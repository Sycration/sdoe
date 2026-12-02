//! Generates the blank/data example pairs for roadmap direction 13: an
//! enzyme-kinetics study with a locally D-optimal design and a
//! Michaelis-Menten model, and a heat-sink computer experiment on a uniform
//! design with a Gaussian-process model.
//!
//! Run with `cargo run --release -p sdoe-core --example gen_pairs_nonlinear`.
//! The program writes `examples/*-blank.sdoe` and `examples/*-data.sdoe` at
//! the workspace root, then reloads each data file and prints its fit.

use sdoe::Engine;
use sdoe::project::{RunStatus, Value};
use sdoe::rng::Rng;
use serde_json::{Value as Json, json};
use std::path::{Path, PathBuf};

fn call(e: &mut Engine, m: &str, p: Json) -> Json {
    let out: Json = serde_json::from_str(&e.call(m, &p.to_string())).expect("engine output is JSON");
    if out["ok"] != json!(true) {
        panic!("{m} {p} failed: {}", out["error"]);
    }
    out["result"].clone()
}

fn set(e: &mut Engine, sheet: &str, row: usize, col: usize, text: &str) {
    call(e, "sheet.set", json!({"sheet": sheet, "row": row, "col": col, "text": text}));
}

fn continuous(e: &mut Engine, name: &str, units: &str, low: f64, high: f64) -> u64 {
    let row = e.project.factors.len();
    set(e, "factors", row, 1, name);
    set(e, "factors", row, 2, units);
    set(e, "factors", row, 6, &high.to_string());
    set(e, "factors", row, 5, &low.to_string());
    e.project.factors[row].id
}

fn response(e: &mut Engine, name: &str, units: &str, goal: &str, lower: &str, upper: &str) -> u64 {
    let row = e.project.responses.len();
    set(e, "responses", row, 0, name);
    set(e, "responses", row, 1, units);
    set(e, "responses", row, 2, goal);
    set(e, "responses", row, 3, lower);
    set(e, "responses", row, 5, upper);
    e.project.responses[row].id
}

fn normal(rng: &mut Rng) -> f64 {
    let u = rng.uniform().max(1e-300);
    let v = rng.uniform();
    (-2.0 * u.ln()).sqrt() * (2.0 * std::f64::consts::PI * v).cos()
}

fn save(e: &mut Engine, dir: &Path, file: &str) -> PathBuf {
    let text = call(e, "project.save", json!({}))["text"].as_str().unwrap().to_string();
    let path = dir.join(file);
    std::fs::write(&path, text).expect("write project file");
    path
}

fn num(v: &Value) -> f64 {
    match v {
        Value::Num(x) => *x,
        Value::Text(t) => t.parse().unwrap(),
    }
}

fn enzyme(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Enzyme kinetics: Michaelis-Menten parameters";
    let s = continuous(&mut e, "Substrate", "mM", 0.0, 50.0);
    let rate = response(&mut e, "Rate", "µmol/min", "None", "", "");
    call(&mut e, "design.preview", json!({"method": "nonlinear_optimal", "options": {"formula": "Vmax * Substrate / (Km + Substrate)", "guesses": "Vmax = 12, Km = 6", "runs": 8}}));
    call(&mut e, "design.apply", json!({"randomize": true, "seed": 5}));
    call(&mut e, "model.nonlinear", json!({"response": rate.to_string(), "formula": "Vmax * Substrate / (Km + Substrate)", "parameters": [{"name": "Vmax", "start": 12.0, "lower": 0.0}, {"name": "Km", "start": 6.0, "lower": 0.0}]}));
    let plan = "Initial rate of an enzyme reaction against the substrate concentration (0 to 50 mM), to estimate the maximum rate Vmax and the Michaelis constant Km of the Michaelis-Menten model Rate = Vmax · S / (Km + S). \
Design: locally D-optimal design for that model at the guesses Vmax = 12 µmol/min and Km = 6 mM (Design page, Optimal (nonlinear model)), 8 runs: 4 at the highest concentration and 4 at Km · Smax / (2 Km + Smax) = 4.84 mM. \
Analysis: Analysis page, Model, Nonlinear model (stored): the estimates with standard errors and profile-likelihood intervals.";
    call(&mut e, "project.set", json!({"title": title, "notes": plan}));
    let blank = save(&mut e, dir, "bio-enzyme-kinetics-nonlinear-blank.sdoe");
    let mut rng = Rng::new(31);
    for k in 0..e.project.runs.len() {
        let x = num(&e.project.runs[k].settings[&s]);
        let y = 13.4 * x / (7.1 + x) * (1.0 + 0.04 * normal(&mut rng));
        let run = &mut e.project.runs[k];
        run.responses.insert(rate, (y * 100.0).round() / 100.0);
        run.status = RunStatus::Done;
    }
    call(&mut e, "project.set", json!({"title": title, "notes": format!("{plan} DATA ARE SIMULATED for this example: Vmax = 13.4 µmol/min, Km = 7.1 mM, 4 % relative error.")}));
    let data = save(&mut e, dir, "bio-enzyme-kinetics-nonlinear-data.sdoe");
    (blank, data)
}

