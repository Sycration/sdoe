//! Generates blank/data example pairs for food science, pharmaceuticals and
//! biotechnology (files `examples/bio-*-blank.sdoe` and `examples/bio-*-data.sdoe`
//! in the workspace root), then reloads every file and fits the responses of the
//! data files as a check.
//!
//! Run with `cargo run --release -p sdoe-core --example gen_lifesci`.

#![allow(clippy::needless_range_loop)]

use sdoe::Engine;
use sdoe::project::{RunStatus, Value};
use sdoe::rng::Rng;
use serde_json::{Value as Json, json};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Engine helpers
// ---------------------------------------------------------------------------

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

enum Kind<'a> {
    Cont(f64, f64),
    Mix(f64, f64),
    Cat(&'a str),
}

/// Adds a factor through the factor sheet and returns its id.
fn factor(e: &mut Engine, name: &str, units: &str, kind: Kind, role: &str) -> u64 {
    let row = e.project.factors.len();
    set(e, "factors", row, 1, name);
    if !units.is_empty() {
        set(e, "factors", row, 2, units);
    }
    match kind {
        Kind::Cont(lo, hi) | Kind::Mix(lo, hi) => {
            let t = if matches!(kind, Kind::Mix(..)) { "Mixture" } else { "Continuous" };
            set(e, "factors", row, 3, t);
            // High first: the default range of a new factor is -1..1 (0..total for mixtures).
            set(e, "factors", row, 6, &hi.to_string());
            set(e, "factors", row, 5, &lo.to_string());
        }
        Kind::Cat(levels) => {
            set(e, "factors", row, 3, "Categorical");
            set(e, "factors", row, 7, levels);
        }
    }
    set(e, "factors", row, 4, role);
    e.project.factors[row].id
}

/// Adds a response through the response sheet and returns its id.
#[allow(clippy::too_many_arguments)]
fn response(e: &mut Engine, name: &str, units: &str, goal: &str, lower: Option<f64>, target: Option<f64>, upper: Option<f64>, importance: f64) -> u64 {
    let row = e.project.responses.len();
    set(e, "responses", row, 0, name);
    set(e, "responses", row, 1, units);
    set(e, "responses", row, 2, goal);
    for (c, v) in [(3, lower), (4, target), (5, upper)] {
        if let Some(v) = v {
            set(e, "responses", row, c, &v.to_string());
        }
    }
    set(e, "responses", row, 7, &importance.to_string());
    e.project.responses[row].id
}

/// Previews and applies a design in randomized order, then rounds numeric settings
/// to 6 decimals so that the files hold no float noise.
fn design(e: &mut Engine, method: &str, options: Json, seed: u64) -> Json {
    let pv = call(e, "design.preview", json!({"method": method, "options": options}));
    for n in pv["notes"].as_array().into_iter().flatten() {
        println!("    design note: {}", n.as_str().unwrap_or(""));
    }
    call(e, "design.apply", json!({"mode": "replace", "randomize": true, "seed": seed}));
    for run in e.project.runs.iter_mut() {
        for v in run.settings.values_mut() {
            if let Value::Num(x) = v {
                *x = rnd(*x, 6);
            }
        }
    }
    pv
}

/// Indices of the runs in run order.
fn run_order(e: &Engine) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..e.project.runs.len()).collect();
    idx.sort_by_key(|&i| e.project.runs[i].run_order);
    idx
}

fn num(e: &Engine, ri: usize, id: u64) -> f64 {
    e.project.runs[ri].settings[&id].as_num().expect("numeric setting")
}

fn text(e: &Engine, ri: usize, id: u64) -> String {
    match &e.project.runs[ri].settings[&id] {
        Value::Text(t) => t.clone(),
        Value::Num(v) => v.to_string(),
    }
}

/// Coded value (-1..1) of an actual value on [lo, hi].
fn coded(x: f64, lo: f64, hi: f64) -> f64 {
    (x - (lo + hi) / 2.0) / ((hi - lo) / 2.0)
}

/// Rounds to `d` decimals (negative `d` rounds to tens, hundreds…).
fn rnd(x: f64, d: i32) -> f64 {
    if d >= 0 {
        let f = 10f64.powi(d);
        (x * f).round() / f
    } else {
        let f = 10f64.powi(-d);
        (x / f).round() * f
    }
}

fn put(e: &mut Engine, ri: usize, rid: u64, v: f64) {
    e.project.runs[ri].responses.insert(rid, v);
}

fn put_setting(e: &mut Engine, ri: usize, fid: u64, v: Value) {
    e.project.runs[ri].settings.insert(fid, v);
}

fn done(e: &mut Engine, ri: usize) {
    e.project.runs[ri].status = RunStatus::Done;
}

fn note(e: &mut Engine, ri: usize, note: &str) {
    e.project.runs[ri].note = note.into();
}

fn append_note(e: &mut Engine, ri: usize, extra: &str) {
    let old = e.project.runs[ri].note.clone();
    e.project.runs[ri].note = if old.is_empty() { extra.into() } else { format!("{old}; {extra}") };
}

fn save(e: &mut Engine, dir: &Path, file: &str) -> PathBuf {
    let text = call(e, "project.save", json!({}))["text"].as_str().unwrap().to_string();
    let path = dir.join(file);
    std::fs::write(&path, text).expect("write project file");
    path
}

fn project_set(e: &mut Engine, title: &str, notes: &str) {
    call(e, "project.set", json!({"title": title, "notes": notes}));
}

/// Asserts that a blank project holds no data and no models.
fn assert_blank(e: &Engine) {
    assert!(e.project.runs.iter().all(|r| r.status == RunStatus::Planned && r.responses.is_empty()));
    assert!(e.project.models.is_empty());
}

// ---------------------------------------------------------------------------
// 1. Tablet formulation: I-optimal mixture-process design + room humidity
// ---------------------------------------------------------------------------

