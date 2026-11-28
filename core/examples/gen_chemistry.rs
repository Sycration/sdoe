//! Generates paired (blank and data) example projects for chemistry and
//! process engineering: a cooling crystallisation, an emulsion polymerisation,
//! an esterification, a hydrogenation screening and a solvent recovery column.
//!
//! Run with `cargo run --release -p sdoe-core --example gen_chemistry`. The
//! program writes `examples/chem-<slug>-blank.sdoe` and
//! `examples/chem-<slug>-data.sdoe` at the workspace root, then reloads every
//! file in a fresh engine and runs the analyses as a check.
//!
//! The simulated responses come from fixed underlying models in coded units
//! plus measurement noise; all random numbers come from fixed seeds, so the
//! output is identical on every run.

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

/// Adds a factor through the factors sheet and returns its id.
/// `kind` is Continuous, Discrete or Categorical; `range` applies to continuous
/// factors, `levels` to discrete and categorical ones.
fn factor(e: &mut Engine, name: &str, units: &str, kind: &str, role: &str, range: Option<(f64, f64)>, levels: Option<&str>) -> u64 {
    let row = e.project.factors.len();
    set(e, "factors", row, 1, name);
    set(e, "factors", row, 2, units);
    set(e, "factors", row, 3, kind);
    set(e, "factors", row, 4, role);
    if let Some((lo, hi)) = range {
        // The new range has to stay valid after each single edit.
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

/// Adds a response through the responses sheet and returns its id.
#[allow(clippy::too_many_arguments)]
fn response(e: &mut Engine, name: &str, units: &str, goal: &str, lower: &str, target: &str, upper: &str, importance: f64) -> u64 {
    let row = e.project.responses.len();
    set(e, "responses", row, 0, name);
    set(e, "responses", row, 1, units);
    set(e, "responses", row, 2, goal);
    set(e, "responses", row, 3, lower);
    set(e, "responses", row, 4, target);
    set(e, "responses", row, 5, upper);
    set(e, "responses", row, 7, &importance.to_string());
    e.project.responses[row].id
}

fn rnd(x: f64, decimals: i32) -> f64 {
    let m = 10f64.powi(decimals);
    let r = (x * m).round() / m;
    if r == 0.0 { 0.0 } else { r }
}

fn num(e: &Engine, ri: usize, id: u64) -> f64 {
    e.project.runs[ri].settings[&id].as_num().expect("numeric setting")
}

fn text(e: &Engine, ri: usize, id: u64) -> String {
    match &e.project.runs[ri].settings[&id] {
        Value::Text(t) => t.clone(),
        Value::Num(x) => x.to_string(),
    }
}

/// Coded value of a numeric setting: -1 at the low end of the range, +1 at the high end.
fn coded(e: &Engine, ri: usize, id: u64) -> f64 {
    let f = e.project.factors.iter().find(|f| f.id == id).unwrap();
    let (lo, hi) = f.range();
    (num(e, ri, id) - (lo + hi) / 2.0) / ((hi - lo) / 2.0)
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

/// Previews a design, applies it, and rounds the numeric settings to 6 decimals.
fn design(e: &mut Engine, method: &str, options: Json, randomize: bool, seed: u64) -> Json {
    let pv = call(e, "design.preview", json!({"method": method, "options": options}));
    call(e, "design.apply", json!({"mode": "replace", "randomize": randomize, "seed": seed}));
    for run in e.project.runs.iter_mut() {
        for v in run.settings.values_mut() {
            if let Value::Num(x) = v {
                *x = rnd(*x, 6);
            }
        }
    }
    pv
}

/// Rounds the designed values of a continuous factor to a practical setting precision.
fn round_settings(e: &mut Engine, fid: u64, decimals: i32) {
    for run in e.project.runs.iter_mut() {
        if let Some(Value::Num(x)) = run.settings.get(&fid).cloned() {
            run.settings.insert(fid, Value::Num(rnd(x, decimals)));
        }
    }
}

/// Asserts that a blank project holds no data, models or optimiser settings.
fn assert_blank(e: &Engine) {
    assert!(e.project.runs.iter().all(|r| r.status == RunStatus::Planned && r.responses.is_empty()));
    assert!(e.project.models.is_empty());
}

/// Slowly drifting measured quantity: first-order autocorrelated noise.
struct Drift {
    rng: Rng,
    state: f64,
}

impl Drift {
    fn new(seed: u64) -> Drift {
        Drift { rng: Rng::new(seed), state: 0.0 }
    }
    /// Next autocorrelated noise value with stationary standard deviation `sd`.
    fn next(&mut self, phi: f64, sd: f64) -> f64 {
        self.state = phi * self.state + (1.0 - phi * phi).sqrt() * sd * self.rng.normal();
        self.state
    }
}

// ---------------------------------------------------------------------------
// 1. Cooling crystallisation: D-optimal design planned around raw-material lots
// ---------------------------------------------------------------------------

fn crystallisation(dir: &Path) -> Vec<PathBuf> {
    let mut e = Engine::new();
    let title = "API cooling crystallisation: particle size and filtration";
    let notes = "Seeded cooling crystallisation of an active pharmaceutical ingredient from ethanol/water in a 5 L \
reactor, from 65 °C to 5 °C. Each run is one batch. Cooling rate, seed loading and the agitator speed setting (1-5 on the drive controller) \
are studied with a D-optimal design for a quadratic model. Four lots of crude material are available, each enough for \
six batches; the lot cannot be chosen freely, so it is an environmental factor whose schedule was entered before the \
design was generated, and the runs are randomised within each lot. \
D50 is measured by laser diffraction on the wet cake, isolated yield gravimetrically after drying, and filtration \
time as the time to deliquor the slurry on a 10 cm pressure filter at 1 bar. \
Goal: a D50 of 180 µm with a high yield and a short filtration time.";
    project_set(&mut e, title, notes);
    let fr = factor(&mut e, "Cooling rate", "K/h", "Continuous", "Controlled", Some((5.0, 30.0)), None);
    let fs = factor(&mut e, "Seed loading", "% w/w", "Continuous", "Controlled", Some((0.5, 2.5)), None);
    let fa = factor(&mut e, "Agitator setting", "", "Discrete", "Controlled", None, Some("1, 2, 3, 4, 5"));
    let lots = ["L24-031", "L24-044", "L24-058", "L24-071"];
    let flot = factor(&mut e, "Crude lot", "", "Categorical", "Environmental", None, Some(&lots.join(", ")));
    let rd = response(&mut e, "D50", "µm", "Target", "140", "180", "220", 5.0);
    let ry = response(&mut e, "Isolated yield", "%", "Maximize", "84", "", "92", 3.0);
    let rf = response(&mut e, "Filtration time", "min", "Minimize", "12", "", "40", 2.0);
    let schedule: Vec<&str> = lots.iter().flat_map(|l| std::iter::repeat_n(*l, 6)).collect();
    design(
        &mut e,
        "optimal",
        json!({
            "criterion": "D", "model": "quadratic", "runs": 24, "starts": 30, "seed": 12,
            format!("env_{flot}"): schedule.join(", "),
        }),
        false,
        1,
    );
    round_settings(&mut e, fr, 1);
    round_settings(&mut e, fs, 2);
    // Random order within each lot; lots in delivery order.
    let mut rng = Rng::new(611);
    let mut order: Vec<usize> = Vec::new();
    for l in lots {
        let mut idx: Vec<usize> = (0..e.project.runs.len()).filter(|&i| text(&e, i, flot) == l).collect();
        rng.shuffle(&mut idx);
        order.extend(idx);
    }
    for (k, &i) in order.iter().enumerate() {
        e.project.runs[i].run_order = k as u32 + 1;
    }
    e.project.runs.sort_by_key(|r| r.run_order);
    assert_blank(&e);
    let blank = save(&mut e, dir, "chem-crystallisation-optimal-blank.sdoe");

    let lot_d50 = [6.0, -3.0, -14.0, 9.0];
    let lot_yield = [0.4, -0.9, 0.1, 0.5];
    let mut rng = Rng::new(808);
    for i in 0..e.project.runs.len() {
        let li = lots.iter().position(|l| *l == text(&e, i, flot)).unwrap();
        let (a, b) = (coded(&e, i, fr), coded(&e, i, fs));
        let c = (num(&e, i, fa) - 3.0) / 2.0;
        let d50 = 182.0 - 26.0 * a - 14.0 * b - 9.0 * c - 6.0 * c * c + 7.0 * a * b + 5.0 * a * a + lot_d50[li] + 5.0 * rng.normal();
        let yld = 88.6 - 0.9 * a + 0.5 * b + 0.3 * c + lot_yield[li] + 0.45 * rng.normal();
        let filt = 21.0 * (180.0 / d50).powf(1.7) * (0.07 * rng.normal()).exp();
        let run = &mut e.project.runs[i];
        run.responses.insert(rd, rnd(d50, 0));
        run.responses.insert(ry, rnd(yld, 1));
        run.responses.insert(rf, rnd(filt * 2.0, 0) / 2.0);
        run.status = RunStatus::Done;
        run.note = format!("Lot {}, batch {}", lots[li], i % 6 + 1);
    }
    let run = &mut e.project.runs[10];
    run.responses.remove(&rf);
    run.note = "Filter cloth replaced during deliquoring; filtration time not comparable.".into();
    let run = &mut e.project.runs[19];
    run.status = RunStatus::Excluded;
    // Uncontrolled primary nucleation results in fine crystals and slow filtration.
    run.responses.insert(rd, 104.0);
    run.responses.insert(rf, 52.5);
    run.note = "Seed slurry added 4 K below the planned seeding point (spontaneous nucleation observed).".into();
    let (ex_order, miss_order) = (e.project.runs[19].run_order, e.project.runs[10].run_order);

    for id in [rd, ry] {
        call(&mut e, "model.preset", json!({"response": id.to_string(), "preset": "quadratic"}));
    }
    let auto = call(&mut e, "model.auto", json!({"response": rf.to_string()}));
    println!("   crystallisation filtration time: auto transform {}", auto["transform"]);
    let notes = format!(
        "{notes}\n\nSIMULATED DATA. The values in this file were generated by a simulation with random measurement error; no batch was crystallised. \
The simulation assumes that fast cooling and a high seed loading give smaller crystals, that the agitator has an optimum at the middle setting, \
that the lots differ by up to 14 µm in D50 and about 1 % in yield, and that filtration time rises steeply as D50 falls. \
Run {ex_order} was excluded (seeded too late, spontaneous nucleation) and the filtration time of run {miss_order} is missing. \
Models: quadratic in the three controlled factors plus the lot for D50 and yield; for filtration time the automatic model search chose the transform {} with the model {}. \
Cooling rate, seed loading and agitator setting all lower D50; the lot term is significant for D50.",
        auto["transform"].as_str().unwrap_or("None"),
        auto["formula"].as_str().unwrap_or("")
    );
    project_set(&mut e, title, &notes);
    let data = save(&mut e, dir, "chem-crystallisation-optimal-data.sdoe");
    vec![blank, data]
}

// ---------------------------------------------------------------------------
// 2. Emulsion polymerisation: I-optimal design for a quadratic model
// ---------------------------------------------------------------------------

fn emulsion(dir: &Path) -> Vec<PathBuf> {
    let mut e = Engine::new();
    let title = "Acrylic latex by emulsion polymerisation: process window";
    let notes = "Process window study for a semi-batch emulsion copolymerisation of butyl acrylate and methyl \
methacrylate (about 50 % solids) in a 3 L reactor. Each run is one batch. Initiator and surfactant levels, monomer feed time and reaction \
temperature are varied in an I-optimal design of 24 batches for a quadratic model (the I criterion gives the best prediction over the whole region), \
in randomised order. Before each batch, the MEHQ inhibitor content of the monomer charge (HPLC) and the cooling water supply \
temperature are measured; they cannot be set, so they are recorded in the environmental columns of each run. \
After the batch, measure the Z-average particle size by dynamic light \
scattering, the Brookfield viscosity at 25 °C, the coagulum retained on a 100 µm sieve, and residual monomer by \
headspace GC. Goal: a particle size near 150 nm with low coagulum and residual monomer and a viscosity from 200 to 800 mPa·s.";
    project_set(&mut e, title, notes);
    let fi = factor(&mut e, "Initiator (APS)", "wt% on monomer", "Continuous", "Controlled", Some((0.2, 0.6)), None);
    let fsu = factor(&mut e, "Surfactant (SDS)", "wt% on monomer", "Continuous", "Controlled", Some((0.5, 2.0)), None);
    let ff = factor(&mut e, "Monomer feed time", "min", "Continuous", "Controlled", Some((120.0, 240.0)), None);
    let ft = factor(&mut e, "Reaction temperature", "°C", "Continuous", "Controlled", Some((75.0, 85.0)), None);
    let fm = factor(&mut e, "MEHQ in monomer", "ppm", "Continuous", "Environmental", Some((5.0, 30.0)), None);
    let fw = factor(&mut e, "Cooling water", "°C", "Continuous", "Environmental", Some((8.0, 25.0)), None);
    let rs = response(&mut e, "Particle size Z-avg", "nm", "Target", "130", "150", "170", 5.0);
    let rv = response(&mut e, "Viscosity", "mPa·s", "In range", "200", "", "800", 3.0);
    let rc = response(&mut e, "Coagulum", "% on solids", "Minimize", "0.02", "", "0.5", 4.0);
    let rr = response(&mut e, "Residual monomer", "ppm", "Minimize", "200", "", "1500", 3.0);
    let pv = design(&mut e, "optimal", json!({"criterion": "I", "model": "quadratic", "runs": 24, "starts": 40, "seed": 33}), true, 3301);
    println!("Emulsion I-optimal: {} runs, model {}", pv["runs"], pv["model"]);
    round_settings(&mut e, fi, 3);
    round_settings(&mut e, fsu, 2);
    round_settings(&mut e, ff, 0);
    round_settings(&mut e, ft, 1);
    assert_blank(&e);
    let blank = save(&mut e, dir, "chem-emulsion-polymerisation-blank.sdoe");

    let mut rng = Rng::new(4411);
    let mut drift = Drift::new(19);
    let n = e.project.runs.len();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| e.project.runs[i].run_order);
    for (pos, &i) in order.iter().enumerate() {
        // Monomer drum 2 (more inhibitor) is used from the 13th batch on; the cooling water follows the season.
        let mehq = rnd(if pos < 12 { 11.0 } else { 23.0 } + 3.0 * rng.normal(), 0).clamp(5.0, 30.0);
        let water = rnd((16.0 + 7.0 * (pos as f64 / n as f64 * 3.0).sin() + drift.next(0.5, 1.2)).clamp(8.0, 25.0), 1);
        let (a, s, f, t) = (coded(&e, i, fi), coded(&e, i, fsu), coded(&e, i, ff), coded(&e, i, ft));
        let m = (mehq - 17.5) / 12.5;
        let w = (water - 16.5) / 8.5;
        let size = 150.0 - 4.5 * a - 17.0 * s + 6.0 * f - 3.0 * t + 4.0 * s * s + 3.0 * a * f + 2.5 * m + 1.5 * s * f + 2.5 * rng.normal();
        let ln_visc = (430.0f64).ln() + 0.30 * s - 0.20 * a + 0.12 * f - 0.10 * t + 0.10 * s * s + 0.04 * rng.normal();
        let ln_coag = (0.14f64).ln() - 0.55 * s + 0.35 * a + 0.20 * t - 0.25 * f + 0.22 * w + 0.20 * s * s + 0.12 * rng.normal();
        let ln_res = (650.0f64).ln() - 0.35 * a - 0.22 * t + 0.28 * f + 0.14 * m + 0.10 * a * a + 0.07 * rng.normal();
        let run = &mut e.project.runs[i];
        run.settings.insert(fm, Value::Num(mehq));
        run.settings.insert(fw, Value::Num(water));
        run.responses.insert(rs, rnd(size, 0));
        run.responses.insert(rv, rnd(ln_visc.exp(), 0));
        run.responses.insert(rc, rnd(ln_coag.exp(), 3));
        run.responses.insert(rr, rnd(ln_res.exp(), 0));
        run.status = RunStatus::Done;
        run.note = format!("Batch {}, monomer drum {}", pos + 1, if pos < 12 { 1 } else { 2 });
    }
    let miss = order[7];
    e.project.runs[miss].responses.remove(&rc);
    e.project.runs[miss].note = format!("{}; sieve torn during the coagulum filtration, no coagulum value", e.project.runs[miss].note);
    let ex = order[16];
    e.project.runs[ex].status = RunStatus::Excluded;
    e.project.runs[ex].note = format!("{}; feed pump stalled for 15 min, monomer feed interrupted", e.project.runs[ex].note);

    // Models: quadratic with environment interactions, reduced by stepwise AICc.
    let mut formulas = Vec::new();
    for (id, tr) in [(rs, "None"), (rv, "Ln"), (rc, "Ln"), (rr, "Ln")] {
        let rid = id.to_string();
        call(&mut e, "model.preset", json!({"response": rid, "preset": "quadratic", "env_interactions": true}));
        if tr != "None" {
            call(&mut e, "model.set", json!({"response": rid, "transform": tr}));
        }
        let sel = call(&mut e, "model.select", json!({"response": rid, "method": "aicc"}));
        formulas.push(sel["formula"].as_str().unwrap_or("").to_string());
    }
    let notes = format!(
        "{notes}\n\nSIMULATED DATA. The values in this file were generated by a simulation with random measurement error; no latex was made. \
The simulation assumes that more surfactant gives smaller particles, lower coagulum and a higher viscosity, that more initiator and a higher temperature shorten the reaction and lower the residual monomer \
(a higher initiator level also raises the coagulum), and that a long feed time gives larger particles and more residual monomer. \
The MEHQ content (monomer drum 2 from batch 13 on contains more inhibitor) raises the particle size and the residual monomer slightly, and warmer cooling water raises the coagulum. \
Batch {} was excluded (feed pump stall) and the coagulum of batch {} is missing. \
Models: quadratic terms with the two environmental factors as main effects and as interactions with the controlled factors, reduced by stepwise selection on AICc; \
viscosity, coagulum and residual monomer are modelled on the Ln scale. Selected models: size {}; viscosity {}; coagulum {}; residual monomer {}.",
        e.project.runs[ex].run_order,
        e.project.runs[miss].run_order,
        formulas[0],
        formulas[1],
        formulas[2],
        formulas[3]
    );
    project_set(&mut e, title, &notes);
    let data = save(&mut e, dir, "chem-emulsion-polymerisation-data.sdoe");
    vec![blank, data]
}

// ---------------------------------------------------------------------------
// 3. Esterification: three-level full factorial with measured feedstock water
// ---------------------------------------------------------------------------

fn esterification(dir: &Path) -> Vec<PathBuf> {
    let mut e = Engine::new();
    let title = "Esterification of oleic acid: three-level factorial";
    let notes = "Batch esterification of oleic acid with 2-ethylhexanol in toluene with p-toluenesulfonic acid as catalyst and \
azeotropic water removal (Dean-Stark trap). Each run is one batch in a 2 L jacketed reactor. Jacket temperature, reaction time and catalyst loading are studied with a \
three-level full factorial design (27 batches, no replicates and no centre points, since the middle level of each factor is part of the design), run in random order. \
The three levels allow the curvature of each factor to be estimated. \
The water content of the oleic acid feedstock is not controlled; it is measured by Karl Fischer titration before each \
batch and recorded as an environmental factor. A new feedstock drum was opened partway through the campaign. \
Ester yield is determined by GC against an internal standard, the bis(2-ethylhexyl) ether by-product as GC area %, \
and the colour of the crude product on the platinum-cobalt (APHA) scale.";
    project_set(&mut e, title, notes);
    let ft = factor(&mut e, "Temperature", "°C", "Continuous", "Controlled", Some((80.0, 100.0)), None);
    let fb = factor(&mut e, "Reaction time", "h", "Continuous", "Controlled", Some((2.0, 6.0)), None);
    let fc = factor(&mut e, "Catalyst loading", "mol%", "Continuous", "Controlled", Some((0.6, 1.8)), None);
    let fw = factor(&mut e, "Feedstock water", "% w/w", "Continuous", "Environmental", Some((0.05, 0.35)), None);
    let ry = response(&mut e, "Ester yield", "%", "Maximize", "85", "", "97", 5.0);
    let ri = response(&mut e, "Ether impurity", "area %", "Minimize", "0.15", "", "0.8", 3.0);
    let rc = response(&mut e, "Colour", "Pt-Co", "Minimize", "20", "", "70", 2.0);
    let pv = design(&mut e, "full_factorial", json!({"levels": 3, "replicates": 1, "center_points": 0}), true, 4107);
    println!("Esterification full factorial: {} runs", pv["runs"]);
    assert_blank(&e);
    let blank = save(&mut e, dir, "chem-esterification-factorial-blank.sdoe");

    let mut rng = Rng::new(9001);
    let mut drift = Drift::new(77);
    let n = e.project.runs.len();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| e.project.runs[i].run_order);
    for (pos, &i) in order.iter().enumerate() {
        // Water content increases with moisture uptake after the drum is opened; drum 2 is used from batch 15 on.
        let (base, k) = if pos < 14 { (0.10, pos as f64) } else { (0.08, (pos - 14) as f64) };
        let water = rnd((base + 0.017 * k + drift.next(0.6, 0.015)).max(0.04), 2);
        let (a, b, c) = (coded(&e, i, ft), coded(&e, i, fb), coded(&e, i, fc));
        let w = (water - 0.20) / 0.15;
        let yield_ = 92.0 + 2.1 * a + 1.7 * b + 1.3 * c - 1.6 * a * a - 1.0 * b * b - 0.8 * c * c - 0.9 * a * b - 2.8 * w + 1.4 * b * w
            + 0.55 * rng.normal();
        let ln_imp = (0.32f64).ln() + 0.42 * a + 0.30 * c + 0.08 * b + 0.12 * a * c + 0.07 * rng.normal();
        let colour = 34.0 + 11.0 * a + 5.0 * b + 3.5 * a * b + 4.5 * a * a + 2.0 * c + 2.5 * rng.normal();
        let run = &mut e.project.runs[i];
        run.settings.insert(fw, Value::Num(water));
        run.responses.insert(ry, rnd(yield_.min(99.6), 1));
        run.responses.insert(ri, rnd(ln_imp.exp(), 2));
        run.responses.insert(rc, rnd(colour.max(5.0), 0));
        run.status = RunStatus::Done;
        run.note = format!("Batch {}, feedstock drum {}", pos + 1, if pos < 14 { 1 } else { 2 });
    }
    // A failed GC injection and one spoiled batch.
    let miss = order[6];
    e.project.runs[miss].responses.remove(&ri);
    e.project.runs[miss].note = format!("{}; second GC injection failed, ether impurity not reported", e.project.runs[miss].note);
    let ex = order[17];
    e.project.runs[ex].status = RunStatus::Excluded;
    e.project.runs[ex].responses.insert(ry, 78.4);
    e.project.runs[ex].note = format!("{}; Dean-Stark trap overflowed after 40 min, separated water ran back into the flask", e.project.runs[ex].note);

    // Models: quadratic, the term B*C removed (no effect in the simulation).
    for id in [ry, ri, rc] {
        let rid = id.to_string();
        call(&mut e, "model.preset", json!({"response": rid, "preset": "quadratic"}));
        if id == ri {
            call(&mut e, "model.set", json!({"response": rid, "transform": "Ln"}));
        }
        let before = call(&mut e, "analysis.fit", json!({"response": rid}));
        for row in before["coefficients"]["rows"].as_array().unwrap() {
            let cells = row.as_array().unwrap();
            if cells[0].as_str().unwrap().contains("B*C") {
                println!("   Esterification B*C before removal: {row}");
            }
        }
        call(&mut e, "model.remove_term", json!({"response": rid, "term": "B*C"}));
    }
    let notes = format!(
        "{notes}\n\nSIMULATED DATA. The values in this file were generated by a simulation with random measurement error; no batch was run. \
The simulation assumes that yield rises with temperature, time and catalyst loading with diminishing returns (a quadratic loss at the high end), \
that feedstock water lowers the yield, and more so for short batches (a time by water interaction). The ether impurity (Ln scale) grows with temperature and catalyst loading; colour rises with temperature and time. \
The water content rose from about 0.10 % w/w after each drum was opened (drum 2 from batch 15). \
Batch {} was excluded (Dean-Stark overflow) and the ether impurity of batch {} is missing. \
Models: the full quadratic model in the three controlled factors plus the water, with the interaction of time and catalyst loading (B*C) removed because it has no effect; the ether impurity is modelled on the Ln scale.",
        e.project.runs[ex].run_order,
        e.project.runs[miss].run_order
    );
    project_set(&mut e, title, &notes);
    let data = save(&mut e, dir, "chem-esterification-factorial-data.sdoe");
    vec![blank, data]
}

// ---------------------------------------------------------------------------
// 4. Hydrogenation screening: Plackett-Burman design
// ---------------------------------------------------------------------------

fn hydrogenation(dir: &Path) -> Vec<PathBuf> {
    let mut e = Engine::new();
    let title = "Nitro group hydrogenation: screening of eight variables";
    let notes = "Screening study for the hydrogenation of 4-chloro-2-nitrotoluene to the corresponding aniline in a \
parallel pressure reactor block. Each run is one reactor of the block. Eight process variables are screened with a Plackett-Burman design of 12 runs (the smallest design for eight factors) \
without centre points, in randomised order: catalyst (Pd/C or Pt/C) and solvent (methanol or ethyl acetate) with two levels each, \
hydrogen pressure, temperature, catalyst loading, agitation, substrate concentration and reaction time. \
Conversion is measured by HPLC at the end of the run; the hydrodechlorinated by-product (o-toluidine) is reported as HPLC area %, \
since it is difficult to purge downstream. The aim is to identify the few variables with a large effect on conversion and \
dechlorination before a response surface study; only main effects can be estimated.";
    project_set(&mut e, title, notes);
    let fcat = factor(&mut e, "Catalyst", "", "Categorical", "Controlled", None, Some("Pd/C, Pt/C"));
    let fsol = factor(&mut e, "Solvent", "", "Categorical", "Controlled", None, Some("MeOH, EtOAc"));
    let fp = factor(&mut e, "H2 pressure", "bar", "Continuous", "Controlled", Some((2.0, 8.0)), None);
    let ft = factor(&mut e, "Temperature", "°C", "Continuous", "Controlled", Some((25.0, 55.0)), None);
    let fl = factor(&mut e, "Catalyst loading", "wt%", "Continuous", "Controlled", Some((2.0, 6.0)), None);
    let _fa = factor(&mut e, "Agitation", "rpm", "Continuous", "Controlled", Some((600.0, 1200.0)), None);
    let _fs = factor(&mut e, "Substrate concentration", "mol/L", "Continuous", "Controlled", Some((0.2, 0.6)), None);
    let fh = factor(&mut e, "Reaction time", "h", "Continuous", "Controlled", Some((2.0, 6.0)), None);
    let rconv = response(&mut e, "Conversion", "%", "Maximize", "90", "", "99.5", 4.0);
    let rdes = response(&mut e, "Des-chloro impurity", "area %", "Minimize", "0.05", "", "0.5", 5.0);
    let pv = design(&mut e, "plackett_burman", json!({"runs": 0, "center_points": 0}), true, 2219);
    println!("Hydrogenation Plackett-Burman: {} runs", pv["runs"]);
    assert_blank(&e);
    let blank = save(&mut e, dir, "chem-hydrogenation-screening-blank.sdoe");

    let mut rng = Rng::new(5150);
    let n = e.project.runs.len();
    for i in 0..n {
        let pd = if text(&e, i, fcat) == "Pd/C" { 1.0 } else { -1.0 };
        let etoac = if text(&e, i, fsol) == "EtOAc" { 1.0 } else { -1.0 };
        let (p, t, l, h) = (coded(&e, i, fp), coded(&e, i, ft), coded(&e, i, fl), coded(&e, i, fh));
        let conv = 92.0 + 3.0 * p + 2.4 * l + 1.5 * pd + 1.6 * h - 0.8 * etoac + 0.5 * rng.normal();
        let ln_des = (0.14f64).ln() + 0.50 * pd + 0.32 * t + 0.14 * h + 0.07 * rng.normal();
        let run = &mut e.project.runs[i];
        run.responses.insert(rconv, rnd(conv.min(99.9), 1));
        run.responses.insert(rdes, rnd(ln_des.exp(), 2));
        run.status = RunStatus::Done;
        run.note = format!("Reactor {} of the block", i % 12 + 1);
    }
    let miss = 9;
    e.project.runs[miss].responses.remove(&rdes);
    e.project.runs[miss].note = format!("{}; des-chloro peak co-eluted with a solvent impurity, not quantified", e.project.runs[miss].note);
    let ex = 4;
    e.project.runs[ex].status = RunStatus::Excluded;
    e.project.runs[ex].responses.insert(rconv, 61.0);
    e.project.runs[ex].note = format!("{}; hydrogen supply to the reactor leaked (pressure fell by 2 bar), run discarded", e.project.runs[ex].note);

    let mut formulas = Vec::new();
    for (id, tr) in [(rconv, "None"), (rdes, "Ln")] {
        let rid = id.to_string();
        call(&mut e, "model.preset", json!({"response": rid, "preset": "linear"}));
        if tr != "None" {
            call(&mut e, "model.set", json!({"response": rid, "transform": tr}));
        }
        let sel = call(&mut e, "model.select", json!({"response": rid, "method": "backward"}));
        formulas.push(sel["formula"].as_str().unwrap_or("").to_string());
    }
    let notes = format!(
        "{notes}\n\nSIMULATED DATA. The values in this file were generated by a simulation with random measurement error; no reactor was run. \
The simulation assumes that conversion rises with hydrogen pressure, catalyst loading, reaction time and (slightly) with Pd/C, \
and that the dechlorination (Ln scale) is higher with Pd/C than with Pt/C, rises with temperature and with reaction time. Agitation and substrate concentration have no effect. \
Run {} was excluded (hydrogen leak) and the des-chloro value of run {} is missing. \
Models: the linear model in all eight factors reduced by backward elimination at the default alpha; des-chloro impurity on the Ln scale. \
Selected models: conversion {}; des-chloro impurity {}. Next step: a response surface study of the retained factors.",
        e.project.runs[ex].run_order,
        e.project.runs[miss].run_order,
        formulas[0],
        formulas[1]
    );
    project_set(&mut e, title, &notes);
    let data = save(&mut e, dir, "chem-hydrogenation-screening-data.sdoe");
    vec![blank, data]
}

// ---------------------------------------------------------------------------
// 5. Solvent recovery column: spherical central composite design
// ---------------------------------------------------------------------------

fn distillation(dir: &Path) -> Vec<PathBuf> {
    let mut e = Engine::new();
    let title = "Solvent recovery column: operating window";
    let notes = "Study of a continuous tray column for the recovery of isopropanol (IPA) from aqueous \
process waste as the IPA-water azeotrope. Each run is one steady state of the column. Reflux ratio, reboiler steam rate, feed temperature and the feed tray are \
the operating variables, studied with a central composite design with a spherical axial distance and a full factorial core (the factor ranges are the factorial levels; the axial points go beyond them, to reflux ratios of 1 to 5, steam rates of 80 to 260 kg/h, feed temperatures of 40 to 100 °C and trays 6 to 26 of the 30-tray column); the cooling water inlet temperature and the IPA content of the feed vary with season and \
upstream production and are recorded as environmental factors at each steady state. \
Hold each setting until the column reaches steady state before sampling. \
Distillate IPA is measured by GC or density, IPA in the bottoms by headspace GC, specific steam use as steam mass \
per mass of recovered IPA, and the column pressure drop by the differential pressure transmitter. \
Goal: a distillate close to the azeotrope (up to 87.5 % w/w) with little IPA lost in the bottoms and a low steam use.";
    project_set(&mut e, title, notes);
    let fr = factor(&mut e, "Reflux ratio", "", "Continuous", "Controlled", Some((2.0, 4.0)), None);
    let fs = factor(&mut e, "Reboiler steam", "kg/h", "Continuous", "Controlled", Some((125.0, 215.0)), None);
    let ft = factor(&mut e, "Feed temperature", "°C", "Continuous", "Controlled", Some((55.0, 85.0)), None);
    let ftr = factor(&mut e, "Feed tray", "", "Continuous", "Controlled", Some((11.0, 21.0)), None);
    let fw = factor(&mut e, "Cooling water inlet", "°C", "Continuous", "Environmental", Some((10.0, 28.0)), None);
    let fi = factor(&mut e, "IPA in feed", "% w/w", "Continuous", "Environmental", Some((40.0, 70.0)), None);
    let rd = response(&mut e, "Distillate IPA", "% w/w", "Maximize", "85", "", "87.5", 5.0);
    let rb = response(&mut e, "IPA in bottoms", "ppm", "Minimize", "200", "", "2000", 4.0);
    let rst = response(&mut e, "Specific steam use", "kg/kg", "Minimize", "1.2", "", "2.5", 3.0);
    let rp = response(&mut e, "Column pressure drop", "mbar", "In range", "20", "", "60", 2.0);
    let pv = design(&mut e, "ccd", json!({"alpha": "spherical", "fraction": "full"}), true, 6118);
    println!("Column CCD (spherical, full): {} runs", pv["runs"]);
    for n in pv["notes"].as_array().unwrap() {
        println!("   note: {}", n.as_str().unwrap());
    }
    round_settings(&mut e, fr, 2);
    round_settings(&mut e, fs, 0);
    round_settings(&mut e, ft, 1);
    round_settings(&mut e, ftr, 0);
    assert_blank(&e);
    let blank = save(&mut e, dir, "chem-solvent-recovery-ccd-blank.sdoe");

    let mut rng = Rng::new(7722);
    let mut drift = Drift::new(5);
    let n = e.project.runs.len();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| e.project.runs[i].run_order);
    for (pos, &i) in order.iter().enumerate() {
        // Cooling water warms over the campaign; the feed composition changes with the upstream campaign.
        let water = rnd((16.0 + 8.0 * (pos as f64 / n as f64) + drift.next(0.7, 1.5)).clamp(10.0, 28.0), 1);
        let ipa = rnd((if pos < n / 2 { 52.0 } else { 60.0 } + 3.0 * rng.normal()).clamp(40.0, 70.0), 1);
        let (r, s, t, tr) = (coded(&e, i, fr), coded(&e, i, fs), coded(&e, i, ft), coded(&e, i, ftr));
        let w = (water - 19.0) / 9.0;
        let x = (ipa - 55.0) / 15.0;
        let dist = (86.4 + 0.40 * r + 0.22 * s - 0.12 * t + 0.08 * tr - 0.18 * r * r - 0.10 * s * s - 0.18 * w + 0.10 * x + 0.12 * rng.normal()).min(87.35);
        let ln_bot = (650.0f64).ln() - 0.42 * r - 0.34 * s + 0.16 * t - 0.12 * tr + 0.07 * r * r + 0.05 * s * s + 0.08 * r * s + 0.15 * w - 0.20 * x + 0.09 * rng.normal();
        let steam = 1.75 + 0.22 * r + 0.30 * s - 0.10 * t + 0.05 * w - 0.20 * x + 0.04 * s * s + 0.04 * rng.normal();
        let dp = 40.0 + 11.0 * s + 3.0 * r + 1.5 * w - 1.0 * tr + 1.5 * s * s + 1.4 * rng.normal();
        let run = &mut e.project.runs[i];
        run.settings.insert(fw, Value::Num(water));
        run.settings.insert(fi, Value::Num(ipa));
        run.responses.insert(rd, rnd(dist, 2));
        run.responses.insert(rb, rnd(ln_bot.exp(), 0));
        run.responses.insert(rst, rnd(steam, 2));
        run.responses.insert(rp, rnd(dp, 1));
        run.status = RunStatus::Done;
        run.note = format!("Steady state {}, hold time 3 h", pos + 1);
    }
    let miss = order[11];
    e.project.runs[miss].responses.remove(&rp);
    e.project.runs[miss].note = format!("{}; differential pressure transmitter out for calibration, no pressure drop", e.project.runs[miss].note);
    let ex = order[23];
    e.project.runs[ex].status = RunStatus::Excluded;
    e.project.runs[ex].note = format!("{}; feed pump tripped, column did not reach steady state before sampling", e.project.runs[ex].note);

    for id in [rd, rst, rp] {
        call(&mut e, "model.preset", json!({"response": id.to_string(), "preset": "quadratic"}));
    }
    let auto = call(&mut e, "model.auto", json!({"response": rb.to_string()}));
    println!("   column bottoms: auto transform {}", auto["transform"]);
    let notes = format!(
        "{notes}\n\nSIMULATED DATA. The values in this file were generated by a simulation with random measurement error; no steady state was run. \
The simulation assumes that more reflux and more steam raise the distillate purity towards the azeotrope (with diminishing returns) and lower the IPA in the bottoms, \
that steam use and pressure drop rise with the steam rate, and that warm cooling water and a lean feed make the separation harder. \
Steady state {} was excluded (feed pump trip) and the pressure drop of steady state {} is missing. \
Models: quadratic in the four operating variables plus the two environmental factors for distillate IPA, steam use and pressure drop; \
for the IPA in the bottoms the automatic model search chose the transform {} with the model {}.",
        e.project.runs[ex].run_order,
        e.project.runs[miss].run_order,
        auto["transform"].as_str().unwrap_or("None"),
        auto["formula"].as_str().unwrap_or("")
    );
    project_set(&mut e, title, &notes);
    let data = save(&mut e, dir, "chem-solvent-recovery-ccd-data.sdoe");
    vec![blank, data]
}

