//! Delimited text import/export and project serialisation. All functions
//! work on strings; reading and writing files belongs to the frontend.

use crate::format;
use crate::project::*;
use crate::sheet;
use serde::Serialize;
use std::collections::BTreeSet;

/// Largest id of a factor, response or run: ids above 2^53 cannot pass
/// through a JSON number, and the counter must not reach `u64::MAX`.
const MAX_ID: u64 = 1 << 53;

pub fn save_project(p: &Project) -> Result<String, String> {
    serde_json::to_string_pretty(p).map_err(|e| e.to_string())
}

pub fn load_project(text: &str) -> Result<Project, String> {
    let raw: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("not a valid project file: {e}"))?;
    // a power transform written as `"lambda": null` (older files saved a
    // non-finite lambda that way) gets a message that names the response
    if let Some(models) = raw.get("models").and_then(|m| m.as_object()) {
        for (rid, spec) in models {
            let tr = &spec["transform"];
            if tr["type"] == "power" && !tr["lambda"].is_number() {
                return Err(format!("not a valid project file: the power transform of the model of response {rid} has no finite lambda"));
            }
        }
    }
    let p: Project = serde_json::from_value(raw).map_err(|e| format!("not a valid project file: {e}"))?;
    if p.format == 0 {
        return Err("not a valid project file: the format version is 0".into());
    }
    if p.format > FORMAT_VERSION {
        return Err("the project was saved by a newer version".into());
    }
    let mut p = p;
    validate_project(&mut p)?;
    // Older versions differ only by fields that take their defaults.
    p.format = FORMAT_VERSION;
    crate::expr::refresh(&mut p);
    Ok(p)
}

