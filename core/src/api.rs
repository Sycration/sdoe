//! Engine: project data, undo history and the last design preview, with
//! JSON command dispatch. Every frontend (the Qt application and the C
//! ABI) goes through `Engine::call`.

use crate::analysis::{self, center_point, display_value, model_for, parse_value, point_from_json, set_model};
use crate::design::{self, Generated};
use crate::format::{self, num};
use crate::io;
use crate::multivar;
use crate::model::equation::{Syntax, equations};
use crate::model::select;
use crate::model::terms::{Preset, Term, format_formula, parse_formula, preset_terms, term_label};
use crate::optimize;
use crate::plot::{Plot, Series, data_axis, nice_axis};
use crate::project::*;
use crate::results;
use crate::rng::Rng;
use crate::sheet;
use crate::table::Table;
use serde_json::{Map, Value as Json, json};

const UNDO_LIMIT: usize = 200;

pub struct Engine {
    pub project: Project,
    undo: Vec<Project>,
    redo: Vec<Project>,
    dirty: bool,
    /// the project as last saved or loaded; `dirty` is true when the project differs from it
    saved: Project,
    revision: u64,
    epoch: u64,
    preview: Option<Generated>,
    /// Counts changes of `preview`, so that [`Engine::adopt`] can tell
    /// whether a snapshot replaced it.
    preview_serial: u64,
    /// Counts changes of `saved`.
    saved_serial: u64,
    /// For a snapshot: (revision, epoch, preview_serial, saved_serial) of
    /// the engine it was taken from.
    base: Option<(u64, u64, u64, u64)>,
    /// Cancellation flag of the running command.
    cancel: crate::cancel::Canceller,
    /// Commands that led to the project (see `log`), and the ones undone.
    log: Vec<crate::log::Entry>,
    log_redo: Vec<crate::log::Entry>,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

type R = Result<Json, String>;

fn arg_str<'a>(a: &'a Map<String, Json>, k: &str) -> Result<&'a str, String> {
    a.get(k).and_then(|v| v.as_str()).ok_or_else(|| format!("missing '{k}'"))
}

/// Largest integer that a JSON number holds exactly.
const MAX_EXACT_INT: f64 = 9007199254740991.0;

/// Reads a non-negative integer given as a JSON number or a decimal string.
fn json_u64(v: &Json) -> Option<u64> {
    match v {
        Json::Number(n) => n.as_u64().or_else(|| n.as_f64().filter(|f| *f >= 0.0 && f.fract() == 0.0 && *f <= MAX_EXACT_INT).map(|f| f as u64)),
        Json::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn arg_u64(a: &Map<String, Json>, k: &str) -> Result<u64, String> {
    match a.get(k) {
        Some(v @ (Json::Number(_) | Json::String(_))) => json_u64(v).ok_or_else(|| format!("'{k}' must be a non-negative integer")),
        _ => Err(format!("missing '{k}'")),
    }
}

/// Reads an optional array of row indices; an absent key gives an empty list.
fn arg_rows(a: &Map<String, Json>, k: &str) -> Result<Vec<usize>, String> {
    match a.get(k) {
        None | Some(Json::Null) => Ok(Vec::new()),
        Some(Json::Array(v)) => v
            .iter()
            .map(|x| json_u64(x).filter(|_| !x.is_string()).map(|u| u as usize).ok_or_else(|| format!("'{k}' must hold non-negative integers, not {x}")))
            .collect(),
        Some(_) => Err(format!("'{k}' must be an array of row indices")),
    }
}

/// Reads the id of an existing response.
fn arg_response(p: &Project, a: &Map<String, Json>, k: &str) -> Result<u64, String> {
    let id = arg_u64(a, k)?;
    p.response_index(id).map(|_| id).ok_or_else(|| format!("unknown response {id}"))
}

fn arg_usize(a: &Map<String, Json>, k: &str) -> Result<usize, String> {
    arg_u64(a, k).map(|v| v as usize)
}

fn opt_str<'a>(a: &'a Map<String, Json>, k: &str, d: &'a str) -> &'a str {
    a.get(k).and_then(|v| v.as_str()).unwrap_or(d)
}

/// The stored model of `rid`, created from the current terms when absent.
fn special_entry(p: &mut Project, rid: u64) -> &mut crate::project::ModelSpec {
    if !p.models.contains_key(&rid) {
        let (terms, tr) = model_for(p, rid);
        let terms = crate::model::terms::to_specs(p, &terms);
        p.models.insert(rid, crate::project::ModelSpec { terms, transform: tr, ..Default::default() });
    }
    p.models.get_mut(&rid).unwrap()
}

/// Optional array of ids (numbers or numeric strings); absent or null gives
/// None.
fn arg_ids(a: &Map<String, Json>, k: &str) -> Result<Option<Vec<u64>>, String> {
    match a.get(k) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Array(v)) => v.iter().map(|x| json_u64(x).ok_or_else(|| format!("'{k}' must be a list of ids"))).collect::<Result<Vec<_>, _>>().map(Some),
        _ => Err(format!("'{k}' must be a list of ids")),
    }
}

fn opt_bool(a: &Map<String, Json>, k: &str, d: bool) -> bool {
    a.get(k).and_then(|v| v.as_bool()).unwrap_or(d)
}

