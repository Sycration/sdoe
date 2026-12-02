//! Generates the blank/data example pairs for roadmap direction 15 (quality
//! tools): a production log for capability and control charts, a gauge
//! study (R&R, bias and linearity), an accelerated life test with censored
//! units, and an assay transfer between two sites (tolerance interval and
//! equivalence test).
//!
//! Run with `cargo run --release -p sdoe-core --example gen_pairs_quality`.
//! The program writes `examples/*-blank.sdoe` and `examples/*-data.sdoe` at
//! the workspace root, then prints the main results of each data file.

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

/// Adds a factor: `kind` Continuous (with `lo`, `hi`) or Categorical (with
/// `levels`), `role` Controlled or Environmental.
fn factor(e: &mut Engine, name: &str, units: &str, kind: &str, role: &str, lo: f64, hi: f64, levels: &str) -> u64 {
    let row = e.project.factors.len();
    set(e, "factors", row, 1, name);
    set(e, "factors", row, 2, units);
    set(e, "factors", row, 3, kind);
    set(e, "factors", row, 4, role);
    if kind == "Continuous" {
        set(e, "factors", row, 6, &hi.to_string());
        set(e, "factors", row, 5, &lo.to_string());
    } else {
        set(e, "factors", row, 7, levels);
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

fn add_run(e: &mut Engine, values: Json) -> usize {
    call(e, "design.add_run", json!({"values": values, "type": ""}))["row"].as_u64().unwrap() as usize
}

fn save(e: &mut Engine, dir: &Path, file: &str) -> PathBuf {
    let text = call(e, "project.save", json!({}))["text"].as_str().unwrap().to_string();
    let path = dir.join(file);
    std::fs::write(&path, text).expect("write project file");
    path
}

fn fill(e: &mut Engine, row: usize, values: &[(u64, f64)]) {
    let run = &mut e.project.runs[row];
    for &(id, v) in values {
        run.responses.insert(id, v);
    }
    run.status = RunStatus::Done;
}

fn round(x: f64, d: i32) -> f64 {
    let f = 10f64.powi(d);
    (x * f).round() / f
}

/// Shaft diameters: 25 subgroups of 5 from a turning cell, with a tool
/// change at subgroup 19 that raises the mean.
fn shaft(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Turned shaft: capability and control of the bearing seat diameter";
    let sg = factor(&mut e, "Subgroup", "", "Continuous", "Environmental", 1.0, 25.0, "");
    let d = response(&mut e, "Diameter", "mm", "Target", "24.97", "25", "25.03");
    let mut rows = Vec::new();
    for g in 1..=25 {
        for _ in 0..5 {
            rows.push((g, add_run(&mut e, json!({ sg.to_string(): g.to_string() }))));
        }
    }
    let plan = "A turning cell makes shafts with a bearing seat of 25.00 ± 0.03 mm. Every hour, the operator measures the last 5 shafts with a micrometer (subgroup of 5, in run order). \
Quality page: Process capability of Diameter with subgroups by Subgroup and the specification limits 24.97 and 25.03; Control chart X̄ and R by Subgroup, Western Electric tests.";
    call(&mut e, "project.set", json!({"title": title, "notes": plan}));
    let blank = save(&mut e, dir, "mfg-shaft-capability-blank.sdoe");
    let mut rng = Rng::new(15);
    for &(g, row) in &rows {
        let shift = if g >= 19 { 0.006 } else { 0.0 };
        let x = round(25.002 + shift + 0.0055 * rng.normal(), 4);
        fill(&mut e, row, &[(d, x)]);
    }
    call(
        &mut e,
        "project.set",
        json!({"title": title, "notes": format!("{plan} DATA ARE SIMULATED for this example: the mean rises by 0.006 mm after a tool change before subgroup 19.")}),
    );
    let data = save(&mut e, dir, "mfg-shaft-capability-data.sdoe");
    (blank, data)
}

/// Gauge study: 10 parts across the range, 3 operators, 3 repeats each, in
/// random order; reference values from a coordinate measuring machine.
fn caliper(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Caliper gauge study: R&R, bias and linearity";
    let parts: Vec<String> = (1..=10).map(|i| format!("P{i:02}")).collect();
    let part = factor(&mut e, "Part", "", "Categorical", "Controlled", 0.0, 0.0, &parts.join(", "));
    let op = factor(&mut e, "Operator", "", "Categorical", "Controlled", 0.0, 0.0, "Ana, Ben, Chloé");
    let rf = factor(&mut e, "Reference", "mm", "Continuous", "Environmental", 19.9, 20.3, "");
    let m = response(&mut e, "Diameter", "mm", "None", "", "", "");
    call(&mut e, "model.set", json!({"response": m.to_string(), "formula": "A * B"}));
    let mut order: Vec<(usize, usize)> = Vec::new();
    for _ in 0..3 {
        for o in 0..3 {
            for p in 0..10 {
                order.push((p, o));
            }
        }
    }
    let mut rng = Rng::new(42);
    rng.shuffle(&mut order);
    let ops = ["Ana", "Ben", "Chloé"];
    let mut rows = Vec::new();
    for &(p, o) in &order {
        rows.push((p, o, add_run(&mut e, json!({ part.to_string(): parts[p], op.to_string(): ops[o] }))));
    }
    let plan = "Ten parts spanning the production range (19.95 to 20.25 mm) are each measured three times by three operators with the same digital caliper, in random order and without seeing earlier results (crossed study, 90 runs). \
A coordinate measuring machine gives the reference value of each part (the measured factor Reference). Tolerance of the feature: 0.4 mm. \
Quality page: Gauge R&R of Diameter by Part and Operator (crossed, tolerance 0.4); Gauge bias and linearity of Diameter against Reference.";
    call(&mut e, "project.set", json!({"title": title, "notes": plan}));
    let blank = save(&mut e, dir, "mfg-caliper-msa-blank.sdoe");
    let truth: Vec<f64> = (0..10).map(|p| 19.95 + 0.03 * p as f64 + 0.01 * rng.normal()).collect();
    let op_bias = [0.0, 0.015, -0.008];
    let inter: Vec<f64> = (0..30).map(|_| 0.002 * rng.normal()).collect();
    for &(p, o, row) in &rows {
        let x = truth[p] + op_bias[o] + 0.004 + 0.04 * (truth[p] - 20.1) + inter[p * 3 + o] + 0.008 * rng.normal();
        e.project.runs[row].settings.insert(rf, sdoe::project::Value::Num(round(truth[p], 4)));
        fill(&mut e, row, &[(m, round(x, 3))]);
    }
    call(
        &mut e,
        "project.set",
        json!({"title": title, "notes": format!("{plan} DATA ARE SIMULATED for this example: repeatability SD 0.008 mm, operator offsets 0, +0.015 and −0.008 mm, and a bias of 0.004 mm at 20.1 mm that grows by 0.04 mm per mm of size.")}),
    );
    let data = save(&mut e, dir, "mfg-caliper-msa-data.sdoe");
    (blank, data)
}

/// Accelerated life test of bearings: 3 loads × 2 lubricants, 8 bearings
/// each, stopped at 3000 h.
fn bearing(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Bearing life: accelerated test with censored units";
    let load = factor(&mut e, "Load", "kN", "Continuous", "Controlled", 2.0, 6.0, "");
    let lub = factor(&mut e, "Lubricant", "", "Categorical", "Controlled", 0.0, 0.0, "Mineral, Synthetic");
    let life = response(&mut e, "Life", "h", "Maximize", "500", "", "3000");
    let status = response(&mut e, "Status", "", "None", "", "", "");
    let mut units = Vec::new();
    for &l in &[2.0f64, 4.0, 6.0] {
        for b in ["Mineral", "Synthetic"] {
            for _ in 0..8 {
                units.push((l, b));
            }
        }
    }
    let mut rows = Vec::new();
    for &(l, b) in &units {
        rows.push((l, b, add_run(&mut e, json!({ load.to_string(): l.to_string(), lub.to_string(): b }))));
    }
    let plan = "48 bearings run on 8 test rigs at three radial loads (2, 4 and 6 kN) with two lubricants, 8 bearings per combination. The test stops at 3000 h; bearings still running then are censored (Status 0; Status 1 for a failure). \
Quality page: Life data of Life with Status, Weibull distribution, terms A + B (an accelerated life model), percentiles 10 and 50; then without terms, with a condition such as A == 2, for one setting.";
    call(&mut e, "project.set", json!({"title": title, "notes": plan}));
    let blank = save(&mut e, dir, "mfg-bearing-life-blank.sdoe");
    let mut rng = Rng::new(7);
    for &(l, b, row) in &rows {
        let a = (l - 4.0) / 2.0;
        let eta = (8.2 - 0.9 * a + if b == "Synthetic" { 0.25 } else { -0.25f64 }).exp();
        let t = eta * (-(1.0 - rng.uniform()).ln()).powf(1.0 / 1.7);
        let (t, s) = if t >= 3000.0 { (3000.0, 0.0) } else { (round(t, 0).max(1.0), 1.0) };
        fill(&mut e, row, &[(life, t), (status, s)]);
    }
    call(
        &mut e,
        "project.set",
        json!({"title": title, "notes": format!("{plan} DATA ARE SIMULATED for this example: Weibull lives with shape 1.7 and a characteristic life of exp(8.2 − 0.9 A ± 0.25) h (+ for Synthetic).")}),
    );
    let data = save(&mut e, dir, "mfg-bearing-life-data.sdoe");
    (blank, data)
}

/// Assay transfer: 12 potency results at the sending site and 12 at the
/// receiving site.
fn assay(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Potency assay transfer: equivalence of two sites";
    let site = factor(&mut e, "Site", "", "Categorical", "Controlled", 0.0, 0.0, "Sending, Receiving");
    let pot = response(&mut e, "Potency", "%", "Target", "90", "100", "110");
    let mut rows = Vec::new();
    for k in 0..24 {
        let s = if k % 2 == 0 { "Sending" } else { "Receiving" };
        rows.push((s, add_run(&mut e, json!({ site.to_string(): s }))));
    }
    let plan = "Before the receiving site releases batches, the transfer protocol requires equivalent results: the difference of the mean potency (Receiving − Sending) within ±3 % (two one-sided tests, α = 0.05). \
Each site tests 12 samples of one homogeneous lot, alternating. \
Quality page: Equivalence test of Potency by Site, margins −3 and 3; Tolerance interval of Potency (90 % of results, 95 % confidence) against the release limits 90 to 110 %.";
    call(&mut e, "project.set", json!({"title": title, "notes": plan}));
    let blank = save(&mut e, dir, "bio-assay-transfer-blank.sdoe");
    let mut rng = Rng::new(3);
    for &(s, row) in &rows {
        let x = 99.6 + if s == "Receiving" { 0.9 } else { 0.0 } + 1.6 * rng.normal();
        fill(&mut e, row, &[(pot, round(x, 1))]);
    }
    call(
        &mut e,
        "project.set",
        json!({"title": title, "notes": format!("{plan} DATA ARE SIMULATED for this example: the receiving site reads 0.9 % higher, with an SD of 1.6 % at both sites.")}),
    );
    let data = save(&mut e, dir, "bio-assay-transfer-data.sdoe");
    (blank, data)
}

fn show(r: &Json) {
    for n in r["notes"].as_array().unwrap() {
        println!("   {}", n.as_str().unwrap());
    }
    for t in r["tables"].as_array().unwrap() {
        println!("   -- {}", t["title"].as_str().unwrap());
        let tab = &t["table"];
        println!("   {}", tab["columns"].as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect::<Vec<_>>().join(" | "));
        for row in tab["rows"].as_array().unwrap() {
            println!("   {}", row.as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect::<Vec<_>>().join(" | "));
        }
    }
}

fn open(path: &Path) -> Engine {
    let mut e = Engine::new();
    call(&mut e, "project.open", json!({"text": std::fs::read_to_string(path).unwrap()}));
    e
}

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("examples");
    std::fs::create_dir_all(&dir).expect("create examples directory");
    let mut data = Vec::new();
    for (b, d) in [shaft(&dir), caliper(&dir), bearing(&dir), assay(&dir)] {
        println!("wrote {}\nwrote {}", b.display(), d.display());
        data.push(d);
    }
    let runs = |kind: &str, o: Json, path: &Path| {
        let mut e = open(path);
        println!("\n== {} {kind} ==", path.file_name().unwrap().to_string_lossy());
        show(&call(&mut e, "quality.run", json!({"kind": kind, "options": o})));
    };
    let rid = |path: &Path, k: usize| {
        let mut e = open(path);
        format!("response:{}", call(&mut e, "responses.list", json!({}))[k]["id"].as_str().unwrap())
    };
    let fid = |path: &Path, k: usize| {
        let e = open(path);
        format!("factor:{}", e.project.factors[k].id)
    };
    runs("capability", json!({"column": rid(&data[0], 0), "by": fid(&data[0], 0), "lower": "24.97", "upper": "25.03"}), &data[0]);
    runs("control", json!({"column": rid(&data[0], 0), "by": fid(&data[0], 0), "chart": "xbar_r", "rules": "western_electric"}), &data[0]);
    runs("gauge", json!({"column": rid(&data[1], 0), "part": fid(&data[1], 0), "operator": fid(&data[1], 1), "tolerance": "0.4"}), &data[1]);
    runs("linearity", json!({"column": rid(&data[1], 0), "reference": fid(&data[1], 2), "variation": "0.4"}), &data[1]);
    runs("life", json!({"column": rid(&data[2], 0), "status": rid(&data[2], 1), "formula": "A + B"}), &data[2]);
    runs("equivalence", json!({"column": rid(&data[3], 0), "by": fid(&data[3], 0), "lower": "-3", "upper": "3"}), &data[3]);
    runs("tolerance", json!({"column": rid(&data[3], 0)}), &data[3]);
}