/// Rejects project files whose contents break the rules the sheets enforce,
/// and repairs what can be repaired without losing data (next_id, models of
/// missing responses).
fn validate_project(p: &mut Project) -> Result<(), String> {
    let finite = |x: f64, what: &str| if x.is_finite() { Ok(()) } else { Err(format!("{what} is not a finite number")) };
    finite(p.mixture_total, "the mixture total")?;
    if p.mixture_total <= 0.0 {
        return Err("the mixture total must be positive".into());
    }
    if p.next_id > MAX_ID {
        return Err(format!("next_id is larger than {MAX_ID}"));
    }
    let mut seen = BTreeSet::new();
    let mut symbols = BTreeSet::new();
    let mut names = BTreeSet::new();
    for f in &p.factors {
        let n = &f.name;
        if f.id > MAX_ID {
            return Err(format!("factor '{n}' has an id larger than {MAX_ID}"));
        }
        if !seen.insert(f.id) {
            return Err(format!("factor '{n}' has an id that is used by another factor"));
        }
        if f.symbol.trim().is_empty() {
            return Err(format!("factor '{n}' has an empty symbol"));
        }
        if !symbols.insert(f.symbol.trim().to_lowercase()) {
            return Err(format!("the symbol '{}' is used by more than one factor", f.symbol));
        }
        if n.trim().is_empty() {
            return Err(format!("the factor with the symbol '{}' has an empty name", f.symbol));
        }
        if !names.insert(n.trim().to_lowercase()) {
            return Err(format!("the name '{n}' is used by more than one factor"));
        }
        match &f.kind {
            FactorKind::Continuous { low, high } | FactorKind::Mixture { low, high } => {
                finite(*low, &format!("the low of factor '{n}'"))?;
                finite(*high, &format!("the high of factor '{n}'"))?;
                if low >= high {
                    return Err(format!("factor '{n}' needs low below high"));
                }
            }
            FactorKind::Discrete { levels } => {
                if levels.len() < 2 {
                    return Err(format!("factor '{n}' needs at least two levels"));
                }
                if levels.iter().any(|v| !v.is_finite()) {
                    return Err(format!("a level of factor '{n}' is not a finite number"));
                }
                let mut distinct = BTreeSet::new();
                if !levels.iter().all(|v| distinct.insert((*v + 0.0).to_bits())) {
                    return Err(format!("factor '{n}' has a level that appears twice"));
                }
            }
            FactorKind::Categorical { levels } => {
                if levels.len() < 2 {
                    return Err(format!("factor '{n}' needs at least two levels"));
                }
                let mut distinct = BTreeSet::new();
                if !levels.iter().all(|l| distinct.insert(l.trim().to_lowercase())) {
                    return Err(format!("factor '{n}' has a level that appears twice"));
                }
            }
        }
    }
    let mut rids = BTreeSet::new();
    for r in &p.responses {
        if r.id > MAX_ID {
            return Err(format!("response '{}' has an id larger than {MAX_ID}", r.name));
        }
        if !rids.insert(r.id) {
            return Err(format!("response '{}' has an id that is used by another response", r.name));
        }
        let nm = &r.name;
        for (x, what) in [(r.lower, "lower"), (r.target, "target"), (r.upper, "upper")] {
            if let Some(x) = x {
                finite(x, &format!("the {what} limit of response '{nm}'"))?;
            }
        }
        finite(r.weight, &format!("the weight of response '{nm}'"))?;
        finite(r.importance, &format!("the importance of response '{nm}'"))?;
        sheet::check_limits(r.lower, r.target, r.upper, r.weight).map_err(|e| format!("response '{nm}': {e}"))?;
    }
    for f in &p.factors {
        if let Some(c) = &f.condition {
            if !p.factors.iter().any(|g| g.id == c.factor && g.id != f.id) {
                return Err(format!("the condition of factor '{}' refers to a factor that does not exist", f.name));
            }
        }
    }
    let mut run_ids = BTreeSet::new();
    for run in &p.runs {
        if run.id > MAX_ID {
            return Err(format!("a run has an id larger than {MAX_ID}"));
        }
        if !run_ids.insert(run.id) {
            return Err(format!("run {} has an id that is used by another run", run.id));
        }
        for (fid, v) in &run.settings {
            let Some(f) = p.factors.iter().find(|f| f.id == *fid) else {
                return Err(format!("run {} has a value for the factor {fid}, which does not exist", run.id));
            };
            match (&f.kind, v) {
                (FactorKind::Categorical { .. }, Value::Num(_)) => {
                    return Err(format!("run {} has a number for the categorical factor '{}'", run.id, f.name));
                }
                (FactorKind::Categorical { .. }, Value::Text(t)) => {
                    if f.level_index(t).is_none() {
                        return Err(format!("run {} has '{t}' for factor '{}', which is not one of its levels", run.id, f.name));
                    }
                }
                (_, Value::Text(t)) => {
                    return Err(format!("run {} has the text '{t}' for the numeric factor '{}'", run.id, f.name));
                }
                (_, Value::Num(x)) => finite(*x, "a run setting")?,
            }
        }
        for rid in run.responses.keys() {
            if !rids.contains(rid) {
                return Err(format!("run {} has a value for the response {rid}, which does not exist", run.id));
            }
        }
        if run.responses.values().any(|v| !v.is_finite()) {
            return Err("a run response is not a finite number".into());
        }
    }
    for (rid, m) in &p.models {
        let name = p.responses.iter().find(|r| r.id == *rid).map(|r| r.name.clone()).unwrap_or_else(|| rid.to_string());
        m.family.check().map_err(|e| format!("the model of response '{name}': {e}"))?;
        if let Some(t) = m.family.trials {
            if t == *rid || !rids.contains(&t) {
                return Err(format!("the model of response '{name}' takes its trials from a response that does not exist"));
            }
        }
        if !m.family.is_normal() && m.transform != Transform::None {
            return Err(format!("the model of response '{name}' has a transform and a non-normal distribution"));
        }
    }
    for (i, c) in p.constraints.iter().enumerate() {
        crate::constraint::check(p, c).map_err(|e| format!("constraint {}: {e}", i + 1))?;
    }
    if let Some(d) = &p.design {
        for t in &d.model {
            if t.0.iter().any(|(fid, _)| !seen.contains(fid)) {
                return Err("a term of the design model refers to a factor that does not exist".into());
            }
        }
    }
    if let Some(fid) = p.optimize.fixed.keys().chain(p.optimize.env.keys()).find(|fid| !seen.contains(fid)) {
        return Err(format!("the optimisation settings refer to the factor {fid}, which does not exist"));
    }
    p.models.retain(|id, _| rids.contains(id));
    for (rid, spec) in &p.models {
        if !spec.transform.is_valid() {
            return Err(format!(
                "the power transform of the model of response {rid} needs a finite lambda between -{m} and {m}",
                m = MAX_POWER_LAMBDA
            ));
        }
    }
    for spec in p.models.values() {
        for t in spec.terms.iter().chain(&spec.dispersion) {
            for &(fid, pw) in &t.0 {
                if !seen.contains(&fid) {
                    return Err("a model term refers to a factor that does not exist".into());
                }
                if pw == 0 || pw > crate::model::terms::MAX_POWER {
                    return Err(format!("a model term has the power {pw}; powers run from 1 to {}", crate::model::terms::MAX_POWER));
                }
            }
        }
    }
    let top = p
        .factors
        .iter()
        .map(|f| f.id)
        .chain(p.responses.iter().map(|r| r.id))
        .chain(p.runs.iter().map(|r| r.id))
        .max();
    if let Some(top) = top {
        if p.next_id <= top {
            p.next_id = top.checked_add(1).ok_or("an id is too large")?;
        }
    }
    Ok(())
}