/// Coded points, model terms and source name of an evaluation.
/// Points, model, source label and the whole plot of each point (split-plot
/// runs).
type EvalInputs = (Vec<Vec<Option<Coded>>>, Vec<Term>, &'static str, Option<Vec<usize>>);

/// Applies the family parameters of `model.set` (distribution, link,
/// trials, quasi, firth) to `fam`. A new distribution resets the link to
/// its default and drops the options it does not have.
fn family_from_args(p: &Project, rid: u64, mut fam: Family, a: &Map<String, Json>) -> Result<Family, String> {
    if let Some(v) = a.get("distribution") {
        let t = v.as_str().ok_or("'distribution' must be text")?;
        let d = Distribution::parse(t).ok_or_else(|| format!("unknown distribution '{t}'"))?;
        if d != fam.distribution {
            fam = Family { distribution: d, ..Default::default() };
        }
    }
    if let Some(v) = a.get("link") {
        let t = v.as_str().ok_or("'link' must be text")?;
        fam.link = if t.trim().is_empty() { None } else { Some(Link::parse(t).ok_or_else(|| format!("unknown link '{t}'"))?) };
    }
    if let Some(v) = a.get("trials") {
        let t = match v {
            Json::String(s) => s.trim().to_string(),
            Json::Number(n) => n.to_string(),
            Json::Null => String::new(),
            _ => return Err("'trials' must be a response id".into()),
        };
        fam.trials = if t.is_empty() {
            None
        } else {
            let id: u64 = t.parse().map_err(|_| format!("unknown response '{t}'"))?;
            if id == rid || p.response_index(id).is_none() {
                return Err("the trials must be another response".into());
            }
            Some(id)
        };
    }
    if let Some(v) = a.get("quasi") {
        fam.quasi = v.as_bool().ok_or("'quasi' must be true or false")?;
    }
    if let Some(v) = a.get("firth") {
        fam.firth = v.as_bool().ok_or("'firth' must be true or false")?;
    }
    fam.check()?;
    Ok(fam)
}

fn opt_f64(a: &Map<String, Json>, k: &str, d: f64) -> f64 {
    match a.get(k) {
        Some(Json::Number(n)) => n.as_f64().unwrap_or(d),
        Some(Json::String(s)) => format::parse_num(s).unwrap_or(d),
        _ => d,
    }
}

impl Engine {
    pub fn new() -> Engine {
        Engine {
            project: Project::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            dirty: false,
            saved: Project::default(),
            revision: 0,
            epoch: 0,
            preview: None,
            preview_serial: 0,
            saved_serial: 0,
            base: None,
            cancel: crate::cancel::Canceller::new(),
            log: Vec::new(),
            log_redo: Vec::new(),
        }
    }

    /// Handle that cancels the command running on this engine from another
    /// thread, without the engine itself. A cancelled command returns the
    /// error "cancelled" and leaves the engine unchanged; a request made
    /// while no command runs cancels the next one.
    pub fn canceller(&self) -> crate::cancel::Canceller {
        self.cancel.clone()
    }

    /// Copy of the engine without the undo and redo history, for running a
    /// command without holding a lock on this engine. Commands run on the
    /// copy as on the engine itself, except `edit.undo` and `edit.redo`
    /// (the copy has no history). [`Engine::adopt`] takes the result back.
    pub fn snapshot(&self) -> Engine {
        Engine {
            project: self.project.clone(),
            undo: Vec::new(),
            redo: Vec::new(),
            dirty: self.dirty,
            saved: self.saved.clone(),
            revision: self.revision,
            epoch: self.epoch,
            preview: self.preview.clone(),
            preview_serial: self.preview_serial,
            saved_serial: self.saved_serial,
            base: Some((self.revision, self.epoch, self.preview_serial, self.saved_serial)),
            cancel: crate::cancel::Canceller::new(),
            log: Vec::new(),
            log_redo: Vec::new(),
        }
    }

    /// Takes over the changes that commands made on `snap`, a snapshot of
    /// this engine: the project with its undo entries, the design preview
    /// and the saved state. Returns an error, and changes nothing, when the
    /// snapshot changed the project while this engine's project also
    /// changed since the snapshot was taken.
    pub fn adopt(&mut self, snap: Engine) -> Result<(), String> {
        let Some((rev0, epoch0, preview0, saved0)) = snap.base else {
            return Err("the engine passed to adopt is not a snapshot".into());
        };
        let project_changed = snap.revision != rev0 || snap.epoch != epoch0;
        if project_changed && (self.revision != rev0 || self.epoch != epoch0) {
            return Err("the project changed while the command ran; run it again".into());
        }
        if project_changed {
            if snap.epoch != epoch0 {
                // A different project was loaded: its history replaces ours.
                self.undo = snap.undo;
                self.log = snap.log;
            } else {
                self.undo.extend(snap.undo);
                let excess = self.undo.len().saturating_sub(UNDO_LIMIT);
                self.undo.drain(..excess);
                self.log.extend(snap.log);
            }
            self.log_redo.clear();
            self.redo = snap.redo;
            self.project = snap.project;
            self.revision = snap.revision;
            self.epoch = snap.epoch;
            if snap.saved_serial != saved0 && self.saved_serial == saved0 {
                self.saved = snap.saved;
                self.saved_serial += 1;
            }
            self.dirty = self.project != self.saved;
        } else if snap.saved_serial != saved0 {
            self.saved = snap.saved;
            self.saved_serial += 1;
            self.dirty = self.project != self.saved;
        }
        if snap.preview_serial != preview0 {
            self.preview = snap.preview;
            self.preview_serial += 1;
        }
        Ok(())
    }

    fn set_preview(&mut self, g: Option<Generated>) {
        self.preview = g;
        self.preview_serial += 1;
    }

    fn changed(&mut self) {
        self.dirty = self.project != self.saved;
        self.revision += 1;
    }

    /// Marks the current project as the saved state.
    fn mark_clean(&mut self) {
        self.saved = self.project.clone();
        self.saved_serial += 1;
        self.dirty = false;
    }

    /// Runs a mutation with undo support; the snapshot is dropped on error.
    fn mutate<F: FnOnce(&mut Project) -> R>(&mut self, f: F) -> R {
        let snapshot = self.project.clone();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let r = f(&mut self.project);
            crate::expr::refresh(&mut self.project);
            r
        }));
        let outcome = match outcome {
            Ok(r) => r,
            Err(payload) => {
                // a panic leaves the project as it was before the command
                self.project = snapshot;
                std::panic::resume_unwind(payload);
            }
        };
        let outcome = if crate::cancel::cancelled() { Err(crate::cancel::CANCELLED.to_string()) } else { outcome };
        match outcome {
            Ok(v) => {
                if self.project != snapshot {
                    self.undo.push(snapshot);
                    if self.undo.len() > UNDO_LIMIT {
                        self.undo.remove(0);
                    }
                    self.redo.clear();
                    self.set_preview(None);
                    self.changed();
                }
                Ok(v)
            }
            Err(e) => {
                self.project = snapshot;
                Err(e)
            }
        }
    }

    /// Updates the command log after a command that succeeded.
    fn record(&mut self, method: &str, args: &Map<String, Json>, rev: u64, epoch: u64) {
        use crate::log::{Entry, starts_log, unlogged};
        if self.revision == rev && self.epoch == epoch {
            return;
        }
        match method {
            "edit.undo" => {
                if let Some(e) = self.log.pop() {
                    self.log_redo.push(e);
                }
            }
            "edit.redo" => {
                if let Some(e) = self.log_redo.pop() {
                    self.log.push(e);
                }
            }
            m if unlogged(m) => {}
            m => {
                if starts_log(m) || self.epoch != epoch {
                    self.log.clear();
                }
                self.log.push(Entry { method: m.to_string(), params: args.clone() });
                self.log_redo.clear();
            }
        }
    }

    /// Runs the commands of a script in order; see `script.run` in API.md.
    fn run_script(&mut self, a: &Map<String, Json>) -> Result<Json, String> {
        let src = a.get("script").or_else(|| a.get("commands")).ok_or("give 'script' (a script or its text) or 'commands'")?;
        let entries = crate::log::parse(src)?;
        let skip: Vec<String> = match a.get("skip") {
            None | Some(Json::Null) => Vec::new(),
            Some(Json::Array(v)) => v.iter().map(|x| x.as_str().map(String::from).ok_or("'skip' must hold kinds as text")).collect::<Result<_, _>>()?,
            Some(_) => return Err("'skip' must be a list of kinds".into()),
        };
        if let Some(k) = skip.iter().find(|k| !crate::log::KINDS.contains(&k.as_str())) {
            return Err(format!("unknown kind '{k}'; kinds are {}", crate::log::KINDS.join(", ")));
        }
        let keep_going = opt_bool(a, "continue", false);
        let (mut ran, mut skipped, mut failed) = (0, 0, 0);
        let mut results = Vec::new();
        for (i, e) in entries.iter().enumerate() {
            let kind = crate::log::kind(&e.method, &e.params);
            if skip.iter().any(|k| k == kind) {
                skipped += 1;
                continue;
            }
            if e.method.starts_with("script.") {
                return Err(format!("command {} runs a script; scripts cannot run scripts", i + 1));
            }
            let reply: Json = serde_json::from_str(&self.call(&e.method, &Json::Object(e.params.clone()).to_string())).unwrap_or(Json::Null);
            ran += 1;
            let ok = reply["ok"] == json!(true);
            if !ok {
                failed += 1;
                results.push(json!({ "index": i, "method": e.method, "error": reply["error"] }));
                if !keep_going {
                    break;
                }
            }
        }
        Ok(json!({ "commands": entries.len(), "ran": ran, "skipped": skipped, "failed": failed, "errors": results }))
    }

    /// JSON entry point: returns `{"ok":true,"result":...}` or `{"ok":false,"error":...}`.
    pub fn call(&mut self, method: &str, params: &str) -> String {
        let args: Map<String, Json> = if params.trim().is_empty() {
            Map::new()
        } else {
            match serde_json::from_str::<Json>(params) {
                Ok(Json::Object(m)) => m,
                Ok(_) => return json!({"ok": false, "error": "parameters must be a JSON object"}).to_string(),
                Err(e) => return json!({"ok": false, "error": format!("invalid JSON: {e}")}).to_string(),
            }
        };
        let rev = self.revision;
        let epoch = self.epoch;
        let preview_serial = self.preview_serial;
        let saved_serial = self.saved_serial;
        let cancel = self.cancel.clone();
        let res = {
            let _scope = crate::cancel::enter(&cancel);
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.dispatch(method, &args)))
        };
        // A command that completed its change before the request arrived
        // stands; one that changed nothing reports the cancellation (its
        // result may come from loops that stopped early).
        let unchanged = self.revision == rev && self.preview_serial == preview_serial && self.saved_serial == saved_serial;
        if cancel.take() && unchanged {
            return json!({"ok": false, "error": crate::cancel::CANCELLED}).to_string();
        }
        if matches!(res, Ok(Ok(_))) {
            self.record(method, &args, rev, epoch);
        }
        let out = match res {
            Ok(Ok(v)) => json!({"ok": true, "result": v, "changed": self.revision != rev, "revision": self.revision}),
            Ok(Err(e)) => json!({"ok": false, "error": e}),
            Err(payload) => {
                let msg = payload
                    .downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "unknown panic".into());
                json!({"ok": false, "error": format!("internal error: {msg}")})
            }
        };
        out.to_string()
    }

    pub fn dispatch(&mut self, method: &str, a: &Map<String, Json>) -> R {
        match method {
            "app.version" => Ok(json!(env!("CARGO_PKG_VERSION"))),
            "project.new" => {
                self.project = Project::default();
                self.undo.clear();
                self.redo.clear();
                self.set_preview(None);
                self.epoch += 1;
                self.changed();
                self.mark_clean();
                Ok(json!(null))
            }
            "project.open" => {
                let p = io::load_project(arg_str(a, "text")?)?;
                self.project = p;
                self.undo.clear();
                self.redo.clear();
                self.set_preview(None);
                self.epoch += 1;
                self.changed();
                self.mark_clean();
                Ok(json!(null))
            }
            "project.save" => {
                let text = io::save_project(&self.project)?;
                Ok(json!({ "text": text }))
            }
            "project.mark_saved" => {
                self.mark_clean();
                Ok(json!(null))
            }
            "project.state" => Ok(self.state()),
            "project.set" => self.mutate(|p| {
                if let Some(t) = a.get("title").and_then(|v| v.as_str()) {
                    p.title = t.to_string();
                }
                if let Some(t) = a.get("notes").and_then(|v| v.as_str()) {
                    p.notes = t.to_string();
                }
                if let Some(raw) = a.get("mixture_total") {
                    let v = match raw {
                        Json::Number(n) => n.as_f64(),
                        Json::String(s) => format::parse_num(s),
                        _ => None,
                    }
                    .ok_or_else(|| format!("'{}' is not a number", raw.as_str().map(str::to_string).unwrap_or_else(|| raw.to_string())))?;
                    if v <= 0.0 {
                        return Err("the mixture total must be positive".into());
                    }
                    p.mixture_total = v;
                }
                Ok(json!(null))
            }),
            "project.example" => {
                let p = crate::examples::build(opt_str(a, "name", "reactor"))?;
                self.project = p;
                self.undo.clear();
                self.redo.clear();
                self.set_preview(None);
                self.epoch += 1;
                self.changed();
                self.mark_clean();
                Ok(json!(null))
            }
            "edit.undo" => {
                let prev = self.undo.pop().ok_or("nothing to undo")?;
                self.redo.push(std::mem::replace(&mut self.project, prev));
                self.set_preview(None);
                self.changed();
                Ok(json!(null))
            }
            "edit.redo" => {
                let next = self.redo.pop().ok_or("nothing to redo")?;
                self.undo.push(std::mem::replace(&mut self.project, next));
                self.set_preview(None);
                self.changed();
                Ok(json!(null))
            }

            // Sheets -----------------------------------------------------
            "sheet.get" => Ok(serde_json::to_value(sheet::get(&self.project, arg_str(a, "sheet")?)?).unwrap()),
            "sheet.set" => {
                let (s, r, c) = (arg_str(a, "sheet")?.to_string(), arg_usize(a, "row")?, arg_usize(a, "col")?);
                let t = opt_str(a, "text", "").to_string();
                self.mutate(|p| sheet::set(p, &s, r, c, &t).map(|_| json!(null)))
            }
            "sheet.paste" => {
                let (s, r, c) = (arg_str(a, "sheet")?.to_string(), arg_usize(a, "row")?, arg_usize(a, "col")?);
                let t = opt_str(a, "text", "").to_string();
                self.mutate(|p| sheet::paste(p, &s, r, c, &t).map(|e| json!({ "errors": e })))
            }
            "sheet.clear" => {
                let s = arg_str(a, "sheet")?.to_string();
                let (t, l, b, r) = (arg_usize(a, "top")?, arg_usize(a, "left")?, arg_usize(a, "bottom")?, arg_usize(a, "right")?);
                self.mutate(|p| sheet::clear(p, &s, t, l, b, r).map(|_| json!(null)))
            }
            "sheet.copy" => {
                let t = sheet::copy(
                    &self.project,
                    arg_str(a, "sheet")?,
                    arg_usize(a, "top")?,
                    arg_usize(a, "left")?,
                    arg_usize(a, "bottom")?,
                    arg_usize(a, "right")?,
                    opt_bool(a, "header", false),
                )?;
                Ok(json!({ "text": t }))
            }
            "sheet.delete_rows" => {
                let s = arg_str(a, "sheet")?.to_string();
                let rows = arg_rows(a, "rows")?;
                self.mutate(|p| sheet::delete_rows(p, &s, &rows).map(|_| json!(null)))
            }
            "sheet.insert_row" => {
                let s = arg_str(a, "sheet")?.to_string();
                let r = arg_usize(a, "row")?;
                self.mutate(|p| sheet::insert_row(p, &s, r).map(|_| json!(null)))
            }
            "runs.randomize" => {
                let seed = a.get("seed").and_then(|v| v.as_u64()).unwrap_or_else(|| self.revision.wrapping_mul(2654435761) ^ 0x5eed);
                self.mutate(|p| {
                    randomize(p, seed);
                    Ok(json!(null))
                })
            }
            "runs.sort" => {
                // `by`: a column key, or a list of column keys or
                // {column, descending} objects.
                let desc = opt_bool(a, "descending", false);
                let by: Vec<(crate::expr::Col, bool)> = match a.get("by") {
                    None | Some(Json::Null) => vec![(crate::expr::Col::Run, desc)],
                    Some(Json::String(k)) => vec![(crate::data::parse_key(&self.project, k)?, desc)],
                    Some(Json::Array(v)) => v
                        .iter()
                        .map(|x| match x {
                            Json::String(k) => Ok((crate::data::parse_key(&self.project, k)?, desc)),
                            Json::Object(o) => Ok((
                                crate::data::parse_key(&self.project, o.get("column").and_then(Json::as_str).ok_or("each sort column needs 'column'")?)?,
                                o.get("descending").and_then(Json::as_bool).unwrap_or(false),
                            )),
                            _ => Err("'by' must hold column keys".to_string()),
                        })
                        .collect::<Result<_, _>>()?,
                    Some(_) => return Err("'by' must be a column key or a list of them".into()),
                };
                self.mutate(|p| {
                    crate::data::sort(p, &by);
                    Ok(json!(null))
                })
            }
            "runs.select" => {
                let rows = crate::expr::select(&self.project, arg_str(a, "where")?)?;
                Ok(json!({ "rows": rows }))
            }
            "runs.distinct" => {
                let c = crate::data::parse_key(&self.project, arg_str(a, "column")?)?;
                let vals = crate::data::distinct(&self.project, &c);
                Ok(json!({ "values": vals.iter().map(|(v, n)| json!({ "value": v, "count": n })).collect::<Vec<_>>() }))
            }
            "runs.recode" => {
                let c = crate::data::parse_key(&self.project, arg_str(a, "column")?)?;
                let map: Vec<(String, String)> = match a.get("map") {
                    Some(Json::Array(v)) => v
                        .iter()
                        .map(|x| match x.as_array().map(|p| p.as_slice()) {
                            Some([f, t]) => Ok((json_text(f), json_text(t))),
                            _ => Err("'map' must hold [from, to] pairs".to_string()),
                        })
                        .collect::<Result<_, _>>()?,
                    Some(Json::Object(o)) => o.iter().map(|(k, v)| (k.clone(), json_text(v))).collect(),
                    _ => return Err("'map' must hold [from, to] pairs".into()),
                };
                self.mutate(|p| crate::data::recode(p, &c, &map).map(|n| json!({ "changed": n })))
            }
            "runs.validation_split" => {
                let frac = |key: &str| -> Result<f64, String> {
                    let v = opt_f64(a, key, 0.0);
                    if (0.0..1.0).contains(&v) { Ok(v) } else { Err(format!("{key} must be a fraction from 0 to below 1")) }
                };
                let (fv, ft) = (frac("validation")?, frac("test")?);
                if fv + ft >= 1.0 {
                    return Err("the validation and test fractions leave no runs to fit".into());
                }
                let seed = a.get("seed").and_then(|v| v.as_u64()).unwrap_or(1);
                self.mutate(|p| {
                    let changed = validation_split(p, fv, ft, seed);
                    Ok(json!({ "validation": changed.0, "test": changed.1 }))
                })
            }
            "runs.set_status" => {
                let st = RunStatus::from_label(arg_str(a, "status")?).ok_or("bad status")?;
                let rows = arg_rows(a, "rows")?;
                self.mutate(|p| {
                    for r in rows {
                        if let Some(run) = p.runs.get_mut(r) {
                            run.status = st;
                        }
                    }
                    Ok(json!(null))
                })
            }
            "factors.list" => Ok(self.factor_list()),
            "responses.list" => Ok(json!(self
                .project
                .responses
                .iter()
                .map(|r| json!({
                    "id": r.id.to_string(),
                    "name": r.name,
                    "units": r.units,
                    "goal": r.goal.label(),
                    "count": self.project.runs.iter().filter(|x| x.responses.contains_key(&r.id)).count(),
                }))
                .collect::<Vec<_>>())),

            // Design ------------------------------------------------------
            "design.methods" => Ok(serde_json::to_value(design::methods(&self.project)).unwrap()),
            "design.goals" => Ok(design::recommend::goals()),
            "design.recommend" => {
                let budget = match a.get("budget") {
                    None | Some(Json::Null) => None,
                    Some(v) => match v.as_u64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())) {
                        Some(0) => None,
                        Some(b) => Some(b as usize),
                        None if v.as_str().is_some_and(|s| s.trim().is_empty()) => None,
                        None => return Err("'budget' must be a number of runs".into()),
                    },
                };
                let (recs, notes) = design::recommend::recommend(&self.project, arg_str(a, "goal")?, budget)?;
                Ok(json!({ "recommendations": recs, "notes": notes }))
            }
            "design.preview" => {
                let method = arg_str(a, "method")?;
                let opts = a.get("options").and_then(|v| v.as_object()).cloned().unwrap_or_default();
                let g = design::generate(&self.project, method, &opts)?;
                let table = self.preview_table(&g);
                let model = format_formula(&self.project, &g.model);
                let out = json!({
                    "runs": g.runs.len(),
                    "blocks": g.blocks,
                    "notes": g.notes,
                    "table": table,
                    "model": model,
                    "augment": g.keeps_existing,
                });
                if crate::cancel::cancelled() {
                    return Err(crate::cancel::CANCELLED.into());
                }
                self.set_preview(Some(g));
                Ok(out)
            }
            "design.apply" => {
                let g = self.preview.clone().ok_or("preview a design first")?;
                let replace = opt_str(a, "mode", "replace") == "replace" && !g.keeps_existing;
                let rand = opt_bool(a, "randomize", true);
                let seed = a.get("seed").and_then(|v| v.as_u64()).unwrap_or(self.revision + 17);
                self.mutate(|p| {
                    apply_design(p, &g, replace, rand, seed);
                    Ok(json!({ "runs": p.runs.len() }))
                })
            }
            "design.next_run" => self.next_run(a),
            "design.add_run" => {
                let vals = a.get("values").cloned();
                let pt = opt_str(a, "type", "added").to_string();
                self.mutate(|p| {
                    let ri = sheet::new_run(p, &pt);
                    if let Some(Json::Object(m)) = vals {
                        for (k, v) in m {
                            let Ok(id) = k.parse::<u64>() else { continue };
                            let Some(fi) = p.factor_index(id) else { continue };
                            let Some(t) = v.as_str() else { continue };
                            if t.trim().is_empty() {
                                continue;
                            }
                            let val = parse_value(p, fi, t)?;
                            p.runs[ri].settings.insert(id, val);
                        }
                    }
                    Ok(json!({ "row": ri }))
                })
            }

            // Models ------------------------------------------------------
            "model.get" => {
                let rid = arg_response(&self.project, a, "response")?;
                let (terms, tr) = model_for(&self.project, rid);
                let mut transforms = crate::model::effects::transform_labels();
                if !transforms.contains(&tr.label()) {
                    transforms.push(tr.label());
                }
                let p = &self.project;
                let fam = p.models.get(&rid).map(|m| m.family.clone()).unwrap_or_default();
                let trials: Vec<Json> = p.responses.iter().filter(|r| r.id != rid).map(|r| json!([r.id.to_string(), r.name])).collect();
                Ok(json!({
                    "random_blocks": p.models.get(&rid).is_some_and(|m| m.random_blocks),
                    "has_blocks": p.factors.iter().any(|f| f.role == Role::Block),
                    "random_factors": p.factors.iter().filter(|f| f.role == Role::WholePlot).map(|f| f.name.clone()).collect::<Vec<_>>(),
                    "distribution": fam.distribution.label(),
                    "link": fam.link().label(),
                    "trials": fam.trials.map(|t| t.to_string()).unwrap_or_default(),
                    "quasi": fam.quasi,
                    "firth": fam.firth,
                    "distributions": Distribution::all().iter().map(|d| d.label()).collect::<Vec<_>>(),
                    "links": fam.distribution.links().iter().map(|l| l.label()).collect::<Vec<_>>(),
                    "trial_choices": trials,
                    "formula": format_formula(&self.project, &terms),
                    "dispersion": p.models.get(&rid).map(|m| format_formula(p, &crate::model::terms::from_specs(p, &m.dispersion))).unwrap_or_default(),
                    "transform": tr.label(),
                    "terms": terms.iter().map(|t| term_label(&self.project, t)).collect::<Vec<_>>(),
                    "factors": results::model_factor_ids(&self.project, &terms).iter().map(|i| i.to_string()).collect::<Vec<_>>(),
                    "presets": Preset::all().iter().map(|(k, l)| json!([k, l])).collect::<Vec<_>>(),
                    "syntaxes": Syntax::all().iter().map(|(k, l)| json!([k, l])).collect::<Vec<_>>(),
                    "transforms": transforms,
                    "kind": match p.models.get(&rid) {
                        Some(m) if m.nonlinear.is_some() => "nonlinear",
                        Some(m) if m.gp.is_some() => "gp",
                        _ => "linear",
                    },
                    "nonlinear": p.models.get(&rid).and_then(|m| m.nonlinear.clone()),
                    "gp": p.models.get(&rid).and_then(|m| m.gp.clone()),
                    "special_factors": p.models.get(&rid).and_then(|m| m.nonlinear.as_ref()).and_then(|nl| crate::model::nonlin::Model::parse(p, &nl.formula).ok()).map(|m| m.factors.iter().map(|&f| p.factors[f].id.to_string()).collect::<Vec<_>>()),
                }))
            }
            "model.parameters" => {
                let rid = arg_response(&self.project, a, "response")?;
                let ps = crate::model::special::parameters(&self.project, rid, arg_str(a, "formula")?)?;
                Ok(json!(ps))
            }
            "model.nonlinear" => {
                let rid = arg_response(&self.project, a, "response")?;
                let formula = arg_str(a, "formula")?.trim().to_string();
                let mut params = crate::model::special::parameters(&self.project, rid, &formula)?;
                if let Some(v) = a.get("parameters") {
                    let given: Vec<crate::model::nonlin::ParamSpec> = serde_json::from_value(v.clone()).map_err(|e| format!("'parameters': {e}"))?;
                    for q in params.iter_mut() {
                        if let Some(g) = given.iter().find(|g| g.name == q.name) {
                            if !g.start.is_finite() {
                                return Err(format!("the start value of {} must be a number", q.name));
                            }
                            if let (Some(lo), Some(hi)) = (g.lower, g.upper) {
                                if lo > hi {
                                    return Err(format!("the bounds of {} are reversed", q.name));
                                }
                            }
                            *q = g.clone();
                        }
                    }
                }
                let spec = crate::model::nonlin::NonlinearSpec { formula, parameters: params.clone() };
                self.mutate(|p| {
                    let entry = special_entry(p, rid);
                    entry.nonlinear = Some(spec);
                    entry.gp = None;
                    Ok(json!({ "parameters": params }))
                })
            }
            "model.gp" => {
                let rid = arg_response(&self.project, a, "response")?;
                let kernel = crate::model::gp::Kernel::parse(opt_str(a, "kernel", "gauss")).ok_or("'kernel' must be gauss or matern52")?;
                let spec = crate::model::gp::GpSpec { kernel, nugget: opt_bool(a, "nugget", false) };
                self.mutate(|p| {
                    let entry = special_entry(p, rid);
                    entry.gp = Some(spec);
                    entry.nonlinear = None;
                    Ok(json!(null))
                })
            }
            "model.linear" => {
                let rid = arg_response(&self.project, a, "response")?;
                self.mutate(|p| {
                    if let Some(m) = p.models.get_mut(&rid) {
                        m.nonlinear = None;
                        m.gp = None;
                    }
                    Ok(json!(null))
                })
            }
            "model.set" => {
                let rid = arg_response(&self.project, a, "response")?;
                let formula = a.get("formula").and_then(|v| v.as_str()).map(String::from);
                let tr = a.get("transform").and_then(|v| v.as_str()).map(String::from);
                let dispersion = match a.get("dispersion") {
                    None => None,
                    Some(v) => Some(v.as_str().ok_or("'dispersion' must be a formula")?.to_string()),
                };
                let hier = opt_bool(a, "hierarchy", false);
                let family_args = ["distribution", "link", "trials", "quasi", "firth"].iter().any(|k| a.contains_key(*k));
                let random_blocks = match a.get("random_blocks") {
                    None => None,
                    Some(v) => Some(v.as_bool().ok_or("'random_blocks' must be true or false")?),
                };
                let a2 = a.clone();
                self.mutate(|p| {
                    p.response_index(rid).ok_or("unknown response")?;
                    let (mut terms, mut transform) = model_for(p, rid);
                    let mut fam = p.models.get(&rid).map(|m| m.family.clone()).unwrap_or_default();
                    if family_args {
                        fam = family_from_args(p, rid, fam, &a2)?;
                        if !fam.is_normal() {
                            transform = Transform::None;
                        }
                    }
                    if let Some(f) = formula {
                        terms = parse_formula(p, &f)?;
                        if hier {
                            terms = crate::model::terms::complete_hierarchy(&terms);
                        }
                        if terms.is_empty() {
                            return Err("the model needs at least one term".into());
                        }
                    }
                    if let Some(t) = tr {
                        transform = Transform::parse(&t).ok_or("unknown transform")?;
                        if transform != Transform::None && !fam.is_normal() {
                            return Err("transforms apply to responses with the normal distribution".into());
                        }
                    }
                    // Variance model: normal responses, no block or
                    // whole-plot factors (random effects).
                    let disp_specs = match &dispersion {
                        Some(f) if !f.trim().is_empty() => {
                            let mut dt = parse_formula(p, f)?;
                            if hier {
                                dt = crate::model::terms::complete_hierarchy(&dt);
                            }
                            dt.retain(|t| !t.is_intercept());
                            if let Some(t) = dt.iter().find(|t| t.factors().any(|fi| matches!(p.factors[fi].role, Role::Block | Role::WholePlot))) {
                                return Err(format!("the variance model cannot contain block or whole-plot factors ({})", term_label(p, t)));
                            }
                            if !dt.is_empty() && !fam.is_normal() {
                                return Err("a variance model applies to responses with the normal distribution".into());
                            }
                            Some(crate::model::terms::to_specs(p, &dt))
                        }
                        Some(_) => Some(Vec::new()),
                        None => None,
                    };
                    set_model(p, rid, &terms, transform);
                    if let Some(m) = p.models.get_mut(&rid) {
                        if let Some(d) = disp_specs {
                            m.dispersion = d;
                        }
                        if !fam.is_normal() {
                            m.dispersion.clear();
                        }
                        m.family = fam;
                        if let Some(rb) = random_blocks {
                            m.random_blocks = rb;
                        }
                    }
                    Ok(json!(null))
                })
            }
            "model.preset" => {
                let rid = arg_response(&self.project, a, "response")?;
                let preset = Preset::parse(arg_str(a, "preset")?).ok_or("unknown preset")?;
                let env = opt_bool(a, "env_interactions", false);
                self.mutate(|p| {
                    let (_, tr) = model_for(p, rid);
                    let terms = preset_terms(p, preset, env);
                    set_model(p, rid, &terms, tr);
                    Ok(json!(null))
                })
            }
            "model.remove_term" => {
                let rid = arg_response(&self.project, a, "response")?;
                let label = arg_str(a, "term")?.to_string();
                self.mutate(|p| {
                    let (mut terms, tr) = model_for(p, rid);
                    let before = terms.len();
                    let target = terms.iter().find(|t| term_label(p, t) == label).cloned().ok_or("term not in model")?;
                    if terms.iter().any(|t| t.contains(&target)) {
                        return Err(format!("{label} is part of a higher-order term in the model; remove that term first"));
                    }
                    terms.retain(|t| *t != target);
                    if terms.len() == before || terms.is_empty() {
                        return Err("cannot remove the last term".into());
                    }
                    set_model(p, rid, &terms, tr);
                    Ok(json!(null))
                })
            }
            "model.select" => {
                let rid = arg_response(&self.project, a, "response")?;
                let method = opt_str(a, "method", "aicc").to_string();
                let alpha = opt_f64(a, "alpha", 0.10);
                let pool_name = opt_str(a, "pool", "current").to_string();
                let env = opt_bool(a, "env_interactions", false);
                self.mutate(|p| {
                    let (cur, tr) = model_for(p, rid);
                    let pool: Vec<Term> = match Preset::parse(&pool_name) {
                        Some(pr) => {
                            let mut v = preset_terms(p, pr, env);
                            for t in &cur {
                                if !v.contains(t) {
                                    v.push(t.clone());
                                }
                            }
                            v
                        }
                        None => cur.clone(),
                    };
                    let (terms, log) = if method == "backward" {
                        select::backward_p(p, rid, &pool, tr, alpha)?
                    } else {
                        let start = preset_terms(p, Preset::Linear, false);
                        let start: Vec<Term> = start.into_iter().filter(|t| pool.contains(t)).collect();
                        select::stepwise_aicc(p, rid, &pool, tr, &start)?
                    };
                    if terms.is_empty() {
                        return Err("selection removed every term".into());
                    }
                    set_model(p, rid, &terms, tr);
                    let steps: Vec<String> = log
                        .iter()
                        .map(|s| {
                            if s.term.is_empty() {
                                format!("{} (criterion {})", s.action, num(s.criterion, 5))
                            } else if s.criterion.is_nan() {
                                format!("{} {}", s.action, s.term)
                            } else {
                                format!("{} {} ({})", s.action, s.term, num(s.criterion, 5))
                            }
                        })
                        .collect();
                    Ok(json!({ "steps": steps, "formula": format_formula(p, &terms) }))
                })
            }
            "model.compare" => self.model_compare(a),
            "model.auto" => {
                let rid = arg_response(&self.project, a, "response")?;
                let env = opt_bool(a, "env_interactions", true);
                self.mutate(|p| {
                    let cands = select::auto_model(p, rid, env)?;
                    let best = cands[0].clone();
                    set_model(p, rid, &best.terms, best.transform);
                    let mut t = Table::new(&["Transform", "Terms", "Predicted R² (original scale)", "Adjusted R²", "AICc"], &[false, true, true, true, true]);
                    for (i, c) in cands.iter().enumerate() {
                        t.push(
                            vec![c.transform.label(), c.terms.len().to_string(), format::fixed(c.pred_r2, 4), format::fixed(c.adj_r2, 4), format::fixed(c.aicc, 2)],
                            "",
                            if i == 0 { "good" } else { "" },
                        );
                    }
                    Ok(json!({ "table": t, "formula": format_formula(p, &best.terms), "transform": best.transform.label() }))
                })
            }

            // Analysis ----------------------------------------------------
            "analysis.fit" => results::fit_summary(&self.project, arg_response(&self.project, a, "response")?),
            "analysis.equation" => {
                let p = &self.project;
                let rid = arg_response(&self.project, a, "response")?;
                let f = results::fit_for(p, rid)?;
                let ri = p.response_index(rid).ok_or("unknown response")?;
                if let Some(nl) = &f.nonlinear {
                    // The formula (actual units) and the estimates.
                    let mut text = format!("{} = {}\n", p.responses[ri].name, nl.spec.formula);
                    for (k, name) in nl.model.params.iter().enumerate() {
                        text.push_str(&format!("{name} = {}\n", num(nl.theta[k], 10)));
                    }
                    return Ok(json!({ "text": text }));
                }
                if f.gp.is_some() {
                    return Ok(json!({ "text": "A Gaussian-process model has no closed-form equation: the prediction is the mean plus a weighted sum of the correlations with the runs." }));
                }
                let actual = opt_str(a, "units", "actual") == "actual";
                let syntax = Syntax::parse(opt_str(a, "syntax", "plain"));
                let eqs = equations(p, &f, &p.responses[ri].name, actual, syntax, 6);
                let mut text = String::new();
                let comment = match syntax {
                    Syntax::Plain => Some(""),
                    Syntax::Python => Some("# "),
                    Syntax::C => Some("// "),
                    Syntax::Latex => Some("% "),
                    Syntax::Excel => None,
                };
                if syntax == Syntax::Python && eqs.iter().any(|e| e.text.contains("math.")) {
                    text.push_str("import math\n");
                }
                if let (false, Some(c), Some(note)) = (actual, comment, crate::model::equation::coded_note(p, &f)) {
                    text.push_str(&format!("{c}{note}\n"));
                }
                for e in &eqs {
                    if !e.condition.is_empty() {
                        text.push_str(&format!("{}{}:\n", comment.unwrap_or(""), e.condition));
                    }
                    text.push_str(&e.text);
                    text.push('\n');
                    if let Some(x) = &e.explicit {
                        text.push_str(x);
                        text.push('\n');
                    }
                    if eqs.len() > 1 {
                        text.push('\n');
                    }
                }
                Ok(json!({ "text": text.trim_end(), "count": eqs.len() }))
            }
            "analysis.predict" => {
                let p = &self.project;
                let rid = arg_response(&self.project, a, "response")?;
                let f = results::fit_for(p, rid)?;
                let pt = point_from_json(p, a.get("values"))?;
                let pr = f.predict_point(&pt, 0.05).ok_or("missing factor values")?;
                Ok(json!({ "y": num(pr.y, 6), "ci": [num(pr.ci.0, 5), num(pr.ci.1, 5)], "pi": [num(pr.pi.0, 5), num(pr.pi.1, 5)] }))
            }
            "analysis.plot" => self.analysis_plot(a),
            "analysis.robustness" => results::robustness(&self.project, arg_response(&self.project, a, "response")?, opt_str(a, "sn", "nominal")),
            "analysis.summary" => multivar::summary(&self.project),
            "analysis.pca" => {
                let rids = multivar::chosen(&self.project, arg_ids(a, "responses")?.as_deref())?;
                multivar::pca_report(&self.project, &rids, opt_bool(a, "scale", true))
            }
            "analysis.pls" => {
                let p = &self.project;
                let rids = multivar::chosen(p, arg_ids(a, "responses")?.as_deref())?;
                let terms = multivar::terms(p, &rids, opt_str(a, "formula", ""), opt_str(a, "preset", ""))?;
                let ncomp = match a.get("components") {
                    None | Some(Json::Null) => 0,
                    Some(v) => json_u64(v).filter(|&k| k <= 50).ok_or("'components' must be a whole number from 0 (automatic) to 50")? as usize,
                };
                multivar::pls_report(p, &rids, &terms, ncomp, opt_bool(a, "scale", true))
            }
            "analysis.manova" => {
                let p = &self.project;
                let rids = multivar::chosen(p, arg_ids(a, "responses")?.as_deref())?;
                let terms = multivar::terms(p, &rids, opt_str(a, "formula", ""), opt_str(a, "preset", ""))?;
                multivar::manova_report(p, &rids, &terms, opt_str(a, "test", "pillai"))
            }
            "analysis.save_component" => {
                let rids = multivar::chosen(&self.project, arg_ids(a, "responses")?.as_deref())?;
                let scale = opt_bool(a, "scale", true);
                let k = arg_usize(a, "component")?;
                let d = multivar::data(&self.project, &rids, &[Term(Vec::new())])?;
                let pc = multivar::pca(&d.y, scale)?;
                if k == 0 || k > d.names.len() {
                    return Err(format!("'component' must be from 1 to {}", d.names.len()));
                }
                let formula = multivar::component_formula(&d.names, &pc, k - 1);
                let base = opt_str(a, "name", "").trim().to_string();
                self.mutate(|p| {
                    let mut name = if base.is_empty() { format!("PC{k}") } else { base.clone() };
                    let mut i = 2;
                    while p.responses.iter().any(|r| r.name.eq_ignore_ascii_case(&name)) {
                        name = format!("{} ({i})", if base.is_empty() { format!("PC{k}") } else { base.clone() });
                        i += 1;
                    }
                    let ri = crate::sheet::new_response(p, &name);
                    crate::expr::check_formula(p, ri, &formula)?;
                    p.responses[ri].formula = formula.clone();
                    Ok(json!({ "id": p.responses[ri].id, "name": name, "formula": formula }))
                })
            }

            // Evaluation ---------------------------------------------------
            "evaluate.run" => self.evaluate(a),
            "evaluate.sample_size" => self.sample_size(a),

            // Optimisation --------------------------------------------------
            "optimize.get" => Ok(self.optimize_get()),
            "optimize.set" => {
                let s = parse_opt_settings(&self.project, a)?;
                self.mutate(|p| {
                    p.optimize = s;
                    Ok(json!(null))
                })
            }
            "optimize.run" => self.optimize_run(a),
            "optimize.pareto" => self.optimize_pareto(a),
            "design.bayes" => {
                let p = &self.project;
                let rid = arg_response(p, a, "response")?;
                let runs = match a.get("runs") {
                    None | Some(Json::Null) => 1,
                    Some(v) => json_u64(v).filter(|&k| (1..=20).contains(&k)).ok_or("'runs' must be a whole number from 1 to 20")? as usize,
                };
                let env_now = point_from_json(p, a.get("env"))?;
                let xi = opt_f64(a, "xi", 0.0);
                if !(xi >= 0.0) {
                    return Err("'xi' must be 0 or more".into());
                }
                crate::bayesopt::propose(p, rid, runs, &env_now, xi)
            }
            "optimize.profile" => self.optimize_profile(a),
            "optimize.simulate" => self.optimize_simulate(a),
            "optimize.control_law" => self.control_law(a),

            // Command log ---------------------------------------------------
            "log.get" => {
                let mut s = crate::log::script(&self.log);
                s["text"] = json!(serde_json::to_string_pretty(&crate::log::script(&self.log)).unwrap());
                Ok(s)
            }
            "log.clear" => {
                self.log.clear();
                self.log_redo.clear();
                Ok(json!(null))
            }
            "script.run" => self.run_script(a),

            // Exploration ---------------------------------------------------
            "explore.columns" => Ok(json!(crate::explore::columns(&self.project)
                .iter()
                .map(|c| json!({
                    "key": crate::data::key(c),
                    "name": crate::data::name(&self.project, c),
                    "kind": if matches!(c, crate::expr::Col::Response(_)) { "response" } else { "factor" },
                    "categorical": crate::data::levels(&self.project, c).is_some(),
                }))
                .collect::<Vec<_>>())),
            "explore.summary" => {
                let scope = crate::explore::Scope::new(&self.project, opt_bool(a, "excluded", false), a.get("where").and_then(Json::as_str))?;
                Ok(json!({ "table": crate::explore::summary(&self.project, &scope) }))
            }
            "explore.plot" => self.explore_plot(a),

            // Quality tools -------------------------------------------------
            "quality.kinds" => Ok(crate::quality::kind_names()),
            "quality.options" => Ok(json!(crate::quality::options(&self.project, arg_str(a, "kind")?)?)),
            "quality.run" => {
                let scope = crate::explore::Scope::new(&self.project, opt_bool(a, "excluded", false), a.get("where").and_then(Json::as_str))?;
                let empty = Map::new();
                let o = match a.get("options") {
                    Some(Json::Object(m)) => m,
                    None | Some(Json::Null) => &empty,
                    Some(_) => return Err("'options' must be an object".into()),
                };
                Ok(crate::quality::run(&self.project, arg_str(a, "kind")?, o, &scope)?.to_json())
            }

            // Import / export ----------------------------------------------
            "import.preview" => {
                let (src, marks) = import_source(a)?;
                Ok(serde_json::to_value(io::import_preview(&self.project, &src, &marks)?).unwrap())
            }
            "import.apply" => {
                let (src, marks) = import_source(a)?;
                let mapping: Vec<String> = match a.get("mapping") {
                    None | Some(Json::Null) => Vec::new(),
                    Some(Json::Array(v)) => v
                        .iter()
                        .map(|x| x.as_str().map(String::from).ok_or_else(|| format!("'mapping' must hold target keys as text, not {x}")))
                        .collect::<Result<_, _>>()?,
                    Some(_) => return Err("'mapping' must be an array of target keys".into()),
                };
                let replace = opt_str(a, "mode", "append") == "replace";
                self.mutate(|p| io::import_apply(p, &src, &mapping, replace, &marks).map(|r| serde_json::to_value(r).unwrap()))
            }
            "export.csv" => Ok(json!({ "text": io::export_runs_csv(&self.project)? })),
            "export.report" => self.export_report(a),
            "export.r" => Ok(json!({ "text": crate::rscript::script(&self.project) })),
            "export.python" => Ok(json!({ "text": crate::pyscript::script(&self.project) })),
            _ => Err(format!("unknown method '{method}'")),
        }
    }

    fn explore_plot(&self, a: &Map<String, Json>) -> Result<Json, String> {
        let p = &self.project;
        let scope = crate::explore::Scope::new(p, opt_bool(a, "excluded", false), a.get("where").and_then(Json::as_str))?;
        let col = |k: &str| -> Result<crate::expr::Col, String> { crate::data::parse_key(p, arg_str(a, k)?) };
        let cols = || -> Result<Vec<crate::expr::Col>, String> {
            match a.get("columns") {
                Some(Json::Array(v)) => v.iter().map(|x| crate::data::parse_key(p, x.as_str().ok_or("'columns' must hold column keys")?)).collect(),
                None | Some(Json::Null) => Ok(crate::explore::columns(p)),
                Some(_) => Err("'columns' must be a list of column keys".into()),
            }
        };
        let kind = arg_str(a, "kind")?;
        Ok(match kind {
            "distribution" => {
                let (plots, table) = crate::explore::distribution(p, &scope, &col("column")?)?;
                json!({ "plots": plots, "table": table })
            }
            "box" => {
                let by = match a.get("by").and_then(Json::as_str).filter(|s| !s.is_empty()) {
                    Some(k) => Some(crate::data::parse_key(p, k)?),
                    None => None,
                };
                let (plot, table) = crate::explore::box_plot(p, &scope, &col("column")?, by.as_ref())?;
                json!({ "plots": [plot], "table": table })
            }
            "scatter_matrix" => {
                let c = cols()?;
                let c: Vec<_> = if a.get("columns").is_some() { c } else { c.into_iter().take(6).collect() };
                let plots = crate::explore::scatter_matrix(p, &scope, &c)?;
                json!({ "plots": plots, "size": c.len() })
            }
            "correlation" => {
                let (plot, table) = crate::explore::correlation(p, &scope, &cols()?)?;
                json!({ "plots": [plot], "table": table })
            }
            _ => return Err(format!("unknown plot kind '{kind}'; use distribution, box, scatter_matrix or correlation")),
        })
    }

    /// The report in a format (`html`, `pdf`, `docx`) and template.
    fn export_report(&mut self, a: &Map<String, Json>) -> R {
        let template = crate::report::Template::parse(opt_str(a, "template", "full"))?;
        let format = opt_str(a, "format", "html").to_string();
        // The optimum, when a response has a goal (and the optimiser finds
        // one); the report leaves it out otherwise.
        let opt = if template != crate::report::Template::Data && self.project.responses.iter().any(|r| r.goal != crate::project::Goal::None) {
            self.optimize_run(&Map::new()).ok().and_then(|r| serde_json::from_value::<Table>(r["table"].clone()).ok())
        } else {
            None
        };
        let blocks = crate::report::blocks(&self.project, template, opt.as_ref());
        Ok(match format.as_str() {
            "html" => json!({ "html": crate::report::html(&blocks) }),
            "pdf" => json!({ "data": crate::xlsx::base64_encode(&crate::report_pdf::pdf(&blocks)) }),
            "docx" => json!({ "data": crate::xlsx::base64_encode(&crate::report_docx::docx(&blocks)) }),
            f => return Err(format!("unknown format '{f}'; use html, pdf or docx")),
        })
    }

    fn state(&self) -> Json {
        let p = &self.project;
        let done = p.runs.iter().filter(|r| r.status == RunStatus::Done || r.status.is_held_out()).count();
        json!({
            "title": p.title,
            "notes": p.notes,
            "dirty": self.dirty,
            "can_undo": !self.undo.is_empty(),
            "can_redo": !self.redo.is_empty(),
            "revision": self.revision,
            "epoch": self.epoch,
            "factors": p.factors.len(),
            "responses": p.responses.len(),
            "runs": p.runs.len(),
            "done": done,
            "mixture_total": p.mixture_total,
            "has_mixture": p.factors.iter().any(|f| f.is_mixture()),
            "has_env": p.factors.iter().any(|f| f.role == Role::Environmental),
            "constraints": p.constraints.len(),
            "design": p.design.as_ref().map(|d| json!({ "method": d.method, "notes": d.notes })),
        })
    }

    fn factor_list(&self) -> Json {
        let p = &self.project;
        let center = center_point(p);
        json!(p
            .factors
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let (lo, hi) = f.range();
                let levels: Vec<String> = match &f.kind {
                    FactorKind::Categorical { levels } => levels.clone(),
                    FactorKind::Discrete { levels } => levels.iter().map(|v| num(*v, 10)).collect(),
                    _ => vec![],
                };
                json!({
                    "id": f.id.to_string(),
                    "symbol": f.symbol,
                    "name": f.name,
                    "units": f.units,
                    "kind": format!("{:?}", f.kind).split_whitespace().next().unwrap_or("").to_string(),
                    "role": f.role.label(),
                    "numeric": f.is_numeric(),
                    "categorical": f.is_categorical(),
                    "low": lo,
                    "high": hi,
                    "levels": levels,
                    "center": display_value(p, i, center[i]),
                    "condition": crate::condition::describe(p, i),
                })
            })
            .collect::<Vec<_>>())
    }

    fn preview_table(&self, g: &Generated) -> Table {
        let p = &self.project;
        let shown: Vec<usize> = (0..p.factors.len())
            .filter(|&f| g.runs.iter().any(|r| r.coded[f].is_some() || r.env[f].is_some()))
            .collect();
        let split = g.runs.iter().any(|r| r.whole_plot.is_some());
        let mut cols: Vec<String> = vec!["#".into(), "Type".into()];
        if g.blocks > 1 {
            cols.push("Block".into());
        }
        if split {
            cols.push("Whole plot".into());
        }
        cols.extend(shown.iter().map(|&f| format!("{}: {}", p.factors[f].symbol, p.factors[f].name)));
        let colrefs: Vec<&str> = cols.iter().map(String::as_str).collect();
        let mut numeric = vec![true, false];
        if g.blocks > 1 {
            numeric.push(true);
        }
        if split {
            numeric.push(true);
        }
        numeric.extend(shown.iter().map(|&f| p.factors[f].is_numeric()));
        let mut t = Table::new(&colrefs, &numeric);
        for (i, r) in g.runs.iter().enumerate() {
            let mut row = vec![(i + 1).to_string(), r.point_type.clone()];
            if g.blocks > 1 {
                row.push((r.block + 1).to_string());
            }
            if split {
                row.push(r.whole_plot.map(|w| (w + 1).to_string()).unwrap_or_default());
            }
            for &f in &shown {
                row.push(match (&r.coded[f], &r.env[f]) {
                    (Some(c), _) => display_value(p, f, Some(*c)),
                    (None, Some(Value::Num(x))) => num(*x, 6),
                    (None, Some(Value::Text(s))) => s.clone(),
                    _ => String::new(),
                });
            }
            t.push(row, "", "");
        }
        t
    }

    fn analysis_plot(&self, a: &Map<String, Json>) -> R {
        let p = &self.project;
        let rid = arg_response(&self.project, a, "response")?;
        let kind = arg_str(a, "kind")?;
        if kind == "data" {
            let fid = arg_u64(a, "x")?;
            let fi = p.factor_index(fid).ok_or("unknown factor")?;
            return Ok(serde_json::to_value(results::data_scatter(p, rid, fi)?).unwrap());
        }
        let f = results::fit_for(p, rid)?;
        if (f.nonlinear.is_some() || f.gp.is_some()) && (matches!(kind, "boxcox" | "pareto" | "halfnormal") || (f.gp.is_some() && kind == "cooks")) {
            return Err(format!("this plot applies to linear models; the response has a {} model", if f.gp.is_some() { "Gaussian-process" } else { "nonlinear" }));
        }
        let current = point_from_json(p, a.get("values"))?;
        let factor = |k: &str| -> Result<usize, String> { p.factor_index(arg_u64(a, k)?).ok_or_else(|| "unknown factor".to_string()) };
        let plot: Plot = match kind {
            "pred_actual" => results::plot_pred_actual(p, &f, rid),
            "resid_fitted" => results::plot_resid_fitted(p, &f),
            "resid_normal" => results::plot_resid_normal(p, &f),
            "resid_order" => results::plot_resid_order(p, &f),
            "cooks" => results::plot_cooks(p, &f),
            "boxcox" => results::plot_boxcox(&f)?,
            "pareto" => results::plot_pareto(&f),
            "halfnormal" => results::plot_half_normal(&f),
            "interaction" => results::interaction(p, &f, rid, factor("x")?, factor("y")?, &current),
            "contour" => results::contour(p, &f, rid, factor("x")?, factor("y")?, &current)?,
            "surface" => results::surface(p, &f, rid, factor("x")?, factor("y")?, &current, opt_f64(a, "azimuth", 35.0), opt_f64(a, "elevation", 30.0))?,
            "profiler" => {
                let set = if opt_bool(a, "average", false) { Some(crate::model::validate::averaging_set(p, rid)?) } else { None };
                let (plots, info) = results::profiler(p, &f, rid, &current, results::Band::parse(opt_str(a, "band", "ci"))?, set.as_deref());
                return Ok(json!({ "plots": plots, "prediction": info }));
            }
            _ => return Err(format!("unknown plot '{kind}'")),
        };
        Ok(serde_json::to_value(plot).unwrap())
    }

    /// Runs and model of `evaluate.run` and `evaluate.sample_size`: the coded
    /// points, the model terms and the name of the source.
    fn evaluate_inputs(&self, a: &Map<String, Json>) -> Result<EvalInputs, String> {
        let p = &self.project;
        let preview = opt_str(a, "source", "runs") == "preview";
        // Whole plots: from the whole-plot factor of the current runs, and
        // from the generated whole plots of a preview.
        let wp_fi = p.factors.iter().position(|f| f.role == Role::WholePlot);
        let wp_key = |r: &Run| -> Option<usize> {
            let wi = wp_fi?;
            let v = r.settings.get(&p.factors[wi].id)?;
            Some(match v {
                Value::Text(t) => p.factors[wi].level_index(t).unwrap_or(usize::MAX / 2 + t.len()),
                Value::Num(x) => (*x as i64).unsigned_abs() as usize + 1_000_000,
            })
        };
        let active: Vec<&Run> = p.runs.iter().filter(|r| r.status.is_fitted()).collect();
        let mut groups: Option<Vec<usize>> = None;
        let points: Vec<Vec<Option<Coded>>> = if preview {
            let g = self.preview.as_ref().ok_or("no design preview")?;
            let mut pts: Vec<Vec<Option<Coded>>> = if g.keeps_existing {
                active.iter().map(|r| p.coded_run(r)).collect()
            } else {
                vec![]
            };
            if g.runs.iter().any(|r| r.whole_plot.is_some()) {
                let base = 10_000_000;
                let mut gs: Vec<usize> = if g.keeps_existing { active.iter().enumerate().map(|(i, r)| wp_key(r).unwrap_or(2 * base + i)).collect() } else { vec![] };
                gs.extend(g.runs.iter().enumerate().map(|(i, r)| r.whole_plot.map(|w| base + w).unwrap_or(3 * base + i)));
                groups = Some(gs);
            }
            for r in &g.runs {
                let mut pt = r.coded.clone();
                for (f, v) in r.env.iter().enumerate() {
                    if let Some(v) = v {
                        pt[f] = p.code(f, v);
                    }
                }
                pts.push(pt);
            }
            pts
        } else {
            if wp_fi.is_some() {
                groups = Some(active.iter().enumerate().map(|(i, r)| wp_key(r).unwrap_or(20_000_000 + i)).collect());
            }
            active.iter().map(|r| p.coded_run(r)).collect()
        };
        let formula = opt_str(a, "formula", "");
        let terms = if formula.trim().is_empty() {
            match Preset::parse(opt_str(a, "preset", "")) {
                Some(pr) => preset_terms(p, pr, opt_bool(a, "env_interactions", false)),
                None => match &self.preview {
                    Some(g) if preview => g.model.clone(),
                    _ => analysis::default_terms(p),
                },
            }
        } else {
            parse_formula(p, formula)?
        };
        Ok((points, terms, if preview { "Design preview" } else { "Current runs" }, groups))
    }

    fn evaluate(&self, a: &Map<String, Json>) -> R {
        let p = &self.project;
        let (points, terms, _, groups) = self.evaluate_inputs(a)?;
        let o = design::power::options_from_json(a)?;
        let e = design::evaluate::evaluate_grouped(p, &points, groups.as_deref(), &terms, &o)?;
        let mut t = Table::new(&["Term", "Std. error / σ", "VIF"], &[false, true, true]);
        for i in 0..e.kept_labels.len() {
            t.push(
                vec![
                    e.kept_labels[i].clone(),
                    format::fixed(e.se_unit[i], 4),
                    if e.vif[i].is_finite() { format::fixed(e.vif[i], 2) } else { String::new() },
                ],
                "",
                "",
            );
        }
        let pct = |x: f64| if x.is_finite() { format!("{:.1} %", 100.0 * x) } else { String::new() };
        let detect_title = if o.glm.is_some() {
            format!("Detectable effect, link scale ({} power)", pct(o.target))
        } else {
            format!("Detectable effect / σ ({} power)", pct(o.target))
        };
        let mut pcols = vec!["Term", "df", "Power", &detect_title];
        let mut pnum = vec![false, true, true, true];
        if e.split.is_some() {
            pcols.insert(2, "Error df");
            pnum.insert(2, true);
        }
        let mut pw = Table::new(&pcols, &pnum);
        for tp in &e.term_power {
            let mut row = vec![tp.label.clone(), tp.df.to_string()];
            if e.split.is_some() {
                row.push(num(tp.den_df, 4));
            }
            pw.push(
                row.into_iter()
                    .chain([
                    pct(tp.power),
                    if tp.detectable.is_finite() { num(tp.detectable, 4) } else { String::new() },
                    ])
                    .collect(),
                "",
                if tp.power < o.target { "muted" } else { "" },
            );
        }
        let stats = vec![
            ("Runs".to_string(), e.n.to_string()),
            ("Model coefficients".into(), e.p.to_string()),
        ];
        let mut stats = stats;
        if let Some((nw, df_w, df_s)) = e.split {
            stats.push(("Whole plots".into(), nw.to_string()));
            stats.push(("Whole-plot error df".into(), num(df_w, 4)));
            stats.push(("Subplot error df".into(), num(df_s, 4)));
        } else {
            stats.push(("Residual df".into(), num(e.df_resid, 4)));
            stats.push(("Pure error df".into(), num(e.pure_error_df, 4)));
            stats.push(("Lack-of-fit df".into(), if e.df_resid > 0.0 { num(e.lack_of_fit_df, 4) } else { String::new() }));
        }
        stats.extend(vec![
            ("D-efficiency".into(), format!("{} %", format::fixed(e.d_eff, 2))),
            ("G-efficiency".into(), if e.g_eff.is_finite() { format!("{} %", format::fixed(e.g_eff, 2)) } else { String::new() }),
            ("A (trace of (X'X)⁻¹)".into(), num(e.a_value, 5)),
            ("Average prediction variance".into(), num(e.i_value, 5)),
        ]);
        if let Some(hw) = o.half_width {
            stats.push((format!("Fraction of design space with half-width ≤ {} σ", num(hw, 4)), pct(e.fds_fraction)));
        }
        // Correlation heat map.
        let k = e.corr_labels.len();
        let mut values = Vec::new();
        for i in 0..k {
            for j in 0..k {
                values.push(e.corr[(i, j)].abs());
            }
        }
        let corr_plot = Plot {
            title: "Correlation of model terms (|r|)".into(),
            x: crate::plot::category_axis(&e.corr_labels),
            y: crate::plot::Axis { min: k as f64 - 0.5, max: -0.5, ticks: crate::plot::category_axis(&e.corr_labels).ticks, hidden: false },
            heatmap: Some(crate::plot::Heatmap {
                nx: k,
                ny: k,
                x0: 0.0,
                x1: k as f64 - 1.0,
                y0: 0.0,
                y1: k as f64 - 1.0,
                values,
                vmin: 0.0,
                vmax: 1.0,
                diverging: false,
                row_labels: e.corr_labels.clone(),
                col_labels: e.corr_labels.clone(),
            }),
            kind: "matrix",
            ..Default::default()
        };
        let n = e.fds.len();
        let fx: Vec<f64> = (0..n).map(|i| (i as f64 + 0.5) / n as f64).collect();
        let fds_plot = Plot {
            title: "Fraction of design space".into(),
            x_label: "Fraction of design space".into(),
            y_label: "Scaled prediction variance".into(),
            x: nice_axis(0.0, 1.0, 6, true),
            // The half-width limit is drawn when it is near the curve, so that
            // a distant limit does not compress the curve.
            y: {
                let top = e.fds.last().copied().unwrap_or(0.0);
                let mut v = e.fds.clone();
                if e.spv_limit.is_finite() && e.spv_limit <= 1.5 * top {
                    v.push(e.spv_limit);
                }
                data_axis(&v, 6)
            },
            series: {
                let mut v = vec![Series::new("SPV", "line", fx, e.fds.clone(), 0)];
                if e.spv_limit.is_finite() && e.spv_limit <= 1.5 * e.fds.last().copied().unwrap_or(0.0) {
                    v.push(Series::new("Half-width limit", "hline", vec![], vec![e.spv_limit], -2));
                }
                v
            },
            kind: "xy",
            ..Default::default()
        };
        Ok(json!({
            "formula": format_formula(p, &terms),
            "stats": stats,
            "table": t,
            "power": pw,
            "split": e.split.is_some(),
            "warnings": e.warnings,
            "correlation": corr_plot,
            "fds": fds_plot,
        }))
    }

    fn sample_size(&self, a: &Map<String, Json>) -> R {
        let p = &self.project;
        let (points, terms, source, groups) = self.evaluate_inputs(a)?;
        if groups.is_some() {
            return Err("the sample size search does not handle whole plots; evaluate split-plot designs with different numbers of whole plots instead".into());
        }
        let o = design::power::options_from_json(a)?;
        let s = design::power::sample_size(p, source, &points, &terms, &o)?;
        let pct = |x: f64| if x.is_finite() { format!("{:.1} %", 100.0 * x) } else { String::new() };
        let mut cols = vec!["Design".to_string(), "Runs".into(), "Residual df".into(), "Lowest power".into(), format!("Runs for {} power", pct(o.target))];
        let mut numeric = vec![false, true, true, true, true];
        if let Some(hw) = o.half_width {
            cols.push(format!("Half-width ≤ {} σ", num(hw, 4)));
            numeric.push(true);
        }
        cols.push("Note".into());
        numeric.push(false);
        let col_refs: Vec<&str> = cols.iter().map(String::as_str).collect();
        let mut t = Table::new(&col_refs, &numeric);
        for r in &s.rows {
            let reps = match r.replicates {
                Some(1) => r.runs.to_string(),
                Some(k) => format!("{} ({k} × {})", k * r.runs, r.runs),
                None if r.lowest_power.is_finite() || r.note.is_empty() => format!("> {} × {}", design::power::MAX_REPLICATES, r.runs),
                None => String::new(),
            };
            let mut row = vec![r.design.clone(), r.runs.to_string(), num(r.df_resid, 4), pct(r.lowest_power), reps];
            if o.half_width.is_some() {
                row.push(pct(r.fds_fraction));
            }
            row.push(r.note.clone());
            let good = r.lowest_power >= o.target;
            t.push(row, "", if good { "good" } else if r.lowest_power.is_finite() { "" } else { "muted" });
        }
        Ok(json!({ "formula": format_formula(p, &terms), "design_formula": format_formula(p, &s.design_terms), "table": t, "notes": s.notes }))
    }

    fn next_run(&self, a: &Map<String, Json>) -> R {
        let p = &self.project;
        let env_now = point_from_json(p, a.get("env"))?;
        let mode = opt_str(a, "mode", "info");
        let values: Vec<Option<Coded>> = if mode == "best" {
            let mut s = p.optimize.clone();
            for (fi, f) in p.factors.iter().enumerate() {
                if f.role == Role::Environmental {
                    if let Some(c) = env_now[fi] {
                        s.env.insert(f.id, EnvSetting { mode: "fixed".into(), value: Some(p.decode(fi, c)), mean: None, sd: None });
                    }
                }
            }
            let (models, _) = optimize::response_models(p);
            let prob = optimize::Problem::new(p, &s, models)?;
            let sol = prob.solve(1, None);
            let (pt, _) = sol.into_iter().next().ok_or("no solution")?;
            let mut pt = pt;
            for (fi, f) in p.factors.iter().enumerate() {
                if f.role == Role::Environmental {
                    pt[fi] = env_now[fi];
                }
            }
            pt
        } else {
            let formula = opt_str(a, "formula", "");
            let terms = if formula.trim().is_empty() {
                match p.responses.first() {
                    Some(r) => model_for(p, r.id).0,
                    None => analysis::default_terms(p),
                }
            } else {
                parse_formula(p, formula)?
            };
            let mut base = vec![None; p.factors.len()];
            for (fi, f) in p.factors.iter().enumerate() {
                if !f.role.is_designed() {
                    base[fi] = env_now[fi].or(if f.role == Role::Block { Some(Coded::Level(0)) } else { None });
                }
            }
            let nr = design::optimal::next_run(p, &terms, &base)?;
            nr.point
        };
        let mut values = values;
        let conds = crate::condition::coded_conditions(p);
        let act = crate::condition::activity(&conds, &values);
        crate::condition::blank_inactive(&conds, &mut values);
        let mut rows = Table::new(&["Factor", "Value"], &[false, true]);
        let mut map = Map::new();
        for (fi, f) in p.factors.iter().enumerate() {
            if matches!(f.role, Role::Block | Role::WholePlot) {
                continue;
            }
            let txt = display_value(p, fi, values[fi]);
            let shown = if act[fi] == Some(false) { "—".to_string() } else { txt.clone() };
            let style = if f.role == Role::Environmental || act[fi] == Some(false) { "muted" } else { "" };
            rows.push(vec![format!("{}: {}", f.symbol, f.name), shown], &f.id.to_string(), style);
            map.insert(f.id.to_string(), json!(txt));
        }
        // Predictions at the suggested point.
        let mut preds = Vec::new();
        for r in &p.responses {
            if let Ok(fit) = results::fit_for(p, r.id) {
                if let Some(pr) = fit.predict_point(&values, 0.05) {
                    // A GLM has no prediction interval; its line gives the
                    // confidence interval of the mean.
                    preds.push(if pr.pi.0.is_nan() {
                        format!("{}: {} (95% CI of the mean {} to {})", r.name, num(pr.y, 5), num(pr.ci.0, 4), num(pr.ci.1, 4))
                    } else {
                        format!("{}: {} (95% PI {} to {})", r.name, num(pr.y, 5), num(pr.pi.0, 4), num(pr.pi.1, 4))
                    });
                }
            }
        }
        Ok(json!({ "table": rows, "values": map, "predictions": preds }))
    }

    fn optimize_get(&self) -> Json {
        let p = &self.project;
        let mut env = Vec::new();
        let mut fixed = Vec::new();
        for (fi, f) in p.factors.iter().enumerate() {
            let s = p.optimize.env.get(&f.id);
            match f.role {
                Role::Environmental | Role::Noise => {
                    let obs = analysis::factor_stats(p, fi);
                    let (c, h) = f.center_half();
                    let mean = s.and_then(|s| s.mean).or(obs.map(|o| o.0)).unwrap_or(c);
                    let sd = s.and_then(|s| s.sd).or(obs.map(|o| o.1)).unwrap_or(h / 2.0);
                    let value = s.and_then(|s| s.value.clone()).map(|v| match v {
                        Value::Num(x) => num(x, 6),
                        Value::Text(t) => t,
                    });
                    let default_value = display_value(p, fi, center_point(p)[fi]);
                    env.push(json!({
                        "id": f.id.to_string(),
                        "name": f.name,
                        "symbol": f.symbol,
                        "role": f.role.label(),
                        "categorical": f.is_categorical(),
                        "levels": f.cat_levels(),
                        "mode": s.map(|s| s.mode.clone()).unwrap_or(if f.role == Role::Noise { "random".into() } else { "fixed".into() }),
                        "value": value.unwrap_or(default_value),
                        "mean": num(mean, 6),
                        "sd": num(sd, 6),
                    }));
                }
                Role::Controlled => {
                    fixed.push(json!({
                        "id": f.id.to_string(),
                        "name": f.name,
                        "symbol": f.symbol,
                        "categorical": f.is_categorical(),
                        "levels": f.cat_levels(),
                        "value": p.optimize.fixed.get(&f.id).map(|v| match v {
                            Value::Num(x) => num(*x, 6),
                            Value::Text(t) => t.clone(),
                        }).unwrap_or_default(),
                    }));
                }
                Role::Block | Role::WholePlot => {}
            }
        }
        let goals: Vec<Json> = p
            .responses
            .iter()
            .map(|r| json!({ "name": r.name, "goal": r.goal.label(), "lower": r.lower, "target": r.target, "upper": r.upper }))
            .collect();
        // Simulation: the settings, and the controlled factors that can vary
        // around their setting (numeric ones, held or not).
        let sim = p.optimize.simulation.clone().unwrap_or_default();
        let variation: Vec<Json> = p
            .factors
            .iter()
            .filter(|f| f.role == Role::Controlled && matches!(f.kind, FactorKind::Continuous { .. } | FactorKind::Discrete { .. }))
            .map(|f| json!({ "id": f.id.to_string(), "name": f.name, "units": f.units, "sd": sim.sd.get(&f.id).map(|v| num(*v, 6)).unwrap_or_default() }))
            .collect();
        let simulation = json!({ "factors": variation, "coefficients": sim.coefficients, "error": sim.error, "runs": sim.runs });
        let criterion = if p.optimize.criterion == SearchCriterion::Probability { "probability" } else { "desirability" };
        json!({ "env": env, "fixed": fixed, "goals": goals, "simulation": simulation, "criterion": criterion })
    }

    /// Table of candidate models for a response, ranked by `rank`.
    fn model_compare(&self, a: &Map<String, Json>) -> R {
        use crate::model::validate::{self, FOLDS};
        let p = &self.project;
        let rid = arg_response(p, a, "response")?;
        let cands = validate::compare(p, rid, opt_bool(a, "env_interactions", true))?;
        let has_val = cands.iter().any(|c| c.validation.is_some());
        let rank = match opt_str(a, "rank", "auto") {
            "auto" => if has_val { "validation" } else { "cv" },
            r @ ("cv" | "validation" | "aicc" | "bic" | "adj_r2" | "pred_r2") => r,
            r => return Err(format!("unknown rank '{r}' (auto, cv, validation, aicc, bic, adj_r2, pred_r2)")),
        };
        if rank == "validation" && !has_val {
            return Err("no validation runs (set the status of some runs to Validation)".into());
        }
        let pred_r2 = |c: &validate::Candidate| if c.fit.glm.is_some() || c.fit.mixed.is_some() { f64::NAN } else { c.fit.pred_r2_original() };
        // Smaller is better; NaN last.
        let key = |c: &validate::Candidate| {
            let v = match rank {
                "cv" => c.kfold.map_or(f64::NAN, |s| s.rmse),
                "validation" => c.validation.map_or(f64::NAN, |s| s.rmse),
                "aicc" => c.fit.aicc,
                "bic" => c.fit.bic,
                "adj_r2" => -c.fit.adj_r2,
                _ => -pred_r2(c),
            };
            if v.is_nan() { f64::INFINITY } else { v }
        };
        let mut order: Vec<usize> = (0..cands.len()).collect();
        order.sort_by(|&i, &j| key(&cands[i]).total_cmp(&key(&cands[j])));
        let mut cols = vec!["#".to_string(), "Transform".into(), "Terms".into(), "Adjusted R²".into(), "Predicted R²".into(), "AICc".into(), "BIC".into(), format!("RMSE ({FOLDS}-fold)")];
        if has_val {
            cols.push("Validation RMSE".into());
        }
        cols.push("Model".into());
        let refs: Vec<&str> = cols.iter().map(String::as_str).collect();
        let mut numeric = vec![true; cols.len()];
        numeric[1] = false;
        *numeric.last_mut().unwrap() = false;
        let mut t = Table::new(&refs, &numeric);
        let fx = |v: f64, d: usize| if v.is_finite() { format::fixed(v, d) } else { "—".to_string() };
        let mut out = Vec::new();
        for (pos, &i) in order.iter().enumerate() {
            let c = &cands[i];
            let formula = format_formula(p, &c.terms);
            let mut row = vec![(pos + 1).to_string(), c.transform.label(), c.terms.len().to_string(), fx(c.fit.adj_r2, 4), fx(pred_r2(c), 4), fx(c.fit.aicc, 2), fx(c.fit.bic, 2), c.kfold.map_or("—".into(), |s| num(s.rmse, 5))];
            if has_val {
                row.push(c.validation.map_or("—".into(), |s| num(s.rmse, 5)));
            }
            row.push(formula.clone());
            // The current model is bold.
            t.push(row, &pos.to_string(), if c.current { "strong" } else { "" });
            out.push(json!({ "formula": formula, "transform": c.transform.label(), "current": c.current }));
        }
        Ok(json!({ "table": t, "candidates": out, "rank": rank }))
    }

    /// Monte Carlo simulation around a setting. The settings in the
    /// arguments are stored with the project.
    fn optimize_simulate(&mut self, a: &Map<String, Json>) -> R {
        let p = &self.project;
        let mut sim = p.optimize.simulation.clone().unwrap_or_default();
        if let Some(sd) = a.get("sd") {
            let Json::Object(sd) = sd else { return Err("sd must be an object of factor ids and standard deviations".into()) };
            sim.sd.clear();
            for (k, v) in sd {
                let fi = k.parse::<u64>().ok().and_then(|id| p.factor_index(id)).ok_or_else(|| format!("unknown factor '{k}'"))?;
                let f = &p.factors[fi];
                let x = match v {
                    Json::Null => continue,
                    Json::String(t) if t.trim().is_empty() => continue,
                    Json::String(t) => format::parse_num(t).ok_or_else(|| format!("the SD of {} is not a number", f.name))?,
                    Json::Number(n) => n.as_f64().unwrap_or(f64::NAN),
                    _ => return Err(format!("the SD of {} is not a number", f.name)),
                };
                if !(x >= 0.0 && x.is_finite()) {
                    return Err(format!("the SD of {} must be 0 or more", f.name));
                }
                if !(f.role == Role::Controlled && matches!(f.kind, FactorKind::Continuous { .. } | FactorKind::Discrete { .. })) {
                    return Err(format!("{} cannot vary in the simulation (only numeric controlled factors)", f.name));
                }
                if x > 0.0 {
                    sim.sd.insert(f.id, x);
                }
            }
        }
        for (key, slot) in [("coefficients", &mut sim.coefficients), ("error", &mut sim.error)] {
            if let Some(v) = a.get(key) {
                *slot = v.as_bool().ok_or_else(|| format!("{key} must be true or false"))?;
            }
        }
        if let Some(v) = a.get("runs") {
            let n = v.as_u64().filter(|n| (100..=100_000).contains(n)).ok_or("runs must be a whole number from 100 to 100000")?;
            sim.runs = n as usize;
        }
        let seed = a.get("seed").map(|v| v.as_u64().ok_or("seed must be a whole number")).transpose()?.unwrap_or(1);
        let stored = if sim == SimulationSettings::default() { None } else { Some(sim.clone()) };
        if stored != p.optimize.simulation {
            self.mutate(|p| {
                p.optimize.simulation = stored;
                Ok(json!(null))
            })?;
        }
        let p = &self.project;
        let pt = point_from_json(p, a.get("values"))?;
        let (models, _) = optimize::response_models(p);
        let prob = optimize::Problem::new(p, &p.optimize, models)?;
        let sd: Vec<(usize, f64)> = sim
            .sd
            .iter()
            .filter_map(|(id, &v)| {
                let fi = p.factor_index(*id)?;
                Some((fi, v / p.factors[fi].center_half().1))
            })
            .collect();
        let res = prob.simulate(&pt, &optimize::Simulation { sd, coefficients: sim.coefficients, error: sim.error, runs: sim.runs, seed });

        let mut t = Table::new(&["Response", "Mean", "SD", "2.5%", "Median", "97.5%", "Outside limits (%)"], &[false, true, true, true, true, true, true]);
        let mut plots = Vec::new();
        let mut outside_any = vec![false; sim.runs];
        // Mean and SD of the finite values; the quantiles keep infinite ones
        // (a run beyond the pole of an inverse transform), the histogram
        // shows the finite ones.
        let summary = |v: &[f64]| {
            let mut all: Vec<f64> = v.iter().cloned().filter(|x| !x.is_nan()).collect();
            all.sort_by(f64::total_cmp);
            let f: Vec<f64> = all.iter().cloned().filter(|x| x.is_finite()).collect();
            let q = |pr: f64| crate::uncertainty::quantile_sorted(&all, pr);
            (crate::stats::mean(&f), crate::stats::std_dev(&f), q(0.025), q(0.5), q(0.975), f)
        };
        for (k, m) in prob.models.iter().enumerate() {
            let r = &p.responses[m.index];
            let ys = &res.responses[k];
            let (mean, sd, q1, q2, q3, sorted) = summary(ys);
            let limits = m.spec.limits();
            let outside = limits.map(|(lo, hi)| {
                let mut n = 0;
                for (i, &y) in ys.iter().enumerate() {
                    if !(y >= lo && y <= hi) {
                        n += 1;
                        outside_any[i] = true;
                    }
                }
                100.0 * n as f64 / ys.len().max(1) as f64
            });
            t.push(
                vec![r.name.clone(), num(mean, 5), num(sd, 4), num(q1, 5), num(q2, 5), num(q3, 5), outside.map_or("—".to_string(), |v| format::fixed(v, 2))],
                &k.to_string(),
                "",
            );
            plots.push(histogram(&sorted, &results::resp_label(p, r.id), limits, false));
        }
        let has_goal = prob.models.iter().any(|m| m.spec.limits().is_some());
        if has_goal {
            let (mean, sd, q1, q2, q3, sorted) = summary(&res.d);
            let out = 100.0 * outside_any.iter().filter(|&&o| o).count() as f64 / sim.runs.max(1) as f64;
            t.push(vec!["Desirability".into(), format::fixed(mean, 4), format::fixed(sd, 4), format::fixed(q1, 4), format::fixed(q2, 4), format::fixed(q3, 4), format::fixed(out, 2)], "d", "strong");
            plots.push(histogram(&sorted, "Desirability", None, true));
        }
        let mut notes = Vec::new();
        let names: Vec<String> = prob.models.iter().zip(&res.no_run_model).filter(|(_, n)| **n).map(|(m, _)| p.responses[m.index].name.clone()).collect();
        if sim.error && !names.is_empty() {
            notes.push(format!("No distribution of single runs with an estimated dispersion: {} simulated without run-to-run variation.", names.join(", ")));
        }
        if prob.models.iter().any(|m| m.fit.mixed.is_some()) && sim.error {
            notes.push("Mixed models: each simulated run is in a new whole plot (and block).".into());
        }
        Ok(json!({ "table": t, "plots": plots, "notes": notes, "runs": sim.runs }))
    }

    fn optimize_pareto(&self, a: &Map<String, Json>) -> R {
        let p = &self.project;
        let n_cand = match a.get("candidates") {
            None | Some(Json::Null) => 2000,
            Some(v) => json_u64(v).filter(|&k| (100..=20_000).contains(&k)).ok_or("'candidates' must be a whole number from 100 to 20000")? as usize,
        };
        let n_refine = match a.get("refine") {
            None | Some(Json::Null) => 30,
            Some(v) => json_u64(v).filter(|&k| k <= 200).ok_or("'refine' must be a whole number from 0 to 200")? as usize,
        };
        let (models, problems) = optimize::response_models(p);
        let prob = optimize::Problem::new(p, &p.optimize, models)?;
        let (front, all) = prob.pareto(n_cand, n_refine)?;
        let goals: Vec<usize> = (0..prob.models.len()).filter(|&i| prob.models[i].spec.goal != crate::project::Goal::None).collect();
        let pick = |key: &str, default: usize| -> Result<usize, String> {
            match a.get(key) {
                None | Some(Json::Null) => Ok(default),
                Some(v) => {
                    let id = json_u64(v).ok_or_else(|| format!("'{key}' must be a response id"))?;
                    goals.iter().position(|&mi| p.responses[prob.models[mi].index].id == id).ok_or_else(|| format!("'{key}' must be a response with a goal"))
                }
            }
        };
        let (gx, gy) = (pick("x", 0)?, pick("y", 1)?);
        // Table: the front, by the first goal.
        let dec: Vec<usize> = prob.cont.iter().chain(&prob.discrete).chain(&prob.mixture).chain(&prob.cats).copied().collect();
        let mut dec_sorted = dec.clone();
        dec_sorted.sort_unstable();
        let mut cols: Vec<String> = vec!["#".into()];
        cols.extend(dec_sorted.iter().map(|&fi| p.factors[fi].name.clone()));
        cols.extend(goals.iter().map(|&mi| p.responses[prob.models[mi].index].name.clone()));
        cols.push("D".into());
        let cref: Vec<&str> = cols.iter().map(|c| c.as_str()).collect();
        let numeric: Vec<bool> = (0..cref.len()).map(|i| i == 0 || i > dec_sorted.len()).collect();
        let mut t = Table::new(&cref, &numeric);
        let mut solutions = Vec::new();
        for (k, (pt, e)) in front.iter().enumerate() {
            let mut row = vec![(k + 1).to_string()];
            let mut vals = Map::new();
            for &fi in &dec_sorted {
                let txt = display_value(p, fi, pt[fi]);
                vals.insert(p.factors[fi].id.to_string(), json!(txt));
                row.push(txt);
            }
            row.extend(goals.iter().map(|&mi| num(e.responses[mi].0, 5)));
            row.push(format::fixed(e.d, 4));
            t.push(row, &k.to_string(), if e.d > 0.0 { "" } else { "muted" });
            solutions.push(json!({ "values": vals, "d": e.d }));
        }
        // Plot of two goals: every evaluated point and the front.
        let name = |mi: usize| crate::results::resp_label(p, p.responses[prob.models[mi].index].id);
        let gi = |mi: usize| goals.iter().position(|&g| g == mi).unwrap();
        let (ix, iy) = (gi(goals[gx]), gi(goals[gy]));
        let ax: Vec<f64> = all.iter().map(|o| o[ix]).collect();
        let ay: Vec<f64> = all.iter().map(|o| o[iy]).collect();
        let mut fpts: Vec<(f64, f64)> = front.iter().map(|(_, e)| (e.responses[goals[gx]].0, e.responses[goals[gy]].0)).collect();
        fpts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut xs: Vec<f64> = ax.clone();
        xs.extend(fpts.iter().map(|q| q.0));
        let mut ys: Vec<f64> = ay.clone();
        ys.extend(fpts.iter().map(|q| q.1));
        let mut front_s = Series::new("Pareto front", "points", fpts.iter().map(|q| q.0).collect(), fpts.iter().map(|q| q.1).collect(), 1);
        front_s.ids = (1..=front.len() as i64).collect();
        let plot = Plot {
            title: "Pareto front".into(),
            x_label: name(goals[gx]),
            y_label: name(goals[gy]),
            x: data_axis(&xs, 6),
            y: data_axis(&ys, 6),
            series: vec![
                Series::new("Evaluated settings", "points", ax, ay, -1),
                Series::new("", "line", fpts.iter().map(|q| q.0).collect(), fpts.iter().map(|q| q.1).collect(), 1),
                front_s,
            ],
            kind: "xy",
            legend: true,
            ..Default::default()
        };
        let mut notes = vec![format!(
            "{} settings on the Pareto front of {} goals ({} settings evaluated): no other setting is better in one goal without being worse in another.",
            front.len(),
            goals.len(),
            all.len()
        )];
        notes.extend(problems);
        Ok(json!({
            "table": t,
            "solutions": solutions,
            "plot": plot,
            "goals": goals.iter().map(|&mi| json!({"id": p.responses[prob.models[mi].index].id.to_string(), "name": p.responses[prob.models[mi].index].name})).collect::<Vec<_>>(),
            "notes": notes,
        }))
    }

    fn optimize_run(&mut self, a: &Map<String, Json>) -> R {
        if a.contains_key("env") || a.contains_key("fixed") || a.contains_key("criterion") {
            let s = parse_opt_settings(&self.project, a)?;
            if s != self.project.optimize {
                self.mutate(|p| {
                    p.optimize = s;
                    Ok(json!(null))
                })?;
            }
        }
        let p = &self.project;
        let (models, problems) = optimize::response_models(p);
        let prob = optimize::Problem::new(p, &p.optimize, models)?;
        let nsol = a.get("solutions").and_then(|v| v.as_u64()).unwrap_or(8) as usize;
        let sols = prob.solve(nsol, None);
        if sols.is_empty() && !prob.cons.is_empty() {
            return Err("no setting satisfies the constraints (with the held factors at their values)".into());
        }
        let robust = prob.scenarios.len() > 1;
        let dec: Vec<usize> = prob.cont.iter().chain(&prob.discrete).chain(&prob.mixture).chain(&prob.cats).cloned().collect();
        let mut dec_sorted = dec.clone();
        dec_sorted.sort_unstable();
        let mut cols: Vec<String> = vec!["#".into(), "Desirability".into(), "P(all goals)".into()];
        cols.extend(dec_sorted.iter().map(|&f| p.factors[f].name.clone()));
        for m in &prob.models {
            let r = &p.responses[m.index];
            cols.push(r.name.clone());
            if robust {
                cols.push(format!("{} SD", r.name));
            }
            // A variance model predicts the spread of single runs.
            if m.fit.dispersion.is_some() {
                cols.push(format!("{} run SD", r.name));
            }
        }
        // Predictions within 1e-9 of 0, relative to the observed scale of the
        // response, are shown as 0 (an optimum on the bound of a goal can end
        // at e.g. -2.9e-11).
        let scales: Vec<f64> = prob
            .models
            .iter()
            .map(|m| {
                let id = p.responses[m.index].id;
                p.runs.iter().filter_map(|r| r.responses.get(&id)).fold(0.0f64, |a, y| a.max(y.abs()))
            })
            .collect();
        let snap = |x: f64, scale: f64| if x.abs() <= 1e-9 * scale { 0.0 } else { x };
        let refs: Vec<&str> = cols.iter().map(String::as_str).collect();
        let mut numeric = vec![true, true, true];
        numeric.extend(dec_sorted.iter().map(|&f| p.factors[f].is_numeric()));
        numeric.extend(std::iter::repeat_n(true, cols.len() - numeric.len()));
        let mut t = Table::new(&refs, &numeric);
        let mut out_sols = Vec::new();
        let conds = crate::condition::coded_conditions(p);
        for (i, (pt, e)) in sols.iter().enumerate() {
            let mut row = vec![(i + 1).to_string(), format::fixed(e.d, 4)];
            let mut values = Map::new();
            let mut pt = pt.clone();
            crate::condition::blank_inactive(&conds, &mut pt);
            for &f in &dec_sorted {
                let txt = display_value(p, f, pt[f]);
                values.insert(p.factors[f].id.to_string(), json!(txt));
                row.push(if txt.is_empty() { "—".to_string() } else { txt });
            }
            for (fi, fac) in p.factors.iter().enumerate() {
                if !dec_sorted.contains(&fi) && !matches!(fac.role, Role::Block | Role::WholePlot) {
                    values.insert(fac.id.to_string(), json!(display_value(p, fi, pt[fi])));
                }
            }
            // The probability at the setting as listed: the optimum itself
            // is only determined to the flatness of the desirability, and the
            // probability is not flat there.
            let mut listed = pt.clone();
            if let Ok(q) = point_from_json(p, Some(&Json::Object(values.clone()))) {
                for (fi, f) in p.factors.iter().enumerate() {
                    if values.contains_key(&f.id.to_string()) {
                        listed[fi] = q[fi];
                    }
                }
            }
            let (_, joint) = prob.goal_probabilities(&listed);
            row.insert(2, if joint.is_finite() { format::fixed(joint, 4) } else { "—".to_string() });
            // The probability criterion's optimum is not stationary in the
            // desirability and the predictions, so they are those of the
            // setting as listed too.
            let listed_e;
            let e = if prob.probability {
                listed_e = prob.evaluate(&listed);
                row[1] = format::fixed(listed_e.d, 4);
                &listed_e
            } else {
                e
            };
            for (((mean, sd, _), &scale), m) in e.responses.iter().zip(&scales).zip(&prob.models) {
                row.push(num(snap(*mean, scale), 5));
                if robust {
                    row.push(num(snap(*sd, scale), 4));
                }
                if m.fit.dispersion.is_some() {
                    row.push(num(m.fit.run_variance_at(&listed).sqrt(), 4));
                }
            }
            t.push(row, &i.to_string(), if i == 0 { "good" } else { "" });
            out_sols.push(json!({ "values": values, "d": e.d, "p_all": if joint.is_finite() { json!(joint) } else { json!(null) } }));
        }
        let mut notes = problems;
        if !prob.unused.is_empty() {
            let names: Vec<String> = prob.unused.iter().map(|&f| p.factors[f].name.clone()).collect();
            notes.push(format!("Not in the model of any response with a goal, held at the centre: {}.", names.join(", ")));
        }
        if robust {
            notes.push(format!(
                "Robust optimisation: desirability averaged over {} combinations of the random environmental and noise factors.",
                prob.scenarios.len()
            ));
        }
        if prob.probability {
            notes.push("Ranked by the probability that a run meets all goals (desirability breaks ties).".into());
        }
        if sols.first().is_some_and(|s| s.1.d == 0.0) {
            notes.push("No setting satisfies all goals; the table lists the closest settings. Widen the limits on the Responses page.".into());
        }
        Ok(json!({ "table": t, "solutions": out_sols, "notes": notes, "robust": robust }))
    }

    /// Desirability profiler: response curves for each decision factor at a point.
    fn optimize_profile(&self, a: &Map<String, Json>) -> R {
        let p = &self.project;
        let pt = point_from_json(p, a.get("values"))?;
        let (models, _) = optimize::response_models(p);
        let prob = optimize::Problem::new(p, &p.optimize, models)?;
        let dec: Vec<usize> = {
            let mut v: Vec<usize> = prob.cont.iter().chain(&prob.discrete).chain(&prob.cats).chain(&prob.mixture).cloned().collect();
            v.sort_unstable();
            v
        };
        let base = prob.evaluate(&pt);
        // Bands only without random factors: with them a curve is the mean
        // over their scenarios.
        let robust = prob.scenarios.len() > 1;
        let band = if robust { results::Band::None } else { results::Band::parse(opt_str(a, "band", "none"))? };
        let mut rows: Vec<Vec<Plot>> = Vec::new();
        let nr = prob.models.len();
        // Rows: the responses, the run SD of the responses with a variance
        // model, and the desirability last.
        let dmods: Vec<usize> = (0..nr).filter(|&k| prob.models[k].fit.dispersion.is_some()).collect();
        let last = nr + dmods.len();
        let z = crate::stats::normal_quantile(0.975);
        let mut curves: Vec<Vec<(Vec<f64>, Vec<f64>)>> = vec![Vec::new(); last + 1];
        let mut bands: Vec<Vec<(Vec<f64>, Vec<f64>)>> = vec![Vec::new(); last];
        for &fi in &dec {
            let mix_pos = prob.mixture.iter().position(|&f| f == fi);
            let sweep: Vec<Coded> = match &p.factors[fi].kind {
                FactorKind::Categorical { levels } => (0..levels.len()).map(Coded::Level).collect(),
                FactorKind::Mixture { .. } => {
                    // Feasible range of the component; the other components
                    // rescale so that the blend keeps the mixture total.
                    let (lo, hi) = mix_pos.map(|i| prob.mixture_range(i)).unwrap_or((0.0, 1.0));
                    (0..21).map(|i| Coded::Num(lo + (hi - lo) * i as f64 / 20.0)).collect()
                }
                FactorKind::Discrete { .. } => design::level_grid(p, fi, 0),
                _ => (0..31).map(|i| Coded::Num(-1.0 + 2.0 * i as f64 / 30.0)).collect(),
            };
            let mut xs = Vec::new();
            let mut ys = vec![Vec::new(); last + 1];
            let mut los = vec![Vec::new(); last];
            let mut his = vec![Vec::new(); last];
            for c in sweep {
                let mut q = pt.clone();
                match mix_pos {
                    Some(i) => prob.set_mixture(&mut q, i, c.num()),
                    None => q[fi] = Some(c),
                }
                let e = prob.evaluate(&q);
                xs.push(if p.factors[fi].is_categorical() {
                    c.num()
                } else {
                    p.decode(fi, c).as_num().unwrap_or(c.num())
                });
                for (k, r) in e.responses.iter().enumerate() {
                    ys[k].push(r.0);
                    let (lo, hi) = if band == results::Band::None { (f64::NAN, f64::NAN) } else { prob.prediction(k, &q, 0.05).map_or((f64::NAN, f64::NAN), |pr| band.ends(&pr)) };
                    los[k].push(lo);
                    his[k].push(hi);
                }
                for (j, &k) in dmods.iter().enumerate() {
                    let dm = prob.models[k].fit.dispersion.as_ref().expect("a variance model");
                    let (lv, se) = dm.log_var(&q).unwrap_or((f64::NAN, f64::NAN));
                    ys[nr + j].push((lv / 2.0).exp());
                    let (lo, hi) = if band == results::Band::None { (f64::NAN, f64::NAN) } else { (((lv - z * se) / 2.0).exp(), ((lv + z * se) / 2.0).exp()) };
                    los[nr + j].push(lo);
                    his[nr + j].push(hi);
                }
                ys[last].push(e.d);
            }
            for k in 0..=last {
                curves[k].push((xs.clone(), ys[k].clone()));
            }
            for k in 0..last {
                bands[k].push((std::mem::take(&mut los[k]), std::mem::take(&mut his[k])));
            }
        }
        for k in 0..=last {
            let mut all: Vec<f64> = curves[k].iter().flat_map(|c| c.1.clone()).collect();
            if k < last {
                all.extend(bands[k].iter().flat_map(|(lo, hi)| lo.iter().chain(hi)).filter(|v| v.is_finite()));
            }
            let yax = if k == last { nice_axis(0.0, 1.0, 3, true) } else { data_axis(&all, 4) };
            let label = if k == last {
                "Desirability".to_string()
            } else if k >= nr {
                format!("{} run SD", p.responses[prob.models[dmods[k - nr]].index].name)
            } else {
                p.responses[prob.models[k].index].name.clone()
            };
            let mut row = Vec::new();
            for (j, &fi) in dec.iter().enumerate() {
                let (xs, ys) = &curves[k][j];
                let cur_x = pt[fi].map(|c| if p.factors[fi].is_categorical() { c.num() } else { p.decode(fi, c).as_num().unwrap_or(0.0) }).unwrap_or(0.0);
                let mut v = Series::new("", "vline", vec![cur_x], vec![], -3);
                v.dashed = true;
                let stepped = matches!(p.factors[fi].kind, FactorKind::Categorical { .. } | FactorKind::Discrete { .. });
                let kind = if stepped { "linepoints" } else { "line" };
                let band_s = if k < last { results::band_series(band, xs, bands[k][j].0.clone(), bands[k][j].1.clone(), stepped, if k >= nr { 1 } else { 0 }) } else { None };
                let x = match &p.factors[fi].kind {
                    FactorKind::Categorical { levels } => crate::plot::category_axis(levels),
                    _ => {
                        let (lo, hi) = p.factors[fi].range();
                        nice_axis(lo, hi, 4, false)
                    }
                };
                row.push(Plot {
                    x_label: if k == last { p.factors[fi].name.clone() } else { String::new() },
                    y_label: if j == 0 { label.clone() } else { String::new() },
                    x,
                    y: yax.clone(),
                    series: band_s.into_iter().chain([Series::new("", kind, xs.clone(), ys.clone(), if k == last { 2 } else if k >= nr { 1 } else { 0 }), v]).collect(),
                    kind: "xy",
                    note: p.factors[fi].id.to_string(),
                    ..Default::default()
                });
            }
            rows.push(row);
        }
        let values: Vec<String> = base.responses.iter().map(|r| num(r.0, 5)).collect();
        // Uncertainty at the point: intervals (without random factors) and
        // the probability of meeting each goal.
        let (probs, joint) = prob.goal_probabilities(&pt);
        let mut t = Table::new(&["Response", "Prediction", "95% CI", "95% PI", "P(within limits)"], &[false, true, false, false, true]);
        let interval = |a: f64, b: f64| if a.is_finite() || b.is_finite() { format!("{} to {}", num(a, 5), num(b, 5)) } else { "—".to_string() };
        for (k, m) in prob.models.iter().enumerate() {
            let pr = if robust { None } else { prob.prediction(k, &pt, 0.05) };
            let (ci, pi) = pr.map_or(("—".to_string(), "—".to_string()), |pr| (interval(pr.ci.0, pr.ci.1), interval(pr.pi.0, pr.pi.1)));
            let pg = if probs[k].is_finite() { format::fixed(probs[k], 4) } else { "—".to_string() };
            t.push(vec![p.responses[m.index].name.clone(), num(base.responses[k].0, 5), ci, pi, pg], &k.to_string(), "");
        }
        Ok(json!({ "rows": rows, "desirability": base.d, "values": values, "uncertainty": t, "p_all": if joint.is_finite() { json!(joint) } else { json!(null) } }))
    }

    fn control_law(&self, a: &Map<String, Json>) -> R {
        let p = &self.project;
        let fid = arg_u64(a, "factor")?;
        let fi = p.factor_index(fid).ok_or("unknown factor")?;
        let law = optimize::control_law(p, &p.optimize, fi, 13)?;
        if law.env_values.is_empty() {
            return Err("no solutions found".into());
        }
        let mut plots = Vec::new();
        let mut formulas = Vec::new();
        let ename = crate::model::equation::sanitize_ident(&p.factors[fi].name);
        for (d, coef, r2) in &law.fits {
            let ys: Vec<f64> = law.settings.iter().map(|pt| p.decode(*d, pt[*d].unwrap()).as_num().unwrap_or(f64::NAN)).collect();
            let fx: Vec<f64> = (0..50).map(|i| law.env_values[0] + (law.env_values[law.env_values.len() - 1] - law.env_values[0]) * i as f64 / 49.0).collect();
            let fy: Vec<f64> = fx.iter().map(|x| coef.iter().enumerate().map(|(k, c)| c * x.powi(k as i32)).sum()).collect();
            let (lo, hi) = p.factors[*d].range();
            let mut yv = ys.clone();
            yv.extend([lo, hi]);
            let mut fit_line = Series::new("Fitted law", "line", fx, fy, -2);
            fit_line.dashed = true;
            plots.push(Plot {
                title: format!("Best {} vs {}", p.factors[*d].name, p.factors[fi].name),
                x_label: p.factors[fi].name.clone(),
                y_label: p.factors[*d].name.clone(),
                x: data_axis(&law.env_values, 6),
                y: data_axis(&yv, 6),
                series: vec![Series::new("Optimum", "linepoints", law.env_values.clone(), ys, 0), fit_line],
                kind: "xy",
                legend: true,
                ..Default::default()
            });
            let dname = crate::model::equation::sanitize_ident(&p.factors[*d].name);
            let (ymin, ymax) = law.settings.iter().filter_map(|pt| p.decode(*d, pt[*d]?).as_num()).fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| (a.0.min(v), a.1.max(v)));
            if ymax - ymin <= 1e-9 * ymax.abs().max(1.0) {
                formulas.push(format!("{dname} = {}    (independent of {ename})", num(ymin, 6)));
                plots.last_mut().map(|pl: &mut Plot| pl.series.truncate(1));
                continue;
            }
            // Drops terms whose contribution over the range is negligible.
            let (elo, ehi) = (law.env_values[0], law.env_values[law.env_values.len() - 1]);
            let span = (ymax - ymin).abs();
            let mut terms = vec![num(coef[0], 6)];
            for (k, c) in coef.iter().enumerate().skip(1) {
                let contrib = (c * ehi.powi(k as i32)).abs().max((c * elo.powi(k as i32)).abs());
                if contrib < 1e-6 * span {
                    continue;
                }
                let pw = if k == 1 { ename.clone() } else { format!("{ename}^{k}") };
                terms.push(format!("{} {}*{}", if *c < 0.0 { "-" } else { "+" }, num(c.abs(), 6), pw));
            }
            formulas.push(format!("{dname} = {}    (R² = {})", terms.join(" "), format::fixed(*r2, 4)));
        }
        let mut cols = vec![p.factors[fi].name.clone(), "Desirability".into()];
        let dec: Vec<usize> = (0..p.factors.len()).filter(|&i| p.factors[i].role == Role::Controlled && !p.optimize.fixed.contains_key(&p.factors[i].id)).collect();
        cols.extend(dec.iter().map(|&i| p.factors[i].name.clone()));
        let refs: Vec<&str> = cols.iter().map(String::as_str).collect();
        let mut numeric = vec![true, true];
        numeric.extend(dec.iter().map(|&i| p.factors[i].is_numeric()));
        let mut t = Table::new(&refs, &numeric);
        for (k, x) in law.env_values.iter().enumerate() {
            let mut row = vec![num(*x, 5), format::fixed(law.desirability[k], 4)];
            row.extend(dec.iter().map(|&i| display_value(p, i, law.settings[k][i])));
            t.push(row, "", "");
        }
        Ok(json!({ "plots": plots, "formulas": formulas, "table": t }))
    }
}

