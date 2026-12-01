//! Generates two blank/data example pairs for sequential augmentation:
//! a resolution III screening fraction followed by the fold-over that the
//! Analysis page suggests (powder coating cure), and a two-level factorial
//! with center points followed by axial and center points in a second block
//! (enzyme assay). Both plans use the power table and the sample-size
//! comparison of the Evaluate page.
//!
//! Run with `cargo run --release -p sdoe-core --example gen_pairs_sequential`.
//! The program writes `examples/*-blank.sdoe` and `examples/*-data.sdoe` at the
//! workspace root, then reloads every file in a fresh engine and fits the
//! responses of the data files as a check.

use sdoe::Engine;
use sdoe::project::RunStatus;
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

/// Adds a continuous controlled factor through the factors sheet and returns its id.
fn factor(e: &mut Engine, name: &str, units: &str, lo: f64, hi: f64) -> u64 {
    let row = e.project.factors.len();
    set(e, "factors", row, 1, name);
    set(e, "factors", row, 2, units);
    set(e, "factors", row, 6, &hi.to_string());
    set(e, "factors", row, 5, &lo.to_string());
    e.project.factors[row].id
}

/// Adds a response through the responses sheet and returns its id.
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

fn rnd(x: f64, decimals: i32) -> f64 {
    let m = 10f64.powi(decimals);
    (x * m).round() / m
}

/// Coded value of a numeric setting on [-1, 1].
fn coded(run: &sdoe::project::Run, id: u64, lo: f64, hi: f64) -> f64 {
    (run.settings[&id].as_num().expect("numeric setting") - (lo + hi) / 2.0) / ((hi - lo) / 2.0)
}

fn save(e: &mut Engine, dir: &Path, file: &str) -> PathBuf {
    let text = call(e, "project.save", json!({}))["text"].as_str().unwrap().to_string();
    let path = dir.join(file);
    std::fs::write(&path, text).expect("write project file");
    path
}

fn preview(e: &mut Engine, method: &str, options: Json) -> Json {
    call(e, "design.preview", json!({"method": method, "options": options}))
}

fn apply(e: &mut Engine, seed: u64) {
    call(e, "design.apply", json!({"mode": "replace", "randomize": true, "seed": seed}));
}

fn set_notes(e: &mut Engine, title: &str, notes: &str) {
    call(e, "project.set", json!({"title": title, "notes": notes}));
}

fn lowest_power(e: &mut Engine, params: Json) -> String {
    let ev = call(e, "evaluate.run", params);
    let rows = ev["power"]["rows"].as_array().unwrap().clone();
    rows.iter().map(|r| r[2].as_str().unwrap().trim_end_matches(" %").parse::<f64>().unwrap()).fold(f64::INFINITY, f64::min).to_string()
}

// ---------------------------------------------------------------------------
// 1. Powder coating cure: resolution III screen and suggested fold-over
// ---------------------------------------------------------------------------