fn tablet(dir: &Path) -> Vec<PathBuf> {
    let mut e = Engine::new();
    let title = "Immediate-release tablet: excipient blend and compression force";
    let plan = "Direct-compression tablet, 400 mg, with 14 % w/w API and 1 % w/w magnesium stearate held constant; \
the remaining 85 % w/w is split between microcrystalline cellulose (filler), povidone K30 (binder) and croscarmellose \
sodium (disintegrant). One run is one blend, compressed on a single-station instrumented press at the planned force. \
Room relative humidity is logged during compression because the binder and the disintegrant are hygroscopic. \
Hardness is the mean of 10 tablets, disintegration time the slowest of 6 tablets (Ph. Eur. 2.9.1, water, 37 °C) \
and dissolution the mean of 6 vessels (USP II, 50 rpm, pH 6.8). Quality targets: hardness at least 80 N, \
disintegration below 3 min, dissolution at 30 min near 90 % (not below 80 %). \
Design: I-optimal (best prediction over the whole region), 22 runs, for the quadratic mixture-process model: the Scheffé quadratic blend terms, \
the compression force with its square, and blend × force products, because the effect of the force depends on the blend; \
blends are weighed to 0.01 % w/w, with the filler making up the balance.";
    call(&mut e, "project.set", json!({"title": title, "notes": plan, "mixture_total": 85}));
    let a = factor(&mut e, "Microcrystalline cellulose", "% w/w", Kind::Mix(72.0, 82.0), "Controlled");
    let b = factor(&mut e, "Povidone K30", "% w/w", Kind::Mix(2.0, 8.0), "Controlled");
    let c = factor(&mut e, "Croscarmellose sodium", "% w/w", Kind::Mix(1.0, 6.0), "Controlled");
    let d = factor(&mut e, "Compression force", "kN", Kind::Cont(8.0, 20.0), "Controlled");
    let rh = factor(&mut e, "Room relative humidity", "%RH", Kind::Cont(30.0, 60.0), "Environmental");
    let y_h = response(&mut e, "Hardness", "N", "Maximize", Some(80.0), None, Some(140.0), 3.0);
    let y_dt = response(&mut e, "Disintegration time", "s", "Minimize", Some(30.0), None, Some(180.0), 4.0);
    let y_ds = response(&mut e, "Dissolution at 30 min", "%", "Target", Some(80.0), Some(90.0), Some(100.0), 5.0);
    let pv = design(&mut e, "optimal", json!({"criterion": "I", "model": "quadratic", "runs": 22, "starts": 40, "seed": 4}), 101);
    println!("tablet: {} runs", pv["runs"]);
    let order = run_order(&e);
    // Blends as weighed (0.01 % w/w), with the filler making up the balance.
    for &ri in &order {
        let bv = rnd(num(&e, ri, b), 2);
        let cv = rnd(num(&e, ri, c), 2);
        put_setting(&mut e, ri, b, Value::Num(bv));
        put_setting(&mut e, ri, c, Value::Num(cv));
        put_setting(&mut e, ri, a, Value::Num(rnd(85.0 - bv - cv, 2)));
    }
    assert_blank(&e);
    let blank = save(&mut e, dir, "bio-tablet-formulation-blank.sdoe");

    let mut rng = Rng::new(1101);
    let span = 85.0 - (72.0 + 2.0 + 1.0);
    let n = order.len();
    for (k, &ri) in order.iter().enumerate() {
        let za = (num(&e, ri, a) - 72.0) / span;
        let zb = (num(&e, ri, b) - 2.0) / span;
        let zc = (num(&e, ri, c) - 1.0) / span;
        let f = coded(num(&e, ri, d), 8.0, 20.0);
        // Humidity: a humid spell over the second half of the campaign.
        let t = k as f64 / (n - 1) as f64;
        let hum = 34.0 + 21.0 * t + 3.0 * (6.0 * t).sin() + 1.5 * rng.normal();
        let hum = rnd(hum.clamp(28.0, 62.0), 0);
        put_setting(&mut e, ri, rh, Value::Num(hum));
        let hc = coded(hum, 30.0, 60.0);
        let hard = 78.0 * za + 158.0 * zb + 62.0 * zc + 30.0 * za * zb - 25.0 * zb * zc
            + (26.0 * za + 38.0 * zb + 20.0 * zc) * f
            - 12.0 * hc
            + 3.5 * rng.normal();
        let dt_log = (95.0f64).ln() * za + (460.0f64).ln() * zb + (22.0f64).ln() * zc + 0.6 * zb * zc
            + (0.32 * za + 0.45 * zb + 0.25 * zc) * f
            + 0.10 * hc
            + 0.07 * rng.normal();
        let diss = 93.0 * za + 71.0 * zb + 97.0 * zc + 12.0 * za * zc - 8.0 * za * zb
            + (-2.0 * za - 6.5 * zb - 1.0 * zc) * f
            + 1.6 * rng.normal();
        put(&mut e, ri, y_h, rnd(hard, 0));
        put(&mut e, ri, y_dt, rnd(dt_log.exp(), 0));
        put(&mut e, ri, y_ds, rnd(diss.min(100.4), 1));
        done(&mut e, ri);
        note(&mut e, ri, &format!("Blend B{:02}", k + 1));
    }
    // A dissolution vessel failure and a run with capping at a high force.
    let ri = order[8];
    e.project.runs[ri].responses.remove(&y_ds);
    append_note(&mut e, ri, "Dissolution not reported: vessel 4 paddle height out of tolerance");
    let missing = e.project.runs[ri].run_order;
    let ri = *order
        .iter()
        .filter(|&&x| x != order[8])
        .max_by(|&&x, &&y| num(&e, x, d).partial_cmp(&num(&e, y, d)).unwrap().then(num(&e, x, b).partial_cmp(&num(&e, y, b)).unwrap()))
        .unwrap();
    e.project.runs[ri].status = RunStatus::Excluded;
    append_note(&mut e, ri, "Capping on ejection; tablets unsuitable for testing");
    e.project.runs[ri].responses.remove(&y_dt);
    e.project.runs[ri].responses.remove(&y_ds);
    let capped = e.project.runs[ri].run_order;

    let mut formulas = Vec::new();
    for r in [y_h, y_dt, y_ds] {
        let id = r.to_string();
        call(&mut e, "model.preset", json!({"response": id, "preset": "quadratic"}));
        if r == y_dt {
            call(&mut e, "model.set", json!({"response": id, "transform": "Ln"}));
        }
        let s = call(&mut e, "model.select", json!({"response": id, "method": "aicc", "pool": "current"}));
        formulas.push(s["formula"].as_str().unwrap().to_string());
    }
    println!("   tablet models: {}", formulas.join(" | "));
    call(&mut e, "optimize.set", json!({"env": {rh.to_string(): {"mode": "fixed", "value": "45"}}}));
    project_set(
        &mut e,
        title,
        &format!(
            "{plan} \
\n\nSIMULATED DATA. The values in this file were generated by a simulation with random measurement error; no tablet was pressed. \
The simulation assumes that hardness rises with the povidone content and with the compression force (most strongly for povidone) and falls on humid days, \
that disintegration time is shortest with croscarmellose and rises with the binder and the force (log-normal scatter, analysed on the Ln scale), \
and that dissolution is highest with croscarmellose and the filler and is lowered by the binder, mainly at a high force. \
Humidity rose from about 34 to 55 %RH over the campaign. \
Run {capped} is excluded (capping on ejection) and the dissolution result of run {missing} is missing (vessel fault). \
Models: quadratic mixture-process model, reduced by stepwise selection on AICc; the humidity enters as a main effect. \
The optimiser holds the humidity at 45 %RH, the usual value in the compression suite."
        ),
    );
    let data = save(&mut e, dir, "bio-tablet-formulation-data.sdoe");
    vec![blank, data]
}

