//! Generates two blank/data example pairs with constrained regions: a
//! mixture-process sealant formulation (component bounds, a linear
//! constraint on two components, cure temperature as a process factor;
//! I-optimal design) and a hydrogenation reactor (a linear safety limit on
//! temperature and pressure and an excluded catalyst/temperature
//! combination; D-optimal design).
//!
//! Run with `cargo run --release -p sdoe-core --example gen_pairs_constrained`.
//! The program writes `examples/*-blank.sdoe` and `examples/*-data.sdoe` at the
//! workspace root, then reloads every file in a fresh engine, checks that
//! every run satisfies the constraints and fits the responses of the data
//! files.

use sdoe::Engine;
use sdoe::project::{RunStatus, Value};
use sdoe::rng::Rng;
use serde_json::{Value as Json, json};
use std::path::{Path, PathBuf};

fn try_call(e: &mut Engine, m: &str, p: Json) -> Result<Json, String> {
    let out: Json = serde_json::from_str(&e.call(m, &p.to_string())).expect("engine output is JSON");
    if out["ok"] == json!(true) { Ok(out["result"].clone()) } else { Err(out["error"].as_str().unwrap_or("?").to_string()) }
}

fn call(e: &mut Engine, m: &str, p: Json) -> Json {
    try_call(e, m, p.clone()).unwrap_or_else(|err| panic!("{m} {p} failed: {err}"))
}

fn set(e: &mut Engine, sheet: &str, row: usize, col: usize, text: &str) {
    call(e, "sheet.set", json!({"sheet": sheet, "row": row, "col": col, "text": text}));
}

/// Adds a factor through the factors sheet and returns its id.
fn factor(e: &mut Engine, name: &str, units: &str, kind: &str, range: Option<(f64, f64)>, levels: Option<&str>) -> u64 {
    let row = e.project.factors.len();
    set(e, "factors", row, 1, name);
    set(e, "factors", row, 2, units);
    set(e, "factors", row, 3, kind);
    if let Some((lo, hi)) = range {
        let cur_lo = e.project.factors[row].range().0;
        if hi > cur_lo {
            set(e, "factors", row, 6, &hi.to_string());
            set(e, "factors", row, 5, &lo.to_string());
        } else {
            set(e, "factors", row, 5, &lo.to_string());
            set(e, "factors", row, 6, &hi.to_string());
        }
    }
    if let Some(l) = levels {
        set(e, "factors", row, 7, l);
    }
    e.project.factors[row].id
}

fn response(e: &mut Engine, name: &str, units: &str, goal: &str, lower: &str, target: &str, upper: &str) -> u64 {
    let row = e.project.responses.len();
    set(e, "responses", row, 0, name);
    set(e, "responses", row, 1, units);
    set(e, "responses", row, 2, goal);
    set(e, "responses", row, 3, lower);
    set(e, "responses", row, 4, target);
    set(e, "responses", row, 5, upper);
    e.project.responses[row].id
}

fn constraint(e: &mut Engine, text: &str) {
    let row = e.project.constraints.len();
    set(e, "constraints", row, 0, text);
}

fn rnd(x: f64, decimals: i32) -> f64 {
    let m = 10f64.powi(decimals);
    (x * m).round() / m
}

fn num(run: &sdoe::project::Run, id: u64) -> f64 {
    run.settings[&id].as_num().expect("numeric setting")
}

fn coded(run: &sdoe::project::Run, id: u64, lo: f64, hi: f64) -> f64 {
    (num(run, id) - (lo + hi) / 2.0) / ((hi - lo) / 2.0)
}

fn save(e: &mut Engine, dir: &Path, file: &str) -> PathBuf {
    let text = call(e, "project.save", json!({}))["text"].as_str().unwrap().to_string();
    let path = dir.join(file);
    std::fs::write(&path, text).expect("write project file");
    path
}

fn set_notes(e: &mut Engine, title: &str, notes: &str) {
    call(e, "project.set", json!({"title": title, "notes": notes}));
}

// ---------------------------------------------------------------------------
// 1. Sealant: constrained mixture with a process factor
// ---------------------------------------------------------------------------