fn coating(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Powder coating cure: screening fraction and fold-over";
    let ranges = [(160.0, 200.0), (8.0, 16.0), (60.0, 90.0), (0.5, 1.5), (15.0, 35.0)];
    let a = factor(&mut e, "Oven temperature", "°C", ranges[0].0, ranges[0].1);
    let b = factor(&mut e, "Cure time", "min", ranges[1].0, ranges[1].1);
    let c = factor(&mut e, "Film thickness", "µm", ranges[2].0, ranges[2].1);
    let d = factor(&mut e, "Catalyst", "% w/w", ranges[3].0, ranges[3].1);
    let f = factor(&mut e, "Line speed", "m/min", ranges[4].0, ranges[4].1);
    let ids = [a, b, c, d, f];
    let y = response(&mut e, "Impact resistance", "kg·cm", "Maximize", "40", "", "90");

    preview(&mut e, "fractional_factorial", json!({"resolution": 3}));
    apply(&mut e, 4410);
    let p1 = lowest_power(&mut e, json!({"preset": "linear", "snr": 3}));
    println!("coating stage 1 lowest power at Effect / sigma = 3: {p1} %");
    let plan = format!(
        "Cure of a polyester powder coating on steel panels in a pilot oven. One run is one panel, coated, cured and tested by falling-weight impact (ASTM D2794). \
Five factors are screened: oven temperature, cure time, film thickness, catalyst level and line speed. \
Stage 1: the 2^(5-2) fraction of 8 runs, resolution III (D = AB, E = AC), for the linear model. On the Evaluate page, an effect of 3 σ has {p1} % power for each main effect (Effect / σ = 3): enough to find large effects, \
not to tell a main effect from the two-factor interactions it is aliased with. \
Stage 2 depends on the analysis of stage 1: when significant effects are aliased, the Analysis page suggests a fold-over (Design page, Augment group), run as a second block. \
Record for each panel: impact resistance (largest drop height × weight without cracking)."
    );
    set_notes(&mut e, title, &plan);
    let blank = save(&mut e, dir, "mfg-coating-foldover-blank.sdoe");

    // Simulated response: oven temperature and cure time interact strongly;
    // in the fraction, A*B is aliased with D (catalyst).
    let mut rng = Rng::new(2718);
    let fill = |e: &mut Engine, from: usize, rng: &mut Rng| {
        for k in from..e.project.runs.len() {
            let run = &mut e.project.runs[k];
            let x: Vec<f64> = ids.iter().zip(ranges).map(|(&id, (lo, hi))| coded(run, id, lo, hi)).collect();
            let block2 = run.point_type == "foldover";
            let v = 62.0 + 6.0 * x[0] + 4.0 * x[1] + 9.0 * x[0] * x[1] - 2.5 * x[2] + 0.5 * x[3] + 0.3 * x[4] + if block2 { 1.5 } else { 0.0 } + 1.2 * rng.normal();
            run.responses.insert(y, rnd(v, 1));
            run.status = RunStatus::Done;
        }
    };
    fill(&mut e, 0, &mut rng);
    let rid = y.to_string();
    call(&mut e, "model.preset", json!({"response": rid, "preset": "linear"}));
    let fit = call(&mut e, "analysis.fit", json!({"response": rid}));
    let s = fit["suggestion"].clone();
    assert_eq!(s["method"], json!("foldover"), "coating: no fold-over suggested: {fit}");
    println!("coating suggestion: {}", s["text"]);
    let pv = preview(&mut e, "foldover", s["options"].clone());
    println!("coating fold-over notes: {}", pv["notes"]);
    call(&mut e, "design.apply", json!({"randomize": true, "seed": 4411}));
    fill(&mut e, 8, &mut rng);
    call(&mut e, "model.set", json!({"response": rid, "formula": "A + B + C + D + E + A*B + F"}));
    set_notes(
        &mut e,
        title,
        &format!(
            "{plan} \
Stage 2 (block 2, point type foldover): the Analysis page of stage 1 reported \"{}\" The fold-over from that suggestion was added as block 2. \
DATA ARE SIMULATED for this example. The planted effects: oven temperature and cure time raise the impact resistance, with a strong temperature by time interaction; thicker films lower it; \
catalyst and line speed have small effects. Block 2 is 1.5 kg·cm higher (a new batch of powder). Stored model: main effects, A*B and the block.",
            s["text"].as_str().unwrap()
        ),
    );
    let data = save(&mut e, dir, "mfg-coating-foldover-data.sdoe");
    (blank, data)
}

// ---------------------------------------------------------------------------
// 2. Enzyme assay: factorial with center points, then axial points
// ---------------------------------------------------------------------------