// ---------------------------------------------------------------------------
// 2. Plant micropropagation: full factorial with centre points and replicates
// ---------------------------------------------------------------------------

fn micropropagation(dir: &Path) -> Vec<PathBuf> {
    let mut e = Engine::new();
    let title = "Micropropagation medium for a blueberry cultivar";
    let plan = "Shoot multiplication of a highbush blueberry cultivar on a Murashige-Skoog-based medium (half-strength macronutrients, pH 5.5, 8 g/L agar, 22 °C, 16 h light). \
One run is one tray of 5 jars with 4 nodal explants each (20 explants), all on the same medium; shoots are counted after 6 weeks. \
Factors: type of cytokinin (BAP or kinetin), type of auxin (NAA or IBA), cytokinin concentration, auxin concentration and sucrose concentration. \
Design: full factorial with 2 levels per factor, 3 centre points per replicate (6 in all; the two categorical factors cycle through their levels) and 2 replicates of the whole design, in random order; \
the replicates are not blocks, because all trays are prepared from the same medium stocks and share the growth room shelves. \
Record for each run: shoots per explant (shoots longer than 5 mm, mean of the 20 explants), length of the longest shoot per explant (mm, mean) and the percentage of vitrified (glassy) shoots. \
Questions: which cytokinin and which concentration give the most shoots without vitrification, and does the type of auxin matter?";
    project_set(&mut e, title, plan);
    let cyt = factor(&mut e, "Cytokinin type", "", Kind::Cat("BAP, Kinetin"), "Controlled");
    let aux = factor(&mut e, "Auxin type", "", Kind::Cat("NAA, IBA"), "Controlled");
    let cc = factor(&mut e, "Cytokinin concentration", "mg/L", Kind::Cont(0.5, 2.0), "Controlled");
    let ac = factor(&mut e, "Auxin concentration", "mg/L", Kind::Cont(0.05, 0.5), "Controlled");
    let su = factor(&mut e, "Sucrose", "g/L", Kind::Cont(20.0, 40.0), "Controlled");
    let y_s = response(&mut e, "Shoots per explant", "", "Maximize", Some(3.0), None, Some(9.0), 5.0);
    let y_l = response(&mut e, "Longest shoot", "mm", "Maximize", Some(15.0), None, Some(35.0), 3.0);
    let y_v = response(&mut e, "Vitrified shoots", "%", "Minimize", Some(0.0), None, Some(20.0), 3.0);
    let pv = design(&mut e, "full_factorial", json!({"levels": 2, "center_points": 3, "replicates": 2, "block_replicates": false}), 202);
    println!("micropropagation: {} runs", pv["runs"]);
    assert_blank(&e);
    let blank = save(&mut e, dir, "bio-micropropagation-medium-blank.sdoe");

    let mut rng = Rng::new(2207);
    let order = run_order(&e);
    for (k, &ri) in order.iter().enumerate() {
        let bap = if text(&e, ri, cyt) == "BAP" { 1.0 } else { -1.0 };
        let iba = if text(&e, ri, aux) == "IBA" { 1.0 } else { -1.0 };
        let c = coded(num(&e, ri, cc), 0.5, 2.0);
        let d = coded(num(&e, ri, ac), 0.05, 0.5);
        let s = coded(num(&e, ri, su), 20.0, 40.0);
        // Shoot count per explant: a rate that grows with BAP and its concentration (toxic at the top), averaged over 20 explants.
        let ln_rate = 1.35 + 0.22 * bap + 0.28 * c + 0.10 * bap * c - 0.12 * d - 0.06 * iba + 0.08 * s - 0.10 * c * c;
        let rate = ln_rate.exp();
        let shoots = (rate * (1.0 + 0.06 * rng.normal()) + (rate / 20.0).sqrt() * rng.normal()).max(0.2);
        let len = 24.0 - 3.0 * c + 2.0 * d + 2.5 * s + 1.5 * iba - 1.2 * bap * c + 1.6 * rng.normal();
        let vit = 5.5 + 3.2 * c + 1.0 * bap - 1.0 * s + 0.9 * c * bap + 1.2 * rng.normal();
        put(&mut e, ri, y_s, rnd(shoots, 1));
        put(&mut e, ri, y_l, rnd(len.max(4.0), 1));
        put(&mut e, ri, y_v, rnd(vit.max(0.0), 1));
        done(&mut e, ri);
        note(&mut e, ri, &format!("Tray T{:03}, 5 jars with 4 explants", k + 1));
    }
    let ex = order[17];
    e.project.runs[ex].status = RunStatus::Excluded;
    append_note(&mut e, ex, "fungal contamination in 3 of 5 jars by week 3; tray discarded");
    e.project.runs[ex].responses.insert(y_s, 1.1);
    let miss = order[40];
    e.project.runs[miss].responses.remove(&y_l);
    append_note(&mut e, miss, "shoot lengths not measured (ruler photographs lost)");

    let mut formulas = Vec::new();
    for r in [y_s, y_l, y_v] {
        let id = r.to_string();
        call(&mut e, "model.preset", json!({"response": id, "preset": "2fi"}));
        if r == y_s {
            call(&mut e, "model.set", json!({"response": id, "transform": "Square root"}));
        }
        let s = call(&mut e, "model.select", json!({"response": id, "method": "aicc", "pool": "current"}));
        formulas.push(s["formula"].as_str().unwrap().to_string());
    }
    println!("   micropropagation models: {}", formulas.join(" | "));
    let (ex_no, miss_no) = (e.project.runs[ex].run_order, e.project.runs[miss].run_order);
    call(&mut e, "optimize.set", json!({"fixed": {aux.to_string(): "NAA"}}));
    project_set(
        &mut e,
        title,
        &format!(
            "{plan} \
\n\nSIMULATED DATA. The values in this file were generated by a simulation with random error; no explant was cultured. \
The simulation assumes that BAP gives more shoots than kinetin, that more cytokinin gives more shoots (with an extra gain for BAP and a small loss at the highest concentration), \
that the auxin concentration slightly lowers the shoot count, and that sucrose raises shoot count and shoot length. Shoot counts are averages of counts with a spread that grows with the mean, so they are analysed on the square-root scale. \
High cytokinin concentration and BAP raise vitrification, high sucrose lowers it, and shoot length falls with the cytokinin concentration. \
Run {} is excluded (fungal contamination) and the shoot length of run {} is missing. \
Models: all two-factor interactions, reduced by stepwise selection on AICc (shoot count on the square-root scale). \
The centre points show curvature only as one combined effect, which cannot be assigned to single factors in a two-level design, so no squared terms are offered. \
The optimiser holds the auxin type at NAA, the type kept in stock.",
            ex_no,
            miss_no
        ),
    );
    let data = save(&mut e, dir, "bio-micropropagation-medium-data.sdoe");
    vec![blank, data]
}

