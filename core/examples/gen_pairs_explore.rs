//! Generates a blank/data example pair for exploring data before a model is
//! fitted: solvent extraction of a plant active, with a derived response
//! (the mass of active recovered, computed from the extract mass and its
//! purity), two lost purity samples and an excluded run.
//!
//! Run with `cargo run --release -p sdoe-core --example gen_pairs_explore`.
//! The program writes `examples/*-blank.sdoe` and `examples/*-data.sdoe` at
//! the workspace root, then reloads both files and prints the column
//! summary and a fit of each response as a check.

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

fn response(e: &mut Engine, name: &str, units: &str, goal: &str, lower: &str, upper: &str, formula: &str) -> u64 {
    let row = e.project.responses.len();
    set(e, "responses", row, 0, name);
    set(e, "responses", row, 1, units);
    set(e, "responses", row, 2, goal);
    set(e, "responses", row, 3, lower);
    set(e, "responses", row, 5, upper);
    if !formula.is_empty() {
        set(e, "responses", row, 8, formula);
    }
    e.project.responses[row].id
}

fn coded(run: &sdoe::project::Run, id: u64, lo: f64, hi: f64) -> f64 {
    (run.settings[&id].as_num().expect("numeric setting") - (lo + hi) / 2.0) / ((hi - lo) / 2.0)
}

/// Standard normal draw (Box-Muller).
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

fn extraction(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Solvent extraction of a plant active";
    let temp = factor(&mut e, "Temperature", "°C", "Continuous", Some((30.0, 70.0)), None);
    let time = factor(&mut e, "Time", "min", "Continuous", Some((30.0, 120.0)), None);
    let ratio = factor(&mut e, "Solvent ratio", "mL/g", "Continuous", Some((5.0, 20.0)), None);
    let solvent = factor(&mut e, "Solvent", "", "Categorical", None, Some("Ethanol, Acetone, Ethyl acetate"));
    let mass = response(&mut e, "Extract mass", "g", "None", "", "", "");
    let purity = response(&mut e, "Purity", "%", "Maximize", "40", "80", "");
    let active = response(&mut e, "Active recovered", "mg", "Maximize", "600", "1300", "\"Extract mass\" * Purity * 10");
    call(&mut e, "design.preview", json!({"method": "optimal", "options": {"model": "quadratic", "criterion": "I", "runs": 26}}));
    call(&mut e, "design.apply", json!({"randomize": true, "seed": 777}));
    let plan = "Extraction of an active compound from 10 g of dried plant material. Factors: temperature, time, solvent-to-plant ratio and solvent. \
Responses: the mass of dry extract and its purity (HPLC); the mass of active recovered is computed from them (Setup page, Responses, Formula: \
\"Extract mass\" * Purity * 10). Design: I-optimal for a quadratic model with the solvent, 26 runs, randomised. \
Before fitting models, look at the data on the Explore page: the distribution of each response, box plots of the responses by solvent, \
the scatterplot matrix and the correlations of the responses with the factors.";
    call(&mut e, "project.set", json!({"title": title, "notes": plan}));
    let blank = save(&mut e, dir, "chem-extraction-explore-blank.sdoe");

    let mut rng = Rng::new(9090);
    let n = e.project.runs.len();
    for k in 0..n {
        let run = &e.project.runs[k];
        let (t, m, r) = (coded(run, temp, 30.0, 70.0), coded(run, time, 30.0, 120.0), coded(run, ratio, 5.0, 20.0));
        let s = match &run.settings[&solvent] {
            Value::Text(t) => t.clone(),
            _ => unreachable!(),
        };
        let (ms, ps) = match s.as_str() {
            "Ethanol" => (0.25, -4.0),
            "Acetone" => (0.0, 3.0),
            _ => (-0.35, 9.0),
        };
        let x = 1.6 + ms + 0.30 * t + 0.25 * m + 0.35 * r - 0.15 * r * r - 0.1 * m * m + 0.08 * normal(&mut rng);
        let p = 62.0 + ps - 5.0 * t - 2.0 * m - 3.0 * r + 2.5 * t * r - 2.0 * t * t + 1.8 * normal(&mut rng);
        let run = &mut e.project.runs[k];
        run.responses.insert(mass, (x * 100.0).round() / 100.0);
        run.responses.insert(purity, (p * 10.0).round() / 10.0);
        run.status = RunStatus::Done;
    }
    // Two purity samples were lost; one run spilled during filtration.
    e.project.runs[4].responses.remove(&purity);
    e.project.runs[4].note = "HPLC sample lost".into();
    e.project.runs[17].responses.remove(&purity);
    e.project.runs[17].note = "HPLC sample lost".into();
    e.project.runs[11].responses.insert(mass, 0.62);
    e.project.runs[11].status = RunStatus::Excluded;
    e.project.runs[11].note = "Extract spilled during filtration".into();
    // The derived response follows the edited values.
    sdoe::expr::refresh(&mut e.project);
    call(&mut e, "model.preset", json!({"response": mass.to_string(), "preset": "quadratic"}));
    call(&mut e, "model.select", json!({"response": mass.to_string(), "method": "aicc", "pool": "current"}));
    call(&mut e, "model.preset", json!({"response": purity.to_string(), "preset": "quadratic"}));
    call(&mut e, "model.select", json!({"response": purity.to_string(), "method": "aicc", "pool": "current"}));
    call(&mut e, "model.preset", json!({"response": active.to_string(), "preset": "quadratic"}));
    call(&mut e, "model.select", json!({"response": active.to_string(), "method": "aicc", "pool": "current"}));
    call(
        &mut e,
        "project.set",
        json!({"title": title, "notes": format!("{plan} \
DATA ARE SIMULATED for this example. The planted models in coded units: extract mass 1.6 g (ethanol +0.25, ethyl acetate −0.35) rising with temperature, time and \
ratio (levelling off in ratio and time), standard deviation 0.08 g; purity 62 % (ethanol −4, ethyl acetate +9) falling with temperature, time and ratio, with a \
temperature by ratio interaction and curvature in temperature, standard deviation 1.8 %. Runs 5 and 18 have no purity (sample lost) and run 12 is excluded \
(spilled). Stored models: quadratic reduced by stepwise AICc for each response.")}),
    );
    let data = save(&mut e, dir, "chem-extraction-explore-data.sdoe");
    (blank, data)
}

