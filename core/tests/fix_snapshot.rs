//! Engine snapshots: a command runs on a copy without the engine lock, and
//! `adopt` takes its changes back unless the project changed meanwhile.

mod common;
use common::*;
use sdoe::Engine;
use serde_json::{Value, json};
use std::ffi::{CStr, CString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

fn result(out: &str) -> Value {
    let v: Value = serde_json::from_str(out).unwrap();
    assert_eq!(v["ok"], json!(true), "{v}");
    v["result"].clone()
}

fn title(e: &mut Engine) -> String {
    call(e, "project.state", json!({}))["title"].as_str().unwrap().to_string()
}

#[test]
fn read_only_command_on_snapshot_leaves_engine_unchanged() {
    let mut e = engine_with_example("bio-tablet-formulation-data.sdoe");
    let before = call(&mut e, "project.state", json!({}));
    let mut snap = e.snapshot();
    result(&snap.call("analysis.plot", &json!({"response": "6", "kind": "contour", "x": "1", "y": "4"}).to_string()));
    e.adopt(snap).unwrap();
    assert_eq!(call(&mut e, "project.state", json!({})), before);
}

#[test]
fn mutation_on_snapshot_is_adopted_with_undo() {
    let mut e = engine_with_example("bio-tablet-formulation-data.sdoe");
    let old = title(&mut e);
    let mut snap = e.snapshot();
    let out: Value = serde_json::from_str(&snap.call("project.set", &json!({"title": "New"}).to_string())).unwrap();
    assert_eq!(out["changed"], json!(true));
    e.adopt(snap).unwrap();
    let st = call(&mut e, "project.state", json!({}));
    assert_eq!(st["title"], json!("New"));
    assert_eq!(st["revision"], out["revision"]);
    assert_eq!(st["dirty"], json!(true));
    call(&mut e, "edit.undo", json!({}));
    assert_eq!(title(&mut e), old);
    call(&mut e, "edit.redo", json!({}));
    assert_eq!(title(&mut e), "New");
}

#[test]
fn concurrent_changes_are_a_conflict() {
    let mut e = engine_with_example("bio-tablet-formulation-data.sdoe");
    let mut snap = e.snapshot();
    result(&snap.call("project.set", &json!({"title": "From snapshot"}).to_string()));
    call(&mut e, "project.set", json!({"title": "Live"}));
    let err = e.adopt(snap).unwrap_err();
    assert!(err.contains("changed while the command ran"), "{err}");
    assert_eq!(title(&mut e), "Live");
    // A snapshot that changed nothing adopts cleanly after a live change.
    let mut snap = e.snapshot();
    result(&snap.call("project.state", "{}"));
    call(&mut e, "project.set", json!({"title": "Live 2"}));
    e.adopt(snap).unwrap();
    assert_eq!(title(&mut e), "Live 2");
}

#[test]
fn design_preview_and_saved_state_are_adopted() {
    let mut e = engine_with_project(&project(vec![cont(1, 0.0, 1.0), cont(2, 0.0, 1.0)]));
    let mut snap = e.snapshot();
    result(&snap.call("design.preview", &json!({"method": "full_factorial", "options": {}}).to_string()));
    e.adopt(snap).unwrap();
    call(&mut e, "design.apply", json!({"randomize": false}));
    assert_eq!(call(&mut e, "project.state", json!({}))["dirty"], json!(true));
    let mut snap = e.snapshot();
    result(&snap.call("project.mark_saved", "{}"));
    e.adopt(snap).unwrap();
    assert_eq!(call(&mut e, "project.state", json!({}))["dirty"], json!(false));
}

#[test]
fn adopt_rejects_a_non_snapshot() {
    let mut e = Engine::new();
    assert!(e.adopt(Engine::new()).is_err());
}

#[test]
fn engine_lock_is_free_while_a_snapshot_command_runs() {
    let mut f = Vec::new();
    for i in 1..=7 {
        f.push(cont(i, 0.0, 1.0));
    }
    let shared = Arc::new(Mutex::new(engine_with_project(&project(f))));
    let started = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let worker = {
        let (shared, started, finished) = (shared.clone(), started.clone(), finished.clone());
        std::thread::spawn(move || {
            let mut snap = shared.lock().unwrap().snapshot();
            started.store(true, Ordering::SeqCst);
            let out = snap.call("design.preview", &json!({"method": "optimal", "options": {"model": "quadratic", "runs": 40, "starts": 40}}).to_string());
            finished.store(true, Ordering::SeqCst);
            shared.lock().unwrap().adopt(snap).unwrap();
            out
        })
    };
    while !started.load(Ordering::SeqCst) {
        std::thread::yield_now();
    }
    // While the long command runs, the engine answers other calls.
    let mut answered_during = 0;
    while !finished.load(Ordering::SeqCst) {
        let Ok(mut g) = shared.try_lock() else {
            // The worker takes the lock only after the command, to adopt.
            assert!(finished.load(Ordering::SeqCst), "engine lock held during the snapshot command");
            break;
        };
        call(&mut g, "project.state", json!({}));
        drop(g);
        if !finished.load(Ordering::SeqCst) {
            answered_during += 1;
        }
    }
    result(&worker.join().unwrap());
    assert!(answered_during > 0, "the command finished before any call was answered");
}

#[test]
fn c_api_snapshot_and_adopt() {
    use sdoe::ffi::*;
    let c = |s: &str| CString::new(s).unwrap();
    unsafe {
        let e = sdoe_engine_new();
        let take = |p: *mut std::ffi::c_char| {
            let s = CStr::from_ptr(p).to_str().unwrap().to_string();
            sdoe_string_free(p);
            s
        };
        result(&take(sdoe_call(e, c("project.example").as_ptr(), std::ptr::null())));
        let snap = sdoe_engine_snapshot(e);
        assert!(!snap.is_null());
        result(&take(sdoe_call(snap, c("project.set").as_ptr(), c(r#"{"title":"C"}"#).as_ptr())));
        let r: Value = serde_json::from_str(&take(sdoe_engine_adopt(e, snap))).unwrap();
        assert_eq!(r["ok"], json!(true));
        let st = result(&take(sdoe_call(e, c("project.state").as_ptr(), std::ptr::null())));
        assert_eq!(st["title"], json!("C"));
        assert!(sdoe_engine_snapshot(std::ptr::null_mut()).is_null());
        let r: Value = serde_json::from_str(&take(sdoe_engine_adopt(e, std::ptr::null_mut()))).unwrap();
        assert_eq!(r["ok"], json!(false));
        sdoe_engine_free(e);
    }
}
