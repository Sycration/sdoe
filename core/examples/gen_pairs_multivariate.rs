//! Generates the blank/data example pair for roadmap direction 12: a biscuit
//! recipe with four correlated quality responses, for the analysis of all
//! responses together (summary, principal components, PLS, MANOVA).
//!
//! Run with `cargo run --release -p sdoe-core --example gen_pairs_multivariate`.
//! The program writes `examples/*-blank.sdoe` and `examples/*-data.sdoe` at
//! the workspace root, then reloads the data file and prints the joint
//! analyses as a check.

use sdoe::Engine;
use sdoe::project::RunStatus;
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

fn biscuit(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Biscuit recipe: texture, spread and liking";
    let butter = continuous(&mut e, "Butter", "g", 40.0, 80.0);
    let sugar = continuous(&mut e, "Sugar", "g", 30.0, 70.0);
    let time = continuous(&mut e, "Baking time", "min", 9.0, 15.0);
    let hard = response(&mut e, "Hardness", "N", "In range", "35", "55");
    let crisp = response(&mut e, "Crispness", "score", "Maximize", "5", "8");
    let spread = response(&mut e, "Spread", "mm", "In range", "62", "72");
    let liking = response(&mut e, "Liking", "score", "Maximize", "6", "8");
    call(&mut e, "design.preview", json!({"method": "ccd", "options": {"alpha": "face", "center_points": 4}}));
    call(&mut e, "design.apply", json!({"randomize": true, "seed": 12}));
    let plan = "Biscuit recipe: butter (40 to 80 g), sugar (30 to 70 g) and baking time (9 to 15 min) per batch of 200 g flour. \
Design: face-centred central composite design with 4 centre points (Design page, Central composite, axial distance Face-centered); 18 batches in random order. \
Responses: hardness of the biscuit (N, texture analyser), crispness (panel score 1 to 9), spread (diameter in mm after baking) and overall liking (panel score 1 to 9). \
The four responses depend on each other: harder biscuits are crisper, and liking follows texture and sugar. \
Analysis: Analysis page, All responses: the summary of the four models, the principal components of the responses, PLS of the responses on the quadratic model, and MANOVA of its terms.";
    call(&mut e, "project.set", json!({"title": title, "notes": plan}));
    let blank = save(&mut e, dir, "food-biscuit-multiresponse-blank.sdoe");

    let mut rng = Rng::new(2024);
    for k in 0..e.project.runs.len() {
        let c = |f: u64, e: &Engine| -> f64 {
            let v = match &e.project.runs[k].settings[&f] {
                sdoe::project::Value::Num(x) => *x,
                sdoe::project::Value::Text(t) => t.parse().unwrap(),
            };
            let fi = e.project.factor_index(f).unwrap();
            let (centre, half) = e.project.factors[fi].center_half();
            (v - centre) / half
        };
        let (b, s, t) = (c(butter, &e), c(sugar, &e), c(time, &e));
        // A texture factor shared by hardness and crispness.
        let texture = 0.9 * t + 0.5 * s - 0.6 * b + 0.25 * t * s - 0.3 * t * t + 0.35 * normal(&mut rng);
        let h = 45.0 + 7.0 * texture + 1.2 * normal(&mut rng);
        let cr = 6.2 + 1.1 * texture - 0.3 * b * b + 0.3 * normal(&mut rng);
        let sp = 66.0 + 3.5 * b + 2.2 * s - 1.0 * t + 0.8 * b * s + 0.7 * normal(&mut rng);
        let lk = 6.8 + 0.5 * cr - 3.1 - 0.6 * s * s - 0.5 * t * t + 0.3 * s + 0.25 * normal(&mut rng);
        let run = &mut e.project.runs[k];
        run.responses.insert(hard, (h * 10.0).round() / 10.0);
        run.responses.insert(crisp, (cr * 10.0).round() / 10.0);
        run.responses.insert(spread, (sp * 10.0).round() / 10.0);
        run.responses.insert(liking, (lk * 10.0).round() / 10.0);
        run.status = RunStatus::Done;
    }
    for r in [hard, crisp, spread, liking] {
        call(&mut e, "model.preset", json!({"response": r.to_string(), "preset": "quadratic"}));
    }
    call(
        &mut e,
        "project.set",
        json!({"title": title, "notes": format!("{plan} DATA ARE SIMULATED for this example: hardness and crispness share one texture effect of time, sugar and butter; spread follows butter and sugar; liking follows crispness with an optimum in sugar and time. Stored models: quadratic.")}),
    );
    let data = save(&mut e, dir, "food-biscuit-multiresponse-data.sdoe");
    (blank, data)
}

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("examples");
    std::fs::create_dir_all(&dir).expect("create examples directory");
    let (b, d) = biscuit(&dir);
    println!("wrote {}\nwrote {}", b.display(), d.display());
    let mut e = Engine::new();
    call(&mut e, "project.open", json!({"text": std::fs::read_to_string(&d).unwrap()}));
    let show = |t: &Json| {
        println!("   {}", t["columns"].as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect::<Vec<_>>().join(" | "));
        for r in t["rows"].as_array().unwrap() {
            println!("   {}", r.as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect::<Vec<_>>().join(" | "));
        }
    };
    let s = call(&mut e, "analysis.summary", json!({}));
    println!("\n== summary ==");
    show(&s["table"]);
    show(&s["correlation_table"]);
    let pc = call(&mut e, "analysis.pca", json!({}));
    println!("\n== PCA ==");
    show(&pc["components"]);
    show(&pc["loadings"]);
    let pl = call(&mut e, "analysis.pls", json!({"preset": "quadratic"}));
    println!("\n== PLS ==\n   {}", pl["notes"][0]);
    show(&pl["stats"]);
    show(&pl["coefficients"]);
    let mv = call(&mut e, "analysis.manova", json!({"preset": "quadratic"}));
    println!("\n== MANOVA ==");
    show(&mv["table"]);
}