fn heat_sink(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Heat sink: simulated peak temperature";
    let h = continuous(&mut e, "Fin height", "mm", 10.0, 40.0);
    let sp = continuous(&mut e, "Fin spacing", "mm", 2.0, 8.0);
    let v = continuous(&mut e, "Air velocity", "m/s", 0.5, 4.0);
    let temp = response(&mut e, "Peak temperature", "°C", "Minimize", "60", "90");
    call(&mut e, "design.preview", json!({"method": "uniform", "options": {"runs": 24}}));
    call(&mut e, "design.apply", json!({"randomize": false}));
    call(&mut e, "model.set", json!({"response": temp.to_string(), "formula": "A + B + C"}));
    call(&mut e, "model.gp", json!({"response": temp.to_string(), "kernel": "matern52"}));
    let plan = "Computer experiment with a thermal simulation of a finned heat sink: fin height (10 to 40 mm), fin spacing (2 to 8 mm) and air velocity (0.5 to 4 m/s); response the peak temperature of the chip (°C). \
Design: uniform design of 24 runs (Design page, Uniform), since the simulation is deterministic and its response is smooth but of unknown form. \
Analysis: Analysis page, Model, Gaussian process, Matérn 5/2 correlation (stored): the predictor interpolates the runs; the leave-one-out predictions show how well it predicts new settings. Optimize page: the settings of lowest temperature.";
    call(&mut e, "project.set", json!({"title": title, "notes": plan}));
    let blank = save(&mut e, dir, "field-heat-sink-gp-blank.sdoe");
    for k in 0..e.project.runs.len() {
        let x1 = num(&e.project.runs[k].settings[&h]);
        let x2 = num(&e.project.runs[k].settings[&sp]);
        let x3 = num(&e.project.runs[k].settings[&v]);
        // Fin area grows with height and falls with spacing; very narrow
        // spacing chokes the air flow.
        let area = x1 / 10.0 * (12.0 / (x2 + 2.0));
        let flow = x3.powf(0.8) * (1.0 - (-(x2 - 1.5) / 1.6).exp());
        let t = 25.0 + 140.0 / (1.0 + 0.9 * area * flow);
        let run = &mut e.project.runs[k];
        run.responses.insert(temp, (t * 100.0).round() / 100.0);
        run.status = RunStatus::Done;
    }
    call(&mut e, "project.set", json!({"title": title, "notes": format!("{plan} DATA ARE SIMULATED for this example by a smooth formula standing in for the thermal simulation (no noise).")}));
    let data = save(&mut e, dir, "field-heat-sink-gp-data.sdoe");
    (blank, data)
}

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("examples");
    std::fs::create_dir_all(&dir).expect("create examples directory");
    for (b, d) in [enzyme(&dir), heat_sink(&dir)] {
        println!("wrote {}\nwrote {}", b.display(), d.display());
        let mut e = Engine::new();
        call(&mut e, "project.open", json!({"text": std::fs::read_to_string(&d).unwrap()}));
        for r in call(&mut e, "responses.list", json!({})).as_array().unwrap() {
            let f = call(&mut e, "analysis.fit", json!({"response": r["id"]}));
            println!("   {} ~ {} ({})", r["name"].as_str().unwrap(), f["formula"].as_str().unwrap(), f["kind"]);
            for s in f["stats"].as_array().unwrap() {
                println!("      {} = {}", s[0].as_str().unwrap(), s[1].as_str().unwrap());
            }
            let t = &f["coefficients"];
            println!("      {}", t["columns"].as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect::<Vec<_>>().join(" | "));
            for row in t["rows"].as_array().unwrap() {
                println!("      {}", row.as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect::<Vec<_>>().join(" | "));
            }
            for w in f["warnings"].as_array().unwrap() {
                println!("      ! {}", w.as_str().unwrap());
            }
        }
    }
}
