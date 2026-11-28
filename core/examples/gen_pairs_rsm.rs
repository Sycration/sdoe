//! Generates four paired example projects (blank plan and simulated data):
//! a definitive screening design, two central composite designs and a
//! Box-Behnken design.
//!
//! Run with `cargo run --release -p sdoe-core --example gen_pairs_rsm`. The
//! program writes `examples/<prefix>-<slug>-blank.sdoe` and
//! `examples/<prefix>-<slug>-data.sdoe` at the workspace root, then reloads
//! every file in a fresh engine and runs the analyses as a check.

use sdoe::Engine;
use sdoe::project::{RunStatus, Value};
use sdoe::rng::Rng;
use serde_json::{Value as Json, json};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Engine helpers
// ---------------------------------------------------------------------------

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
fn response(e: &mut Engine, name: &str, units: &str, goal: &str, lower: &str, target: &str, upper: &str, weight: f64, importance: f64) -> u64 {
    let row = e.project.responses.len();
    set(e, "responses", row, 0, name);
    set(e, "responses", row, 1, units);
    set(e, "responses", row, 2, goal);
    set(e, "responses", row, 3, lower);
    set(e, "responses", row, 4, target);
    set(e, "responses", row, 5, upper);
    set(e, "responses", row, 6, &weight.to_string());
    set(e, "responses", row, 7, &importance.to_string());
    e.project.responses[row].id
}

fn rnd(x: f64, decimals: i32) -> f64 {
    let m = 10f64.powi(decimals);
    (x * m).round() / m
}

fn num(run: &sdoe::project::Run, id: u64) -> f64 {
    run.settings[&id].as_num().expect("numeric setting")
}

fn text(run: &sdoe::project::Run, id: u64) -> String {
    match &run.settings[&id] {
        Value::Text(t) => t.clone(),
        Value::Num(x) => x.to_string(),
    }
}

