//! C ABI over the JSON engine. See `include/sdoe.h`.
//!
//! Every function is safe to call from any thread; each engine handle
//! serialises access internally. Returned strings are owned by the caller
//! and released with `sdoe_string_free`.

use crate::api::Engine;
use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;

pub struct SdoeEngine {
    inner: Mutex<Engine>,
    /// Outside the mutex, so that `sdoe_engine_cancel` works while a
    /// command holds the lock.
    cancel: crate::cancel::Canceller,
}

impl SdoeEngine {
    fn wrap(engine: Engine) -> SdoeEngine {
        SdoeEngine { cancel: engine.canceller(), inner: Mutex::new(engine) }
    }
}

fn to_c(s: String) -> *mut c_char {
    CString::new(s.replace('\0', "")).map(CString::into_raw).unwrap_or(std::ptr::null_mut())
}

/// Creates an engine with an empty project.
#[unsafe(no_mangle)]
pub extern "C" fn sdoe_engine_new() -> *mut SdoeEngine {
    Box::into_raw(Box::new(SdoeEngine::wrap(Engine::new())))
}

/// Destroys an engine. Passing NULL does nothing.
///
/// # Safety
/// `engine` must come from `sdoe_engine_new` and must not be used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sdoe_engine_free(engine: *mut SdoeEngine) {
    if !engine.is_null() {
        drop(unsafe { Box::from_raw(engine) });
    }
}

/// Runs a command. `method` is a command name such as "sheet.get" and
/// `params_json` a JSON object (NULL or "" for none). Returns a JSON
/// object: {"ok":true,"result":...,"changed":bool,"revision":n} or
/// {"ok":false,"error":"..."}.
///
/// # Safety
/// `engine` must be a live handle; the strings must be NUL-terminated UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sdoe_call(engine: *mut SdoeEngine, method: *const c_char, params_json: *const c_char) -> *mut c_char {
    if engine.is_null() || method.is_null() {
        return to_c(r#"{"ok":false,"error":"null argument"}"#.into());
    }
    let eng = unsafe { &*engine };
    let method = unsafe { CStr::from_ptr(method) }.to_string_lossy().into_owned();
    let params = if params_json.is_null() { String::new() } else { unsafe { CStr::from_ptr(params_json) }.to_string_lossy().into_owned() };
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut guard = match eng.inner.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.call(&method, &params)
    }));
    match result {
        Ok(s) => to_c(s),
        Err(_) => to_c(r#"{"ok":false,"error":"internal error"}"#.into()),
    }
}

fn lock(eng: &SdoeEngine) -> std::sync::MutexGuard<'_, Engine> {
    match eng.inner.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// Copies an engine without its undo and redo history, so that a long
/// command can run on the copy while the original stays available to other
/// threads. Returns a new handle (free it with `sdoe_engine_free`, or pass
/// it to `sdoe_engine_adopt`), or NULL for a NULL `engine`.
///
/// # Safety
/// `engine` must be a live handle or NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sdoe_engine_snapshot(engine: *mut SdoeEngine) -> *mut SdoeEngine {
    if engine.is_null() {
        return std::ptr::null_mut();
    }
    let eng = unsafe { &*engine };
    match catch_unwind(AssertUnwindSafe(|| lock(eng).snapshot())) {
        Ok(snap) => Box::into_raw(Box::new(SdoeEngine::wrap(snap))),
        Err(_) => std::ptr::null_mut(),
    }
}

/// Takes the changes made on `snapshot` (from `sdoe_engine_snapshot` of
/// `engine`) back into `engine`, and frees `snapshot`. Returns
/// {"ok":true} or {"ok":false,"error":"..."}; the error case (the project
/// of `engine` also changed in the meantime) leaves `engine` unchanged.
///
/// # Safety
/// `engine` must be a live handle; `snapshot` must come from
/// `sdoe_engine_snapshot` and must not be used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sdoe_engine_adopt(engine: *mut SdoeEngine, snapshot: *mut SdoeEngine) -> *mut c_char {
    if engine.is_null() || snapshot.is_null() {
        return to_c(r#"{"ok":false,"error":"null argument"}"#.into());
    }
    let snap = unsafe { Box::from_raw(snapshot) }.inner.into_inner().unwrap_or_else(|p| p.into_inner());
    let eng = unsafe { &*engine };
    let result = catch_unwind(AssertUnwindSafe(|| lock(eng).adopt(snap)));
    match result {
        Ok(Ok(())) => to_c(r#"{"ok":true}"#.into()),
        Ok(Err(e)) => to_c(serde_json::json!({"ok": false, "error": e}).to_string()),
        Err(_) => to_c(r#"{"ok":false,"error":"internal error"}"#.into()),
    }
}

/// Cancels the command running on `engine` from another thread; when no
/// command runs, the next one is cancelled. The cancelled `sdoe_call`
/// returns {"ok":false,"error":"cancelled"} and leaves the engine unchanged.
/// A command that already completed its change still succeeds. Does not
/// wait for the command to stop. NULL is ignored.
///
/// # Safety
/// `engine` must be a live handle or NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sdoe_engine_cancel(engine: *mut SdoeEngine) {
    if !engine.is_null() {
        unsafe { &*engine }.cancel.cancel();
    }
}

/// Frees a string returned by `sdoe_call`, `sdoe_engine_adopt` or
/// `sdoe_version`.
///
/// # Safety
/// `s` must come from this library and must not be used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sdoe_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(unsafe { CString::from_raw(s) });
    }
}

/// Library version, e.g. "0.1.0". Free with `sdoe_string_free`.
#[unsafe(no_mangle)]
pub extern "C" fn sdoe_version() -> *mut c_char {
    to_c(env!("CARGO_PKG_VERSION").to_string())
}

/// Allocates `len` bytes in the WebAssembly memory, so that JavaScript can
/// pass NUL-terminated strings to `sdoe_call`. Free with `sdoe_dealloc`.
#[cfg(target_family = "wasm")]
#[unsafe(no_mangle)]
pub extern "C" fn sdoe_alloc(len: usize) -> *mut u8 {
    let mut v = std::mem::ManuallyDrop::new(Vec::<u8>::with_capacity(len.max(1)));
    v.as_mut_ptr()
}

/// Frees memory from `sdoe_alloc`.
///
/// # Safety
/// `ptr` and `len` must come from one `sdoe_alloc` call.
#[cfg(target_family = "wasm")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sdoe_dealloc(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        drop(unsafe { Vec::from_raw_parts(ptr, 0, len.max(1)) });
    }
}
