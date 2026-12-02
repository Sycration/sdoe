//! QML-facing objects. The engine from the `sdoe-core` crate is stored in a
//! process-wide mutex. `Backend` contains the QML entry points for JSON
//! commands and the file system code; `SheetModel` is a Qt table model over
//! engine spreadsheets.

use crate::engine;
use core::pin::Pin;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{Orientation, QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QString, QUrl, QVariant, QVector};
use sdoe::table::Table;
use serde_json::{Value, json};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++Qt" {
        include!(<QtCore/QAbstractTableModel>);
        #[qobject]
        type QAbstractTableModel;
    }

    unsafe extern "C++" {
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qbytearray.h");
        type QByteArray = cxx_qt_lib::QByteArray;
        include!("cxx-qt-lib/qvector.h");
        type QVector_i32 = cxx_qt_lib::QVector<i32>;
        include!("cxx-qt-lib/qt.h");
        #[namespace = "Qt"]
        type Orientation = cxx_qt_lib::Orientation;
    }

    unsafe extern "C++" {
        include!("cpp/webfile.h");
        #[cxx_name = "sdoeOpenFileContent"]
        fn open_file_content(filter: &QString, done: fn(name: &QString, content: &QByteArray));
        #[cxx_name = "sdoeSaveFileContent"]
        fn save_file_content(name: &QString, content: &QByteArray);
    }

    unsafe extern "C++" {
        include!("cpp/grab.h");
        #[cxx_name = "sdoeGrabWindow"]
        fn grab_window_image(name: &QString, path: &QString) -> bool;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(bool, busy)]
        #[qproperty(i32, revision)]
        type Backend = super::BackendRust;

        #[qobject]
        #[base = QAbstractTableModel]
        #[qml_element]
        #[qproperty(QString, sheet)]
        #[qproperty(QString, columns)]
        type SheetModel = super::SheetModelRust;

        #[qobject]
        #[base = QAbstractTableModel]
        #[qml_element]
        #[qproperty(QString, source)]
        type ResultModel = super::ResultModelRust;
    }

    impl cxx_qt::Threading for Backend {}

    unsafe extern "RustQt" {
        /// Emitted after any command that changed the project.
        #[qsignal]
        fn changed(self: Pin<&mut Backend>);

        /// Emitted when a background command finishes.
        #[qsignal]
        #[cxx_name = "asyncDone"]
        fn async_done(self: Pin<&mut Backend>, token: i32, result: QString);

        #[qinvokable]
        fn call(self: Pin<&mut Backend>, method: &QString, params: &QString) -> QString;

        #[qinvokable]
        #[cxx_name = "callAsync"]
        fn call_async(self: Pin<&mut Backend>, method: &QString, params: &QString) -> i32;

        /// Like `callAsync`, without the busy state: for refreshes that run
        /// while the interface stays usable.
        #[qinvokable]
        #[cxx_name = "callBackground"]
        fn call_background(self: Pin<&mut Backend>, method: &QString, params: &QString) -> i32;

        /// Cancels the background command with the given token, if it runs.
        #[qinvokable]
        fn cancel(self: &Backend, token: i32);

        /// Cancels every background command that holds the busy state.
        #[qinvokable]
        #[cxx_name = "cancelBusy"]
        fn cancel_busy(self: &Backend);

        #[qinvokable]
        #[cxx_name = "readFile"]
        fn read_file(self: &Backend, url: &QString) -> QString;

        /// A file to import as JSON: `{ok, text}` for text, `{ok, data}`
        /// (base64) for a workbook, or `{ok: false, error}`.
        #[qinvokable]
        #[cxx_name = "readImportFile"]
        fn read_import_file(self: &Backend, url: &QString) -> QString;

        #[qinvokable]
        #[cxx_name = "writeFile"]
        fn write_file(self: &Backend, url: &QString, text: &QString) -> QString;

        /// Writes the bytes of base64 text to a file; returns an error
        /// message, empty on success.
        #[qinvokable]
        #[cxx_name = "writeFileData"]
        fn write_file_data(self: &Backend, url: &QString, data: &QString) -> QString;

        #[qinvokable]
        #[cxx_name = "fileName"]
        fn file_name(self: &Backend, url: &QString) -> QString;

        #[qinvokable]
        #[cxx_name = "startupFile"]
        fn startup_file(self: &Backend) -> QString;

        /// The error of opening the file named on the command line, empty
        /// when there was none.
        #[qinvokable]
        #[cxx_name = "startupError"]
        fn startup_error(self: &Backend) -> QString;

        /// Development aid: directory for automatic page screenshots
        /// (environment variable SDOE_SCREENSHOT_DIR), empty when unset.
        #[qinvokable]
        #[cxx_name = "screenshotDir"]
        fn screenshot_dir(self: &Backend) -> QString;

        /// Development aid: path of a JSON tour file whose steps the
        /// interface runs, saving screenshots into the screenshot directory
        /// (environment variable SDOE_TOUR), empty when unset.
        #[qinvokable]
        #[cxx_name = "tourFile"]
        fn tour_file(self: &Backend) -> QString;

        /// Working directory of the process, for relative tour paths.
        #[qinvokable]
        #[cxx_name = "currentDir"]
        fn current_dir(self: &Backend) -> QString;

        /// Development aid: saves a picture of the top-level window with
        /// object name `name` (dialogs included) to `path`.
        #[qinvokable]
        #[cxx_name = "grabWindow"]
        fn grab_window(self: &Backend, name: &QString, path: &QString) -> bool;

        /// Whether files go through the browser (the WebAssembly build, or
        /// the environment variable SDOE_WEB_FILES as a development aid).
        #[qinvokable]
        #[cxx_name = "webFiles"]
        fn web_files(self: &Backend) -> bool;

        /// Asks for a file through the browser; `contentOpened` delivers it
        /// with the given purpose.
        #[qinvokable]
        #[cxx_name = "openContent"]
        fn open_content(self: Pin<&mut Backend>, filter: &QString, purpose: &QString);

        /// Offers text as a download.
        #[qinvokable]
        #[cxx_name = "saveContent"]
        fn save_content(self: &Backend, name: &QString, text: &QString);

        /// Offers the bytes of base64 text as a download.
        #[qinvokable]
        #[cxx_name = "saveContentData"]
        fn save_content_data(self: &Backend, name: &QString, data: &QString);

        /// The user documentation as JSON (see `help::pages_json`).
        #[qinvokable]
        #[cxx_name = "helpPages"]
        fn help_pages(self: &Backend) -> QString;

        /// A file from `openContent`: its name and decoded text.
        #[qsignal]
        #[cxx_name = "contentOpened"]
        fn content_opened(self: Pin<&mut Backend>, purpose: QString, name: QString, text: QString);
    }

    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginResetModel"]
        unsafe fn begin_reset_model(self: Pin<&mut SheetModel>);
        #[inherit]
        #[cxx_name = "endResetModel"]
        unsafe fn end_reset_model(self: Pin<&mut SheetModel>);
        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(self: Pin<&mut SheetModel>, top_left: &QModelIndex, bottom_right: &QModelIndex, roles: &QVector_i32);
        #[inherit]
        fn index(self: &SheetModel, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        /// Emitted when the engine cannot return the sheet; the model keeps
        /// its previous contents.
        #[qsignal]
        fn failed(self: Pin<&mut SheetModel>, message: QString);

        /// Reloads the sheet from the engine.
        #[qinvokable]
        fn refresh(self: Pin<&mut SheetModel>);

        #[qinvokable]
        #[cxx_name = "cellText"]
        fn cell_text(self: &SheetModel, row: i32, column: i32) -> QString;

        #[qinvokable]
        #[cxx_override]
        fn data(self: &SheetModel, index: &QModelIndex, role: i32) -> QVariant;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &SheetModel) -> QHash_i32_QByteArray;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &SheetModel, parent: &QModelIndex) -> i32;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "columnCount"]
        fn column_count(self: &SheetModel, parent: &QModelIndex) -> i32;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "headerData"]
        fn header_data(self: &SheetModel, section: i32, orientation: Orientation, role: i32) -> QVariant;
    }

    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginResetModel"]
        unsafe fn begin_reset_model(self: Pin<&mut ResultModel>);
        #[inherit]
        #[cxx_name = "endResetModel"]
        unsafe fn end_reset_model(self: Pin<&mut ResultModel>);

        /// Tab-separated text of the whole table including the header.
        #[qinvokable]
        fn tsv(self: &ResultModel) -> QString;
        #[qinvokable]
        fn tag(self: &ResultModel, row: i32) -> QString;
        /// Whether a column holds numbers (also when the table has no rows).
        #[qinvokable]
        #[cxx_name = "columnNumeric"]
        fn column_numeric(self: &ResultModel, column: i32) -> bool;
        #[qinvokable]
        #[cxx_name = "widthHint"]
        fn width_hint(self: &ResultModel, column: i32) -> i32;

        #[qinvokable]
        #[cxx_override]
        fn data(self: &ResultModel, index: &QModelIndex, role: i32) -> QVariant;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &ResultModel) -> QHash_i32_QByteArray;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &ResultModel, parent: &QModelIndex) -> i32;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "columnCount"]
        fn column_count(self: &ResultModel, parent: &QModelIndex) -> i32;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "headerData"]
        fn header_data(self: &ResultModel, section: i32, orientation: Orientation, role: i32) -> QVariant;
    }

    impl cxx_qt::Initialize for ResultModel {}
}

