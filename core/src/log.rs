//! Command log: the commands that changed the project, in order, as a
//! script that runs again through the JSON interface (`script.run`), for
//! example to repeat an analysis on new data.
//!
//! Undo removes the last logged command and redo puts it back, so that the
//! log holds the commands that lead to the current project. Opening,
//! creating or loading a project starts a new log with that command.

use serde_json::{Map, Value as Json, json};

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub method: String,
    pub params: Map<String, Json>,
}

/// Format version of script files.
pub const SCRIPT_VERSION: u64 = 1;

/// Commands that start a log.
pub fn starts_log(method: &str) -> bool {
    matches!(method, "project.open" | "project.new" | "project.example")
}

/// Commands that are never logged: the log itself, scripts, undo and redo
/// (which edit the log instead) and saving.
pub fn unlogged(method: &str) -> bool {
    method.starts_with("log.") || method.starts_with("script.") || matches!(method, "edit.undo" | "edit.redo" | "project.save" | "project.mark_saved")
}

/// Kind of a command: `project`, `setup`, `data`, `design`, `analysis`,
/// `optimize` or `other`.
pub fn kind(method: &str, params: &Map<String, Json>) -> &'static str {
    let sheet = params.get("sheet").and_then(Json::as_str).unwrap_or("");
    match method {
        m if starts_log(m) => "project",
        "project.set" => "setup",
        m if m.starts_with("sheet.") => {
            if sheet == "runs" {
                "data"
            } else {
                "setup"
            }
        }
        m if m.starts_with("runs.") || m.starts_with("import.") || m == "design.add_run" => "data",
        m if m.starts_with("design.") => "design",
        m if m.starts_with("model.") || m.starts_with("analysis.") => "analysis",
        m if m.starts_with("optimize.") => "optimize",
        _ => "other",
    }
}

pub const KINDS: [&str; 7] = ["project", "setup", "data", "design", "analysis", "optimize", "other"];

/// The script of a log as JSON.
pub fn script(entries: &[Entry]) -> Json {
    json!({
        "sdoe_script": SCRIPT_VERSION,
        "commands": entries.iter().map(|e| json!({ "method": e.method, "params": e.params, "kind": kind(&e.method, &e.params) })).collect::<Vec<_>>(),
    })
}

/// Commands of a script: a script object (or its JSON text), or a list of
/// `{method, params}` objects or `[method, params]` pairs.
pub fn parse(v: &Json) -> Result<Vec<Entry>, String> {
    let v = match v {
        Json::String(t) => serde_json::from_str::<Json>(t).map_err(|e| format!("the script is not valid JSON: {e}"))?,
        other => other.clone(),
    };
    let list = match &v {
        Json::Object(o) => {
            if let Some(ver) = o.get("sdoe_script").and_then(Json::as_u64) {
                if ver > SCRIPT_VERSION {
                    return Err("the script was written by a newer version".into());
                }
            }
            o.get("commands").and_then(Json::as_array).ok_or("the script has no 'commands' list")?.clone()
        }
        Json::Array(a) => a.clone(),
        _ => return Err("a script is an object with 'commands' or a list of commands".into()),
    };
    list.iter()
        .enumerate()
        .map(|(i, c)| {
            let (m, p) = match c {
                Json::Object(o) => (o.get("method").and_then(Json::as_str), o.get("params").cloned().unwrap_or(Json::Null)),
                Json::Array(a) if !a.is_empty() => (a[0].as_str(), a.get(1).cloned().unwrap_or(Json::Null)),
                _ => (None, Json::Null),
            };
            let method = m.ok_or_else(|| format!("command {} has no method", i + 1))?.to_string();
            let params = match p {
                Json::Object(o) => o,
                Json::Null => Map::new(),
                _ => return Err(format!("the parameters of command {} ({method}) are not an object", i + 1)),
            };
            Ok(Entry { method, params })
        })
        .collect()
}