fn logistic(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

fn save(e: &mut Engine, dir: &Path, file: &str) -> PathBuf {
    let text = call(e, "project.save", json!({}))["text"].as_str().unwrap().to_string();
    let path = dir.join(file);
    std::fs::write(&path, text).expect("write project file");
    path
}

/// Previews a design and applies it; returns the preview.
fn design(e: &mut Engine, method: &str, options: Json, randomize: bool, seed: u64) -> Json {
    let pv = call(e, "design.preview", json!({"method": method, "options": options}));
    call(e, "design.apply", json!({"mode": "replace", "randomize": randomize, "seed": seed}));
    pv
}

fn project_set(e: &mut Engine, title: &str, notes: &str) {
    call(e, "project.set", json!({"title": title, "notes": notes}));
}

/// Coded value of a numeric setting: -1 at the low end of the range, +1 at the high end.
fn coded(e: &Engine, run: usize, id: u64) -> f64 {
    let f = e.project.factors.iter().find(|f| f.id == id).unwrap();
    let (lo, hi) = f.range();
    (num(&e.project.runs[run], id) - (lo + hi) / 2.0) / ((hi - lo) / 2.0)
}

/// Run indices in standard order (the order of the design table before randomisation).
fn std_order(e: &Engine) -> Vec<usize> {
    let mut order: Vec<usize> = (0..e.project.runs.len()).collect();
    order.sort_by_key(|&i| e.project.runs[i].std_order);
    order
}

/// Asserts that a blank project holds no data, models or optimiser settings.
fn assert_blank(e: &Engine) {
    assert!(e.project.runs.iter().all(|r| r.status == RunStatus::Planned && r.responses.is_empty()));
    assert!(e.project.models.is_empty());
}

// ---------------------------------------------------------------------------
// 1. RAFT polymerisation: definitive screening design
// ---------------------------------------------------------------------------

#[allow(clippy::needless_range_loop)]
fn raft(dir: &Path) -> Vec<PathBuf> {
    let mut e = Engine::new();
    let title = "RAFT polymerisation of butyl acrylate: screening";
    project_set(
        &mut e,
        title,
        "Process development for a controlled-radical (RAFT) polymerisation of n-butyl acrylate in solution, in 20 mL sealed, degassed vials heated in an aluminium block. \
Each run is one vial: monomer, RAFT chain-transfer agent (CTA) and azo initiator are dissolved in the chosen solvent, sparged with nitrogen for 15 min and held at the set temperature for the set time, then quenched in ice. \
Six factors are screened with a definitive screening design with two extra centre points: reaction temperature, monomer to CTA ratio (sets the target chain length), CTA to initiator ratio, monomer concentration, reaction time and solvent (dioxane or toluene). \
Because the solvent has two levels it is crossed with the numeric columns of the design and the centre runs alternate between the solvents. \
Monomer conversion is measured by 1H NMR of the crude mixture (vinyl signals against the ester signal). \
The number-average molar mass Mn comes from gel permeation chromatography (THF, polystyrene calibration). \
Goal: high conversion with an Mn close to 30 kDa. The Mn goal is lenient (weight 0.3) because the polymer is blended with a second batch later and a window from 15 to 45 kDa is acceptable. \
Record per vial: the actual temperature of the block position, conversion in %, Mn in kDa, and any deviation from the procedure in the run note.",
    );
    let t = factor(&mut e, "Temperature", "°C", "Continuous", "Controlled", Some((60.0, 80.0)), None);
    let mcr = factor(&mut e, "Monomer to CTA ratio", "mol/mol", "Continuous", "Controlled", Some((100.0, 400.0)), None);
    let cir = factor(&mut e, "CTA to initiator ratio", "mol/mol", "Continuous", "Controlled", Some((2.0, 10.0)), None);
    let conc = factor(&mut e, "Monomer concentration", "mol/L", "Continuous", "Controlled", Some((1.0, 3.0)), None);
    let time = factor(&mut e, "Reaction time", "h", "Continuous", "Controlled", Some((2.0, 8.0)), None);
    let solv = factor(&mut e, "Solvent", "", "Categorical", "Controlled", None, Some("Dioxane, Toluene"));
    let y_conv = response(&mut e, "Conversion", "%", "Maximize", "60", "", "98", 1.0, 5.0);
    let y_mn = response(&mut e, "Mn", "kDa", "Target", "15", "30", "45", 0.3, 2.0);
    let pv = design(&mut e, "dsd", json!({"extra_center": 2}), true, 5101);
    println!("RAFT DSD: {} runs", pv["runs"]);
    assert_blank(&e);
    let blank = save(&mut e, dir, "chem-raft-polymerisation-dsd-blank.sdoe");

    // Simulated data.
    let mut rng = Rng::new(8801);
    let n = e.project.runs.len();
    let order = std_order(&e);
    for i in 0..n {
        let run = &e.project.runs[i];
        let temp = num(run, t);
        let ratio = num(run, mcr);
        let cta_i = num(run, cir);
        let m = num(run, conc);
        let hours = num(run, time);
        let tol = text(run, solv) == "Toluene";
        // Initiator concentration in mol/L and the apparent rate constant in 1/h.
        let init = m / (ratio * cta_i);
        let k = 0.2 * (0.085 * (temp - 70.0)).exp() * (init / 0.0016).sqrt() * if tol { 0.84 } else { 1.0 };
        // A short induction period (RAFT retardation) at low temperature.
        let eff = (hours - 0.4 * (75.0 - temp) / 15.0).max(0.2);
        let conv = (100.0 * (1.0 - (-k * eff).exp()) + 1.2 * rng.normal()).clamp(2.0, 99.5);
        // Chain length follows the monomer to CTA ratio; chain transfer to solvent and
        // termination at high initiator content lower it.
        let loss = 1.0 - 0.004 * (temp - 70.0) - if tol { 0.07 } else { 0.0 } - 0.35 * (init / 0.012).min(1.0);
        let mn = (128.17 * ratio * conv / 100.0 * loss + 400.0) / 1000.0 * (1.0 + 0.04 * rng.normal());
        let run = &mut e.project.runs[i];
        run.responses.insert(y_conv, rnd(conv, 1));
        run.responses.insert(y_mn, rnd(mn, 1));
        run.status = RunStatus::Done;
    }
    // Run notes in the order of the run sheet (start of day, carried over to the next day).
    for (k, i) in (0..n).enumerate() {
        let run = &mut e.project.runs[i];
        run.note = format!("Block position {}, vial {}", 1 + k % 8, 1 + k);
    }
    // One missing value and one excluded run.
    let miss = order[3];
    e.project.runs[miss].responses.remove(&y_mn);
    e.project.runs[miss].note = format!("{}; GPC injection failed (air bubble in the loop), no Mn", e.project.runs[miss].note);
    let ex = order[8];
    e.project.runs[ex].status = RunStatus::Excluded;
    e.project.runs[ex].note = format!("{}; septum leaked during the run, oxygen ingress, vial discarded", e.project.runs[ex].note);
    {
        let run = &mut e.project.runs[ex];
        run.responses.insert(y_conv, 4.0);
    }

    // Models: automatic model and transform search for each response.
    let mut chosen = Vec::new();
    for (id, name) in [(y_conv, "Conversion"), (y_mn, "Mn")] {
        let r = call(&mut e, "model.auto", json!({"response": id.to_string(), "env_interactions": false}));
        let tr = r["transform"].as_str().unwrap_or("None").to_string();
        println!("   RAFT {name}: auto model {} transform {tr}", r["formula"]);
        chosen.push((name, r["formula"].as_str().unwrap().to_string(), tr));
    }
    let desc: Vec<String> = chosen.iter().map(|(n, f, t)| format!("{n}: {f} (transform: {t})")).collect();
    let notes = format!(
        "{} \
\n\nSIMULATED DATA. The values in this file were generated by a kinetic simulation with random measurement error; no vial was run. \
The simulation assumes first-order monomer consumption with a rate constant that follows an Arrhenius-type temperature dependence and the square root of the initiator concentration, a short induction period at low temperature, \
and Mn proportional to monomer to CTA ratio times conversion, reduced by chain transfer to toluene and by termination at high initiator content. \
Run {} was excluded (septum leak) and Mn of run {} is missing (GPC failure). \
Automatic model search (candidate transforms None, Ln, square root and inverse, ranked by predicted R², no environment interactions) chose: {}. \
Temperature and the initiator level (set by the two ratios and the concentration) drive conversion; Mn follows the monomer to CTA ratio and conversion. \
Next step: use the optimiser to find settings with high conversion and Mn near 30 kDa, then confirm in a few vials.",
        e.project.notes.split("Record per vial").next().unwrap().trim_end(),
        e.project.runs[ex].run_order,
        e.project.runs[miss].run_order,
        desc.join("; ")
    );
    project_set(&mut e, title, &notes);
    let data = save(&mut e, dir, "chem-raft-polymerisation-dsd-data.sdoe");
    vec![blank, data]
}

// ---------------------------------------------------------------------------
// 2. Epoxy bonding: blocked, inscribed central composite design
// ---------------------------------------------------------------------------

struct EpoxyIds {
    temp: u64,
    hard: u64,
    bond: u64,
    adh: u64,
}

fn epoxy_setup(e: &mut Engine) -> EpoxyIds {
    let temp = factor(e, "Cure temperature", "°C", "Continuous", "Controlled", Some((65.0, 100.0)), None);
    let hard = factor(e, "Hardener content", "phr", "Continuous", "Controlled", Some((40.0, 60.0)), None);
    let bond = factor(e, "Bond line thickness", "mm", "Discrete", "Controlled", None, Some("0.1, 0.2, 0.3, 0.4, 0.5"));
    let adh = factor(e, "Adherend", "", "Categorical", "Controlled", None, Some("Aluminium, Steel"));
    EpoxyIds { temp, hard, bond, adh }
}

#[allow(clippy::needless_range_loop)]
fn epoxy(dir: &Path) -> Vec<PathBuf> {
    // Preview the other two alpha choices on the same factors (not applied, not saved).
    {
        let mut e = Engine::new();
        epoxy_setup(&mut e);
        for alpha in ["spherical", "face"] {
            let pv = call(&mut e, "design.preview", json!({"method": "ccd", "options": {"alpha": alpha, "inscribed": true, "fraction": "full", "center_points": 4, "blocks": "2"}}));
            println!("Epoxy CCD preview alpha {alpha}: {} runs", pv["runs"]);
        }
    }
    let mut e = Engine::new();
    let title = "Two-part epoxy bonding: cure and bond line optimisation";
    project_set(
        &mut e,
        title,
        "Process study for a structural two-part epoxy adhesive used to bond sensor housings. \
Each run is one single-lap-shear coupon (25 mm × 12.5 mm overlap, degreased and abraded, bonded with the set glass-bead spacers) cured in a forced-air oven. \
Factors: cure temperature, hardener content (parts per hundred parts resin), bond line thickness (set by glass-bead spacers of 0.1 to 0.5 mm, a discrete factor) and adherend material (aluminium or steel strips), which is crossed with the whole design. \
The design is an inscribed central composite design: orthogonal axial distance, full factorial core, 4 centre points per adherend. The whole design is split into two blocks, the factorial portion and the axial portion with the centre points, \
because the two portions are bonded in two sessions from two adhesive lots; the Block factor records the session. \
Inscribed means that every setting stays within the limits of the oven and the spacer set. \
Responses: lap-shear strength (tensile machine, 2 mm/min, peak load over the overlap area) and fixture time, the time in the oven after which a coupon survives handling (a 1 kg load hung on the overlap, checked every minute). \
Strength is analysed on the Ln scale because the effects act as ratios, and fixture time on the inverse scale because the reciprocal of the time is the cure rate, which rises steeply with temperature. \
Record per coupon: strength in MPa, fixture time in minutes, and failure mode (cohesive or adhesive) in the run note. \
Goal: strength as high as possible and fixture time as short as possible.",
    );
    let ids = epoxy_setup(&mut e);
    let y_str = response(&mut e, "Lap-shear strength", "MPa", "Maximize", "15", "", "28", 1.0, 5.0);
    let y_fix = response(&mut e, "Fixture time", "min", "Minimize", "5", "", "60", 1.0, 3.0);
    let pv = design(&mut e, "ccd", json!({"alpha": "orthogonal", "inscribed": true, "fraction": "full", "center_points": 4, "blocks": "2"}), true, 6202);
    println!("Epoxy CCD (orthogonal, inscribed): {} runs, blocks {}", pv["runs"], pv["blocks"]);
    for n in pv["notes"].as_array().unwrap() {
        println!("   note: {}", n.as_str().unwrap());
    }
    assert_blank(&e);
    let blank = save(&mut e, dir, "mfg-epoxy-bonding-ccd-blank.sdoe");

    // Simulated data.
    let block_id = e.project.factors.iter().find(|f| f.role == sdoe::project::Role::Block).expect("block factor").id;
    let mut rng = Rng::new(3303);
    let n = e.project.runs.len();
    for i in 0..n {
        let run = &e.project.runs[i];
        let temp = num(run, ids.temp);
        let h = num(run, ids.hard);
        let b = num(run, ids.bond);
        let steel = text(run, ids.adh) == "Steel";
        let lot2 = text(run, block_id) == "2";
        // Strength: the optimum is near stoichiometric hardener content, a thin glue line
        // and a cure close to 90 °C (above that the resin degrades).
        let ln_s = 27.0f64.ln()
            - 0.5 * ((h - 50.0) / 7.5).powi(2)
            - 0.5 * ((temp - 90.0) / 17.0).powi(2)
            - 0.5 * ((b - 0.2) / 0.28).powi(2)
            + if steel { 0.05 } else { -0.03 }
            - 0.12 * ((temp - 82.0) / 17.0) * ((h - 50.0) / 10.0)
            - if lot2 { 0.03 } else { 0.0 }
            + 0.03 * rng.normal();
        let s = ln_s.exp();
        // Fixture time: the cure rate rises with temperature and with hardener content;
        // aluminium conducts heat into the bond line faster.
        let rate = 0.042 * (0.075 * (temp - 80.0)).exp() * (1.0 + 0.018 * (h - 50.0)) * if steel { 1.0 } else { 1.22 } * (1.0 - 0.25 * (b - 0.3));
        let time = (1.0 / rate) * (1.0 + 0.05 * rng.normal());
        let run = &mut e.project.runs[i];
        run.responses.insert(y_str, rnd(s, 1));
        run.responses.insert(y_fix, rnd(time.max(2.0), 0));
        run.status = RunStatus::Done;
        let cohesive = rng.uniform() < 0.8;
        run.note = format!("{} failure", if cohesive { "Cohesive" } else { "Mixed-mode" });
    }
    let order = std_order(&e);
    let ex = order[13];
    e.project.runs[ex].status = RunStatus::Excluded;
    e.project.runs[ex].note = "Oven door opened during the cure, temperature dropped by 15 °C for 6 min".into();
    let miss = order[20];
    e.project.runs[miss].responses.remove(&y_fix);
    e.project.runs[miss].note = "Cohesive failure; fixture time not recorded (load check missed)".into();

    // Models: quadratic with the block, Ln for strength, Inverse for fixture time.
    for (id, tr) in [(y_str, "Ln"), (y_fix, "Inverse")] {
        let rid = id.to_string();
        call(&mut e, "model.preset", json!({"response": rid, "preset": "quadratic"}));
        call(&mut e, "model.set", json!({"response": rid, "transform": tr}));
        call(&mut e, "model.select", json!({"response": rid, "method": "backward", "alpha": 0.1, "pool": "current"}));
    }
    // Optimiser: the production parts are aluminium, so the adherend is held at Aluminium.
    call(&mut e, "optimize.set", json!({"fixed": {ids.adh.to_string(): "Aluminium"}}));
    let res = call(&mut e, "optimize.run", json!({}));
    println!("   Epoxy optimum: d = {} values {}", res["solutions"][0]["d"], res["solutions"][0]["values"]);
    let notes = format!(
        "{}\n\nSIMULATED DATA. The strengths and fixture times in this file were generated by a simulation with random measurement error; no coupon was bonded. \
The simulation assumes a strength optimum near 50 phr hardener, a 0.2 mm bond line and a cure near 90 °C, steel strips slightly stronger than aluminium, and a cure rate that rises exponentially with temperature (about +8 % per °C) and is higher on aluminium. \
Two blocks (session and adhesive lot) differ by about 3 % in strength. Run {} was excluded (oven door opened) and the fixture time of run {} is missing. \
Models: quadratic in the four factors plus the block, strength on the Ln scale and fixture time on the inverse scale, reduced by backward elimination (alpha 0.10). \
The optimiser holds the adherend at Aluminium, the material of the production housing, and trades the cure temperature (short fixture time) against the strength loss above 90 °C.",
        e.project.notes,
        e.project.runs[ex].run_order,
        e.project.runs[miss].run_order
    );
    project_set(&mut e, title, &notes);
    let data = save(&mut e, dir, "mfg-epoxy-bonding-ccd-data.sdoe");
    vec![blank, data]
}

// ---------------------------------------------------------------------------
// 3. Recombinant protein expression: five-factor CCD with a noise factor
// ---------------------------------------------------------------------------

#[allow(clippy::needless_range_loop)]
fn expression(dir: &Path) -> Vec<PathBuf> {
    let mut e = Engine::new();
    let title = "Soluble protein expression in E. coli: robust optimisation";
    project_set(
        &mut e,
        title,
        "Optimisation of the induction conditions for a recombinant enzyme expressed in E. coli (T7 promoter) in 250 mL baffled shake flasks with 50 mL of defined medium. \
Each run is one flask: grown at 37 °C to the set optical density, induced with IPTG, then shifted to the set induction temperature for the set time. \
Five controlled factors (induction temperature, IPTG concentration, optical density at induction, post-induction time and glycerol concentration of the feed) and one noise factor, the medium pH at inoculation, \
which is set to defined values in the experiment (buffer adjusted with NaOH) but varies from lot to lot of the medium powder and the buffer in routine production (about 7.0 ± 0.12). \
The design is a central composite design with a half fraction factorial core (32 of the 64 corner combinations of the six factors; the fraction is resolution VI, so main effects and two-factor interactions are not confounded with each other), practical axial distance (the axial points stay at physically possible settings) and the default number of centre points. \
Responses: soluble target protein titre (lysis by sonication, 20 000 g spin, supernatant analysed by quantitative capillary electrophoresis against a standard curve; g per litre of culture) and the soluble fraction (soluble target / total target by the same method, %). \
Record per flask: titre, soluble fraction, final OD600 and any deviation in the run note. \
Goal: a high titre and a high soluble fraction that stay high when the medium pH varies, so the controlled settings are chosen with the pH set to its production distribution (the noise factor in random mode), and confirmed with extra flasks at the chosen setting.",
    );
    let temp = factor(&mut e, "Induction temperature", "°C", "Continuous", "Controlled", Some((20.0, 30.0)), None);
    let iptg = factor(&mut e, "IPTG concentration", "mM", "Continuous", "Controlled", Some((0.2, 0.8)), None);
    let od = factor(&mut e, "OD600 at induction", "", "Continuous", "Controlled", Some((0.7, 1.7)), None);
    let hours = factor(&mut e, "Induction time", "h", "Continuous", "Controlled", Some((8.0, 20.0)), None);
    let gly = factor(&mut e, "Glycerol", "% w/v", "Continuous", "Controlled", Some((0.4, 1.0)), None);
    let ph = factor(&mut e, "Medium pH", "", "Continuous", "Noise", Some((6.8, 7.2)), None);
    let y_tit = response(&mut e, "Soluble titre", "g/L", "Maximize", "1", "", "3", 1.0, 5.0);
    let y_frac = response(&mut e, "Soluble fraction", "%", "Maximize", "40", "", "90", 1.0, 3.0);
    let pv = design(&mut e, "ccd", json!({"alpha": "practical", "fraction": "auto"}), true, 7303);
    println!("Expression CCD: {} runs", pv["runs"]);
    for n in pv["notes"].as_array().unwrap() {
        println!("   note: {}", n.as_str().unwrap());
    }
    assert_blank(&e);
    let blank = save(&mut e, dir, "bio-protein-expression-ccd-blank.sdoe");

    // Simulated data. `truth` returns the titre and soluble fraction at coded settings.
    let truth = |x: [f64; 6]| -> (f64, f64) {
        let [a, b, c, d, g, p] = x;
        let titre = 2.6 + 0.65 * (0.30 * a + 0.16 * b + 0.12 * c + 0.42 * d + 0.12 * g
            - 0.42 * a * a
            - 0.28 * b * b
            - 0.24 * c * c
            - 0.45 * d * d
            - 0.14 * g * g
            - 0.12 * a * b
            + 0.16 * a * d
            + 0.10 * c * d
            - 0.18 * p * p
            + 0.20 * a * p
            + 0.06 * b * g);
        let frac = 100.0 * logistic(0.75 - 0.95 * a - 0.35 * b - 0.20 * c + 0.12 * d - 0.10 * a * a - 0.15 * b * b + 0.18 * a * b - 0.12 * p * p + 0.15 * a * p);
        (titre, frac)
    };
    let ids = [temp, iptg, od, hours, gly, ph];
    let mut rng = Rng::new(9904);
    let n = e.project.runs.len();
    for i in 0..n {
        let x: Vec<f64> = ids.iter().map(|&id| coded(&e, i, id)).collect();
        let (tit, frac) = truth([x[0], x[1], x[2], x[3], x[4], x[5]]);
        let run = &mut e.project.runs[i];
        run.responses.insert(y_tit, rnd((tit + 0.07 * rng.normal()).max(0.05), 2));
        run.responses.insert(y_frac, rnd((frac + 1.8 * rng.normal()).clamp(2.0, 99.0), 1));
        run.status = RunStatus::Done;
        run.note = format!("Shaker tray {}, flask {}", 1 + i / 12, 1 + i % 12);
    }
    let order = std_order(&e);
    let ex = order[17];
    e.project.runs[ex].status = RunStatus::Excluded;
    e.project.runs[ex].note = "Contaminated flask (wrong colony morphology on the plate), discarded".into();
    let miss = order[40];
    e.project.runs[miss].responses.remove(&y_frac);
    e.project.runs[miss].note = "Capillary electrophoresis run for the total target failed, no soluble fraction".into();

    // Models: quadratic, the non-significant interaction of OD and glycerol removed.
    for (id, name) in [(y_tit, "titre"), (y_frac, "fraction")] {
        let rid = id.to_string();
        call(&mut e, "model.preset", json!({"response": rid, "preset": "quadratic"}));
        let before = call(&mut e, "analysis.fit", json!({"response": rid}));
        for row in before["coefficients"]["rows"].as_array().unwrap() {
            let cells = row.as_array().unwrap();
            if cells[0].as_str().unwrap().contains("C*E") || cells[0].as_str().unwrap().contains("C×E") {
                println!("   Expression {name} C*E before removal: {}", row);
            }
        }
        call(&mut e, "model.remove_term", json!({"response": rid, "term": "C*E"}));
    }
    // Optimiser: the pH is random in production.
    call(&mut e, "optimize.set", json!({"env": {ph.to_string(): {"mode": "random", "mean": "7.0", "sd": "0.12"}}}));
    let res = call(&mut e, "optimize.run", json!({}));
    let sol = &res["solutions"][0];
    println!("   Expression optimum: d = {} values {} robust {}", sol["d"], sol["values"], res["robust"]);
    // Two confirmation flasks at the optimum: nominal pH and a low-pH lot.
    let mut best = sol["values"].as_object().expect("values object").clone();
    let mut conf_rows = Vec::new();
    for (pval, label) in [("7.0", "nominal pH 7.0"), ("6.85", "pH 6.85, as in a low-pH medium lot")] {
        best.insert(ph.to_string(), json!(pval));
        let row = call(&mut e, "design.add_run", json!({"values": best, "type": "confirmation"}))["row"].as_u64().unwrap() as usize;
        let x: Vec<f64> = ids.iter().map(|&id| coded(&e, row, id)).collect();
        let (tit, frac) = truth([x[0], x[1], x[2], x[3], x[4], x[5]]);
        let run = &mut e.project.runs[row];
        let (tv, fv) = (rnd((tit + 0.07 * rng.normal()).max(0.05), 2), rnd((frac + 1.8 * rng.normal()).clamp(2.0, 99.0), 1));
        run.responses.insert(y_tit, tv);
        run.responses.insert(y_frac, fv);
        run.status = RunStatus::Done;
        run.note = format!("Confirmation flask at the predicted optimum, {label}");
        conf_rows.push((tv, fv));
    }
    let notes = format!(
        "{}\n\nSIMULATED DATA. The titres and soluble fractions in this file were generated by a simulation with random measurement error; no flask was grown. \
The simulation assumes a titre optimum at moderate temperature, IPTG and OD, a long induction, a quadratic loss for medium pH away from 7.0 and a temperature by pH interaction (the culture is more sensitive to pH at high induction temperature); \
the soluble fraction rises at low induction temperature and low IPTG. Flask {} was excluded (contamination) and the soluble fraction of run {} is missing. \
Models: quadratic in all six factors for both responses, with the interaction OD600 × glycerol (C*E) removed because it is not significant. \
The optimiser puts the pH in random mode (mean 7.0, sd 0.12) so the settings are chosen for the production variation of the medium, not for pH 7.0 alone. \
Two confirmation flasks were added at the optimum (nominal pH 7.0: titre {} g/L, soluble fraction {} %; pH 6.85: titre {} g/L, soluble fraction {} %).",
        e.project.notes,
        e.project.runs[ex].run_order,
        e.project.runs[miss].run_order,
        conf_rows[0].0,
        conf_rows[0].1,
        conf_rows[1].0,
        conf_rows[1].1
    );
    project_set(&mut e, title, &notes);
    let data = save(&mut e, dir, "bio-protein-expression-ccd-data.sdoe");
    vec![blank, data]
}

// ---------------------------------------------------------------------------
// 4. Biscuit baking: Box-Behnken design with an environmental factor
// ---------------------------------------------------------------------------

fn biscuit(dir: &Path) -> Vec<PathBuf> {
    let mut e = Engine::new();
    let title = "Oat biscuit baking: crispness and acrylamide";
    project_set(
        &mut e,
        title,
        "Recipe and bake optimisation for an oat biscuit made on a pilot line. Each run is one tray of 24 biscuits baked in a deck oven (27 trays over 9 production days, 3 trays per day in random order). \
Four controlled factors are varied on three levels in a Box-Behnken design with 3 centre trays: oven temperature, bake time, sugar content (percent of flour weight) and asparaginase dose (an enzyme added to the dough to lower free asparagine, the precursor of acrylamide). \
The relative humidity of the production hall cannot be set; it is logged at the oven entrance (data logger, 5 min mean over the tray's bake) and recorded for every tray as an environmental factor, because humidity changes the dough hydration and the surface drying. \
Responses: crispness as the breaking force of a three-point bend test on 10 biscuits (N, mean), where a target of 28 N matches the product reference, and acrylamide (LC-MS/MS on a pooled sample from the tray, µg/kg), where the EU benchmark level for biscuits is 350 µg/kg. \
Record per tray: the logged humidity, breaking force, acrylamide and any oven problem in the run note. \
Goal: breaking force on target with acrylamide as low as possible, and a choice of settings for the typical hall humidity of 55 %.",
    );
    let temp = factor(&mut e, "Oven temperature", "°C", "Continuous", "Controlled", Some((160.0, 200.0)), None);
    let time = factor(&mut e, "Bake time", "min", "Continuous", "Controlled", Some((9.0, 15.0)), None);
    let sugar = factor(&mut e, "Sugar", "% of flour", "Continuous", "Controlled", Some((12.0, 24.0)), None);
    let enz = factor(&mut e, "Asparaginase dose", "ASNU/kg", "Continuous", "Controlled", Some((0.0, 1000.0)), None);
    let rh = factor(&mut e, "Hall humidity", "% RH", "Continuous", "Environmental", Some((30.0, 80.0)), None);
    let y_snap = response(&mut e, "Breaking force", "N", "Target", "20", "28", "36", 1.0, 4.0);
    let y_acr = response(&mut e, "Acrylamide", "µg/kg", "Minimize", "100", "", "350", 1.0, 5.0);
    let pv = design(&mut e, "box_behnken", json!({"center_points": 3}), true, 4404);
    println!("Biscuit Box-Behnken: {} runs", pv["runs"]);
    assert_blank(&e);
    let blank = save(&mut e, dir, "field-biscuit-baking-bbd-blank.sdoe");

    // Simulated data: humidity drifts from day to day.
    let mut rng = Rng::new(6605);
    let n = e.project.runs.len();
    let mut day_rh = Vec::new();
    let mut ar = 0.0f64;
    for _ in 0..n.div_ceil(3) {
        ar = 0.5 * ar + 8.0 * rng.normal();
        day_rh.push((55.0 + ar).clamp(34.0, 78.0));
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| e.project.runs[i].run_order);
    for (pos, &i) in order.iter().enumerate() {
        let day = pos / 3;
        let rhv = rnd((day_rh[day] + 1.5 * rng.normal()).clamp(32.0, 79.0), 0);
        let run = &mut e.project.runs[i];
        run.settings.insert(rh, Value::Num(rhv));
        let (tc, tm, s, d) = (num(run, temp), num(run, time), num(run, sugar), num(run, enz));
        // Residual moisture (%): first-order drying, slower in humid air.
        let k = 0.0016 * (tc - 120.0) * (1.0 - 0.004 * (rhv - 55.0));
        let moisture = 1.6 + 8.5 * (-k * tm).exp() + 0.015 * (s - 18.0);
        // Breaking force falls with moisture; sugar makes a glassier, harder crumb.
        let force = 62.0 * (-0.2 * moisture).exp() + 0.35 * (s - 18.0) - 0.012 * (rhv - 55.0) + 1.0 * rng.normal();
        // Acrylamide: Maillard reaction at the surface, strongly temperature dependent, reduced by the enzyme.
        let acr = 150.0
            * (0.05 * (tc - 180.0)).exp()
            * (0.35 + 0.65 * (tm / 12.0).powf(1.6))
            * (s / 18.0).powf(0.45)
            * (0.22 + 0.78 * (-d / 450.0).exp())
            * (1.0 - 0.004 * (rhv - 55.0))
            * (1.0 + 0.07 * rng.normal());
        run.responses.insert(y_snap, rnd(force, 1));
        run.responses.insert(y_acr, rnd(acr, 0));
        run.status = RunStatus::Done;
        run.note = format!("Day {}, tray {}", day + 1, pos % 3 + 1);
    }
    let ex = order[11];
    e.project.runs[ex].status = RunStatus::Excluded;
    e.project.runs[ex].note = format!("{}; oven fan tripped for 4 min mid-bake, tray unevenly coloured", e.project.runs[ex].note);
    let miss = order[22];
    e.project.runs[miss].responses.remove(&y_acr);
    e.project.runs[miss].note = format!("{}; pooled sample lost in the laboratory, no acrylamide", e.project.runs[miss].note);

    // Models: quadratic with environment interactions, reduced by stepwise AICc.
    for id in [y_snap, y_acr] {
        let rid = id.to_string();
        call(&mut e, "model.preset", json!({"response": rid, "preset": "quadratic", "env_interactions": true}));
        let sel = call(&mut e, "model.select", json!({"response": rid, "method": "aicc", "pool": "current"}));
        println!("   Biscuit model: {}", sel["formula"]);
    }
    call(&mut e, "optimize.set", json!({"env": {rh.to_string(): {"mode": "fixed", "value": "55"}}}));
    let res = call(&mut e, "optimize.run", json!({}));
    println!("   Biscuit optimum at 55 % RH: d = {} values {}", res["solutions"][0]["d"], res["solutions"][0]["values"]);
    let notes = format!(
        "{}\n\nSIMULATED DATA. The values in this file were generated by a simulation with random measurement error; no biscuit was baked. \
The simulation assumes first-order drying (slower at high humidity) that sets the residual moisture and so the breaking force, an acrylamide level that rises steeply with oven temperature and bake time and falls with the asparaginase dose, \
and a humidity effect on both responses (humid hall air: softer biscuits, slightly less surface browning). The humidity wandered between about 35 and 75 % RH over the nine days. \
Tray {} was excluded (oven fan trip) and the acrylamide value of tray {} is missing. \
Models: quadratic terms with the humidity entering as a main effect, as a square and as interactions with the four controlled factors, reduced by stepwise selection on AICc. \
The optimiser holds the humidity fixed at 55 % RH, the typical value in the hall; run it again with other humidity values to see how the best settings move.",
        e.project.notes,
        e.project.runs[ex].run_order,
        e.project.runs[miss].run_order
    );
    project_set(&mut e, title, &notes);
    let data = save(&mut e, dir, "field-biscuit-baking-bbd-data.sdoe");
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
    let roles: Vec<String> = call(&mut e, "factors.list", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .map(|f| format!("{}={} ({}, {})", f["symbol"].as_str().unwrap(), f["name"].as_str().unwrap(), f["kind"].as_str().unwrap(), f["role"].as_str().unwrap()))
        .collect();
    println!("   factors: {}", roles.join("; "));
    if st["done"].as_u64().unwrap() == 0 {
        assert!(e.project.models.is_empty());
        return;
    }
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
    files.extend(raft(&dir));
    files.extend(epoxy(&dir));
    files.extend(expression(&dir));
    files.extend(biscuit(&dir));
    for f in &files {
        println!("wrote {}", f.display());
    }
    for f in &files {
        verify(f);
    }
}