fn verify(path: &PathBuf) {
    let text = std::fs::read_to_string(path).unwrap();
    let mut e = Engine::new();
    call(&mut e, "project.open", json!({"text": text}));
    let st = call(&mut e, "project.state", json!({}));
    println!("\n== {} ==\n   {} runs ({} done)", path.file_name().unwrap().to_string_lossy(), st["runs"], st["done"]);
    if st["done"].as_u64().unwrap() == 0 {
        return;
    }
    let s = call(&mut e, "explore.summary", json!({}));
    for row in s["table"]["rows"].as_array().unwrap() {
        println!("   {}", row.as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect::<Vec<_>>().join("  "));
    }
    for r in call(&mut e, "responses.list", json!({})).as_array().unwrap() {
        let Ok(fit) = try_call(&mut e, "analysis.fit", json!({"response": r["id"]})) else { continue };
        println!("   {} ~ {}", r["name"].as_str().unwrap(), fit["formula"].as_str().unwrap());
        for s in fit["stats"].as_array().unwrap() {
            println!("      {} = {}", s[0].as_str().unwrap(), s[1].as_str().unwrap());
        }
    }
}

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("examples");
    std::fs::create_dir_all(&dir).expect("create examples directory");
    let (blank, data) = extraction(&dir);
    for f in [&blank, &data] {
        println!("wrote {}", f.display());
    }
    for f in [&blank, &data] {
        verify(f);
    }
}