fn sealant(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Silicone sealant: constrained mixture with cure temperature";
    let polymer = factor(&mut e, "Polymer", "fraction", "Mixture", Some((0.40, 0.80)), None);
    let filler = factor(&mut e, "Filler", "fraction", "Mixture", Some((0.10, 0.45)), None);
    let plast = factor(&mut e, "Plasticiser", "fraction", "Mixture", Some((0.05, 0.30)), None);
    let temp = factor(&mut e, "Cure temperature", "°C", "Continuous", Some((20.0, 60.0)), None);
    constraint(&mut e, "Filler + Plasticiser <= 0.5");
    constraint(&mut e, "Filler - 2*Plasticiser >= -0.2");
    let hard = response(&mut e, "Hardness", "Shore A", "Target", "20", "30", "40");
    let elong = response(&mut e, "Elongation", "%", "Maximize", "300", "", "700");
    let pv = call(
        &mut e,
        "design.preview",
        json!({"method": "optimal", "options": {"criterion": "I", "model": "custom", "formula": "A + B + C + A*B + A*C + B*C + A*D + B*D", "runs": 18, "starts": 20}}),
    );
    println!("sealant design notes: {}", pv["notes"]);
    call(&mut e, "design.apply", json!({"randomize": true, "seed": 808}));
    let ev = call(&mut e, "evaluate.run", json!({}));
    let avg = ev["stats"].as_array().unwrap().iter().find(|s| s[0] == json!("Average prediction variance")).unwrap()[1].clone();
    let plan = format!(
        "Formulation of a one-part silicone sealant: a polymer, a filler and a plasticiser in mass fractions that add up to 1, cured at a temperature between 20 and 60 °C. \
One run is one batch of 500 g, cured as test sheets for 7 days. \
The region is constrained: besides the component bounds (polymer 0.40 to 0.80, filler 0.10 to 0.45, plasticiser 0.05 to 0.30), filler and plasticiser together stay at or below 0.5 (extrusion), \
and the filler may exceed twice the plasticiser by at most 0.2 (Filler - 2*Plasticiser >= -0.2, against brittle sheets). \
Design: I-optimal, 18 runs, for the Scheffé quadratic model with the linear blending terms crossed with the cure temperature (A*D + B*D; C*D follows from the mixture total). \
Every run lies inside the constrained region (Setup page, Constraints); the average prediction variance over that region is {}. \
Record for each batch: hardness (Shore A, target 30) and elongation at break (%).",
        avg.as_str().unwrap()
    );
    set_notes(&mut e, title, &plan);
    let blank = save(&mut e, dir, "chem-sealant-constrained-blank.sdoe");

    let mut rng = Rng::new(4242);
    for run in e.project.runs.iter_mut() {
        let (a, b, c) = (num(run, polymer), num(run, filler), num(run, plast));
        let t = coded(run, temp, 20.0, 60.0);
        let h = 22.0 * a + 70.0 * b + 8.0 * c + 30.0 * a * b - 20.0 * b * c + 3.0 * a * t + 4.0 * b * t + 0.8 * rng.normal();
        let el = 650.0 * a + 150.0 * b + 900.0 * c - 400.0 * a * b + 200.0 * a * c - 60.0 * a * t + 12.0 * rng.normal();
        run.responses.insert(hard, rnd(h, 1));
        run.responses.insert(elong, rnd(el, 0));
        run.status = RunStatus::Done;
    }
    for r in [hard, elong] {
        call(&mut e, "model.set", json!({"response": r.to_string(), "formula": "A + B + C + A*B + A*C + B*C + A*D + B*D"}));
    }
    set_notes(
        &mut e,
        title,
        &format!(
            "{plan} \
DATA ARE SIMULATED for this example. The planted model: the filler raises the hardness strongly, more so at higher cure temperature; the plasticiser raises the elongation, the filler lowers it; \
higher cure temperature lowers the elongation of polymer-rich blends. Stored models: the design model for both responses. The optimiser searches inside the constrained region."
        ),
    );
    let data = save(&mut e, dir, "chem-sealant-constrained-data.sdoe");
    (blank, data)
}

// ---------------------------------------------------------------------------
// 2. Hydrogenation reactor: safety limit and excluded combination
// ---------------------------------------------------------------------------

