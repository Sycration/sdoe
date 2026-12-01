//! Generates a blank/data example pair for a split-plot experiment: powder
//! coating cured in an oven whose temperature and cure time are hard to
//! change, with several panels of different film thickness and primer in
//! each oven load. The analysis treats the oven loads as a random effect
//! (REML, Satterthwaite degrees of freedom).
//!
//! Run with `cargo run --release -p sdoe-core --example gen_pairs_splitplot`.
//! The program writes `examples/*-blank.sdoe` and `examples/*-data.sdoe` at the
//! workspace root, then reloads every file in a fresh engine and fits the
//! responses of the data file as a check.

use sdoe::Engine;
use sdoe::project::{Role, RunStatus, Value};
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

fn coating(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Powder coating cure: split-plot design";
    let temp = factor(&mut e, "Oven temperature", "°C", "Continuous", Some((160.0, 200.0)), None, true);
    let time = factor(&mut e, "Cure time", "min", "Continuous", Some((10.0, 20.0)), None, true);
    let film = factor(&mut e, "Film thickness", "µm", "Continuous", Some((60.0, 100.0)), None, false);
    let primer = factor(&mut e, "Primer", "", "Categorical", None, Some("None, Epoxy"), false);
    let impact = response(&mut e, "Impact resistance", "kg·cm", "Maximize", "60", "", "100");
    let gloss = response(&mut e, "Gloss", "GU", "Target", "80", "85", "90");
    call(
        &mut e,
        "design.preview",
        json!({"method": "split_plot", "options": {"criterion": "D", "model": "quadratic", "whole_plots": 9, "runs_per_plot": 4, "ratio": 1.0, "seed": 11}}),
    );
    call(&mut e, "design.apply", json!({"randomize": true, "seed": 5151}));
    let wp = e.project.factors.iter().position(|f| f.role == Role::WholePlot).expect("whole-plot factor");
    let wpid = e.project.factors[wp].id;
    set(&mut e, "factors", wp, 1, "Oven load");
    let plan = "Curing of a polyester powder coating on steel test panels. Heating the batch oven to a new temperature takes most of an hour, so each oven load (whole plot) \
cures four panels at one temperature and one cure time; the film thickness and the primer change from panel to panel within a load. \
Factors: oven temperature and cure time (hard to change: Changes = Hard on the Setup page), film thickness and primer (easy to change). \
Design: D-optimal split-plot for a quadratic model, 9 oven loads of 4 panels (36 panels); the Oven load factor records the load of each panel. \
Run the loads in the randomised order and the panels of a load in any order. Record the impact resistance (reverse impact, ASTM D2794) and the 60° gloss of each panel. \
Analysis: the oven loads enter the model as a random effect (REML). Oven temperature and cure time are tested against the variation between loads, \
with fewer degrees of freedom (Satterthwaite) than the panel factors, which are tested against the variation between panels of a load.";
    set_notes(&mut e, title, plan);
    let blank = save(&mut e, dir, "mfg-coating-splitplot-blank.sdoe");

    let mut rng = Rng::new(8080);
    let loads: Vec<String> = e.project.factors[wp].cat_levels().to_vec();
    let load_eff: Vec<(f64, f64)> = loads.iter().map(|_| (normal(&mut rng), normal(&mut rng))).collect();
    let epoxy = |run: &sdoe::project::Run| matches!(run.settings.get(&primer), Some(Value::Text(t)) if t == "Epoxy");
    for run in e.project.runs.iter_mut() {
        let (t, c, f) = (coded(run, temp, 160.0, 200.0), coded(run, time, 10.0, 20.0), coded(run, film, 60.0, 100.0));
        let p = if epoxy(run) { 1.0 } else { -1.0 };
        let load = match &run.settings[&wpid] {
            Value::Text(l) => loads.iter().position(|x| x == l).unwrap(),
            Value::Num(_) => unreachable!(),
        };
        let (ui, ug) = load_eff[load];
        let imp = 82.0 + 6.0 * t + 4.0 * c - 5.0 * f + 3.0 * p + 2.5 * t * c - 4.0 * t * t - 2.0 * c * c + 2.0 * f * p + 3.0 * ui + 2.0 * normal(&mut rng);
        let gl = 86.0 - 2.5 * t - 1.5 * c + 1.0 * f - 1.5 * t * t + 0.8 * ug + 0.7 * normal(&mut rng);
        run.responses.insert(impact, (imp * 10.0).round() / 10.0);
        run.responses.insert(gloss, (gl * 10.0).round() / 10.0);
        run.status = RunStatus::Done;
    }
    for r in [impact, gloss] {
        let rid = r.to_string();
        call(&mut e, "model.preset", json!({"response": rid, "preset": "quadratic"}));
        call(&mut e, "model.select", json!({"response": rid, "method": "aicc", "pool": "current"}));
    }
    set_notes(
        &mut e,
        title,
        &format!(
            "{plan} \
DATA ARE SIMULATED for this example. The planted models: impact resistance rises with temperature and cure time (with an interaction and curvature), falls with film thickness \
and gains from the epoxy primer, more so on thick films; gloss falls at high temperature and long cure times. Load-to-load variation: standard deviation 3 kg·cm for impact \
resistance (residual 2) and 0.8 GU for gloss (residual 0.7). Stored models: quadratic, reduced by stepwise AICc. The optimiser maximises impact resistance with the gloss near 85 GU."
        ),
    );
    let data = save(&mut e, dir, "mfg-coating-splitplot-data.sdoe");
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
        for w in fit["warnings"].as_array().unwrap() {
            println!("      ! {}", w.as_str().unwrap());
        }
    }
    let res = call(&mut e, "optimize.run", json!({}));
    println!("   optimum: d = {:.3}, values {}", res["solutions"][0]["d"].as_f64().unwrap(), res["solutions"][0]["values"]);
}

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("examples");
    std::fs::create_dir_all(&dir).expect("create examples directory");
    let (blank, data) = coating(&dir);
    for f in [&blank, &data] {
        println!("wrote {}", f.display());
    }
    for f in [&blank, &data] {
        verify(f);
    }
}