fn enzyme(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Enzyme assay conditions: factorial, then axial points";
    let ranges = [(6.0, 8.0), (25.0, 45.0), (5.0, 25.0)];
    let a = factor(&mut e, "pH", "", ranges[0].0, ranges[0].1);
    let b = factor(&mut e, "Temperature", "°C", ranges[1].0, ranges[1].1);
    let c = factor(&mut e, "Substrate", "mM", ranges[2].0, ranges[2].1);
    let ids = [a, b, c];
    let y = response(&mut e, "Activity", "U/mL", "Maximize", "20", "", "60");

    preview(&mut e, "full_factorial", json!({"center_points": 3}));
    apply(&mut e, 1201);
    let sz = call(&mut e, "evaluate.sample_size", json!({"preset": "2fi", "snr": 3}));
    let row0 = sz["table"]["rows"][0].clone();
    println!("enzyme stage 1 sample size row: {row0}");
    let plan = format!(
        "Optimisation of a colorimetric assay of a hydrolase in 96-well plates. One run is one well read at 405 nm after 20 min; the activity comes from the slope of the absorbance. \
Three factors: pH, incubation temperature and substrate concentration. \
Stage 1: the 2^3 factorial with 3 center points (11 runs) for the two-factor-interaction model; the center points give 2 pure-error df and a check for curvature. \
Evaluate page, Sample size… at Effect / σ = 3: the 11 runs give {} lowest power, and {} runs reach 80 %. \
Stage 2, if the center points show curvature: axial and center points (Design page, Augment group, Axial and center points, orthogonal blocking) on a second plate, for a quadratic model. \
Record for each well: activity (U/mL).",
        row0[3].as_str().unwrap(),
        row0[4].as_str().unwrap()
    );
    set_notes(&mut e, title, &plan);
    let blank = save(&mut e, dir, "bio-enzyme-axial-blank.sdoe");

    // Simulated response with a maximum inside the region (curvature in pH
    // and temperature).
    let mut rng = Rng::new(3141);
    let fill = |e: &mut Engine, from: usize, rng: &mut Rng| {
        for k in from..e.project.runs.len() {
            let run = &mut e.project.runs[k];
            let x: Vec<f64> = ids.iter().zip(ranges).map(|(&id, (lo, hi))| coded(run, id, lo, hi)).collect();
            let plate2 = k >= 11;
            let v = 48.0 + 2.0 * x[0] + 3.0 * x[1] + 4.5 * x[2] - 6.0 * x[0] * x[0] - 4.0 * x[1] * x[1] - 1.5 * x[2] * x[2] + 1.8 * x[0] * x[1]
                - if plate2 { 2.0 } else { 0.0 }
                + 0.8 * rng.normal();
            run.responses.insert(y, rnd(v, 1));
            run.status = RunStatus::Done;
        }
    };
    fill(&mut e, 0, &mut rng);
    let rid = y.to_string();
    call(&mut e, "model.preset", json!({"response": rid, "preset": "2fi"}));
    let fit = call(&mut e, "analysis.fit", json!({"response": rid}));
    println!("enzyme stage 1 warnings: {}", fit["warnings"]);
    let pv = preview(&mut e, "axial", json!({"alpha": "orthogonal", "center_points": 3}));
    println!("enzyme axial notes: {}", pv["notes"]);
    call(&mut e, "design.apply", json!({"randomize": true, "seed": 1202}));
    fill(&mut e, 11, &mut rng);
    call(&mut e, "model.preset", json!({"response": rid, "preset": "quadratic"}));
    set_notes(
        &mut e,
        title,
        &format!(
            "{plan} \
Stage 2 (block 2, point types axial and center): stage 1 showed significant lack of fit from the center points, so axial and center points were added on a second plate with orthogonal blocking ({}). \
DATA ARE SIMULATED for this example. The planted model has a maximum near pH 7, 37 °C and high substrate, with a pH by temperature interaction; plate 2 reads 2 U/mL lower. \
Stored model: quadratic with the block.",
            pv["notes"][1].as_str().unwrap().trim_end_matches('.')
        ),
    );
    let data = save(&mut e, dir, "bio-enzyme-axial-data.sdoe");
    (blank, data)
}

fn stat(fit: &Json, name: &str) -> String {
    fit["stats"].as_array().unwrap().iter().find(|s| s[0] == json!(name)).map(|s| s[1].as_str().unwrap().to_string()).unwrap_or_default()
}

fn verify(path: &PathBuf) {
    let text = std::fs::read_to_string(path).unwrap();
    let mut e = Engine::new();
    call(&mut e, "project.open", json!({"text": text}));
    let st = call(&mut e, "project.state", json!({}));
    println!(
        "\n== {} ==\n   \"{}\": {} factors, {} responses, {} runs ({} done), design: {}",
        path.file_name().unwrap().to_string_lossy(),
        st["title"].as_str().unwrap(),
        st["factors"],
        st["responses"],
        st["runs"],
        st["done"],
        st["design"]["method"].as_str().unwrap_or("none")
    );
    if st["done"].as_u64().unwrap() == 0 {
        assert!(e.project.runs.iter().all(|r| r.responses.is_empty()), "blank file holds response values");
        assert!(e.project.models.is_empty(), "blank file holds models");
        return;
    }
    for r in call(&mut e, "responses.list", json!({})).as_array().unwrap() {
        let rid = r["id"].as_str().unwrap();
        let fit = call(&mut e, "analysis.fit", json!({"response": rid}));
        println!(
            "   {} ~ {}\n      R² {}  adj R² {}  pred R² {}  n {}",
            r["name"].as_str().unwrap(),
            fit["formula"].as_str().unwrap(),
            stat(&fit, "R²"),
            stat(&fit, "Adjusted R²"),
            stat(&fit, "Predicted R²"),
            stat(&fit, "Runs used")
        );
        for w in fit["warnings"].as_array().unwrap() {
            println!("      ! {}", w.as_str().unwrap());
        }
        println!("      suggestion: {}", fit["suggestion"]);
    }
    let res = call(&mut e, "optimize.run", json!({}));
    println!("   optimum: d = {:.3}, values {}", res["solutions"][0]["d"].as_f64().unwrap(), res["solutions"][0]["values"]);
}

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("examples");
    std::fs::create_dir_all(&dir).expect("create examples directory");
    let mut files = Vec::new();
    for (blank, data) in [coating(&dir), enzyme(&dir)] {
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
