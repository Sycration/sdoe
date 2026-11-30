//! sdoe desktop application (Qt Quick). The design-of-experiments engine is
//! the `sdoe-core` crate; this crate provides the user interface and file
//! access.

// Release builds on Windows start without a console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod bridge;
mod help;

use cxx_qt_lib::{QQmlApplicationEngine, QString, QUrl};
use cxx_qt_lib_extras::QApplication;
use sdoe::Engine;
use std::sync::{LazyLock, Mutex, MutexGuard};

static ENGINE: LazyLock<Mutex<Engine>> = LazyLock::new(|| Mutex::new(Engine::new()));

/// Locks the process-wide engine.
pub fn engine() -> MutexGuard<'static, Engine> {
    ENGINE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Options of the Qt command line that take a value in the next argument.
const QT_VALUE_OPTIONS: [&str; 6] = ["-platform", "-platformtheme", "-style", "-display", "-geometry", "-plugin"];

/// The project file named by the command line: the first argument that is
/// neither an option nor the value of a Qt option.
fn startup_path(args: &[String]) -> Option<String> {
    let mut skip = false;
    for a in args {
        if skip {
            skip = false;
        } else if QT_VALUE_OPTIONS.contains(&a.as_str()) {
            skip = true;
        } else if !a.starts_with('-') {
            return Some(a.clone());
        }
    }
    None
}

/// Reads a project file with `read` and opens it with `open` (the reply of
/// the `project.open` command). Returns the error text when either step
/// fails, so the caller records the file as open only on success.
fn open_startup_file(path: &str, read: impl FnOnce(&str) -> Result<String, String>, open: impl FnOnce(&str) -> String) -> Result<(), String> {
    let text = read(path).map_err(|e| format!("{path}: {e}"))?;
    let out = open(&text);
    let reply: serde_json::Value = serde_json::from_str(&out).unwrap_or_default();
    if reply.get("ok").and_then(serde_json::Value::as_bool) == Some(true) {
        Ok(())
    } else {
        let msg = reply.get("error").and_then(serde_json::Value::as_str).unwrap_or("the file could not be opened");
        Err(format!("{path}: {msg}"))
    }
}

// The static Qt plugins of the WebAssembly build (see build.rs).
#[cfg(target_os = "emscripten")]
unsafe extern "C" {
    fn sdoe_import_static_plugins();
}

fn main() {
    // In the browser there is no desktop style to follow; Fusion takes its
    // colours from the palette.
    #[cfg(target_os = "emscripten")]
    unsafe {
        sdoe_import_static_plugins();
        if std::env::var_os("QT_QUICK_CONTROLS_STYLE").is_none() {
            std::env::set_var("QT_QUICK_CONTROLS_STYLE", "Fusion");
        }
    };
    // QApplication (rather than QGuiApplication) lets desktop Qt Quick styles
    // that draw with QStyle, such as KDE's org.kde.desktop, load.
    let mut app = QApplication::new();
    if let Some(mut a) = app.as_mut() {
        a.as_mut().set_application_name(&QString::from("sdoe"));
        a.as_mut().set_organization_name(&QString::from("sdoe"));
        a.as_mut().set_application_display_name(&QString::from("sdoe"));
        a.as_mut().set_application_version(&QString::from(env!("CARGO_PKG_VERSION")));
    }
    // Opens a project file given on the command line.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(path) = startup_path(&args) {
        let outcome = open_startup_file(
            &path,
            |p| std::fs::read(p).map(bridge::decode_text).map_err(|e| e.to_string()),
            |text| engine().call("project.open", &serde_json::json!({ "text": text }).to_string()),
        );
        match outcome {
            Ok(()) => unsafe { std::env::set_var("SDOE_OPENED_FILE", &path) },
            Err(e) => {
                eprintln!("{e}");
                unsafe { std::env::set_var("SDOE_STARTUP_ERROR", &e) };
            }
        }
    }
    let mut qml = QQmlApplicationEngine::new();
    if let Some(qml) = qml.as_mut() {
        qml.load(&QUrl::from("qrc:/qt/qml/Sdoe/qml/Main.qml"));
    }
    if let Some(app) = app.as_mut() {
        app.exec();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn startup_path_skips_options() {
        assert_eq!(startup_path(&v(&[])), None);
        assert_eq!(startup_path(&v(&["-platform", "offscreen"])), None);
        assert_eq!(startup_path(&v(&["-platform", "offscreen", "a.sdoe"])), Some("a.sdoe".into()));
        assert_eq!(startup_path(&v(&["--foo", "a.sdoe", "b"])), Some("a.sdoe".into()));
    }

    #[test]
    fn failed_open_reports_error() {
        let r = open_startup_file("p.sdoe", |_| Ok("x".into()), |_| r#"{"ok":false,"error":"bad file"}"#.into());
        assert_eq!(r, Err("p.sdoe: bad file".into()));
        let r = open_startup_file("p.sdoe", |_| Err("denied".into()), |_| unreachable!());
        assert_eq!(r, Err("p.sdoe: denied".into()));
        let r = open_startup_file("p.sdoe", |_| Ok("x".into()), |_| r#"{"ok":true,"result":{}}"#.into());
        assert_eq!(r, Ok(()));
    }
}