// ---------------------------------------------------------------------------
// 3. Bread: face-centred CCD in two baking days, flour lot, sensory panel
// ---------------------------------------------------------------------------

fn bread(dir: &Path) -> Vec<PathBuf> {
    let mut e = Engine::new();
    let title = "Pan bread: water, mixing and proof time";
    let plan = "Development of a white pan bread (straight dough, 450 g dough pieces, baked 25 min at 220 °C). One run is one dough, baked as one loaf. \
Water addition, spiral-mixer time and final proof time were varied in a face-centred central composite design (axial points on the faces of the cube, so no setting leaves the tested range) run on two \
baking days (factorial points on day 1, axial points on day 2, centre points on both). The bakery switched to \
a new flour delivery partway through the trial; the lot used for each dough is recorded. Loaf volume was \
measured by rapeseed displacement 2 h after baking, crumb firmness by texture analyser (25 % compression of a \
25 mm slice) and overall liking by a panel of 10 trained assessors on a 9-point hedonic scale (mean score).";
    project_set(&mut e, title, plan);
    let a = factor(&mut e, "Water addition", "% flour basis", Kind::Cont(58.0, 66.0), "Controlled");
    let b = factor(&mut e, "Mixing time", "min", Kind::Cont(6.0, 12.0), "Controlled");
    let c = factor(&mut e, "Proof time", "min", Kind::Cont(40.0, 70.0), "Controlled");
    let lot = factor(&mut e, "Flour lot", "", Kind::Cat("Lot 24-117, Lot 24-131"), "Environmental");
    let y_v = response(&mut e, "Loaf volume", "mL", "Maximize", Some(1900.0), None, Some(2300.0), 3.0);
    let y_f = response(&mut e, "Crumb firmness", "N", "Minimize", Some(3.0), None, Some(6.0), 3.0);
    let y_l = response(&mut e, "Overall liking", "1-9", "Maximize", Some(5.5), None, Some(7.5), 4.0);
    let pv = design(&mut e, "ccd", json!({"alpha": "face", "center_points": 6, "blocks": "2"}), 303);
    println!("bread: {} runs", pv["runs"]);
    // The block factor added by design.apply is the baking day.
    let bi = e.project.factors.iter().position(|f| f.name == "Block").expect("block factor");
    set(&mut e, "factors", bi, 1, "Baking day");
    set(&mut e, "factors", bi, 7, "Day 1, Day 2");
    let day = e.project.factors[bi].id;
    assert_blank(&e);
    let blank = save(&mut e, dir, "bio-bread-ccd-blank.sdoe");

    let order = run_order(&e);
    let mut rng = Rng::new(3303);
    // Panel: each assessor has a personal offset per day.
    let panel: Vec<f64> = (0..20).map(|_| 0.6 * rng.normal()).collect();
    let mut day2_count = 0;
    for (k, &ri) in order.iter().enumerate() {
        let xa = coded(num(&e, ri, a), 58.0, 66.0);
        let xb = coded(num(&e, ri, b), 6.0, 12.0);
        let xc = coded(num(&e, ri, c), 40.0, 70.0);
        let d2 = text(&e, ri, day) == "Day 2";
        // The bakery starts on the new flour lot after the third dough of day 2.
        let new_lot = if d2 {
            day2_count += 1;
            day2_count > 3
        } else {
            false
        };
        put_setting(&mut e, ri, lot, Value::Text(if new_lot { "Lot 24-131" } else { "Lot 24-117" }.into()));
        let dd = if d2 { 1.0 } else { -1.0 };
        let ll = if new_lot { 1.0 } else { -1.0 };
        let vol = 2140.0 + 55.0 * xa + 40.0 * xb + 85.0 * xc - 62.0 * xa * xa - 48.0 * xb * xb - 55.0 * xc * xc + 28.0 * xa * xb
            - 18.0 * xb * xc
            + 15.0 * dd
            - 35.0 * ll
            + 22.0 * rng.normal();
        let firm = 4.6 - 0.55 * xa - 0.25 * xb - 0.60 * xc + 0.30 * xa * xa + 0.22 * xc * xc + 0.12 * xa * xc + 0.25 * ll
            + 0.18 * rng.normal();
        let latent = 6.5 + 0.25 * xa + 0.18 * xb + 0.40 * xc - 0.38 * xa * xa - 0.30 * xb * xb - 0.42 * xc * xc - 0.12 * ll;
        let off = if d2 { 10 } else { 0 };
        let mut total = 0.0;
        for p in 0..10 {
            let s = (latent + panel[off + p] + 0.9 * rng.normal()).round().clamp(1.0, 9.0);
            total += s;
        }
        put(&mut e, ri, y_v, rnd(vol, -1));
        put(&mut e, ri, y_f, rnd(firm.max(1.0), 2));
        put(&mut e, ri, y_l, rnd(total / 10.0, 1));
        done(&mut e, ri);
        note(&mut e, ri, &format!("Dough {}", k + 1));
    }
    let ri = order[4];
    e.project.runs[ri].status = RunStatus::Excluded;
    append_note(&mut e, ri, "Oven door opened during the bake; loaf collapsed");
    let v = e.project.runs[ri].responses[&y_v];
    put(&mut e, ri, y_v, v - 260.0);
    e.project.runs[ri].responses.remove(&y_l);
    let ex_no = e.project.runs[ri].run_order;
    let ri = order[15];
    e.project.runs[ri].responses.remove(&y_l);
    append_note(&mut e, ri, "Not tasted: panel session ended early");
    let miss_no = e.project.runs[ri].run_order;

    let mut formulas = Vec::new();
    for r in [y_v, y_f, y_l] {
        let id = r.to_string();
        call(&mut e, "model.preset", json!({"response": id, "preset": "quadratic"}));
        let s = call(&mut e, "model.select", json!({"response": id, "method": "aicc", "pool": "current"}));
        formulas.push(s["formula"].as_str().unwrap().to_string());
    }
    println!("   bread models: {}", formulas.join(" | "));
    call(&mut e, "optimize.set", json!({"env": {lot.to_string(): {"mode": "fixed", "value": "Lot 24-131"}}}));
    project_set(
        &mut e,
        title,
        &format!(
            "{plan} \
\n\nSIMULATED DATA. The values in this file were generated by a simulation with random measurement error; no dough was mixed. \
The simulation assumes a maximum of loaf volume and liking inside the region (curvature in all three factors), more volume and a softer crumb with more water and a longer proof, \
a small day effect, and a new flour lot that lowers the volume and raises the firmness; liking is the mean of 10 assessors who each have a personal offset. \
Run {ex_no} is excluded (oven door opened) and the liking of runs {ex_no} and {miss_no} is missing. \
Models: full quadratic model with the baking day and the flour lot as main effects, reduced by stepwise selection on AICc. \
The optimiser uses the new flour lot (Lot 24-131), the one now delivered."
        ),
    );
    let data = save(&mut e, dir, "bio-bread-ccd-data.sdoe");
    vec![blank, data]
}