/// Histogram of sorted values in about 30 classes (percent of the values),
/// with dashed lines at the finite limits within one span of the values (a
/// limit far away would squeeze the histogram). Whole numbers (counts) get
/// classes of whole numbers centred on them; `unit` fixes the axis to 0 to 1
/// (desirability).
/// Text of a JSON value given as a cell: a string, or a number in its
/// shortest form; null is empty.
fn json_text(v: &Json) -> String {
    match v {
        Json::String(t) => t.clone(),
        Json::Null => String::new(),
        Json::Number(n) => n.as_f64().map(|x| format!("{x}")).unwrap_or_default(),
        other => other.to_string(),
    }
}

/// The rows of `import.*` parameters: `text`, or `data` (base64 bytes of a
/// file, a workbook or text) with `sheet`; and the missing-value marks
/// (`missing`, a list of texts; the default marks when absent).
fn import_source(a: &serde_json::Map<String, Json>) -> Result<(io::ImportSource, Vec<String>), String> {
    let src = match (a.get("text").and_then(Json::as_str), a.get("data").and_then(Json::as_str)) {
        (Some(t), _) => io::text_source(t),
        (None, Some(d)) => io::bytes_source(&crate::xlsx::base64_decode(d)?, a.get("sheet").and_then(Json::as_str).filter(|s| !s.is_empty()))?,
        _ => return Err("give 'text' or 'data'".into()),
    };
    let marks = match a.get("missing") {
        None | Some(Json::Null) => io::MISSING_MARKS.iter().map(|s| s.to_string()).collect(),
        Some(Json::Array(v)) => v.iter().filter_map(Json::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
        Some(Json::String(s)) => s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
        Some(_) => return Err("'missing' must be a list of texts".into()),
    };
    Ok((src, marks))
}

fn histogram(sorted: &[f64], label: &str, limits: Option<(f64, f64)>, unit: bool) -> Plot {
    let n = sorted.len().max(1) as f64;
    let (lo, hi) = (sorted.first().copied().unwrap_or(0.0), sorted.last().copied().unwrap_or(1.0));
    let counts_only = sorted.iter().all(|v| v.fract() == 0.0);
    let (start, w, k) = if counts_only {
        let w = ((hi - lo + 1.0) / 30.0).ceil().max(1.0);
        (lo - 0.5, w, ((hi - lo + 1.0) / w).ceil() as usize)
    } else if hi > lo {
        (lo, (hi - lo) / 30.0, 30)
    } else {
        (lo - 0.5, 1.0, 1)
    };
    let mut counts = vec![0.0; k.max(1)];
    for &v in sorted {
        let i = (((v - start) / w).max(0.0) as usize).min(counts.len() - 1);
        counts[i] += 100.0 / n;
    }
    let xs: Vec<f64> = (0..counts.len()).map(|i| start + (i as f64 + 0.5) * w).collect();
    let ymax = counts.iter().cloned().fold(0.0, f64::max);
    let (mut xmin, mut xmax) = (start, start + counts.len() as f64 * w);
    let mut series = vec![Series::new("", "histogram", xs, counts, 0)];
    if let Some((a, b)) = limits {
        let span = (hi - lo).max(w);
        for v in [a, b].into_iter().filter(|v| v.is_finite() && *v >= lo - span && *v <= hi + span) {
            // A little room beyond a line so that it stays off the frame.
            xmin = xmin.min(v - 0.03 * span);
            xmax = xmax.max(v + 0.03 * span);
            let mut line = Series::new("", "vline", vec![v], vec![], -2);
            line.dashed = true;
            series.push(line);
        }
    }
    Plot {
        x_label: label.to_string(),
        y_label: "% of runs".into(),
        x: if unit { nice_axis(0.0, 1.0, 5, false) } else { nice_axis(xmin, xmax, 5, false) },
        y: nice_axis(0.0, ymax.max(1e-9), 4, false),
        series,
        kind: "xy",
        ..Default::default()
    }
}

fn parse_opt_settings(p: &Project, a: &Map<String, Json>) -> Result<OptimizeSettings, String> {
    let mut s = OptimizeSettings { simulation: p.optimize.simulation.clone(), criterion: p.optimize.criterion, ..Default::default() };
    if let Some(c) = a.get("criterion") {
        s.criterion = match c.as_str() {
            Some("desirability") => SearchCriterion::Desirability,
            Some("probability") => SearchCriterion::Probability,
            _ => return Err("criterion must be desirability or probability".into()),
        };
    }
    if let Some(Json::Object(env)) = a.get("env") {
        for (k, v) in env {
            let Ok(id) = k.parse::<u64>() else { continue };
            let Some(fi) = p.factor_index(id) else { continue };
            let Some(o) = v.as_object() else { continue };
            let mode = o.get("mode").and_then(|m| m.as_str()).unwrap_or("fixed").to_string();
            let value = match o.get("value").and_then(|x| x.as_str()) {
                Some(t) if !t.trim().is_empty() => Some(parse_value(p, fi, t)?),
                _ => None,
            };
            let num_of = |key: &str| o.get(key).and_then(|x| match x {
                Json::String(s) => format::parse_num(s),
                Json::Number(n) => n.as_f64(),
                _ => None,
            });
            s.env.insert(id, EnvSetting { mode, value, mean: num_of("mean"), sd: num_of("sd").map(|v| v.abs()) });
        }
    }
    if let Some(Json::Object(fx)) = a.get("fixed") {
        for (k, v) in fx {
            let Ok(id) = k.parse::<u64>() else { continue };
            let Some(fi) = p.factor_index(id) else { continue };
            if let Some(t) = v.as_str() {
                if !t.trim().is_empty() {
                    s.fixed.insert(id, parse_value(p, fi, t)?);
                }
            }
        }
    }
    Ok(s)
}

/// Sets the status of measured runs (Done, Validation or Test) at random:
/// round(fraction x runs) of them Validation and Test, the others Done.
/// Planned and excluded runs keep their status. Returns the numbers of
/// validation and test runs.
pub fn validation_split(p: &mut Project, validation: f64, test: f64, seed: u64) -> (usize, usize) {
    let mut idx: Vec<usize> = (0..p.runs.len()).filter(|&i| p.runs[i].status == RunStatus::Done || p.runs[i].status.is_held_out()).collect();
    let n = idx.len();
    let nv = (validation * n as f64).round() as usize;
    let nt = ((test * n as f64).round() as usize).min(n - nv.min(n));
    Rng::new(seed).shuffle(&mut idx);
    for (k, &i) in idx.iter().enumerate() {
        p.runs[i].status = if k < nv {
            RunStatus::Validation
        } else if k < nv + nt {
            RunStatus::Test
        } else {
            RunStatus::Done
        };
    }
    (nv.min(n), nt)
}

/// Random run order, randomised within blocks; the runs of a whole plot
/// stay together, with the whole plots in random order.
pub fn randomize(p: &mut Project, seed: u64) {
    let mut rng = Rng::new(seed);
    let block_fi = p.factors.iter().position(|f| f.role == Role::Block);
    let wp_fi = p.factors.iter().position(|f| f.role == Role::WholePlot);
    // position of the run's block: the index of its level, or its number;
    // runs without a block value come first
    let block_of = |r: &Run| -> f64 {
        let Some(bi) = block_fi else { return 0.0 };
        match r.settings.get(&p.factors[bi].id) {
            Some(Value::Num(x)) => *x,
            Some(Value::Text(t)) => match p.factors[bi].level_index(t) {
                Some(i) => i as f64,
                None => t.trim().parse().unwrap_or(f64::MAX),
            },
            None => f64::NEG_INFINITY,
        }
    };
    // A random rank per whole plot; runs without one rank individually.
    let mut wp_rank: Vec<(Option<Value>, f64)> = Vec::new();
    let mut rank_of = |r: &Run, rng: &mut Rng| -> f64 {
        let key = wp_fi.and_then(|w| r.settings.get(&p.factors[w].id).cloned());
        if key.is_none() {
            return rng.uniform();
        }
        if let Some((_, v)) = wp_rank.iter().find(|(k, _)| *k == key) {
            return *v;
        }
        let v = rng.uniform();
        wp_rank.push((key, v));
        v
    };
    let mut idx: Vec<usize> = (0..p.runs.len()).collect();
    rng.shuffle(&mut idx);
    let ranks: Vec<f64> = (0..p.runs.len()).map(|i| rank_of(&p.runs[i], &mut rng)).collect();
    idx.sort_by(|&i, &j| block_of(&p.runs[i]).total_cmp(&block_of(&p.runs[j])).then(ranks[i].total_cmp(&ranks[j])));
    for (k, &i) in idx.iter().enumerate() {
        p.runs[i].run_order = k as u32 + 1;
    }
    p.runs.sort_by_key(|r| r.run_order);
}

pub fn apply_design(p: &mut Project, g: &Generated, replace: bool, randomize_order: bool, seed: u64) {
    if replace {
        p.runs.clear();
        p.models.clear();
    }
    // Groups of variance-component designs: the level lists of the random
    // factors (labels already in use stay when runs are added).
    for (fi, levels) in &g.levels {
        if let Some(f) = p.factors.get_mut(*fi) {
            let mut lv: Vec<String> = if replace { Vec::new() } else { f.cat_levels().to_vec() };
            for l in levels {
                if !lv.contains(l) {
                    lv.push(l.clone());
                }
            }
            f.kind = FactorKind::Categorical { levels: lv };
        }
    }
    // New blocks after the existing ones (augmentation): the block factor
    // gains a level per new block, and without a block factor the existing
    // runs become block 1.
    let mut new_labels: Vec<String> = Vec::new();
    let mut new_block_fi = None;
    if g.new_blocks > 0 {
        let bi = match p.factors.iter().position(|f| f.role == Role::Block) {
            Some(i) => i,
            None => {
                let id = p.new_id();
                let symbol = p.next_symbol();
                p.factors.push(Factor {
                    id,
                    symbol,
                    name: "Block".into(),
                    units: String::new(),
                    kind: FactorKind::Categorical { levels: vec!["1".into()] },
                    role: Role::Block,
                    condition: None,
                    hard_to_change: false,
                });
                for r in &mut p.runs {
                    r.settings.insert(id, Value::Text("1".into()));
                }
                p.factors.len() - 1
            }
        };
        let mut levels = p.factors[bi].cat_levels().to_vec();
        for _ in 0..g.new_blocks {
            let mut n = levels.len() + 1;
            while levels.contains(&n.to_string()) {
                n += 1;
            }
            levels.push(n.to_string());
            new_labels.push(n.to_string());
        }
        p.factors[bi].kind = FactorKind::Categorical { levels };
        new_block_fi = Some(bi);
    }
    // Block factor for blocked designs.
    let block_fi = if g.blocks > 1 && g.new_blocks == 0 {
        let levels: Vec<String> = (1..=g.blocks).map(|b| b.to_string()).collect();
        match p.factors.iter().position(|f| f.role == Role::Block) {
            Some(i) => {
                p.factors[i].kind = FactorKind::Categorical { levels };
                Some(i)
            }
            None => {
                let id = p.new_id();
                let symbol = p.next_symbol();
                p.factors.push(Factor { id, symbol, name: "Block".into(), units: String::new(), kind: FactorKind::Categorical { levels }, role: Role::Block, condition: None, hard_to_change: false });
                Some(p.factors.len() - 1)
            }
        }
    } else {
        None
    };
    // Whole-plot factor for split-plot designs: levels numbered after those
    // already in use.
    let nwp = g.runs.iter().filter_map(|r| r.whole_plot).max().map(|m| m + 1).unwrap_or(0);
    let mut wp_labels: Vec<String> = Vec::new();
    let wp_fi = if nwp > 0 {
        let i = match p.factors.iter().position(|f| f.role == Role::WholePlot) {
            Some(i) => i,
            None => {
                let id = p.new_id();
                let symbol = p.next_symbol();
                p.factors.push(Factor { id, symbol, name: "Whole plot".into(), units: String::new(), kind: FactorKind::Categorical { levels: vec![] }, role: Role::WholePlot, condition: None, hard_to_change: false });
                p.factors.len() - 1
            }
        };
        let mut levels = if replace { Vec::new() } else { p.factors[i].cat_levels().to_vec() };
        for _ in 0..nwp {
            let mut n = levels.len() + 1;
            while levels.contains(&n.to_string()) {
                n += 1;
            }
            levels.push(n.to_string());
            wp_labels.push(n.to_string());
        }
        p.factors[i].kind = FactorKind::Categorical { levels };
        Some(i)
    } else {
        None
    };
    let std0 = p.runs.iter().map(|r| r.std_order).max().unwrap_or(0);
    let ord0 = p.runs.iter().map(|r| r.run_order).max().unwrap_or(0);
    let first_new = p.runs.len();
    for (i, gr) in g.runs.iter().enumerate() {
        let id = p.new_id();
        let mut run = Run {
            id,
            std_order: std0 + i as u32 + 1,
            run_order: ord0 + i as u32 + 1,
            point_type: gr.point_type.clone(),
            status: RunStatus::Planned,
            settings: Default::default(),
            responses: Default::default(),
            note: String::new(),
        };
        for (fi, c) in gr.coded.iter().enumerate() {
            if let Some(c) = c {
                if fi < p.factors.len() {
                    run.settings.insert(p.factors[fi].id, p.decode(fi, *c));
                }
            }
            if let Some(v) = &gr.env[fi] {
                run.settings.insert(p.factors[fi].id, v.clone());
            }
        }
        if let Some(bi) = block_fi {
            run.settings.insert(p.factors[bi].id, Value::Text((gr.block + 1).to_string()));
        }
        if let Some(bi) = new_block_fi {
            run.settings.insert(p.factors[bi].id, Value::Text(new_labels[gr.block.min(new_labels.len() - 1)].clone()));
        }
        if let (Some(wi), Some(w)) = (wp_fi, gr.whole_plot) {
            run.settings.insert(p.factors[wi].id, Value::Text(wp_labels[w].clone()));
        }
        p.runs.push(run);
    }
    if randomize_order {
        let mut rng = Rng::new(seed);
        let n = g.runs.len();
        let mut idx: Vec<usize> = (0..n).collect();
        rng.shuffle(&mut idx);
        // Whole plots in random order, runs in random order within them.
        let mut wp_order: Vec<usize> = (0..nwp).collect();
        rng.shuffle(&mut wp_order);
        let wp_rank = |i: usize| g.runs[i].whole_plot.map(|w| wp_order.iter().position(|&x| x == w).unwrap_or(0)).unwrap_or(0);
        idx.sort_by_key(|&i| (g.runs[i].block, wp_rank(i)));
        for (k, &i) in idx.iter().enumerate() {
            p.runs[first_new + i].run_order = ord0 + k as u32 + 1;
        }
        p.runs[first_new..].sort_by_key(|r| r.run_order);
    }
    let mut info = DesignInfo { method: g.method.clone(), notes: g.notes.clone(), model: crate::model::terms::to_specs(p, &g.model) };
    if !replace {
        if let Some(old) = &p.design {
            info.notes.insert(0, format!("Added to a previous {} design.", old.method));
        }
    }
    p.design = Some(info);
}