pub fn detect_delimiter(text: &str) -> char {
    let first: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).take(5).collect();
    let mut best = (',', 0usize);
    for d in ['\t', ';', ','] {
        let counts: Vec<usize> = first.iter().map(|l| l.matches(d).count()).collect();
        if counts.is_empty() || counts[0] == 0 {
            continue;
        }
        let consistent = counts.iter().all(|&c| c == counts[0]);
        let score = counts[0] * if consistent { 2 } else { 1 };
        if score > best.1 {
            best = (d, score);
        }
    }
    best.0
}

/// Parses delimited text with double-quote escaping.
pub fn parse_delimited(text: &str, delim: char) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_q = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_q {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_q = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' && field.is_empty() {
            in_q = true;
        } else if c == delim {
            row.push(std::mem::take(&mut field));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            if row.iter().any(|f| !f.trim().is_empty()) {
                rows.push(std::mem::take(&mut row));
            } else {
                row.clear();
            }
        } else {
            field.push(c);
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        if row.iter().any(|f| !f.trim().is_empty()) {
            rows.push(row);
        }
    }
    rows
}

/// True for text that a spreadsheet reads as a plain number: an optional
/// minus sign, then digits (a leading `+` is a formula trigger, not a number).
fn is_plain_number(s: &str) -> bool {
    let body = s.strip_prefix('-').unwrap_or(s);
    body.starts_with(|c: char| c.is_ascii_digit() || c == '.') && s.parse::<f64>().is_ok_and(f64::is_finite)
}

/// Writes one CSV field. Text that starts with `=`, `+`, `-`, `@`, a tab or a
/// carriage return gets a leading `'`, so that a spreadsheet does not run it
/// as a formula; numbers are left as they are.
fn quote(s: &str, delim: char) -> String {
    let mut s = std::borrow::Cow::Borrowed(s);
    if s.starts_with(['=', '+', '-', '@', '\t', '\r']) && !is_plain_number(&s) {
        s = format!("'{s}").into();
    }
    if s.contains(delim) || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.into_owned()
    }
}

/// Shortest text that parses back to `x`; an exponent form for magnitudes
/// below 1e-7 or from 1e16 up, and `0` for both zeros.
fn exact_num(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    let sci = format!("{x:e}");
    let exp: i32 = sci.split_once('e').and_then(|(_, e)| e.parse().ok()).unwrap_or(0);
    if !(-7..16).contains(&exp) { sci } else { format!("{x}") }
}

/// Run table as CSV text.
pub fn export_runs_csv(p: &Project) -> Result<String, String> {
    let s = sheet::get(p, "runs")?;
    let mut out = String::new();
    out.push_str(&s.columns.iter().map(|c| quote(&c.title, ',')).collect::<Vec<_>>().join(","));
    out.push('\n');
    let n = s.rows.len() - if s.placeholder { 1 } else { 0 };
    for (ri, row) in s.rows[..n].iter().enumerate() {
        let run = &p.runs[ri];
        // numbers are written with the shortest text that parses back to the same value
        let exact = |k: usize, c: &sheet::Cell| -> String {
            if c.text.is_empty() || k < sheet::RUN_META {
                return c.text.clone();
            }
            let k = k - sheet::RUN_META;
            let v = if k < p.factors.len() {
                match run.settings.get(&p.factors[k].id) {
                    Some(Value::Num(x)) => Some(*x),
                    _ => None,
                }
            } else {
                p.responses.get(k - p.factors.len()).and_then(|r| run.responses.get(&r.id).copied())
            };
            v.filter(|x| x.is_finite()).map(exact_num).unwrap_or_else(|| c.text.clone())
        };
        out.push_str(&row.iter().enumerate().map(|(k, c)| quote(&exact(k, c), ',')).collect::<Vec<_>>().join(","));
        out.push('\n');
    }
    Ok(out)
}