// ---------------------------------------------------------------------------
// 4. HPLC method robustness: automatic resolution IV fraction
// ---------------------------------------------------------------------------

fn hplc(dir: &Path) -> Vec<PathBuf> {
    let mut e = Engine::new();
    let title = "HPLC assay method robustness (ICH Q2)";
    let plan = "Robustness study for a reversed-phase assay and related-substances method (C18, 150 × 4.6 mm, 3.5 µm; \
phosphate buffer / acetonitrile, isocratic; UV 254 nm). Six method parameters are varied around their nominal \
values in a two-level fractional factorial of the smallest size that keeps resolution IV (main effects not aliased with two-factor interactions), plus 4 centre points; \
two columns from different packing lots are used (the lot is one of the two-level factors, the centre points cycle through the lots). \
Each run is the mean of duplicate injections of the system suitability solution. System suitability limits, each a range of acceptable values: \
resolution between the API and impurity B from 2.0 to 3.0, API retention time from 6.0 to 7.0 min (6.5 ± 0.5 min), tailing factor from 1.0 to 1.5.";
    project_set(&mut e, title, plan);
    let a = factor(&mut e, "Mobile phase pH", "", Kind::Cont(2.8, 3.2), "Controlled");
    let b = factor(&mut e, "Column temperature", "°C", Kind::Cont(28.0, 32.0), "Controlled");
    let c = factor(&mut e, "Flow rate", "mL/min", Kind::Cont(0.9, 1.1), "Controlled");
    let d = factor(&mut e, "Acetonitrile", "% v/v", Kind::Cont(38.0, 42.0), "Controlled");
    let bc = factor(&mut e, "Buffer concentration", "mM", Kind::Cont(20.0, 30.0), "Controlled");
    let lot = factor(&mut e, "Column lot", "", Kind::Cat("Lot 0821, Lot 1107"), "Controlled");
    let y_rs = response(&mut e, "Resolution API / impurity B", "", "In range", Some(2.0), None, Some(3.0), 5.0);
    let y_tr = response(&mut e, "API retention time", "min", "In range", Some(6.0), None, Some(7.0), 3.0);
    let y_tf = response(&mut e, "API tailing factor", "", "In range", Some(1.0), None, Some(1.5), 2.0);
    let pv = design(&mut e, "fractional_factorial", json!({"runs": "auto", "resolution": 4, "center_points": 4}), 404);
    println!("hplc: {} runs", pv["runs"]);
    assert_blank(&e);
    let blank = save(&mut e, dir, "bio-hplc-robustness-blank.sdoe");

    let order = run_order(&e);
    let mut rng = Rng::new(4404);
    for (k, &ri) in order.iter().enumerate() {
        let ph = num(&e, ri, a);
        let temp = num(&e, ri, b);
        let flow = num(&e, ri, c);
        let acn = num(&e, ri, d);
        let buf = num(&e, ri, bc);
        let l2 = text(&e, ri, lot) == "Lot 1107";
        let (xa, xb, xd, xe) = (coded(ph, 2.8, 3.2), coded(temp, 28.0, 32.0), coded(acn, 38.0, 42.0), coded(buf, 20.0, 30.0));
        let ll = if l2 { 1.0 } else { -1.0 };
        // Retention: log k linear in organic fraction, van 't Hoff temperature term, dead time from flow.
        let kk = 3.33 * 10f64.powf(-0.042 * (acn - 40.0)) * (-0.011 * (temp - 30.0)).exp() * (1.0 + 0.035 * xa) * (1.0 + 0.015 * ll);
        let t0 = 1.5 / flow;
        let tr = t0 * (1.0 + kk) * (1.0 + 0.002 * rng.normal());
        let rs = 2.48 - 0.21 * xa - 0.09 * xb - 0.14 * xd + 0.05 * xe - 0.10 * ll + 0.07 * xa * xd - 0.03 * coded(flow, 0.9, 1.1)
            + 0.035 * rng.normal();
        let tf = 1.21 + 0.05 * xa - 0.03 * xe + 0.04 * ll + 0.018 * rng.normal();
        put(&mut e, ri, y_tr, rnd(tr, 3));
        put(&mut e, ri, y_rs, rnd(rs, 2));
        put(&mut e, ri, y_tf, rnd(tf, 2));
        done(&mut e, ri);
        note(&mut e, ri, &format!("Sequence {}, injections {}-{}", k + 1, 2 * k + 1, 2 * k + 2));
    }
    let ri = order[6];
    e.project.runs[ri].responses.remove(&y_tf);
    append_note(&mut e, ri, "Tailing not reported: baseline disturbance at the peak tail in injection 2");
    let miss_no = e.project.runs[ri].run_order;

    let mut formulas = Vec::new();
    for r in [y_rs, y_tr, y_tf] {
        let id = r.to_string();
        call(&mut e, "model.preset", json!({"response": id, "preset": "linear"}));
        if r == y_tr {
            call(&mut e, "model.set", json!({"response": id, "transform": "Ln"}));
        }
        let s = call(&mut e, "model.select", json!({"response": id, "method": "aicc", "pool": "current"}));
        formulas.push(s["formula"].as_str().unwrap().to_string());
    }
    println!("   hplc models: {}", formulas.join(" | "));
    call(&mut e, "optimize.set", json!({"fixed": {lot.to_string(): "Lot 0821"}}));
    project_set(
        &mut e,
        title,
        &format!(
            "{plan} \
\n\nSIMULATED DATA. The values in this file were generated by a simulation with random error; no injection was made. \
The simulation assumes that retention follows the organic fraction (log k linear in acetonitrile), falls with temperature and flow rate and changes little with pH; \
resolution falls with pH, temperature and acetonitrile and is lower on the second column lot; tailing depends weakly on pH, buffer concentration and the column lot. \
The tailing factor of run {miss_no} is missing (baseline disturbance). \
Models: main effects only (a resolution IV fraction does not separate two-factor interactions from each other), reduced by stepwise selection on AICc; retention time on the Ln scale. \
Resolution stays above 2.0 over most of the studied region, but the corner with high pH, high temperature and high acetonitrile comes close to the limit. \
The optimiser holds the column lot at Lot 0821."
        ),
    );
    let data = save(&mut e, dir, "bio-hplc-robustness-data.sdoe");
    vec![blank, data]
}

