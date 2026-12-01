//! Generates a blank/data example pair for variance modelling: a tablet
//! press whose tablet weight varies more at high turret speed and less with
//! a fast feed frame. The analysis fits a model of the mean and a variance
//! model for the log of the variance (REML), and the optimiser maximises the
//! probability that a tablet meets the weight and hardness goals.
//!
//! Run with `cargo run --release -p sdoe-core --example gen_pairs_variance`.
//! The program writes `examples/*-blank.sdoe` and `examples/*-data.sdoe` at the
//! workspace root, then reloads every file in a fresh engine and fits the
//! responses of the data file as a check.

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

fn factor(e: &mut Engine, name: &str, units: &str, kind: &str, range: Option<(f64, f64)>, levels: Option<&str>, hard: bool) -> u64 {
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
    if hard {
        set(e, "factors", row, 9, "Hard");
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

fn set_notes(e: &mut Engine, title: &str, notes: &str) {
    call(e, "project.set", json!({"title": title, "notes": notes}));
}

fn tablet(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Tablet press: weight uniformity";
    let turret = factor(&mut e, "Turret speed", "rpm", "Continuous", Some((20.0, 60.0)), None, false);
    let feeder = factor(&mut e, "Feed frame speed", "rpm", "Continuous", Some((10.0, 40.0)), None, false);
    let force = factor(&mut e, "Compression force", "kN", "Continuous", Some((8.0, 16.0)), None, false);
    let weight = response(&mut e, "Tablet weight", "mg", "Target", "247", "250", "253");
    let hardness = response(&mut e, "Hardness", "N", "Maximize", "80", "", "120");
    call(&mut e, "design.preview", json!({"method": "full_factorial", "options": {"levels": 3, "replicates": 2}}));
    call(&mut e, "design.apply", json!({"randomize": true, "seed": 4242}));
    let plan = "Settings of a rotary tablet press for a 250 mg tablet. The weight of a tablet depends on how evenly the dies fill: at a high turret speed the dies have less time to fill \
and the weight varies more; a faster feed frame fills them more evenly. Factors: turret speed, feed frame speed and compression force. \
Design: 3-level full factorial in two replicates (54 runs), randomised. For each run, weigh one tablet taken after the press has settled and measure its breaking force (hardness). \
Analysis: a model for the mean weight and a variance model for the log of its variance (Analysis page, Variance model), so that the optimiser can choose settings \
whose tablets stay within 247 to 253 mg, not only settings whose mean weight is on target (Optimize page, Maximize probability of meeting all goals).";
    set_notes(&mut e, title, plan);
    let blank = save(&mut e, dir, "mfg-tablet-press-variance-blank.sdoe");

    let mut rng = Rng::new(5150);
    for run in e.project.runs.iter_mut() {
        let (t, f, c) = (coded(run, turret, 20.0, 60.0), coded(run, feeder, 10.0, 40.0), coded(run, force, 8.0, 16.0));
        let sd = (0.5 * (1.4 + 0.9 * t - 0.7 * f)).exp();
        let w = 250.0 + 1.2 * f - 1.8 * t + 0.6 * c + 0.8 * t * f + sd * normal(&mut rng);
        let h = 96.0 + 12.0 * c - 4.0 * t - 2.5 * c * c + 3.0 * normal(&mut rng);
        run.responses.insert(weight, (w * 10.0).round() / 10.0);
        run.responses.insert(hardness, h.round());
        run.status = RunStatus::Done;
    }
    call(&mut e, "model.set", json!({"response": weight.to_string(), "formula": "A + B + C + A*B", "dispersion": "A + B"}));
    call(&mut e, "model.preset", json!({"response": hardness.to_string(), "preset": "quadratic"}));
    call(&mut e, "model.select", json!({"response": hardness.to_string(), "method": "aicc", "pool": "current"}));
    set_notes(
        &mut e,
        title,
        &format!(
            "{plan} \
DATA ARE SIMULATED for this example. The planted models: the mean weight rises with the feed frame speed and the compression force and falls with the turret speed \
(with a turret by feed frame interaction); the standard deviation of single tablets is exp(0.5 (1.4 + 0.9 A - 0.7 B)) mg in coded units, 0.9 mg at the slowest turret and fastest \
feed frame and 4.9 mg at the opposite corner; hardness rises with the compression force (levelling off) and falls with the turret speed, standard deviation 3 N. \
Stored models: A + B + C + A*B with the variance model A + B for the tablet weight; for the hardness quadratic, reduced by stepwise AICc."
        ),
    );
    let data = save(&mut e, dir, "mfg-tablet-press-variance-data.sdoe");
    (blank, data)
}

fn verify(path: &PathBuf) {
    let text = std::fs::read_to_string(path).unwrap();
    let mut e = Engine::new();
    call(&mut e, "project.open", json!({"text": text}));
    let st = call(&mut e, "project.state", json!({}));
    println!("\n== {} ==\n   {} runs ({} done)", path.file_name().unwrap().to_string_lossy(), st["runs"], st["done"]);
    if st["done"].as_u64().unwrap() == 0 {
        let ev = call(&mut e, "evaluate.run", json!({"source": "runs"}));
        for w in ev["warnings"].as_array().unwrap() {
            println!("      ! {}", w.as_str().unwrap());
        }
        return;
    }
    for r in call(&mut e, "responses.list", json!({})).as_array().unwrap() {
        let Ok(fit) = try_call(&mut e, "analysis.fit", json!({"response": r["id"]})) else { continue };
        println!("   {} ~ {}", r["name"].as_str().unwrap(), fit["formula"].as_str().unwrap());
        for s in fit["stats"].as_array().unwrap() {
            println!("      {} = {}", s[0].as_str().unwrap(), s[1].as_str().unwrap());
        }
        for row in fit["anova"]["rows"].as_array().unwrap() {
            println!("      {}", row.as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect::<Vec<_>>().join("  "));
        }
        if let Some(d) = fit["dispersion"].as_object() {
            println!("      log σ² ~ {}", d["formula"].as_str().unwrap());
            for row in d["coefficients"]["rows"].as_array().unwrap() {
                println!("      {}", row.as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect::<Vec<_>>().join("  "));
            }
        }
        for w in fit["warnings"].as_array().unwrap() {
            println!("      ! {}", w.as_str().unwrap());
        }
    }
    for crit in ["desirability", "probability"] {
        let res = call(&mut e, "optimize.run", json!({"criterion": crit}));
        println!("   optimum ({crit}): d = {:.3}, P(all goals) = {}, values {}", res["solutions"][0]["d"].as_f64().unwrap(), res["solutions"][0]["p_all"], res["solutions"][0]["values"]);
        println!("      {:?}", res["table"]["columns"]);
        println!("      {:?}", res["table"]["rows"][0]);
    }
}

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("examples");
    std::fs::create_dir_all(&dir).expect("create examples directory");
    let (blank, data) = tablet(&dir);
    for f in [&blank, &data] {
        println!("wrote {}", f.display());
    }
    for f in [&blank, &data] {
        verify(f);
    }
}
