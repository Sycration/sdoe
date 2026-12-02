//! Generates blank/data example pairs for the design families of roadmap
//! direction 11: a nested variance-component study of an assay (batches,
//! vials within batches, duplicate assays) and a covering array for testing
//! software configurations.
//!
//! Run with `cargo run --release -p sdoe-core --example gen_pairs_designs`.
//! The program writes `examples/*-blank.sdoe` and `examples/*-data.sdoe` at
//! the workspace root, then reloads each data file and fits its responses
//! as a check.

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

fn categorical(e: &mut Engine, name: &str, levels: &str, role: &str) -> u64 {
    let row = e.project.factors.len();
    set(e, "factors", row, 1, name);
    set(e, "factors", row, 3, "Categorical");
    set(e, "factors", row, 7, levels);
    if !role.is_empty() {
        set(e, "factors", row, 4, role);
    }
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

fn text_of(v: &Value) -> String {
    match v {
        Value::Text(t) => t.clone(),
        Value::Num(x) => x.to_string(),
    }
}

const SEED: u64 = 777;

fn assay(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Potency assay: sources of variation";
    let batch = categorical(&mut e, "Batch", "1, 2", "Whole plot");
    let vial = categorical(&mut e, "Vial", "1, 2", "Whole plot");
    let potency = response(&mut e, "Potency", "% of label", "Target", "95", "105");
    set(&mut e, "responses", 0, 4, "100");
    call(&mut e, "design.preview", json!({"method": "variance_components", "options": {"structure": "nested", "levels_1": 6, "levels_2": 3, "replicates": 2}}));
    call(&mut e, "design.apply", json!({"randomize": true, "seed": 31}));
    let plan = "How much of the variation of a potency assay comes from the production batch, from the vial within a batch, and from the assay itself? \
Design: nested variance-component design (Design page, Variance components): 6 batches, 3 vials from each batch, 2 assays of each vial; 36 assays in random order. \
Batch and Vial are random factors (role Whole plot); the vials are numbered 1 to 18 across the batches, so that each vial belongs to one batch. \
Analysis: the mean model is the intercept only, and the mixed model estimates the variance of batches, vials and assays (REML).";
    call(&mut e, "project.set", json!({"title": title, "notes": plan}));
    let blank = save(&mut e, dir, "bio-potency-variance-components-blank.sdoe");

    let mut rng = Rng::new(SEED);
    let batch_eff: Vec<f64> = (0..6).map(|_| 1.6 * normal(&mut rng)).collect();
    let vial_eff: Vec<f64> = (0..18).map(|_| 0.8 * normal(&mut rng)).collect();
    for k in 0..e.project.runs.len() {
        let b: usize = text_of(&e.project.runs[k].settings[&batch]).parse().unwrap();
        let v: usize = text_of(&e.project.runs[k].settings[&vial]).parse().unwrap();
        let y = 99.5 + batch_eff[b - 1] + vial_eff[v - 1] + 0.6 * normal(&mut rng);
        let run = &mut e.project.runs[k];
        run.responses.insert(potency, (y * 10.0).round() / 10.0);
        run.status = RunStatus::Done;
    }
    call(
        &mut e,
        "project.set",
        json!({"title": title, "notes": format!("{plan} DATA ARE SIMULATED for this example: mean 99.5 %, standard deviation 1.6 between batches, 0.8 between vials of a batch and 0.6 between assays of a vial.")}),
    );
    let data = save(&mut e, dir, "bio-potency-variance-components-data.sdoe");
    (blank, data)
}

fn software(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Web service: configuration test";
    let names = [
        ("Operating system", "Linux, Windows, macOS"),
        ("Database", "PostgreSQL, MySQL, SQLite"),
        ("Cache", "Off, On"),
        ("Compression", "None, gzip, Brotli"),
        ("TLS", "1.2, 1.3"),
        ("Worker threads", "2, 4, 8"),
        ("Logging", "Errors, Info, Debug"),
    ];
    let ids: Vec<u64> = names.iter().map(|(n, l)| categorical(&mut e, n, l, "")).collect();
    let time = response(&mut e, "Response time", "ms", "Minimize", "40", "120");
    call(&mut e, "design.preview", json!({"method": "covering_array", "options": {"strength": 3}}));
    call(&mut e, "design.apply", json!({"randomize": false}));
    let plan = "Release test of a web service across its configuration options: operating system, database, cache, compression, TLS version, worker threads and logging level (3·3·2·3·2·3·3 = 972 combinations). \
Design: covering array of strength 3 (Design page, Covering array): every combination of the settings of any three options appears in at least one test run. \
For each run, the test suite reports the median response time; a failed run is noted. Analysis: main effects of the options on the response time, and the notes of failed runs to find the combination that fails.";
    call(&mut e, "project.set", json!({"title": title, "notes": plan}));
    let blank = save(&mut e, dir, "field-software-config-covering-blank.sdoe");

    let mut rng = Rng::new(9001);
    for k in 0..e.project.runs.len() {
        let lv = |i: usize, e: &Engine| text_of(&e.project.runs[k].settings[&ids[i]]);
        let mut t = 70.0;
        t += match lv(1, &e).as_str() {
            "SQLite" => 18.0,
            "MySQL" => 4.0,
            _ => 0.0,
        };
        if lv(2, &e) == "On" {
            t -= 22.0;
        }
        t += match lv(3, &e).as_str() {
            "Brotli" => 6.0,
            "gzip" => 3.0,
            _ => 0.0,
        };
        t += match lv(5, &e).as_str() {
            "2" => 12.0,
            "4" => 2.0,
            _ => 0.0,
        };
        if lv(6, &e) == "Debug" {
            t += 9.0;
        }
        t += 3.0 * normal(&mut rng);
        let fails = lv(0, &e) == "macOS" && lv(1, &e) == "SQLite";
        let run = &mut e.project.runs[k];
        run.status = RunStatus::Done;
        run.responses.insert(time, (t * 10.0).round() / 10.0);
        if fails {
            run.note = "Two tests failed: database locked".into();
        }
    }
    call(&mut e, "model.preset", json!({"response": time.to_string(), "preset": "linear"}));
    call(
        &mut e,
        "project.set",
        json!({"title": title, "notes": format!("{plan} DATA ARE SIMULATED for this example: the response time depends on the database, cache, compression and worker threads (and debug logging), standard deviation 3 ms; runs with macOS and SQLite fail. Stored model: main effects.")}),
    );
    let data = save(&mut e, dir, "field-software-config-covering-data.sdoe");
    (blank, data)
}

fn verify(path: &PathBuf) {
    let text = std::fs::read_to_string(path).unwrap();
    let mut e = Engine::new();
    call(&mut e, "project.open", json!({"text": text}));
    let st = call(&mut e, "project.state", json!({}));
    println!("\n== {} ==\n   {} runs ({} done)", path.file_name().unwrap().to_string_lossy(), st["runs"], st["done"]);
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
    let mut files = Vec::new();
    for (b, d) in [assay(&dir), software(&dir)] {
        files.push(b);
        files.push(d);
    }
    for f in &files {
        println!("wrote {}", f.display());
    }
    for f in &files {
        verify(f);
    }
}