#[derive(Default)]
pub struct BackendRust {
    busy: bool,
    revision: i32,
    next_token: i32,
    /// Number of `callAsync` commands that have not finished; `busy` holds
    /// while it is above zero.
    running: i32,
    /// Cancellation handles of the running background commands by token,
    /// with whether the command holds the busy state.
    cancellers: std::collections::HashMap<i32, (sdoe::cancel::Canceller, bool)>,
}

fn changed_flag(out: &str) -> bool {
    serde_json::from_str::<Value>(out).ok().and_then(|v| v.get("changed").and_then(Value::as_bool)).unwrap_or(false)
}

/// Decodes UTF-16 bytes with the given byte order; an odd trailing byte is dropped.
fn decode_utf16(bytes: &[u8], big_endian: bool) -> String {
    let units = bytes.chunks_exact(2).map(|c| if big_endian { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) });
    char::decode_utf16(units).map(|r| r.unwrap_or('\u{fffd}')).collect()
}

/// Whether text without a BOM looks like UTF-16 and with which byte order:
/// ASCII text in UTF-16 has a NUL in every second byte.
fn sniff_utf16(bytes: &[u8]) -> Option<bool> {
    if bytes.len() < 2 || bytes.len() % 2 != 0 {
        return None;
    }
    let pairs = bytes.len() / 2;
    let even = bytes.iter().step_by(2).filter(|&&b| b == 0).count();
    let odd = bytes.iter().skip(1).step_by(2).filter(|&&b| b == 0).count();
    // Most pairs have a NUL in the same position, and the other byte is not NUL.
    if odd * 10 >= pairs * 7 && even == 0 {
        Some(false)
    } else if even * 10 >= pairs * 7 && odd == 0 {
        Some(true)
    } else {
        None
    }
}