// ---------------------------------------------------------------------------
// 5. Spray drying: definitive screening design, inlet air humidity recorded
// ---------------------------------------------------------------------------

fn spray(dir: &Path) -> Vec<PathBuf> {
    let mut e = Engine::new();
    let title = "Spray drying of a Lactobacillus probiotic powder";
    let plan = "Study on a laboratory spray dryer (two-fluid nozzle, co-current) for a Lactobacillus \
rhamnosus concentrate in a skim milk / maltodextrin carrier. One run is one drying batch of 300 g feed solids. Inlet temperature, feed rate, atomising air flow \
and carrier solids, the carrier type (maltodextrin or trehalose as the main protective sugar) and the aspirator rate follow a definitive screening design with 3 extra centre runs (16 runs) in randomized order (three levels per continuous factor; main effects are clear of two-factor interactions and the squares are estimable; the centre runs add degrees of freedom for error). \
The absolute humidity of the inlet air depends on the weather and is recorded at the start of each run (environmental factor). \
Viability loss is log10(CFU/g dry matter before drying) minus log10(CFU/g after drying), plated on MRS agar; moisture by Karl Fischer; yield \
as powder collected in the cyclone relative to solids fed; the outlet temperature is read from the dryer and has no goal.";
    project_set(&mut e, title, plan);
    let ti = factor(&mut e, "Inlet temperature", "°C", Kind::Cont(130.0, 170.0), "Controlled");
    let fr = factor(&mut e, "Feed rate", "mL/min", Kind::Cont(4.0, 10.0), "Controlled");
    let af = factor(&mut e, "Atomising air flow", "L/h", Kind::Cont(400.0, 600.0), "Controlled");
    let cs = factor(&mut e, "Carrier solids", "% w/w", Kind::Cont(15.0, 30.0), "Controlled");
    let ct = factor(&mut e, "Carrier type", "", Kind::Cat("Maltodextrin, Trehalose"), "Controlled");
    let ar_ = factor(&mut e, "Aspirator rate", "%", Kind::Cont(70.0, 100.0), "Controlled");
    let hu = factor(&mut e, "Inlet air absolute humidity", "g/kg", Kind::Cont(4.0, 14.0), "Environmental");
    let y_v = response(&mut e, "Viability loss", "log CFU/g", "Minimize", Some(0.3), None, Some(1.5), 5.0);
    let y_m = response(&mut e, "Moisture content", "% w/w", "In range", Some(3.0), None, Some(5.0), 4.0);
    let y_y = response(&mut e, "Powder yield", "%", "Maximize", Some(40.0), None, Some(75.0), 2.0);
    let y_o = response(&mut e, "Outlet temperature", "°C", "None", None, None, None, 1.0);
    let pv = design(&mut e, "dsd", json!({"extra_center": 3}), 505);
    println!("spray: {} runs", pv["runs"]);
    assert_blank(&e);
    let blank = save(&mut e, dir, "bio-spray-drying-blank.sdoe");

    let order = run_order(&e);
    let mut rng = Rng::new(5505);
    let mut ar = 0.0f64;
    for (k, &ri) in order.iter().enumerate() {
        // Weather: a slowly varying humidity with a day-to-day random walk.
        ar = 0.6 * ar + 1.9 * rng.normal();
        let h = rnd((9.0 + ar + 0.8 * rng.normal()).clamp(4.0, 14.0), 1);
        put_setting(&mut e, ri, hu, Value::Num(h));
        let t = coded(num(&e, ri, ti), 130.0, 170.0);
        let f = coded(num(&e, ri, fr), 4.0, 10.0);
        let g = coded(num(&e, ri, af), 400.0, 600.0);
        let s = coded(num(&e, ri, cs), 15.0, 30.0);
        let hc = coded(h, 4.0, 14.0);
        let tre = if text(&e, ri, ct) == "Trehalose" { 1.0 } else { -1.0 };
        let asp = coded(num(&e, ri, ar_), 70.0, 100.0);
        let tout = 62.0 + 10.0 * t - 7.0 * f - 1.5 * g - 2.0 * asp + 1.2 * hc + 0.8 * rng.normal();
        let oc = (tout - 62.0) / 8.0;
        let loss = 0.62 + 0.40 * oc + 0.10 * oc * oc - 0.16 * s - 0.14 * tre + 0.05 * hc - 0.04 * f + 0.04 * rng.normal();
        let moist = 4.0 - 0.75 * oc + 0.45 * f + 0.20 * s + 0.35 * hc + 0.25 * hc * t - 0.25 * asp + 0.10 * tre + 0.08 * rng.normal();
        let yld = 58.0 + 5.0 * t - 4.5 * f + 3.0 * g + 2.5 * s + 2.5 * asp + 3.0 * tre - 2.5 * hc - 3.0 * t * t + 1.2 * rng.normal();
        put(&mut e, ri, y_o, rnd(tout, 1));
        put(&mut e, ri, y_v, rnd(loss.max(0.05), 2));
        put(&mut e, ri, y_m, rnd(moist.max(0.8), 2));
        put(&mut e, ri, y_y, rnd(yld.clamp(10.0, 92.0), 1));
        done(&mut e, ri);
        note(&mut e, ri, &format!("Batch SD-{:02}, inlet air humidity read at the start", k + 1));
    }
    // The lost batch is a centre run: losing one run of a mirror pair of the
    // definitive screening design leaves its partner with leverage 1, so that
    // predicted R² is undefined for models with the carrier type.
    let ex = *order.iter().filter(|&&ri| e.project.runs[ri].point_type == "center").nth(1).expect("centre run");
    e.project.runs[ex].status = RunStatus::Excluded;
    append_note(&mut e, ex, "feed pump pulsed and the nozzle blocked for 6 min; batch not representative");
    let miss = order[2];
    e.project.runs[miss].responses.remove(&y_m);
    append_note(&mut e, miss, "Karl Fischer titrator drifting, moisture not reported");
    let (ex_no, miss_no) = (e.project.runs[ex].run_order, e.project.runs[miss].run_order);

    let mut formulas = Vec::new();
    for (r, name) in [(y_v, "viability loss"), (y_m, "moisture"), (y_y, "yield"), (y_o, "outlet temperature")] {
        let out = call(&mut e, "model.auto", json!({"response": r.to_string(), "env_interactions": true}));
        println!("   spray {name}: {} [{}]", out["formula"], out["transform"]);
        formulas.push(format!("{name}: {} (transform {})", out["formula"].as_str().unwrap(), out["transform"].as_str().unwrap()));
    }
    call(&mut e, "optimize.set", json!({"env": {hu.to_string(): {"mode": "fixed", "value": "8"}}}));
    project_set(
        &mut e,
        title,
        &format!(
            "{plan} \
\n\nSIMULATED DATA. The values in this file were generated by a simulation with random measurement error; no batch was dried. \
The simulation assumes that the outlet temperature follows the inlet temperature and falls with the feed rate, that viability loss grows with the outlet temperature (with some curvature) and falls with the carrier solids and with trehalose as the carrier, \
that moisture falls with the outlet temperature and rises with the feed rate, the solids and the humidity (with a humidity by inlet temperature interaction), and that yield peaks at a medium inlet temperature and falls with the feed rate and the humidity; a higher aspirator rate lowers the outlet temperature and the moisture and raises the yield, and trehalose gives a higher yield. \
The humidity varied between about 4 and 13 g/kg over the campaign. \
Run {ex_no} is excluded (blocked nozzle) and the moisture of run {miss_no} is missing (titrator drift). \
Models: automatic model and transform search (candidates ranked by predicted R², humidity interactions included): {}. \
The optimiser sets the humidity to 8 g/kg, the typical value in the laboratory.",
            formulas.join("; ")
        ),
    );
    let data = save(&mut e, dir, "bio-spray-drying-data.sdoe");
    vec![blank, data]
}

