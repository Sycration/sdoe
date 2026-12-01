//! Cancellation of running commands: the long computations stop early, the
//! call reports "cancelled", and the engine stays as it was.

mod common;
use common::*;
use sdoe::Engine;
use serde_json::{Value, json};
use std::ffi::{CStr, CString};
use std::time::{Duration, Instant};

fn conts(n: u64) -> Vec<Value> {
    (1..=n)
        .map(|i| json!({"id": i, "symbol": format!("X{i}"), "name": format!("F{i}"), "units": "", "kind": {"type": "continuous", "low": -1.0, "high": 1.0}, "role": "controlled"}))
        .collect()
}

/// Runs `method` on a snapshot in another thread, cancels it after `delay`,
/// and returns the reply with the time from the cancel to the reply.
fn cancel_after(e: &Engine, method: &str, params: Value, delay: Duration) -> (Value, Duration) {
    let mut snap = e.snapshot();
    let c = snap.canceller();
    let m = method.to_string();
    let worker = std::thread::spawn(move || snap.call(&m, &params.to_string()));
    std::thread::sleep(delay);
    let t = Instant::now();
    c.cancel();
    let out = worker.join().unwrap();
    (serde_json::from_str(&out).unwrap(), t.elapsed())
}

fn assert_cancelled_quickly(e: &Engine, method: &str, params: Value) {
    let (out, waited) = cancel_after(e, method, params, Duration::from_millis(100));
    assert_eq!(out["error"], json!("cancelled"), "{out}");
    assert!(waited < Duration::from_secs(1), "{method}: stopped {waited:?} after the cancel");
}

#[test]
fn optimal_design_search_stops() {
    // Uncancelled, this search takes many seconds.
    let e = engine_with_project(&project(conts(9)));
    assert_cancelled_quickly(&e, "design.preview", json!({"method": "optimal", "options": {"model": "quadratic", "runs": 80, "starts": 500}}));
}

#[test]
fn fraction_search_stops() {
    let e = engine_with_project(&project(conts(40)));
    assert_cancelled_quickly(&e, "design.preview", json!({"method": "fractional_factorial", "options": {"resolution": 4}}));
}

#[test]
fn sample_size_search_stops() {
    let e = engine_with_project(&project(conts(8)));
    assert_cancelled_quickly(&e, "evaluate.sample_size", json!({"preset": "quadratic", "snr": 0.2}));
}

#[test]
fn latin_hypercube_stops() {
    let e = engine_with_project(&project(conts(10)));
    assert_cancelled_quickly(&e, "design.preview", json!({"method": "lhs", "options": {"runs": 5000, "iterations": 200000}}));
}

#[test]
fn cancelled_preview_is_not_stored() {
    let mut e = engine_with_project(&project(conts(9)));
    let mut snap = e.snapshot();
    snap.canceller().cancel();
    let out: Value = serde_json::from_str(&snap.call("design.preview", &json!({"method": "optimal", "options": {"model": "linear", "runs": 12}}).to_string())).unwrap();
    assert_eq!(out["error"], json!("cancelled"));
    e.adopt(snap).unwrap();
    assert!(call_err(&mut e, "design.apply", json!({})).contains("preview"));
}

#[test]
fn cancelled_mutation_is_rolled_back() {
    let mut e = engine_with_example("bio-tablet-formulation-data.sdoe");
    let before = call(&mut e, "project.state", json!({}));
    e.canceller().cancel();
    let out: Value = serde_json::from_str(&e.call("project.set", &json!({"title": "never"}).to_string())).unwrap();
    assert_eq!(out["error"], json!("cancelled"));
    assert_eq!(call(&mut e, "project.state", json!({})), before);
    call_err(&mut e, "edit.undo", json!({}));
    // The request is used up: the next command runs normally.
    call(&mut e, "project.set", json!({"title": "now"}));
}

#[test]
fn completed_commands_ignore_a_late_cancel() {
    // project.example finishes its change without a checkpoint, so the
    // pending request does not undo it.
    let mut e = Engine::new();
    e.canceller().cancel();
    let out: Value = serde_json::from_str(&e.call("project.example", "{}")).unwrap();
    assert_eq!(out["ok"], json!(true), "{out}");
    assert!(!e.canceller().is_cancelled());
}

#[test]
fn c_api_cancel_while_call_runs() {
    use sdoe::ffi::*;
    let c = |s: &str| CString::new(s).unwrap();
    unsafe {
        let e = sdoe_engine_new();
        let text = json!({ "text": project(conts(9)).to_string() }).to_string();
        sdoe_string_free(sdoe_call(e, c("project.open").as_ptr(), c(&text).as_ptr()));
        // The handle crosses threads as an address.
        let addr = e as usize;
        let worker = std::thread::spawn(move || {
            let params = CString::new(json!({"method": "optimal", "options": {"model": "quadratic", "runs": 80, "starts": 500}}).to_string()).unwrap();
            let m = CString::new("design.preview").unwrap();
            let p = sdoe_call(addr as *mut SdoeEngine, m.as_ptr(), params.as_ptr());
            let s = CStr::from_ptr(p).to_str().unwrap().to_string();
            sdoe_string_free(p);
            s
        });
        std::thread::sleep(Duration::from_millis(100));
        // sdoe_call holds the engine lock; cancel does not need it.
        let t = Instant::now();
        sdoe_engine_cancel(e);
        let out: Value = serde_json::from_str(&worker.join().unwrap()).unwrap();
        assert_eq!(out["error"], json!("cancelled"), "{out}");
        assert!(t.elapsed() < Duration::from_secs(1));
        sdoe_engine_cancel(std::ptr::null_mut());
        sdoe_engine_free(e);
    }
}
