//! Generates three blank/data example pairs for factorial-type designs:
//! a blocked 3-level full factorial with a conditional factor (adhesive
//! bonding), a resolution III fractional factorial with foldover (Suzuki
//! coupling screening) and a Plackett-Burman screen followed by a D-optimal
//! augmentation (CHO fed-batch screening).
//!
//! Run with `cargo run --release -p sdoe-core --example gen_pairs_factorial`.
//! The program writes `examples/*-blank.sdoe` and `examples/*-data.sdoe` at the
//! workspace root, then reloads every file in a fresh engine and fits the
//! responses of the data files as a check.

#![allow(clippy::needless_range_loop)]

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

/// Adds a factor through the factors sheet and returns its id. `cond` is the
/// condition text (empty for none).
#[allow(clippy::too_many_arguments)]
fn factor(e: &mut Engine, name: &str, units: &str, kind: &str, role: &str, range: Option<(f64, f64)>, levels: Option<&str>, cond: &str) -> u64 {
    let row = e.project.factors.len();
    set(e, "factors", row, 1, name);
    set(e, "factors", row, 2, units);
    set(e, "factors", row, 3, kind);
    set(e, "factors", row, 4, role);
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
    if !cond.is_empty() {
        set(e, "factors", row, 8, cond);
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
    match run.settings.get(&id) {
        Some(Value::Text(t)) => t.clone(),
        Some(Value::Num(x)) => x.to_string(),
        None => String::new(),
    }
}

/// Coded value of a numeric setting on [-1, 1].
fn coded(run: &sdoe::project::Run, id: u64, lo: f64, hi: f64) -> f64 {
    (num(run, id) - (lo + hi) / 2.0) / ((hi - lo) / 2.0)
}

fn save(e: &mut Engine, dir: &Path, file: &str) -> PathBuf {
    let text = call(e, "project.save", json!({}))["text"].as_str().unwrap().to_string();
    let path = dir.join(file);
    std::fs::write(&path, text).expect("write project file");
    path
}

fn preview(e: &mut Engine, method: &str, options: Json) -> Json {
    call(e, "design.preview", json!({"method": method, "options": options}))
}

fn apply(e: &mut Engine, mode: &str, randomize: bool, seed: u64) {
    call(e, "design.apply", json!({"mode": mode, "randomize": randomize, "seed": seed}));
}

fn set_notes(e: &mut Engine, title: &str, notes: &str) {
    call(e, "project.set", json!({"title": title, "notes": notes}));
}

fn run_set_note(run: &mut sdoe::project::Run, note: &str) {
    run.note = note.to_string();
}

// ---------------------------------------------------------------------------
// 1. Structural adhesive bonding: blocked full factorial
// ---------------------------------------------------------------------------

fn adhesive(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Aluminium lap-shear joints: cure, overlap and surface preparation";
    let plan = "Single-lap joints of 2 mm aluminium (EN AW-5754) bonded with a two-part epoxy adhesive and tested in tension to ISO 4587. \
One run is one set of five joints made with one combination of settings; the response is the mean of the five joints. \
Factors: cure temperature of the oven (60, 90 and 120 °C, 2 h), overlap length of the joint (12.5 or 25 mm), surface preparation (abrasion only, abrasion plus silane primer, abrasion plus epoxy primer) \
and, for the two primed surfaces only, the flash-off time of the primer before the adhesive is applied (5, 15 or 25 min). The flash-off factor is blank for abraded-only joints. \
Full factorial with 3 levels for the continuous factors, run in 2 replicates and with centre points. Each replicate is a block: the joints of one replicate are made on one day from one batch of adhesive, and the second block uses a new batch. \
Run order is random within each block. \
Record for each run: lap-shear strength (mean peak load divided by the overlap area, MPa) and the glass transition temperature of a cured adhesive coupon from the same oven load (DSC midpoint, °C). \
Questions: which surface preparation and cure schedule give the highest strength, and can the glass transition temperature be held near 85 °C, the service limit of the part, with the lowest cure temperature?";
    set_notes(&mut e, title, plan);
    let a = factor(&mut e, "Cure temperature", "°C", "Continuous", "Controlled", Some((60.0, 120.0)), None, "");
    let b = factor(&mut e, "Overlap length", "mm", "Discrete", "Controlled", None, Some("12.5, 25"), "");
    let c = factor(&mut e, "Surface preparation", "", "Categorical", "Controlled", None, Some("Abraded, Silane, Epoxy"), "");
    let d = factor(&mut e, "Primer flash-off time", "min", "Continuous", "Controlled", Some((5.0, 25.0)), None, "C = Silane, Epoxy");
    let y_ls = response(&mut e, "Lap-shear strength", "MPa", "Maximize", "12", "", "24", 1.0, 5.0);
    let y_tg = response(&mut e, "Glass transition", "°C", "Target", "75", "85", "95", 3.0, 3.0);

    let pv = preview(&mut e, "full_factorial", json!({"levels": 3, "center_points": 4, "replicates": 2, "block_replicates": true}));
    println!("adhesive preview: {} runs, notes {}", pv["runs"], pv["notes"]);
    apply(&mut e, "replace", true, 20261);
    let blank = save(&mut e, dir, "mfg-adhesive-lap-shear-blank.sdoe");

    // ---- data ----
    let block = e.project.factors.iter().find(|f| f.name == "Block").expect("block factor").id;
    let levels = call(&mut e, "factors.list", json!({}));
    let block_levels: Vec<String> = levels.as_array().unwrap().iter().find(|f| f["name"] == json!("Block")).unwrap()["levels"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_string()).collect();
    let mut rng = Rng::new(7311);
    let n = e.project.runs.len();
    for k in 0..n {
        let run = &mut e.project.runs[k];
        let t = num(run, a);
        let ov = num(run, b);
        let surf = text(run, c);
        let fo = run.settings.get(&d).and_then(|v| v.as_num());
        let second = text(run, block) != block_levels[0];
        let tc = (t - 90.0) / 30.0;
        let mut ls = 14.0 + 3.3 * tc - 0.12 * (ov - 18.75);
        match surf.as_str() {
            "Silane" => ls += 3.2 + 1.0 * tc,
            "Epoxy" => ls += 5.4 + 1.8 * tc,
            _ => {}
        }
        if let Some(f) = fo {
            ls += 0.05 * (f - 15.0) + if surf == "Epoxy" { 0.03 * (f - 15.0) } else { 0.0 };
        }
        if second {
            ls += 0.45;
        }
        ls += 0.7 * rng.normal();
        let ttc = t - 60.0;
        let mut tg = 62.0 + 0.55 * ttc - 0.0022 * ttc * ttc;
        match surf.as_str() {
            "Epoxy" => tg += 1.5 * ttc / 60.0,
            "Silane" => tg += 0.5 * ttc / 60.0,
            _ => {}
        }
        tg += 0.9 * rng.normal();
        run.responses.insert(y_ls, rnd(ls, 1));
        run.responses.insert(y_tg, rnd(tg, 1));
        run.status = RunStatus::Done;
        run_set_note(run, &format!("Joint set LS-{:03}", k + 1));
    }
    run_set_note(&mut e.project.runs[19], "Joint set LS-020: two of five joints slipped in the grips, no valid mean strength");
    e.project.runs[19].responses.remove(&y_ls);
    run_set_note(&mut e.project.runs[41], "Joint set LS-042: oven door was open for 20 min during the cure, temperature profile not valid");
    e.project.runs[41].responses.insert(y_tg, 68.4);
    call(&mut e, "runs.set_status", json!({"rows": [41], "status": "Excluded"}));
    run_set_note(&mut e.project.runs[7], "Joint set LS-008: DSC pan lost, no glass transition value");
    e.project.runs[7].responses.remove(&y_tg);

    let ls_id = y_ls.to_string();
    let tg_id = y_tg.to_string();
    call(&mut e, "model.preset", json!({"response": ls_id, "preset": "2fi"}));
    call(&mut e, "model.select", json!({"response": ls_id, "method": "backward", "alpha": 0.05}));
    call(&mut e, "model.set", json!({"response": tg_id, "formula": "A^2 + A*C", "hierarchy": true}));
    call(&mut e, "optimize.set", json!({"fixed": {b.to_string(): "12.5"}}));
    set_notes(
        &mut e,
        title,
        &format!(
            "{plan} \
DATA ARE SIMULATED for this example. Strength rises with cure temperature, the epoxy primer gives the highest strength, the silane primer an intermediate gain, \
and the benefit of the primers grows with the cure temperature; the longer overlap lowers the nominal shear stress slightly, and the second adhesive batch is about 0.5 MPa stronger. \
The glass transition temperature follows the cure temperature with a flattening curve. \
Joint set 20 has no strength (grip slippage), set 8 has no glass transition value, and set 42 is excluded (oven door open during the cure). \
Stored models: strength from the two-factor-interaction model reduced by backward elimination (alpha 0.05); glass transition with a hand-written curvature model and the hierarchy completed. \
The optimiser holds the overlap at the standard 12.5 mm of ISO 4587. A glass transition of 85 °C needs a cure of about 110 °C or more."
        ),
    );
    let data = save(&mut e, dir, "mfg-adhesive-lap-shear-data.sdoe");
    (blank, data)
}

// ---------------------------------------------------------------------------
// 2. Suzuki coupling: resolution III fraction with foldover
// ---------------------------------------------------------------------------

fn suzuki(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Suzuki coupling screening: six factors in 16 runs";
    let plan = "Palladium-catalysed Suzuki-Miyaura coupling of an aryl bromide with an arylboronic acid on a 2 mmol scale in a parallel reactor block (16 h, 1000 rpm stirring, nitrogen atmosphere). \
One run is one reaction vial. Six factors are screened: temperature, palladium loading, base (K3PO4, equivalents), water content of the toluene/water solvent, ligand (PPh3 or SPhos) and the excess of boronic acid. \
Design: a 2^(6-3) fraction of 8 runs, resolution III, built with the generators D=AB, E=AC and F=-BC (water, ligand and boronic acid excess are aliased with products of the other factors), \
followed by its foldover (all signs reversed) to separate the main effects from the two-factor interactions, plus 3 centre points (the categorical ligand cycles through its levels). 19 vials in total, in random order. \
Record for each run: area-% yield of the product by HPLC (254 nm, internal standard) and the area-% of the homocoupling impurity (biaryl from the boronic acid) in the same chromatogram. \
Questions: which factors drive the yield and the impurity, and are any two-factor interactions needed for the model?";
    set_notes(&mut e, title, plan);
    let a = factor(&mut e, "Temperature", "°C", "Continuous", "Controlled", Some((60.0, 100.0)), None, "");
    let b = factor(&mut e, "Palladium loading", "mol %", "Continuous", "Controlled", Some((0.5, 2.0)), None, "");
    let c = factor(&mut e, "Base", "equiv", "Continuous", "Controlled", Some((1.5, 3.0)), None, "");
    let d = factor(&mut e, "Water content", "% v/v", "Continuous", "Controlled", Some((0.0, 20.0)), None, "");
    let f_lig = factor(&mut e, "Ligand", "", "Categorical", "Controlled", None, Some("PPh3, SPhos"), "");
    let g = factor(&mut e, "Boronic acid excess", "equiv", "Continuous", "Controlled", Some((1.0, 1.5)), None, "");
    let y_yield = response(&mut e, "Yield", "area-%", "Maximize", "60", "", "95", 1.0, 5.0);
    let y_imp = response(&mut e, "Homocoupling impurity", "area-%", "Minimize", "0.1", "", "2", 1.0, 3.0);

    // Auto-generator variants, previewed for comparison only.
    for (res, reps) in [(4, 2), (5, 1)] {
        let pv = preview(&mut e, "fractional_factorial", json!({"runs": "auto", "resolution": res, "replicates": reps}));
        println!("suzuki auto resolution {res}, replicates {reps}: {} runs; notes: {}", pv["runs"], pv["notes"]);
    }
    let pv = preview(&mut e, "fractional_factorial", json!({"runs": 8, "generators": "D=AB, E=AC, F=-BC", "foldover": true, "center_points": 3}));
    println!("suzuki preview: {} runs, notes {}", pv["runs"], pv["notes"]);
    apply(&mut e, "replace", true, 20262);
    let blank = save(&mut e, dir, "chem-suzuki-screening-blank.sdoe");

    let mut rng = Rng::new(1904);
    let n = e.project.runs.len();
    for k in 0..n {
        let run = &mut e.project.runs[k];
        let t = coded(run, a, 60.0, 100.0);
        let pd = coded(run, b, 0.5, 2.0);
        let base = coded(run, c, 1.5, 3.0);
        let w = coded(run, d, 0.0, 20.0);
        let spos = text(run, f_lig) == "SPhos";
        let l = if spos { 1.0 } else { -1.0 };
        let ex = coded(run, g, 1.0, 1.5);
        let mut y = 72.0 + 5.5 * t + 4.5 * pd + 3.0 * base + 4.0 * w + 8.0 * l + 1.0 * ex + 2.2 * t * pd + 2.5 * t * l - 1.5 * w * w + 1.5 * rng.normal();
        y = y.clamp(5.0, 98.5);
        let lg = -0.45 + 0.22 * t - 0.18 * pd + 0.04 * base - 0.08 * w - 0.30 * l + 0.17 * ex + 0.06 * t * ex + 0.05 * rng.normal();
        run.responses.insert(y_yield, rnd(y, 1));
        run.responses.insert(y_imp, rnd(10f64.powf(lg), 2).max(0.02));
        run.status = RunStatus::Done;
        run_set_note(run, &format!("Vial {}-{:02}", if k < 16 { "R" } else { "C" }, k + 1));
    }
    run_set_note(&mut e.project.runs[5], "Vial R-06: stir bar stopped after about 4 h, reaction mixture settled; excluded");
    e.project.runs[5].responses.insert(y_yield, 31.2);
    call(&mut e, "runs.set_status", json!({"rows": [5], "status": "Excluded"}));
    run_set_note(&mut e.project.runs[12], "Vial R-13: impurity peak merged with the solvent front, no area");
    e.project.runs[12].responses.remove(&y_imp);

    for r in [y_yield, y_imp] {
        let id = r.to_string();
        call(&mut e, "model.preset", json!({"response": id, "preset": "linear"}));
        if r == y_imp {
            call(&mut e, "model.set", json!({"response": id, "transform": "Log10"}));
        }
        call(&mut e, "model.select", json!({"response": id, "method": "aicc", "pool": "2fi"}));
    }
    call(&mut e, "optimize.set", json!({"fixed": {b.to_string(): "1.0"}}));
    set_notes(
        &mut e,
        title,
        &format!(
            "{plan} \
DATA ARE SIMULATED for this example. The planted effects: SPhos, higher temperature, higher palladium loading, more water and more base raise the yield, with a temperature by ligand interaction and a temperature by palladium interaction; \
the impurity (a few tenths of a percent up to about 2 %) rises with temperature and with the boronic acid excess and falls with SPhos and with palladium loading, and is analysed on the log10 scale. \
Vial R-06 is excluded (stirring failure) and vial R-13 has no impurity value. \
Stored models: linear terms plus two-factor interactions chosen by stepwise AICc; the impurity model uses the Log10 transform. \
The optimiser holds the palladium loading at 1.0 mol % (cost limit of the process)."
        ),
    );
    let data = save(&mut e, dir, "chem-suzuki-screening-data.sdoe");
    (blank, data)
}

// ---------------------------------------------------------------------------
// 3. CHO fed-batch: Plackett-Burman screen and D-optimal augmentation
// ---------------------------------------------------------------------------

struct Cho {
    ids: [u64; 8],
    y_titre: u64,
    y_osm: u64,
    y_lac: u64,
}

fn cho_fill(e: &mut Engine, cho: &Cho, from: usize, rng: &mut Rng) {
    let [a, b, c, d, ee, f, g, h] = cho.ids;
    let n = e.project.runs.len();
    for k in from..n {
        let run = &mut e.project.runs[k];
        let ta = coded(run, a, 34.0, 37.0);
        let ph = coded(run, b, 6.8, 7.2);
        let gl = coded(run, c, 2.0, 6.0);
        let dox = coded(run, d, 30.0, 60.0);
        let sd = coded(run, ee, 0.3, 0.6);
        let fs = coded(run, f, 2.0, 4.0);
        let ag = coded(run, g, 150.0, 250.0);
        let medy = if text(run, h) == "Medium Y" { 1.0 } else { -1.0 };
        let titre = 3.3 + 0.1 * ta + 0.55 * gl - 0.40 * fs - 0.55 * ta * ta - 0.28 * ta * gl + 0.22 * gl * fs + 0.05 * sd + 0.04 * dox + 0.07 * medy + 0.13 * rng.normal();
        let osm = 312.0 + 15.0 * gl + 6.0 * ph + 3.0 * ta + 2.0 * ag + 2.5 * medy + 4.0 * rng.normal();
        let sq = 1.15 + 0.36 * gl + 0.20 * ta - 0.15 * dox + 0.08 * fs + 0.05 * rng.normal();
        run.responses.insert(cho.y_titre, rnd(titre.max(0.3), 2));
        run.responses.insert(cho.y_osm, rnd(osm, 0));
        run.responses.insert(cho.y_lac, rnd(sq.max(0.2).powi(2), 2));
        run.status = RunStatus::Done;
        run_set_note(run, &format!("Vessel V{:02}", k + 1));
    }
}

fn cho(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "CHO fed-batch screening in mini-bioreactors";
    let plan = "Process development for a monoclonal antibody in a CHO cell line, run in 15 mL mini-bioreactors (one vessel per run, 14-day fed-batch). \
Phase 1 screens eight factors in a 12-run Plackett-Burman design plus 3 centre points (the basal medium, a two-level categorical factor, cycles through its levels at the centre points): \
temperature, pH set point, glucose feed target, dissolved oxygen, seeding density, day of the first feed, agitation and basal medium. Run order is the standard order (the vessels are filled in that order and the bioreactor positions are rotated by hand, so no randomisation is used). \
Record for each run: antibody titre on day 14 (Protein A HPLC, g/L), osmolality on day 14 (freezing-point osmometer, mOsm/kg) and the peak lactate concentration (enzymatic analyser, g/L). \
Product quality requires an osmolality between 290 and 340 mOsm/kg at harvest; lactate is monitored and has no goal. \
Phase 2 (added after the screening results): the active factors are studied in more detail with a D-optimal augmentation of the phase 1 runs, using a model with their interactions and the quadratic term of temperature.";
    set_notes(&mut e, title, plan);
    let a = factor(&mut e, "Temperature", "°C", "Continuous", "Controlled", Some((34.0, 37.0)), None, "");
    let b = factor(&mut e, "pH set point", "", "Continuous", "Controlled", Some((6.8, 7.2)), None, "");
    let c = factor(&mut e, "Glucose feed target", "g/L", "Continuous", "Controlled", Some((2.0, 6.0)), None, "");
    let d = factor(&mut e, "Dissolved oxygen", "% air sat.", "Continuous", "Controlled", Some((30.0, 60.0)), None, "");
    let ee = factor(&mut e, "Seeding density", "10^6 cells/mL", "Continuous", "Controlled", Some((0.3, 0.6)), None, "");
    let f = factor(&mut e, "First feed day", "day", "Continuous", "Controlled", Some((2.0, 4.0)), None, "");
    let g = factor(&mut e, "Agitation", "rpm", "Continuous", "Controlled", Some((150.0, 250.0)), None, "");
    let h = factor(&mut e, "Basal medium", "", "Categorical", "Controlled", None, Some("Medium X, Medium Y"), "");
    let y_titre = response(&mut e, "Titre", "g/L", "Maximize", "2.5", "", "5", 1.0, 5.0);
    let y_osm = response(&mut e, "Osmolality", "mOsm/kg", "In range", "290", "", "340", 1.0, 5.0);
    let y_lac = response(&mut e, "Peak lactate", "g/L", "None", "", "", "", 1.0, 1.0);
    let cho = Cho { ids: [a, b, c, d, ee, f, g, h], y_titre, y_osm, y_lac };

    preview(&mut e, "plackett_burman", json!({"runs": 12, "center_points": 3}));
    apply(&mut e, "replace", false, 1);
    call(&mut e, "runs.sort", json!({"by": "std"}));
    let blank = save(&mut e, dir, "bio-cho-fedbatch-pb-blank.sdoe");

    let mut rng = Rng::new(3377);
    cho_fill(&mut e, &cho, 0, &mut rng);
    let n1 = e.project.runs.len();
    run_set_note(&mut e.project.runs[8], "Vessel V09: lactate sample vial dropped, no peak lactate");
    e.project.runs[8].responses.remove(&y_lac);

    let pv = preview(
        &mut e,
        "optimal",
        json!({"criterion": "D", "model": "custom", "formula": "(A+C+F)^2 + A^2", "augment": true, "runs": 10, "starts": 40, "seed": 5}),
    );
    println!("cho augment preview: {} runs, notes {}", pv["runs"], pv["notes"]);
    apply(&mut e, "append", false, 1);
    cho_fill(&mut e, &cho, n1, &mut rng);
    let last = e.project.runs.len() - 1;
    run_set_note(&mut e.project.runs[n1 + 2], &format!("Vessel V{:02}: contaminated (turbid on day 6), run stopped; excluded", n1 + 3));
    call(&mut e, "runs.set_status", json!({"rows": [n1 + 2], "status": "Excluded"}));
    let _ = last;

    let (tid, oid, lid) = (y_titre.to_string(), y_osm.to_string(), y_lac.to_string());
    call(&mut e, "model.set", json!({"response": tid, "formula": "(A+C+F)^2 + A^2", "hierarchy": true}));
    call(&mut e, "model.preset", json!({"response": oid, "preset": "linear"}));
    call(&mut e, "model.select", json!({"response": oid, "method": "aicc"}));
    call(&mut e, "model.preset", json!({"response": lid, "preset": "linear"}));
    call(&mut e, "model.set", json!({"response": lid, "transform": "Square root"}));
    call(&mut e, "model.select", json!({"response": lid, "method": "aicc"}));
    call(&mut e, "optimize.set", json!({"fixed": {h.to_string(): "Medium X"}}));
    set_notes(
        &mut e,
        title,
        &format!(
            "{plan} \
DATA ARE SIMULATED for this example. The screening shows three active factors: temperature (with a clear optimum near 35.5 °C, visible in the centre points), glucose feed target and first feed day, \
with a negative temperature by glucose interaction; the other five factors have small or no effects on the titre. Osmolality is driven mainly by the glucose feed target, and peak lactate (analysed on the square-root scale) by glucose, temperature and dissolved oxygen. \
Phase 2 holds the 10 added runs from the D-optimal augmentation for the model (A+C+F)^2 + A^2; vessel V{} is excluded (contamination) and vessel V09 has no lactate value. \
Stored models: titre with the phase 2 formula; osmolality and lactate from the linear model reduced by stepwise AICc, with the Square root transform for lactate. \
The optimiser holds the basal medium at Medium X, the current platform medium.",
            n1 + 3
        ),
    );
    let data = save(&mut e, dir, "bio-cho-fedbatch-pb-data.sdoe");
    (blank, data)
}

// ---------------------------------------------------------------------------
// Verification
// ---------------------------------------------------------------------------

fn stat(fit: &Json, name: &str) -> String {
    fit["stats"].as_array().unwrap().iter().find(|s| s[0] == json!(name)).map(|s| s[1].as_str().unwrap().to_string()).unwrap_or_default()
}

fn verify(path: &PathBuf) {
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
    if st["done"].as_u64().unwrap() == 0 {
        let blank_runs = e.project.runs.iter().filter(|r| !r.responses.is_empty()).count();
        assert_eq!(blank_runs, 0, "blank file holds response values");
        assert!(e.project.models.is_empty(), "blank file holds models");
        return;
    }
    for r in call(&mut e, "responses.list", json!({})).as_array().unwrap() {
        let rid = r["id"].as_str().unwrap();
        let fit = call(&mut e, "analysis.fit", json!({"response": rid}));
        let idn: u64 = rid.parse().unwrap();
        let vals: Vec<f64> = e.project.runs.iter().filter_map(|r| r.responses.get(&idn).copied()).collect();
        let (lo, hi) = vals.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| (a.0.min(*v), a.1.max(*v)));
        println!("   {} observed {lo} .. {hi} ({} values)", r["name"].as_str().unwrap(), vals.len());
        println!(
            "   {} ~ {}  [{}]\n      R² {}  adj R² {}  pred R² {}  n {}",
            r["name"].as_str().unwrap(),
            fit["formula"].as_str().unwrap(),
            fit["transform"],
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
            println!("      p < 0.01: {}", sig.join(", "));
        }
    }
    let res = call(&mut e, "optimize.run", json!({}));
    println!("   optimum: d = {:.3}, values {}", res["solutions"][0]["d"].as_f64().unwrap(), res["solutions"][0]["values"]);
    let html = call(&mut e, "export.report", json!({}))["html"].as_str().unwrap().len();
    println!("   report {html} bytes");
}

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("examples");
    std::fs::create_dir_all(&dir).expect("create examples directory");
    let mut files = Vec::new();
    for (blank, data) in [adhesive(&dir), suzuki(&dir), cho(&dir)] {
        files.push(blank);
        files.push(data);
    }
    for f in &files {
        println!("wrote {}", f.display());
    }
    for f in &files {
        verify(f);
    }
}