#[derive(Serialize, Clone, Debug)]
pub struct ImportColumn {
    pub name: String,
    pub numeric: bool,
    /// numeric | categorical | text | empty
    pub kind: &'static str,
    /// Cells with a missing-value mark or empty.
    pub missing: usize,
    pub distinct: usize,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub suggestion: String,
    pub sample: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct ImportPreview {
    pub delimiter: String,
    /// Worksheets of a workbook and the one read (empty for text).
    pub sheets: Vec<String>,
    pub sheet: String,
    pub missing_marks: Vec<String>,
    pub rows: usize,
    pub columns: Vec<ImportColumn>,
    pub targets: Vec<(String, String)>,
}

/// Strips the "S: " symbol prefix and " [units]" suffix of exported headers.
fn header_name(h: &str) -> (Option<String>, String) {
    let mut name = h.trim().to_string();
    let mut sym = None;
    if let Some((a, b)) = name.split_once(": ") {
        if !a.contains(' ') && a.len() <= 4 {
            sym = Some(a.to_string());
            name = b.to_string();
        }
    }
    if let Some(i) = name.rfind(" [") {
        if name.ends_with(']') {
            name.truncate(i);
        }
    }
    (sym, name)
}

pub fn import_targets(p: &Project) -> Vec<(String, String)> {
    let mut t = vec![
        ("ignore".to_string(), "Ignore".to_string()),
        ("new_factor".into(), "New controlled factor".into()),
        ("new_env".into(), "New environmental factor".into()),
        ("new_noise".into(), "New noise factor".into()),
        ("new_response".into(), "New response".into()),
        ("meta:run".into(), "Run order".into()),
        ("meta:std".into(), "Standard order".into()),
        ("meta:status".into(), "Status".into()),
        ("meta:note".into(), "Note".into()),
    ];
    for f in &p.factors {
        t.push((format!("factor:{}", f.id), format!("Factor {}: {}", f.symbol, f.name)));
    }
    for r in &p.responses {
        t.push((format!("response:{}", r.id), format!("Response {}", r.name)));
    }
    t
}

/// Rows to import: from delimited text or a worksheet of a workbook.
pub struct ImportSource {
    pub rows: Vec<Vec<String>>,
    pub delimiter: String,
    pub sheets: Vec<String>,
    pub sheet: String,
}

/// Marks of missing values in imported cells (compared without case).
pub const MISSING_MARKS: [&str; 8] = ["NA", "N/A", "NaN", ".", "-", "?", "#N/A", "missing"];

/// Delimiter and rows of import text. With the delimiter `;` a comma inside a
/// number is a decimal comma, so such cells are rewritten with a point.
pub fn text_source(text: &str) -> ImportSource {
    let delim = detect_delimiter(text);
    let mut rows = parse_delimited(text, delim);
    if delim == ';' {
        for r in rows.iter_mut().skip(1) {
            for c in r.iter_mut() {
                *c = format::decimal_commas_to_points(c);
            }
        }
    }
    ImportSource {
        rows,
        delimiter: match delim {
            '\t' => "tab".into(),
            d => d.to_string(),
        },
        sheets: Vec::new(),
        sheet: String::new(),
    }
}

/// The source of the bytes of a file: a workbook (zip) or text.
pub fn bytes_source(bytes: &[u8], sheet: Option<&str>) -> Result<ImportSource, String> {
    if crate::xlsx::is_zip(bytes) {
        let wb = crate::xlsx::read(bytes, sheet)?;
        return Ok(ImportSource { rows: wb.rows, delimiter: String::new(), sheets: wb.sheets, sheet: wb.sheet });
    }
    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return Err("files in the old Excel format (.xls) cannot be read; save the workbook as .xlsx".into());
    }
    Ok(text_source(&crate::xlsx::decode_text(bytes)))
}

/// Cell text with missing-value marks turned into empty text.
fn cell_value<'a>(s: &'a str, marks: &[String]) -> &'a str {
    let t = s.trim();
    if marks.iter().any(|m| m.eq_ignore_ascii_case(t)) { "" } else { t }
}