// ---------------------------------------------------------------------------
// Verification
// ---------------------------------------------------------------------------

fn stat(fit: &Json, name: &str) -> String {
    fit["stats"].as_array().unwrap().iter().find(|s| s[0] == json!(name)).map(|s| s[1].as_str().unwrap().to_string()).unwrap_or_default()
}

fn verify(path: &Path) {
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
    let blank = path.to_string_lossy().ends_with("-blank.sdoe");
    if blank {
        assert_blank(&e);
        assert_eq!(st["done"].as_u64().unwrap(), 0);
        return;
    }
    assert!(!e.project.models.is_empty());
    let resp = call(&mut e, "responses.list", json!({}));
    for r in resp.as_array().unwrap() {
        let rid = r["id"].as_str().unwrap();
        let fit = call(&mut e, "analysis.fit", json!({"response": rid}));
        let idn: u64 = rid.parse().unwrap();
        let vals: Vec<f64> = e.project.runs.iter().filter(|r| r.status != RunStatus::Excluded).filter_map(|r| r.responses.get(&idn).copied()).collect();
        let (lo, hi) = vals.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| (a.0.min(*v), a.1.max(*v)));
        println!("   {} observed {lo} .. {hi} ({} values)", r["name"].as_str().unwrap(), vals.len());
        println!(
            "   {} ~ {} [{}]\n      R² {}  adj R² {}  pred R² {}  n {}",
            r["name"].as_str().unwrap(),
            fit["formula"].as_str().unwrap(),
            fit["transform"].as_str().unwrap_or(""),
            stat(&fit, "R²"),
            stat(&fit, "Adjusted R²"),
            stat(&fit, "Predicted R²"),
            stat(&fit, "Runs used")
        );
        for w in fit["warnings"].as_array().unwrap() {
            println!("      ! {}", w.as_str().unwrap());
        }
        if let Some(rows) = fit["coefficients"]["rows"].as_array() {
            let sig: Vec<String> = rows
                .iter()
                .filter_map(|row| {
                    let cells = row.as_array()?;
                    let label = cells.first()?.as_str()?.to_string();
                    let pv = cells.get(4)?.as_str()?;
                    (pv.starts_with("< ") || pv.parse::<f64>().map(|v| v < 0.01).unwrap_or(false)).then_some(label)
                })
                .collect();
            if !sig.is_empty() {
                println!("      p < 0.01: {}", sig.join(", "));
            }
        }
    }
    let res = call(&mut e, "optimize.run", json!({}));
    println!("   optimum: d = {:.3}, values {}", res["solutions"][0]["d"].as_f64().unwrap(), res["solutions"][0]["values"]);
    let html = call(&mut e, "export.report", json!({}))["html"].as_str().unwrap().len();
    let csv = call(&mut e, "export.csv", json!({}))["text"].as_str().unwrap().lines().count();
    println!("   report {html} bytes, CSV {csv} lines");
}

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("examples");
    std::fs::create_dir_all(&dir).expect("create examples directory");
    let mut files = Vec::new();
    files.extend(crystallisation(&dir));
    files.extend(emulsion(&dir));
    files.extend(esterification(&dir));
    files.extend(hydrogenation(&dir));
    files.extend(distillation(&dir));
    for f in &files {
        println!("wrote {}", f.display());
    }
    for f in &files {
        verify(f);
    }
}
