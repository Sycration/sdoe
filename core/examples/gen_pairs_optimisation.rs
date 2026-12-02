//! Generates the blank/data example pair for roadmap direction 14: a flow
//! reactor optimised by Bayesian optimisation (Gaussian-process surrogate,
//! expected improvement) from a small space-filling start, with a second
//! goal (cost) for the Pareto front.
//!
//! Run with `cargo run --release -p sdoe-core --example gen_pairs_optimisation`.
//! The program writes `examples/*-blank.sdoe` and `examples/*-data.sdoe` at
//! the workspace root, then prints the proposals and the front of the data
//! file.

use sdoe::Engine;
use sdoe::project::{RunStatus, Value};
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

/// The "experiment": yield (%) and cost (EUR/kg) of the flow reactor.
fn experiment(t: f64, tau: f64, cat: f64) -> (f64, f64) {
    let x = (t - 112.0) / 25.0;
    let y = (tau.ln() - 9f64.ln()) / 0.7;
    let z = (cat - 2.2) / 1.6;
    let yield_ = (91.0 - 18.0 * x * x - 10.0 * y * y - 7.0 * z * z + 6.0 * x * y - 4.0 * x * z).max(0.0);
    let cost = 4.0 + 0.9 * cat + 0.05 * tau + 0.012 * (t - 60.0);
    ((yield_ * 10.0).round() / 10.0, (cost * 100.0).round() / 100.0)
}

fn flow_reactor(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Flow reactor: Bayesian optimisation of the yield";
    let t = continuous(&mut e, "Temperature", "°C", 60.0, 140.0);
    let tau = continuous(&mut e, "Residence time", "min", 2.0, 20.0);
    let cat = continuous(&mut e, "Catalyst loading", "mol%", 0.5, 5.0);
    let yid = response(&mut e, "Yield", "%", "Maximize", "70", "95");
    let cid = response(&mut e, "Cost", "EUR/kg", "Minimize", "5", "10");
    call(&mut e, "design.preview", json!({"method": "sequence", "options": {"runs": 10}}));
    call(&mut e, "design.apply", json!({"randomize": false}));
    call(&mut e, "model.set", json!({"response": yid.to_string(), "formula": "A + B + C"}));
    call(&mut e, "model.gp", json!({"response": yid.to_string(), "kernel": "matern52"}));
    call(&mut e, "model.set", json!({"response": cid.to_string(), "formula": "A + B + C"}));
    let plan = "Each run of a flow reactor takes half a day of material and analysis, so the yield is optimised with as few runs as possible: temperature (60 to 140 °C), residence time (2 to 20 min) and catalyst loading (0.5 to 5 mol%). \
Design: 10 points of a Sobol sequence (Design page, Sobol or Halton sequence) to start, then runs proposed one or a few at a time by expected improvement (Runs page, Next run…, Expected improvement), each run done before the next proposal. \
Models: Yield, Gaussian process with Matérn 5/2 correlation (the surrogate); Cost (EUR/kg, from the catalyst, time and energy), linear. \
Optimize page: Pareto front of yield against cost.";
    call(&mut e, "project.set", json!({"title": title, "notes": plan}));
    let blank = save(&mut e, dir, "chem-flow-reactor-bayesopt-blank.sdoe");
    // The 10 start runs, then 6 proposals of expected improvement, each run
    // before the next proposal.
    let fill = |e: &mut Engine, k: usize| {
        let (a, b, c) = (num(&e.project.runs[k].settings[&t]), num(&e.project.runs[k].settings[&tau]), num(&e.project.runs[k].settings[&cat]));
        let (y, co) = experiment(a, b, c);
        let run = &mut e.project.runs[k];
        run.responses.insert(yid, y);
        run.responses.insert(cid, co);
        run.status = RunStatus::Done;
    };
    for k in 0..e.project.runs.len() {
        fill(&mut e, k);
    }
    for _ in 0..6 {
        let b = call(&mut e, "design.bayes", json!({"response": yid.to_string()}));
        let row = call(&mut e, "design.add_run", json!({"values": b["values"][0], "type": "improvement"}))["row"].as_u64().unwrap() as usize;
        fill(&mut e, row);
    }
    call(
        &mut e,
        "project.set",
        json!({"title": title, "notes": format!("{plan} DATA ARE SIMULATED for this example: the yield has its maximum of 91 % near 112 °C, 9 min and 2.2 mol%; runs 11 to 16 are the proposals of expected improvement, in order.")}),
    );
    let data = save(&mut e, dir, "chem-flow-reactor-bayesopt-data.sdoe");
    (blank, data)
}

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("examples");
    std::fs::create_dir_all(&dir).expect("create examples directory");
    let (b, d) = flow_reactor(&dir);
    println!("wrote {}\nwrote {}", b.display(), d.display());
    let mut e = Engine::new();
    call(&mut e, "project.open", json!({"text": std::fs::read_to_string(&d).unwrap()}));
    let show = |t: &Json| {
        println!("   {}", t["columns"].as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect::<Vec<_>>().join(" | "));
        for r in t["rows"].as_array().unwrap() {
            println!("   {}", r.as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect::<Vec<_>>().join(" | "));
        }
    };
    let rl = call(&mut e, "responses.list", json!({}));
    let yid = rl[0]["id"].as_str().unwrap().to_string();
    let rows = call(&mut e, "sheet.get", json!({"sheet": "runs"}));
    for r in rows["rows"].as_array().unwrap() {
        println!("   run {}", r.as_array().unwrap().iter().map(|c| c["text"].as_str().unwrap_or("")).collect::<Vec<_>>().join(" | "));
    }
    let b = call(&mut e, "design.bayes", json!({"response": yid, "runs": 3}));
    println!("\n== next proposals ==\n   {}", b["notes"][0]);
    show(&b["table"]);
    let pf = call(&mut e, "optimize.pareto", json!({}));
    println!("\n== Pareto front ==\n   {}", pf["notes"][0]);
    show(&pf["table"]);
}