/// Bytes of base64 text (standard alphabet).
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for ch in text.bytes() {
        let v = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' => continue,
            _ => return None,
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Base64 text of bytes (standard alphabet with padding).
fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            s.push(if k <= c.len() { A[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

/// Decodes file contents: UTF-16 (with a BOM, or recognised by its NUL
/// bytes), UTF-8 (with or without BOM), otherwise Latin-1.
pub(crate) fn decode_text(bytes: Vec<u8>) -> String {
    let text = if bytes.starts_with(&[0xff, 0xfe]) {
        decode_utf16(&bytes[2..], false)
    } else if bytes.starts_with(&[0xfe, 0xff]) {
        decode_utf16(&bytes[2..], true)
    } else if let Some(be) = sniff_utf16(&bytes) {
        decode_utf16(&bytes, be)
    } else {
        match String::from_utf8(bytes) {
            Ok(s) => s,
            Err(e) => return e.into_bytes().iter().map(|&b| b as char).collect(),
        }
    };
    text.trim_start_matches('\u{feff}').to_string()
}

/// Writes `text` to `path` through a temporary file next to the real target
/// (the target of a symbolic link, not the link), keeping its permissions.
fn write_through(path: &str, text: &str) -> std::io::Result<()> {
    write_bytes_through(path, text.as_bytes())
}

fn write_bytes_through(path: &str, text: &[u8]) -> std::io::Result<()> {
    let target = match std::fs::canonicalize(path) {
        Ok(p) => p,
        Err(_) => std::path::PathBuf::from(path),
    };
    let mut tmp_name = target.as_os_str().to_os_string();
    tmp_name.push(".tmp-sdoe");
    let tmp = std::path::PathBuf::from(tmp_name);
    let res = (|| {
        std::fs::write(&tmp, text)?;
        if let Ok(meta) = std::fs::metadata(&target) {
            std::fs::set_permissions(&tmp, meta.permissions())?;
        }
        std::fs::rename(&tmp, &target)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

/// Runs a command off the GUI thread. The WebAssembly build has no threads
/// and runs it directly; its result still arrives through the event loop.
fn run_command(job: impl FnOnce() + Send + 'static) {
    #[cfg(target_os = "emscripten")]
    job();
    #[cfg(not(target_os = "emscripten"))]
    std::thread::spawn(job);
}

/// Whether a command needs the undo history, which snapshots do not have,
/// and so runs on the engine itself.
fn needs_history(method: &str) -> bool {
    method == "edit.undo" || method == "edit.redo"
}

/// Runs a command on a snapshot of the engine and adopts the result, so
/// that the engine lock is held only to take the snapshot and to adopt:
/// synchronous calls from the interface thread do not wait for a long
/// command. A cancelled command changes nothing, so its snapshot is dropped.
fn run_on_snapshot(mut snap: sdoe::Engine, method: &str, params: &str) -> String {
    let out = snap.call(method, params);
    if serde_json::from_str::<Value>(&out).ok().and_then(|v| v.get("error").and_then(Value::as_str).map(|e| e == sdoe::cancel::CANCELLED)) == Some(true) {
        return out;
    }
    match engine().adopt(snap) {
        Ok(()) => out,
        Err(e) => json!({ "ok": false, "error": e }).to_string(),
    }
}

/// The purpose of the pending `openContent` request and the Backend that
/// receives the file.
static PENDING_OPEN: std::sync::Mutex<Option<(String, cxx_qt::CxxQtThread<qobject::Backend>)>> = std::sync::Mutex::new(None);

fn content_ready(name: &QString, content: &QByteArray) {
    let Some((purpose, qt)) = PENDING_OPEN.lock().unwrap_or_else(|p| p.into_inner()).take() else { return };
    let name = name.to_string();
    let bytes = content.as_slice();
    // A workbook to import goes to the engine as base64 bytes.
    let (purpose, text) = if purpose == "import" && bytes.starts_with(b"PK\x03\x04") {
        ("import-data".to_string(), base64(bytes))
    } else {
        (purpose, decode_text(bytes.to_vec()))
    };
    let _ = qt.queue(move |this| {
        this.content_opened(QString::from(&purpose), QString::from(&name), QString::from(&text));
    });
}

fn local_path(url: &QString) -> String {
    let s = url.to_string();
    if s.starts_with("file:") {
        QUrl::from(url).to_local_file_or_default().to_string()
    } else {
        s
    }
}

impl qobject::Backend {
    fn call(mut self: Pin<&mut Self>, method: &QString, params: &QString) -> QString {
        let out = engine().call(&method.to_string(), &params.to_string());
        if changed_flag(&out) {
            let r = self.revision + 1;
            self.as_mut().set_revision(r);
            self.as_mut().changed();
        }
        QString::from(&out)
    }

    fn call_async(mut self: Pin<&mut Self>, method: &QString, params: &QString) -> i32 {
        let running = self.running + 1;
        self.as_mut().rust_mut().running = running;
        self.as_mut().set_busy(true);
        self.start_command(method, params, true)
    }

    fn call_background(self: Pin<&mut Self>, method: &QString, params: &QString) -> i32 {
        self.start_command(method, params, false)
    }

    /// Runs a command off the GUI thread and delivers the reply through
    /// `asyncDone`; `counted` commands hold the busy state until they finish.
    fn start_command(mut self: Pin<&mut Self>, method: &QString, params: &QString, counted: bool) -> i32 {
        let token = self.next_token + 1;
        self.as_mut().rust_mut().next_token = token;
        let qt = self.qt_thread();
        let (m, p) = (method.to_string(), params.to_string());
        // The snapshot is taken here, on the interface thread, so that its
        // canceller is registered before the command can start.
        let snap = if needs_history(&m) { None } else { Some(engine().snapshot()) };
        if let Some(s) = &snap {
            self.as_mut().rust_mut().cancellers.insert(token, (s.canceller(), counted));
        }
        run_command(move || {
            let out = match snap {
                Some(s) => run_on_snapshot(s, &m, &p),
                None => engine().call(&m, &p),
            };
            let changed = changed_flag(&out);
            let _ = qt.queue(move |mut this| {
                this.as_mut().rust_mut().cancellers.remove(&token);
                if changed {
                    let r = this.revision + 1;
                    this.as_mut().set_revision(r);
                    this.as_mut().changed();
                }
                if counted {
                    let running = (this.running - 1).max(0);
                    this.as_mut().rust_mut().running = running;
                    this.as_mut().set_busy(running > 0);
                }
                this.as_mut().async_done(token, QString::from(&out));
            });
        });
        token
    }

    fn cancel(&self, token: i32) {
        if let Some((c, _)) = self.cancellers.get(&token) {
            c.cancel();
        }
    }

    fn cancel_busy(&self) {
        for (c, counted) in self.cancellers.values() {
            if *counted {
                c.cancel();
            }
        }
    }

    fn read_file(&self, url: &QString) -> QString {
        let path = local_path(url);
        let out = match std::fs::read(&path) {
            Ok(bytes) => json!({ "ok": true, "text": decode_text(bytes), "path": path }),
            Err(e) => json!({ "ok": false, "error": format!("{path}: {e}") }),
        };
        QString::from(&out.to_string())
    }

    fn read_import_file(&self, url: &QString) -> QString {
        let path = local_path(url);
        let out = match std::fs::read(&path) {
            Ok(bytes) if bytes.starts_with(b"PK\x03\x04") => json!({ "ok": true, "data": base64(&bytes) }),
            Ok(bytes) => json!({ "ok": true, "text": decode_text(bytes) }),
            Err(e) => json!({ "ok": false, "error": format!("{path}: {e}") }),
        };
        QString::from(&out.to_string())
    }

    fn write_file_data(&self, url: &QString, data: &QString) -> QString {
        let path = local_path(url);
        let Some(bytes) = base64_decode(&data.to_string()) else { return QString::from("the data to write is not base64 text") };
        match write_bytes_through(&path, &bytes) {
            Ok(()) => QString::default(),
            Err(e) => QString::from(&format!("{path}: {e}")),
        }
    }

    fn write_file(&self, url: &QString, text: &QString) -> QString {
        let path = local_path(url);
        match write_through(&path, &text.to_string()) {
            Ok(()) => QString::default(),
            Err(e) => QString::from(&format!("{path}: {e}")),
        }
    }

    fn startup_file(&self) -> QString {
        match std::env::var("SDOE_OPENED_FILE") {
            Ok(p) => QUrl::from_local_file(&QString::from(&p)).to_qstring(),
            Err(_) => QString::default(),
        }
    }

    fn startup_error(&self) -> QString {
        QString::from(&std::env::var("SDOE_STARTUP_ERROR").unwrap_or_default())
    }

    fn screenshot_dir(&self) -> QString {
        QString::from(&std::env::var("SDOE_SCREENSHOT_DIR").unwrap_or_default())
    }

    fn tour_file(&self) -> QString {
        QString::from(&std::env::var("SDOE_TOUR").unwrap_or_default())
    }

    fn grab_window(&self, name: &QString, path: &QString) -> bool {
        qobject::grab_window_image(name, path)
    }

    fn current_dir(&self) -> QString {
        QString::from(&std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default())
    }

    fn help_pages(&self) -> QString {
        QString::from(&crate::help::pages_json())
    }

    fn web_files(&self) -> bool {
        cfg!(target_os = "emscripten") || std::env::var_os("SDOE_WEB_FILES").is_some()
    }

    fn open_content(self: Pin<&mut Self>, filter: &QString, purpose: &QString) {
        *PENDING_OPEN.lock().unwrap_or_else(|p| p.into_inner()) = Some((purpose.to_string(), self.qt_thread()));
        qobject::open_file_content(filter, content_ready);
    }

    fn save_content(&self, name: &QString, text: &QString) {
        qobject::save_file_content(name, &QByteArray::from(text.to_string().as_str()));
    }

    fn save_content_data(&self, name: &QString, data: &QString) {
        if let Some(bytes) = base64_decode(&data.to_string()) {
            qobject::save_file_content(name, &QByteArray::from(bytes.as_slice()));
        }
    }

    fn file_name(&self, url: &QString) -> QString {
        let path = local_path(url);
        let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        QString::from(&name)
    }
}

/// A reply of the `sheet.get` command (the C API returns the same JSON).
#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct Reply {
    result: Sheet,
}

/// The sheet of a `sheet.get` reply, or the error text of a failed command.
fn parse_sheet_reply(out: &str) -> Result<Sheet, String> {
    let v: Value = serde_json::from_str(out).map_err(|e| format!("sheet.get: {e}"))?;
    if v.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err(v.get("error").and_then(Value::as_str).unwrap_or("sheet.get failed").to_string());
    }
    serde_json::from_value::<Reply>(v).map(|r| r.result).map_err(|e| format!("sheet.get: {e}"))
}

#[derive(serde::Deserialize, serde::Serialize, PartialEq, Default)]
#[serde(default)]
struct Cell {
    text: String,
    state: String,
    editable: bool,
}

#[derive(serde::Deserialize, serde::Serialize, PartialEq, Default)]
#[serde(default)]
struct Column {
    title: String,
    kind: String,
    tip: String,
    editor: String,
    choices: Vec<String>,
    numeric: bool,
}

/// Inclusive ranges of row indices whose cells differ between two row lists
/// of equal length.
fn changed_row_ranges(old: &[Vec<Cell>], new: &[Vec<Cell>]) -> Vec<(usize, usize)> {
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for (i, (a, b)) in old.iter().zip(new).enumerate() {
        if a != b {
            match ranges.last_mut() {
                Some(r) if r.1 + 1 == i => r.1 = i,
                _ => ranges.push((i, i)),
            }
        }
    }
    ranges
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct Sheet {
    columns: Vec<Column>,
    rows: Vec<Vec<Cell>>,
    placeholder: bool,
}

#[derive(Default)]
pub struct SheetModelRust {
    sheet: QString,
    columns: QString,
    data: Sheet,
}

const ROLE_DISPLAY: i32 = 0;
const ROLE_STATE: i32 = 257;
const ROLE_EDITABLE: i32 = 258;

impl qobject::SheetModel {
    fn refresh(mut self: Pin<&mut Self>) {
        let name = self.sheet.to_string();
        let out = engine().call("sheet.get", &serde_json::json!({ "sheet": name }).to_string());
        let new = match parse_sheet_reply(&out) {
            Ok(sheet) => sheet,
            Err(e) => {
                self.as_mut().failed(QString::from(&e));
                return;
            }
        };
        let same_shape = new.rows.len() == self.data.rows.len()
            && new.columns.len() == self.data.columns.len()
            && new.columns.iter().zip(&self.data.columns).all(|(a, b)| a.title == b.title && a.editor == b.editor && a.choices == b.choices);
        let cols = serde_json::to_string(&new.columns).unwrap_or_default();
        if same_shape {
            // Only rows whose cells changed are announced, so a one-cell edit
            // does not make the view re-read every cell.
            let ranges = changed_row_ranges(&self.data.rows, &new.rows);
            self.as_mut().rust_mut().data = new;
            let ncols = self.data.columns.len() as i32;
            if ncols > 0 {
                for (top, bottom) in ranges {
                    let tl = self.index(top as i32, 0, &QModelIndex::default());
                    let br = self.index(bottom as i32, ncols - 1, &QModelIndex::default());
                    self.as_mut().data_changed(&tl, &br, &QVector::<i32>::default());
                }
            }
        } else {
            unsafe {
                self.as_mut().begin_reset_model();
            }
            self.as_mut().rust_mut().data = new;
            unsafe {
                self.as_mut().end_reset_model();
            }
        }
        if self.columns.to_string() != cols {
            self.as_mut().set_columns(QString::from(&cols));
        }
    }

    fn cell_text(&self, row: i32, column: i32) -> QString {
        self.data
            .rows
            .get(row as usize)
            .and_then(|r| r.get(column as usize))
            .map(|c| QString::from(&c.text))
            .unwrap_or_default()
    }

    fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(c) = self.data.rows.get(index.row() as usize).and_then(|r| r.get(index.column() as usize)) else {
            return QVariant::default();
        };
        match role {
            ROLE_DISPLAY => QVariant::from(&QString::from(&c.text)),
            ROLE_STATE => QVariant::from(&QString::from(&c.state)),
            ROLE_EDITABLE => QVariant::from(&c.editable),
            _ => QVariant::default(),
        }
    }

    fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut h = QHash::<QHashPair_i32_QByteArray>::default();
        h.insert(ROLE_DISPLAY, QByteArray::from("display"));
        h.insert(ROLE_STATE, QByteArray::from("cellState"));
        h.insert(ROLE_EDITABLE, QByteArray::from("editable"));
        h
    }

    fn row_count(&self, _p: &QModelIndex) -> i32 {
        self.data.rows.len() as i32
    }

    fn column_count(&self, _p: &QModelIndex) -> i32 {
        self.data.columns.len() as i32
    }

    fn header_data(&self, section: i32, orientation: Orientation, role: i32) -> QVariant {
        if role != ROLE_DISPLAY {
            return QVariant::default();
        }
        if orientation == Orientation::Horizontal {
            return self.data.columns.get(section as usize).map(|c| QVariant::from(&QString::from(&c.title))).unwrap_or_default();
        }
        let last = self.data.rows.len() as i32 - 1;
        let label = if self.data.placeholder && section == last { "+".to_string() } else { (section + 1).to_string() };
        QVariant::from(&QString::from(&label))
    }
}

/// Whether the table marks a column as numeric; false outside the columns.
fn is_numeric_column(table: &Table, column: i32) -> bool {
    usize::try_from(column).ok().and_then(|c| table.numeric.get(c)).copied().unwrap_or(false)
}

#[derive(Default)]
pub struct ResultModelRust {
    source: QString,
    table: Table,
}

const ROLE_EMPHASIS: i32 = 259;
const ROLE_NUMERIC: i32 = 260;

impl cxx_qt::Initialize for qobject::ResultModel {
    fn initialize(self: Pin<&mut Self>) {
        self.on_source_changed(|mut this| {
            let t: Table = serde_json::from_str(&this.source.to_string()).unwrap_or_default();
            unsafe {
                this.as_mut().begin_reset_model();
            }
            this.as_mut().rust_mut().table = t;
            unsafe {
                this.as_mut().end_reset_model();
            }
        })
        .release();
    }
}

impl qobject::ResultModel {
    fn tsv(&self) -> QString {
        let mut s = self.table.columns.join("\t");
        s.push('\n');
        for r in &self.table.rows {
            s.push_str(&r.join("\t"));
            s.push('\n');
        }
        QString::from(&s)
    }

    fn tag(&self, row: i32) -> QString {
        self.table.tags.get(row as usize).map(|t| QString::from(t)).unwrap_or_default()
    }

    fn column_numeric(&self, column: i32) -> bool {
        is_numeric_column(&self.table, column)
    }

    /// Character count of the widest cell in a column (header included).
    fn width_hint(&self, column: i32) -> i32 {
        let c = column as usize;
        let head = self.table.columns.get(c).map(|s| s.chars().count()).unwrap_or(0);
        self.table.rows.iter().filter_map(|r| r.get(c)).map(|s| s.chars().count()).fold(head, usize::max) as i32
    }

    fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let (r, c) = (index.row() as usize, index.column() as usize);
        match role {
            ROLE_DISPLAY => self.table.rows.get(r).and_then(|x| x.get(c)).map(|s| QVariant::from(&QString::from(s))).unwrap_or_default(),
            ROLE_EMPHASIS => QVariant::from(&QString::from(self.table.emphasis.get(r).map(String::as_str).unwrap_or(""))),
            ROLE_NUMERIC => QVariant::from(&self.table.numeric.get(c).copied().unwrap_or(false)),
            _ => QVariant::default(),
        }
    }

    fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut h = QHash::<QHashPair_i32_QByteArray>::default();
        h.insert(ROLE_DISPLAY, QByteArray::from("display"));
        h.insert(ROLE_EMPHASIS, QByteArray::from("emphasis"));
        h.insert(ROLE_NUMERIC, QByteArray::from("numeric"));
        h
    }

    fn row_count(&self, _p: &QModelIndex) -> i32 {
        self.table.rows.len() as i32
    }

    fn column_count(&self, _p: &QModelIndex) -> i32 {
        self.table.columns.len() as i32
    }

    fn header_data(&self, section: i32, orientation: Orientation, role: i32) -> QVariant {
        if role != ROLE_DISPLAY || orientation != Orientation::Horizontal {
            return QVariant::default();
        }
        self.table.columns.get(section as usize).map(|c| QVariant::from(&QString::from(c))).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn changed_rows_are_grouped_into_ranges() {
        let c = |t: &str| Cell { text: t.into(), ..Default::default() };
        let old: Vec<Vec<Cell>> = ["a", "b", "c", "d", "e"].iter().map(|t| vec![c(t)]).collect();
        let new: Vec<Vec<Cell>> = ["a", "B", "C", "d", "E"].iter().map(|t| vec![c(t)]).collect();
        assert_eq!(changed_row_ranges(&old, &new), vec![(1, 2), (4, 4)]);
        assert!(changed_row_ranges(&old, &old.iter().map(|r| vec![c(&r[0].text)]).collect::<Vec<_>>()).is_empty());
    }

    #[test]
    fn cancelled_snapshot_command_changes_nothing() {
        // A cancelled mutation is rolled back and the snapshot is not adopted.
        let before = engine().call("project.state", "{}");
        let snap = engine().snapshot();
        snap.canceller().cancel();
        let out: serde_json::Value = serde_json::from_str(&run_on_snapshot(snap, "project.set", r#"{"title":"never"}"#)).unwrap();
        assert_eq!(out["error"], serde_json::json!("cancelled"), "{out}");
        assert_eq!(engine().call("project.state", "{}"), before);
    }

    #[test]
    fn background_commands_run_on_a_snapshot() {
        // Undo works after a command adopted from a snapshot, and undo itself
        // runs on the engine.
        let run = |m: &str, p: &str| {
            if needs_history(m) {
                return engine().call(m, p);
            }
            // The guard of `engine()` must end before `run_on_snapshot`
            // locks again to adopt.
            let snap = engine().snapshot();
            run_on_snapshot(snap, m, p)
        };
        let out: serde_json::Value = serde_json::from_str(&run("project.example", "{}")).unwrap();
        assert_eq!(out["ok"], serde_json::json!(true));
        let title = |s: &str| -> String { serde_json::from_str::<serde_json::Value>(s).unwrap()["result"]["title"].as_str().unwrap().to_string() };
        let before = title(&engine().call("project.state", "{}"));
        run("project.set", r#"{"title":"Changed in background"}"#);
        assert_eq!(title(&engine().call("project.state", "{}")), "Changed in background");
        let out: serde_json::Value = serde_json::from_str(&run("edit.undo", "{}")).unwrap();
        assert_eq!(out["ok"], serde_json::json!(true), "{out}");
        assert_eq!(title(&engine().call("project.state", "{}")), before);
    }

    use super::*;

    fn utf16(s: &str, be: bool, bom: bool) -> Vec<u8> {
        let mut out = Vec::new();
        let mut push = |u: u16| out.extend_from_slice(&if be { u.to_be_bytes() } else { u.to_le_bytes() });
        if bom {
            push(0xfeff);
        }
        s.encode_utf16().for_each(push);
        out
    }

    #[test]
    fn decodes_utf16_with_and_without_bom() {
        let text = "A\tB\n1,5\t\u{e9}\n";
        for be in [false, true] {
            for bom in [false, true] {
                assert_eq!(decode_text(utf16(text, be, bom)), text, "be={be} bom={bom}");
            }
        }
    }

    #[test]
    fn numeric_column_without_rows() {
        let t = Table::new(&["a", "b"], &[false, true]);
        assert!(t.rows.is_empty());
        assert!(is_numeric_column(&t, 1));
        assert!(!is_numeric_column(&t, 0));
        assert!(!is_numeric_column(&t, 2));
        assert!(!is_numeric_column(&t, -1));
    }

    #[test]
    fn failed_sheet_get_is_an_error() {
        let e = parse_sheet_reply(r#"{"ok":false,"error":"no such sheet"}"#).err();
        assert_eq!(e.as_deref(), Some("no such sheet"));
        assert!(parse_sheet_reply("not json").is_err());
        let ok = parse_sheet_reply(r#"{"ok":true,"result":{"columns":[],"rows":[]}}"#).unwrap();
        assert!(ok.rows.is_empty());
    }

    #[test]
    fn decodes_utf8_and_latin1() {
        assert_eq!(decode_text("\u{feff}a,b".as_bytes().to_vec()), "a,b");
        assert_eq!(decode_text(vec![b'a', 0xe9]), "a\u{e9}");
        assert_eq!(decode_text(b"plain".to_vec()), "plain");
        assert_eq!(decode_text(Vec::new()), "");
    }

    #[cfg(unix)]
    #[test]
    fn write_keeps_permissions_and_symlinks() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = std::env::temp_dir().join(format!("sdoe-write-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let real = dir.join("real.sdoe");
        let link = dir.join("link.sdoe");
        std::fs::write(&real, "old").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o640)).unwrap();
        symlink(&real, &link).unwrap();
        write_through(link.to_str().unwrap(), "new").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "new");
        assert_eq!(std::fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o640);
        assert!(!dir.join("real.sdoe.tmp-sdoe").exists());
        let _ = std::fs::remove_file(&real);
        let _ = std::fs::remove_file(&link);
        let _ = std::fs::remove_dir(&dir);
    }
}