pub fn import_preview(p: &Project, src: &ImportSource, marks: &[String]) -> Result<ImportPreview, String> {
    let rows = &src.rows;
    if rows.len() < 2 {
        return Err("the data needs a header line and at least one data line".into());
    }
    let header = &rows[0];
    let data = &rows[1..];
    let mut cols = Vec::new();
    let mut last_numeric = None;
    for (j, h) in header.iter().enumerate() {
        let vals: Vec<&str> = data.iter().map(|r| r.get(j).map_or("", |c| cell_value(c, marks))).filter(|s| !s.is_empty()).collect();
        let nums: Vec<f64> = vals.iter().filter_map(|v| format::parse_num(v)).collect();
        let numeric = !vals.is_empty() && nums.len() == vals.len();
        let distinct: BTreeSet<&str> = vals.iter().cloned().collect();
        if numeric {
            last_numeric = Some(j);
        }
        let kind = if vals.is_empty() {
            "empty"
        } else if numeric {
            "numeric"
        } else if distinct.len() <= 12.max(vals.len() / 2) && distinct.len() < vals.len().max(2) {
            "categorical"
        } else {
            "text"
        };
        cols.push(ImportColumn {
            name: h.trim().to_string(),
            numeric,
            kind,
            missing: data.len() - vals.len(),
            distinct: distinct.len(),
            min: nums.iter().cloned().reduce(f64::min),
            max: nums.iter().cloned().reduce(f64::max),
            suggestion: String::new(),
            sample: vals.iter().take(3).map(|s| s.to_string()).collect(),
        });
    }
    let any_existing_response = cols.iter().any(|c| {
        let (_, n) = header_name(&c.name);
        p.responses.iter().any(|r| r.name.eq_ignore_ascii_case(&n))
    });
    for (j, c) in cols.iter_mut().enumerate() {
        let (sym, name) = header_name(&c.name);
        let lname = name.to_ascii_lowercase();
        c.suggestion = if let Some(f) = p.factors.iter().find(|f| {
            f.name.eq_ignore_ascii_case(&name) || sym.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(&f.symbol) && f.name.eq_ignore_ascii_case(&name))
        }) {
            format!("factor:{}", f.id)
        } else if let Some(r) = p.responses.iter().find(|r| r.name.eq_ignore_ascii_case(&name)) {
            format!("response:{}", r.id)
        } else {
            match lname.as_str() {
                "run" | "run order" | "runorder" => "meta:run".into(),
                "std" | "std order" | "standard order" | "stdorder" => "meta:std".into(),
                "status" => "meta:status".into(),
                "note" | "notes" | "comment" => "meta:note".into(),
                "type" | "point type" => "ignore".into(),
                _ if c.distinct == 0 => "ignore".into(),
                // Identifiers and free text.
                _ if c.kind == "text" => "ignore".into(),
                _ if Some(j) == last_numeric && !any_existing_response && p.responses.is_empty() => "new_response".into(),
                _ => "new_factor".into(),
            }
        };
    }
    Ok(ImportPreview {
        delimiter: src.delimiter.clone(),
        sheets: src.sheets.clone(),
        sheet: src.sheet.clone(),
        missing_marks: marks.to_vec(),
        rows: data.len(),
        columns: cols,
        targets: import_targets(p),
    })
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct ImportReport {
    pub runs: usize,
    pub new_factors: usize,
    pub new_responses: usize,
    pub skipped_cells: usize,
    pub messages: Vec<String>,
}