// ---------------------------------------------------------------------------
// 6. Set yoghurt fermentation: full factorial with centre points, milk protein recorded
// ---------------------------------------------------------------------------

fn yoghurt(dir: &Path) -> Vec<PathBuf> {
    let mut e = Engine::new();
    let title = "Set yoghurt fermentation";
    let plan = "Set-yoghurt process study in 500 mL cups filled from one vat per batch of runs. One run is one cup: starter culture, inoculation rate, incubation temperature and milk solids-non-fat are the factors; the protein content of each milk batch is \
measured (mid-infrared analyser) before inoculation and recorded as an environmental factor. \
Design: full factorial with 2 levels per factor and 3 centre points (the culture cycles through its levels; the incubation temperature of the centre points is 42 °C), in random order. \
Fermentation ends at pH 4.6; gel firmness (penetration test) and syneresis (whey separated by centrifuging) are \
measured after 24 h at 4 °C and acceptability by a consumer panel on a 9-point hedonic scale. A gel firmness of about 90 g is wanted; a softer yoghurt is judged thin, a firmer one pasty.";
    project_set(&mut e, title, plan);
    let cu = factor(&mut e, "Starter culture", "", Kind::Cat("Culture A (mild), Culture B (high EPS)"), "Controlled");
    let inn = factor(&mut e, "Inoculation rate", "% v/v", Kind::Cont(1.0, 3.0), "Controlled");
    let tm = factor(&mut e, "Incubation temperature", "°C", Kind::Cont(40.0, 44.0), "Controlled");
    let sn = factor(&mut e, "Milk solids-non-fat", "% w/w", Kind::Cont(9.0, 13.0), "Controlled");
    let pr = factor(&mut e, "Milk protein content", "% w/w", Kind::Cont(3.1, 3.7), "Environmental");
    let y_t = response(&mut e, "Time to pH 4.6", "min", "Minimize", Some(240.0), None, Some(420.0), 3.0);
    let y_g = response(&mut e, "Gel firmness", "g", "Target", Some(70.0), Some(90.0), Some(110.0), 3.0);
    let y_s = response(&mut e, "Syneresis", "% w/w", "Minimize", Some(1.0), None, Some(6.0), 4.0);
    let y_a = response(&mut e, "Acceptability", "1-9", "Maximize", Some(6.0), None, Some(8.0), 5.0);
    let pv = design(&mut e, "full_factorial", json!({"levels": 2, "center_points": 3}), 606);
    println!("yoghurt: {} runs", pv["runs"]);
    assert_blank(&e);
    let blank = save(&mut e, dir, "bio-yoghurt-fermentation-blank.sdoe");

    let order = run_order(&e);
    let mut rng = Rng::new(6606);
    let mut drift = 0.0f64;
    for (k, &ri) in order.iter().enumerate() {
        // Milk batch: the protein content changes with every fifth cup.
        if k % 5 == 0 {
            drift = 0.12 * rng.normal();
        }
        let p = rnd((3.4 + drift + 0.02 * rng.normal()).clamp(3.05, 3.75), 2);
        put_setting(&mut e, ri, pr, Value::Num(p));
        let cult = if text(&e, ri, cu).starts_with("Culture B") { 1.0 } else { -1.0 };
        let i = coded(num(&e, ri, inn), 1.0, 3.0);
        let t = coded(num(&e, ri, tm), 40.0, 44.0);
        let s = coded(num(&e, ri, sn), 9.0, 13.0);
        let pc = coded(p, 3.1, 3.7);
        let ln_t = (310.0f64).ln() - 0.10 * i - 0.22 * t + 0.05 * s - 0.04 * pc + 0.07 * cult + 0.03 * rng.normal();
        let gel = 88.0 + 7.0 * s + 11.0 * pc + 9.0 * cult - 3.0 * t + 4.0 * s * pc + 5.0 * cult * t + 3.0 * rng.normal();
        let syn = 3.6 - 0.8 * s - 0.9 * pc - 1.0 * cult + 0.3 * t + 0.35 * i * cult + 0.3 * rng.normal();
        let acc = 6.7 + 0.20 * s + 0.30 * cult + 0.15 * pc - 0.12 * i * cult - 0.25 * t * t - 0.20 * (syn - 3.6) + 0.15 * rng.normal();
        put(&mut e, ri, y_t, rnd(ln_t.exp(), 0));
        put(&mut e, ri, y_g, rnd(gel, 0));
        put(&mut e, ri, y_s, rnd(syn.max(0.5), 1));
        put(&mut e, ri, y_a, rnd(acc.clamp(1.0, 9.0), 1));
        done(&mut e, ri);
        note(&mut e, ri, &format!("Cup Y{:02}, milk batch {}", k + 1, k / 5 + 1));
    }
    let ex = order[12];
    e.project.runs[ex].status = RunStatus::Excluded;
    append_note(&mut e, ex, "incubator door left open for 40 min; temperature profile not valid");
    let miss = order[3];
    e.project.runs[miss].responses.remove(&y_s);
    append_note(&mut e, miss, "centrifuge tube broke; no syneresis value");
    let (ex_no, miss_no) = (e.project.runs[ex].run_order, e.project.runs[miss].run_order);

    let mut formulas = Vec::new();
    for r in [y_t, y_g, y_s, y_a] {
        let id = r.to_string();
        call(&mut e, "model.preset", json!({"response": id, "preset": "2fi"}));
        if r == y_t {
            call(&mut e, "model.set", json!({"response": id, "transform": "Ln"}));
        }
        let s = call(&mut e, "model.select", json!({"response": id, "method": "backward", "alpha": 0.10}));
        formulas.push(s["formula"].as_str().unwrap().to_string());
    }
    println!("   yoghurt models: {}", formulas.join(" | "));
    call(&mut e, "optimize.set", json!({"env": {pr.to_string(): {"mode": "fixed", "value": "3.4"}}}));
    project_set(
        &mut e,
        title,
        &format!(
            "{plan} \
\n\nSIMULATED DATA. The values in this file were generated by a simulation with random measurement error; no yoghurt was made. \
The simulation assumes that fermentation is faster at a high temperature and with more inoculum (log-normal scatter, analysed on the Ln scale), that the gel firmness rises with the solids, the protein content and the high-EPS culture (whose firmness gain grows with the temperature), \
that syneresis falls with all three, and that acceptability peaks at the middle incubation temperature (curvature, seen in the centre points) and is lowered by syneresis. \
The protein content of the milk varied between about 3.2 and 3.6 % w/w from batch to batch. \
Run {ex_no} is excluded (incubator door open) and the syneresis of run {miss_no} is missing. \
Models: all two-factor interactions with the milk protein as a main effect, reduced by backward elimination (alpha 0.10); time to pH 4.6 on the Ln scale. \
The optimiser holds the milk protein at 3.4 % w/w, the nominal value of the supplier."
        ),
    );
    let data = save(&mut e, dir, "bio-yoghurt-fermentation-data.sdoe");
    vec![blank, data]
}