fn reactor(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Hydrogenation in a constrained operating window";
    let t = factor(&mut e, "Temperature", "°C", "Continuous", Some((120.0, 200.0)), None);
    let pr = factor(&mut e, "Pressure", "bar", "Continuous", Some((5.0, 25.0)), None);
    let cat = factor(&mut e, "Catalyst", "", "Categorical", None, Some("Pd/C, Ni"));
    let load = factor(&mut e, "Catalyst load", "% w/w", "Continuous", Some((0.5, 2.5)), None);
    constraint(&mut e, "Temperature + 4*Pressure <= 260");
    constraint(&mut e, "not (Catalyst = Ni and Temperature < 150)");
    let y = response(&mut e, "Conversion", "%", "Maximize", "80", "", "99");
    let s = response(&mut e, "Selectivity", "%", "Maximize", "85", "", "99");
    let pv = call(&mut e, "design.preview", json!({"method": "optimal", "options": {"criterion": "D", "model": "quadratic", "runs": 24, "starts": 20}}));
    println!("reactor design notes: {}", pv["notes"]);
    call(&mut e, "design.apply", json!({"randomize": true, "seed": 2600}));
    let plan = "Hydrogenation of a nitroarene in a 1 L autoclave. One run is one batch of 4 h. Factors: temperature, hydrogen pressure, catalyst (palladium on carbon or Raney nickel) and catalyst load. \
The operating window is constrained: the vessel rating limits temperature and pressure together (Temperature + 4*Pressure <= 260, so 25 bar only up to 160 °C), \
and the nickel catalyst is inactive below 150 °C (excluded combination: not (Catalyst = Ni and Temperature < 150)). \
Design: D-optimal, 24 runs, for the quadratic model; every run satisfies both constraints (Setup page, Constraints). \
A full factorial or central composite design would put runs outside the window; on the Design page they lose those runs (see the design notes). \
Record for each batch: conversion and selectivity to the aniline by GC (%).";
    set_notes(&mut e, title, plan);
    let blank = save(&mut e, dir, "chem-hydrogenation-constrained-blank.sdoe");

    let mut rng = Rng::new(97);
    for run in e.project.runs.iter_mut() {
        let x1 = coded(run, t, 120.0, 200.0);
        let x2 = coded(run, pr, 5.0, 25.0);
        let x4 = coded(run, load, 0.5, 2.5);
        let ni = matches!(run.settings.get(&cat), Some(Value::Text(c)) if c == "Ni");
        let l = if ni { 1.0 } else { -1.0 };
        let conv = 88.0 + 5.0 * x1 + 4.0 * x2 + 3.0 * x4 - 2.0 * l + 1.5 * x1 * l - 3.0 * x1 * x1 - 1.5 * x4 * x4 + 0.8 * rng.normal();
        let sel = 93.0 - 3.5 * x1 + 0.5 * x2 - 1.0 * x4 + 1.5 * l - 1.0 * x1 * x2 - 1.0 * x1 * x1 + 0.6 * rng.normal();
        run.responses.insert(y, rnd(conv.min(99.9), 1));
        run.responses.insert(s, rnd(sel.min(99.9), 1));
        run.status = RunStatus::Done;
    }
    for r in [y, s] {
        call(&mut e, "model.preset", json!({"response": r.to_string(), "preset": "quadratic"}));
        call(&mut e, "model.select", json!({"response": r.to_string(), "method": "aicc", "pool": "current"}));
    }
    set_notes(
        &mut e,
        title,
        &format!(
            "{plan} \
DATA ARE SIMULATED for this example. The planted model: temperature, pressure and catalyst load raise the conversion (with curvature in temperature and load); nickel converts less except at high temperature; \
selectivity falls with temperature. Stored models: quadratic, reduced by stepwise AICc. The optimiser searches inside the operating window."
        ),
    );
    let data = save(&mut e, dir, "chem-hydrogenation-constrained-data.sdoe");
    (blank, data)
}

fn verify(path: &PathBuf) {
    let text = std::fs::read_to_string(path).unwrap();
    let mut e = Engine::new();
    call(&mut e, "project.open", json!({"text": text}));
    let st = call(&mut e, "project.state", json!({}));
    println!(
        "\n== {} ==\n   \"{}\": {} factors, {} constraints, {} runs ({} done), design: {}",
        path.file_name().unwrap().to_string_lossy(),
        st["title"].as_str().unwrap(),
        st["factors"],
        st["constraints"],
        st["runs"],
        st["done"],
        st["design"]["method"].as_str().unwrap_or("none")
    );
    let sheet = call(&mut e, "sheet.get", json!({"sheet": "constraints"}));
    for row in sheet["rows"].as_array().unwrap().iter().filter(|r| !r[0]["text"].as_str().unwrap().is_empty()) {
        println!("   constraint {}: broken by {} runs", row[0]["text"].as_str().unwrap(), row[2]["text"].as_str().unwrap());
        assert_eq!(row[2]["text"], json!("0"), "a run breaks a constraint");
    }
    if st["done"].as_u64().unwrap() == 0 {
        assert!(e.project.runs.iter().all(|r| r.responses.is_empty()), "blank file holds response values");
        return;
    }
    for r in call(&mut e, "responses.list", json!({})).as_array().unwrap() {
        let fit = call(&mut e, "analysis.fit", json!({"response": r["id"]}));
        let r2 = fit["stats"].as_array().unwrap().iter().find(|s| s[0] == json!("R²")).unwrap()[1].clone();
        println!("   {} ~ {}  R² {}", r["name"].as_str().unwrap(), fit["formula"].as_str().unwrap(), r2);
    }
    let res = call(&mut e, "optimize.run", json!({}));
    println!("   optimum: d = {:.3}, values {}", res["solutions"][0]["d"].as_f64().unwrap(), res["solutions"][0]["values"]);
}

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("examples");
    std::fs::create_dir_all(&dir).expect("create examples directory");
    let mut files = Vec::new();
    for (blank, data) in [sealant(&dir), reactor(&dir)] {
        files.push(blank);
        files.push(data);
    }
    for f in &files {
        println!("wrote {}", f.display());
    }
    for f in &files {
        verify(f);
    }
}