/// Imports rows as runs according to the column mapping (one target per column).
pub fn import_apply(p: &mut Project, src: &ImportSource, mapping: &[String], replace: bool, marks: &[String]) -> Result<ImportReport, String> {
    let rows = &src.rows;
    if rows.len() < 2 {
        return Err("no data rows".into());
    }
    let header = rows[0].clone();
    let data = &rows[1..];
    let mut rep = ImportReport::default();
    // Resolves targets, creating factors and responses.
    #[derive(Clone)]
    enum Target {
        Ignore,
        Factor(u64),
        Response(u64),
        Run,
        Std,
        Status,
        Note,
    }
    let mut targets = Vec::new();
    for (j, h) in header.iter().enumerate() {
        let m = mapping.get(j).map(String::as_str).unwrap_or("ignore");
        let (_, name) = header_name(h);
        let vals: Vec<&str> = data.iter().map(|r| r.get(j).map_or("", |c| cell_value(c, marks))).filter(|s| !s.is_empty()).collect();
        let nums: Vec<f64> = vals.iter().filter_map(|v| format::parse_num(v)).collect();
        let numeric = !vals.is_empty() && nums.len() == vals.len();
        let t = match m {
            "new_factor" | "new_env" | "new_noise" => {
                let id = p.new_id();
                let kind = if numeric {
                    let lo = nums.iter().cloned().fold(f64::INFINITY, f64::min);
                    let hi = nums.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                    let hi = if hi > lo { hi } else { lo + 1.0 };
                    FactorKind::Continuous { low: lo, high: hi }
                } else {
                    let mut lv: Vec<String> = Vec::new();
                    for v in &vals {
                        if !lv.iter().any(|x| x == v) {
                            lv.push(v.to_string());
                        }
                    }
                    if lv.len() < 2 {
                        lv.push("Other".into());
                    }
                    FactorKind::Categorical { levels: lv }
                };
                let symbol = p.next_symbol();
                p.factors.push(Factor {
                    id,
                    symbol,
                    name: if name.is_empty() { format!("Factor {}", p.factors.len() + 1) } else { name.clone() },
                    units: String::new(),
                    kind,
                    role: match m {
                        "new_env" => Role::Environmental,
                        "new_noise" => Role::Noise,
                        _ => Role::Controlled,
                    },
                    condition: None,
                    hard_to_change: false,
                });
                rep.new_factors += 1;
                Target::Factor(id)
            }
            "new_response" => {
                let i = sheet::new_response(p, &name);
                rep.new_responses += 1;
                Target::Response(p.responses[i].id)
            }
            "meta:run" => Target::Run,
            "meta:std" => Target::Std,
            "meta:status" => Target::Status,
            "meta:note" => Target::Note,
            s if s.starts_with("factor:") => Target::Factor(s[7..].parse().map_err(|_| "bad mapping")?),
            s if s.starts_with("response:") => Target::Response(s[9..].parse().map_err(|_| "bad mapping")?),
            _ => Target::Ignore,
        };
        targets.push(t);
    }
    if replace {
        p.runs.clear();
    }
    for row in data {
        let ri = sheet::new_run(p, "imported");
        let mut has_resp = false;
        let mut status: Option<RunStatus> = None;
        for (j, t) in targets.iter().enumerate() {
            let Some(v) = row.get(j).map(|s| cell_value(s, marks)) else { continue };
            if v.is_empty() {
                continue;
            }
            match t {
                Target::Ignore => {}
                Target::Factor(id) => {
                    let Some(fi) = p.factor_index(*id) else { continue };
                    let val = sheet::entered_value(p, fi, v).ok();
                    match val {
                        Some(val) => {
                            p.runs[ri].settings.insert(*id, val);
                        }
                        // Marks such as "n/a" in a conditional factor's column.
                        None if p.factors[fi].condition.is_some() => {}
                        None => rep.skipped_cells += 1,
                    }
                }
                Target::Response(id) => match format::parse_num(v) {
                    Some(x) => {
                        p.runs[ri].responses.insert(*id, x);
                        has_resp = true;
                    }
                    None => rep.skipped_cells += 1,
                },
                Target::Run => {
                    if let Some(x) = format::parse_num(v) {
                        p.runs[ri].run_order = x as u32;
                    }
                }
                Target::Std => {
                    if let Some(x) = format::parse_num(v) {
                        p.runs[ri].std_order = x as u32;
                    }
                }
                Target::Status => status = RunStatus::from_label(v),
                Target::Note => p.runs[ri].note = v.to_string(),
            }
        }
        p.runs[ri].status = status.unwrap_or(if has_resp { RunStatus::Done } else { RunStatus::Planned });
        rep.runs += 1;
    }
    // Widens continuous ranges to cover imported values.
    for fi in 0..p.factors.len() {
        let id = p.factors[fi].id;
        if let FactorKind::Continuous { low, high } = p.factors[fi].kind {
            let vals: Vec<f64> = p.runs.iter().filter_map(|r| r.settings.get(&id).and_then(|v| v.as_num())).collect();
            let lo = vals.iter().cloned().fold(low, f64::min);
            let hi = vals.iter().cloned().fold(high, f64::max);
            if lo < low || hi > high {
                if p.factors[fi].role == Role::Environmental {
                    p.factors[fi].kind = FactorKind::Continuous { low: lo, high: hi };
                } else {
                    rep.messages.push(format!("Some values of {} lie outside its range.", p.factors[fi].name));
                }
            }
        }
    }
    if rep.skipped_cells > 0 {
        rep.messages.push(format!("{} cells could not be read and were left empty.", rep.skipped_cells));
    }
    Ok(rep)
}