// ---------------------------------------------------------------------------
// Verification
// ---------------------------------------------------------------------------

fn stat(fit: &Json, name: &str) -> String {
    fit["stats"].as_array().unwrap().iter().find(|s| s[0] == json!(name)).map(|s| s[1].as_str().unwrap().to_string()).unwrap_or_default()
}

/// Terms with p < 0.05 in the coefficient table.
fn significant(fit: &Json) -> Vec<String> {
    let rows = fit["coefficients"]["rows"].as_array().cloned().unwrap_or_default();
    rows.iter()
        .filter(|r| r[4].as_str().map(|p| p.trim_start_matches('<').trim().parse::<f64>().map(|v| v < 0.05).unwrap_or(false)).unwrap_or(false))
        .map(|r| r[0].as_str().unwrap().to_string())
        .filter(|l| l != "Intercept")
        .collect()
}

fn verify(path: &Path) -> bool {
    let mut ok = true;
    let text = std::fs::read_to_string(path).unwrap();
    let mut e = Engine::new();
    call(&mut e, "project.open", json!({"text": text}));
    let p = &e.project;
    let done_runs = p.runs.iter().filter(|r| r.status == RunStatus::Done).count();
    let excl = p.runs.iter().filter(|r| r.status == RunStatus::Excluded).count();
    println!("\n== {} ==", path.file_name().unwrap().to_string_lossy());
    println!("   {}", p.title);
    println!("   design: {}", p.design.as_ref().map(|d| d.method.clone()).unwrap_or_else(|| "none".into()));
    println!("   runs: {} ({} done, {} excluded)", p.runs.len(), done_runs, excl);
    let roles: Vec<String> = p.factors.iter().map(|f| format!("{}={}({})", f.symbol, f.name, f.role.label())).collect();
    println!("   factors: {}", roles.join(", "));
    if done_runs == 0 {
        let has_values = p.runs.iter().any(|r| !r.responses.is_empty() || r.status != RunStatus::Planned);
        if has_values || !p.models.is_empty() {
            println!("   CHECK FAILED: blank file holds values or models");
            return false;
        }
        println!("   blank: no values, no models");
        return ok;
    }
    let responses = call(&mut e, "responses.list", json!({}));
    for r in responses.as_array().unwrap() {
        let rid = r["id"].as_str().unwrap().to_string();
        let name = r["name"].as_str().unwrap().to_string();
        let out: Json = serde_json::from_str(&e.call("analysis.fit", &json!({"response": rid}).to_string())).unwrap();
        if out["ok"] != json!(true) {
            println!("   [{name}] FIT ERROR: {}", out["error"]);
            ok = false;
            continue;
        }
        let fit = &out["result"];
        println!(
            "   [{name}] {} [{}]  R²={} adjR²={} predR²={}  sig: {}",
            fit["formula"].as_str().unwrap(),
            fit["transform"],
            stat(fit, "R²"),
            stat(fit, "Adjusted R²"),
            stat(fit, "Predicted R²"),
            significant(fit).join(" ")
        );
        for w in fit["warnings"].as_array().unwrap() {
            println!("        warning: {}", w.as_str().unwrap());
        }
    }
    let out: Json = serde_json::from_str(&e.call("optimize.run", "{}")).unwrap();
    match out["ok"].as_bool() {
        Some(true) => println!("   optimize: best d={}", out["result"]["solutions"][0]["d"]),
        _ => println!("   optimize error: {}", out["error"]),
    }
    let out: Json = serde_json::from_str(&e.call("export.report", "{}")).unwrap();
    if out["ok"] != json!(true) {
        println!("   report error: {}", out["error"]);
        ok = false;
    }
    ok
}

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("examples");
    std::fs::create_dir_all(&dir).expect("create examples directory");
    let mut files = Vec::new();
    files.extend(tablet(&dir));
    files.extend(micropropagation(&dir));
    files.extend(bread(&dir));
    files.extend(hplc(&dir));
    files.extend(spray(&dir));
    files.extend(yoghurt(&dir));
    let mut ok = true;
    for f in &files {
        ok &= verify(f);
    }
    println!("\n{}", if ok { "ALL CHECKS PASSED" } else { "SOME CHECKS FAILED" });
}
