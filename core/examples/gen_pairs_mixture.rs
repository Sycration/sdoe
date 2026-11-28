//! Generates paired example projects (blank and with synthetic data) for
//! mixture designs and Taguchi robust designs.
//!
//! Run with `cargo run --release -p sdoe-core --example gen_pairs_mixture`.
//! The program writes `examples/*-blank.sdoe` and `examples/*-data.sdoe` at the
//! workspace root, reloads every written file in a fresh engine, fits all
//! responses of the data files and previews every Taguchi inner array.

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
/// `kind` is Continuous, Discrete, Categorical or Mixture; `range` applies to
/// continuous and mixture factors, `levels` to discrete and categorical ones,
/// `condition` is the text of the condition column.
#[allow(clippy::too_many_arguments)]
fn factor(e: &mut Engine, name: &str, units: &str, kind: &str, role: &str, range: Option<(f64, f64)>, levels: Option<&str>, condition: &str) -> u64 {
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
    if !condition.is_empty() {
        set(e, "factors", row, 8, condition);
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

fn set_notes(e: &mut Engine, notes: &str) {
    call(e, "project.set", json!({"notes": notes}));
}

fn rnd(x: f64, decimals: i32) -> f64 {
    let m = 10f64.powi(decimals);
    let r = (x * m).round() / m;
    if r == 0.0 { 0.0 } else { r }
}

/// Linear coding of an actual value to [-1, 1].
fn coded(v: f64, lo: f64, hi: f64) -> f64 {
    (v - (lo + hi) / 2.0) / ((hi - lo) / 2.0)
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

fn save(e: &mut Engine, dir: &Path, file: &str) -> PathBuf {
    let text = call(e, "project.save", json!({}))["text"].as_str().unwrap().to_string();
    let path = dir.join(file);
    std::fs::write(&path, text).expect("write project file");
    path
}

/// Previews and applies a design; returns the number of runs of the preview.
fn design(e: &mut Engine, method: &str, options: Json, mode: &str, randomize: bool, seed: u64) -> usize {
    let pv = call(e, "design.preview", json!({"method": method, "options": options}));
    call(e, "design.apply", json!({"mode": mode, "randomize": randomize, "seed": seed}));
    // Removes floating-point noise of the design values (such as 1.1999999999999997).
    for run in &mut e.project.runs {
        for v in run.settings.values_mut() {
            if let Value::Num(x) = v {
                *x = rnd(*x, 6);
            }
        }
    }
    pv["runs"].as_u64().unwrap_or(0) as usize
}

fn rid(e: &mut Engine, name: &str) -> String {
    call(e, "responses.list", json!({})).as_array().unwrap().iter().find(|r| r["name"] == json!(name)).unwrap()["id"].as_str().unwrap().to_string()
}

fn stat(fit: &Json, name: &str) -> String {
    fit["stats"].as_array().unwrap().iter().find(|s| s[0] == json!(name)).map(|s| s[1].as_str().unwrap().to_string()).unwrap_or_default()
}

/// Pseudo-component coordinates of the runs for the mixture factors `ids`
/// with lower bounds `lows` and a mixture total of 1.
fn pseudo(run: &sdoe::project::Run, ids: &[u64], lows: &[f64]) -> Vec<f64> {
    let span = 1.0 - lows.iter().sum::<f64>();
    ids.iter().zip(lows).map(|(id, l)| (num(run, *id) - l) / span).collect()
}

// ---------------------------------------------------------------------------
// 1. Gluten-free bread: simplex lattice with lower bounds
// ---------------------------------------------------------------------------

fn bread_blend(dir: &Path) -> (PathBuf, PathBuf) {
    println!("Building gluten-free flour blend (simplex lattice)");
    let mut e = Engine::new();
    call(&mut e, "project.set", json!({"title": "Gluten-free bread: rice, tapioca and sorghum flour blend"}));
    let lows = [0.30, 0.10, 0.10];
    let rice = factor(&mut e, "Rice flour", "fraction of blend", "Mixture", "Controlled", Some((lows[0], 0.80)), None, "");
    let tap = factor(&mut e, "Tapioca starch", "fraction of blend", "Mixture", "Controlled", Some((lows[1], 0.60)), None, "");
    let sorg = factor(&mut e, "Sorghum flour", "fraction of blend", "Mixture", "Controlled", Some((lows[2], 0.60)), None, "");
    let y_vol = response(&mut e, "Specific volume", "mL/g", "Maximize", "2.5", "", "4.2", 2.0, 5.0);
    let y_hard = response(&mut e, "Crumb hardness", "N", "Minimize", "2", "", "9", 1.0, 3.0);
    let blank_notes = "Formulation study for a gluten-free sandwich loaf in a small bakery. The flour part of the dough (the other ingredients are fixed: 100 parts flour blend, \
90 parts water, 6 parts psyllium husk, 2 parts yeast, 2 parts salt, 4 parts sugar, 6 parts oil) is a blend of rice flour, tapioca starch and sorghum flour. \
The blend has to contain at least 30 % rice flour, 10 % tapioca starch and 10 % sorghum flour, so the three proportions add up to 1 and each lies above its lower bound; the program works with pseudo-components between the bounds. \
Plan: a degree-3 simplex lattice (the 3 pure-ish vertices, 6 points at one third and two thirds along the edges and the centroid) plus 3 axial check blends, 13 blends in all, each baked twice on different days: 26 loaves. \
One run is one loaf: 500 g of dough in a 20 cm tin, proofed 45 min at 32 degrees C and baked 40 min at 200 degrees C. \
Specific volume is the loaf volume by rapeseed displacement divided by the loaf mass after 2 h cooling (mL/g). \
Crumb hardness is the force for 25 % compression of a 25 mm crumb slice on the texture analyser after 24 h in a sealed bag (N). \
Question: which blend gives the highest volume with soft crumb? Record both responses for every loaf; a loaf that fails (collapsed, burnt) is set to Excluded.";
    set_notes(&mut e, blank_notes);
    let n = design(&mut e, "simplex_lattice", json!({"degree": 3, "centroid": false, "axial": true, "replicates": 2}), "replace", true, 2611);
    println!("    {n} runs");
    let blank = save(&mut e, dir, "bio-gluten-free-flour-lattice-blank.sdoe");

    // Synthetic loaves. The Scheffe model works in the pseudo-components.
    let mut rng = Rng::new(7301);
    let ids = [rice, tap, sorg];
    for (k, run) in e.project.runs.iter_mut().enumerate() {
        let x = pseudo(run, &ids, &lows);
        let (r, t, s) = (x[0], x[1], x[2]);
        let vol = 2.9 * r + 3.7 * t + 2.3 * s + 2.8 * r * t + 0.6 * r * s - 1.8 * t * s + 1.2 * r * t * (r - t) + 0.08 * rng.normal();
        let hard = 6.0 * r + 3.5 * t + 8.5 * s - 4.0 * r * t + 1.5 * r * s + 5.0 * t * s + 0.35 * rng.normal();
        run.responses.insert(y_vol, rnd(vol, 2));
        run.responses.insert(y_hard, rnd(hard, 1));
        run.status = RunStatus::Done;
        if s > 0.8 {
            run.note = "Crumb dry and crumbly, crust pale".into();
        }
        if t > 0.8 {
            run.note = "Very elastic dough, gummy crumb near the crust".into();
        }
        if k == 9 {
            run.status = RunStatus::Excluded;
            run.note = "Oven door opened for 3 min during the bake; loaf collapsed on one side".into();
        }
        if k == 17 {
            run.responses.remove(&y_hard);
            run.note = "Slice crumbled when cut; hardness not measured".into();
        }
    }
    set_notes(
        &mut e,
        &format!(
            "{blank_notes}\n\nThe response values in this file are simulated; no loaves were baked. \
They follow a Scheffe model in the pseudo-components (quadratic, with a small cubic term) with a synergy between rice flour and tapioca starch (volume), \
a dense, hard crumb for blends rich in sorghum flour and noise of about 0.08 mL/g and 0.35 N. Run 10 is excluded (oven door opened) and the hardness of run 18 is missing. \
The stored models start from the cubic Scheffe preset and are reduced by backward elimination, which keeps the quadratic blending terms. \
The analysis shows the highest volume on the rice-tapioca edge with the sorghum flour at its lower bound, while the hardness rises steeply with sorghum flour."
        ),
    );
    for r in [&y_vol, &y_hard] {
        let id = r.to_string();
        call(&mut e, "model.preset", json!({"response": id, "preset": "cubic"}));
        call(&mut e, "model.select", json!({"response": id, "method": "backward", "alpha": 0.1}));
    }
    let data = save(&mut e, dir, "bio-gluten-free-flour-lattice-data.sdoe");
    (blank, data)
}

// ---------------------------------------------------------------------------
// 2. Degreasing solvent blend: simplex centroid plus appended lattice
// ---------------------------------------------------------------------------

fn solvent_blend(dir: &Path) -> (PathBuf, PathBuf) {
    println!("Building degreasing solvent blend (simplex centroid, append)");
    let mut e = Engine::new();
    call(&mut e, "project.set", json!({"title": "Degreasing solvent blend: isopropanol, d-limonene and ethyl acetate"}));
    let ipa = factor(&mut e, "Isopropanol", "mass fraction", "Mixture", "Controlled", Some((0.0, 1.0)), None, "");
    let lim = factor(&mut e, "d-Limonene", "mass fraction", "Mixture", "Controlled", Some((0.0, 1.0)), None, "");
    let eta = factor(&mut e, "Ethyl acetate", "mass fraction", "Mixture", "Controlled", Some((0.0, 1.0)), None, "");
    let y_dry = response(&mut e, "Drying time", "s", "Minimize", "40", "", "250", 1.0, 4.0);
    let y_kb = response(&mut e, "Kauri-butanol value", "", "Target", "55", "70", "90", 1.0, 3.0);
    let blank_notes = "Choice of a solvent blend for the final degreasing of machined aluminium housings before bonding, in a maintenance workshop. \
The blend is made of isopropanol, d-limonene and ethyl acetate; the three mass fractions add up to 1 and any single solvent is allowed. \
Phase 1 is a simplex centroid design with axial check blends: 3 pure solvents, 3 equal binary blends, the 3-solvent centroid and 3 axial blends, 10 blends in all, each made up once (200 g, mixed 10 min). \
It supports the special cubic model, which has a term for the three-solvent blend. \
Drying time: 0.5 mL of blend on a clean 50 mm x 50 mm aluminium coupon at 23 degrees C and 50 % RH, time until the surface is visibly dry (stopwatch, seconds). \
Kauri-butanol value (solvency) is determined by titration according to the standard method; a value of about 70 dissolves the machining oil without attacking the anodised coating. \
Goals: dry as fast as possible (minimise) with a solvency value on the target of 70. Record both responses for every blend.";
    set_notes(&mut e, blank_notes);
    let n1 = design(&mut e, "simplex_centroid", json!({"axial": true, "replicates": 1}), "replace", true, 515);
    println!("    phase 1: {n1} runs");
    let blank = save(&mut e, dir, "chem-degreaser-solvent-blend-blank.sdoe");

    let mut rng = Rng::new(9917);
    let dry = |x: &[f64], rng: &mut Rng| {
        let (a, b, c) = (x[0], x[1], x[2]);
        let v = 95.0 * a + 430.0 * b + 48.0 * c - 40.0 * a * b + 20.0 * a * c - 110.0 * b * c + 900.0 * a * b * c;
        v * (1.0 + 0.025 * rng.normal()) + 1.5 * rng.normal()
    };
    let kb = |x: &[f64], rng: &mut Rng| {
        let (a, b, c) = (x[0], x[1], x[2]);
        38.0 * a + 66.0 * b + 92.0 * c + 10.0 * a * b + 8.0 * a * c - 6.0 * b * c + 60.0 * a * b * c + 0.9 * rng.normal()
    };
    let ids = [ipa, lim, eta];
    for (k, run) in e.project.runs.iter_mut().enumerate() {
        let x: Vec<f64> = ids.iter().map(|id| num(run, *id)).collect();
        run.responses.insert(y_dry, rnd(dry(&x, &mut rng), 0));
        run.responses.insert(y_kb, rnd(kb(&x, &mut rng), 1));
        run.status = RunStatus::Done;
        if k == 6 {
            run.responses.remove(&y_kb);
            run.note = "Titration overshot the end point; solvency value not recorded".into();
        }
    }
    // Phase 2: replicate blends, appended to the design.
    let n2 = design(&mut e, "simplex_lattice", json!({"degree": 2, "centroid": true, "axial": false, "replicates": 1}), "append", true, 516);
    println!("    phase 2: {n2} runs, {} in all", e.project.runs.len());
    let first = e.project.runs.len() - n2;
    let col = 4 + 3;
    let mut paste = String::new();
    for run in &e.project.runs[first..] {
        let x: Vec<f64> = ids.iter().map(|id| num(run, *id)).collect();
        // A second operator and a new bottle of d-limonene in phase 2: slightly slower drying.
        let d = dry(&x, &mut rng) * 1.02 + 2.0;
        let s = kb(&x, &mut rng) + 0.4;
        paste.push_str(&format!("{}\t{}\n", rnd(d, 0), rnd(s, 1)));
    }
    let res = call(&mut e, "sheet.paste", json!({"sheet": "runs", "row": first, "col": col, "text": paste}));
    assert!(res["errors"].as_array().map(|a| a.is_empty()).unwrap_or(true), "paste errors: {res}");
    let excl = first + 3;
    call(&mut e, "runs.set_status", json!({"rows": [excl], "status": "Excluded"}));
    e.project.runs[excl].note = "Coupon contaminated with a fingerprint before the drying test".into();
    for run in &mut e.project.runs[first..] {
        if run.note.is_empty() {
            run.note = "Phase 2 replicate blend".into();
        }
    }
    set_notes(
        &mut e,
        &format!(
            "{blank_notes}\n\nPhase 2: the 3 pure solvents, the 3 equal binary blends and the centroid were made up again as a second simplex lattice (degree 2) and appended to the design. \
Both responses of these 7 runs were entered by pasting the lab sheet into the Runs sheet. They come from a second operator and a new bottle of d-limonene.\n\n\
The response values in this file are simulated; no blends were tested. They follow a special cubic model with a slow, strongly solvating d-limonene, fast ethyl acetate, \
a drying time that is lower than the average for limonene-ethyl acetate blends and a positive three-solvent term. Run 7 has no solvency value and run 14 (phase 2) is excluded. \
The stored models are the special cubic model entered by hand. The analysis shows how the drying time falls with ethyl acetate, that limonene-rich blends dry slowly, and that a solvency near 70 is reached with about 45 % isopropanol and 55 % ethyl acetate."
        ),
    );
    for r in [&y_dry, &y_kb] {
        call(&mut e, "model.set", json!({"response": r.to_string(), "formula": "A + B + C + A*B + A*C + B*C + A*B*C"}));
    }
    let data = save(&mut e, dir, "chem-degreaser-solvent-blend-data.sdoe");
    (blank, data)
}

// ---------------------------------------------------------------------------
// 3. Film lamination: Taguchi L18 with 2 noise factors
// ---------------------------------------------------------------------------

fn lamination(dir: &Path) -> (PathBuf, PathBuf) {
    println!("Building film lamination (Taguchi L18)");
    let mut e = Engine::new();
    call(&mut e, "project.set", json!({"title": "Hot-melt lamination of packaging film: robust parameter design"}));
    let ad = factor(&mut e, "Adhesive", "", "Categorical", "Controlled", None, Some("EVA, Polyolefin"), "");
    let tmp = factor(&mut e, "Application temperature", "°C", "Continuous", "Controlled", Some((140.0, 180.0)), None, "");
    let coat = factor(&mut e, "Coat weight", "g/m²", "Continuous", "Controlled", Some((1.5, 3.5)), None, "");
    let spd = factor(&mut e, "Line speed", "m/min", "Continuous", "Controlled", Some((80.0, 160.0)), None, "");
    let prs = factor(&mut e, "Nip pressure", "bar", "Continuous", "Controlled", Some((2.0, 5.0)), None, "");
    let chill = factor(&mut e, "Chill-roll temperature", "°C", "Continuous", "Controlled", Some((10.0, 25.0)), None, "");
    let amb = factor(&mut e, "Ambient temperature", "°C", "Discrete", "Noise", None, Some("15, 30"), "");
    let sen = factor(&mut e, "Film surface energy", "mN/m", "Discrete", "Noise", None, Some("36, 42"), "");
    let y_peel = response(&mut e, "Peel strength", "N/15 mm", "Target", "4.5", "6", "7.5", 1.0, 5.0);
    let y_curl = response(&mut e, "Curl", "mm", "Minimize", "0", "", "8", 1.0, 3.0);
    let blank_notes = "Robust parameter design for a PET/PE laminate on a solvent-free hot-melt laminating line (packaging for frozen food). \
Six process settings are controlled: adhesive type (EVA or polyolefin hot-melt), application temperature, coat weight, line speed, nip pressure and chill-roll temperature. \
They form an L18 inner array (18 settings; the adhesive type takes the two-level column, the five continuous settings use three levels). \
Two conditions cannot be controlled in production and form the outer array (full factorial, 4 conditions): the hall temperature (15 or 30 degrees C, winter to summer) and the surface energy of the printed PET film (36 mN/m for film at the end of its corona-treatment life, 42 mN/m for fresh film). \
Every inner setting is run under all 4 outer conditions: 72 runs. A run is one 200 m roll of laminate; samples are cut after the first 50 m. \
Peel strength is the mean of 5 strips of 15 mm width, T-peel at 300 mm/min after 24 h (target 6 N/15 mm). Curl is the height of the corners of an A4 sheet lying on a flat table after 24 h (mm). \
Question: which controlled settings give a peel strength on target that changes little with hall temperature and film surface energy? \
Analyse with Analysis > Robustness (nominal-the-best for peel strength, smaller-the-better for curl) and model the control x noise interactions.";
    set_notes(&mut e, blank_notes);
    let n = design(&mut e, "taguchi", json!({"levels": 3, "inner": "L18", "outer": "full"}), "replace", true, 1818);
    println!("    {n} runs");
    assert_eq!(n, 72);
    let blank = save(&mut e, dir, "mfg-film-lamination-taguchi-blank.sdoe");

    let mut rng = Rng::new(1802);
    let order: Vec<usize> = (0..e.project.runs.len()).collect();
    for &i in &order {
        let run = &mut e.project.runs[i];
        let t = if text(run, ad) == "EVA" { 1.0 } else { -1.0 };
        let a = coded(num(run, tmp), 140.0, 180.0);
        let c = coded(num(run, coat), 1.5, 3.5);
        let d = coded(num(run, spd), 80.0, 160.0);
        let p = coded(num(run, prs), 2.0, 5.0);
        let h = coded(num(run, chill), 10.0, 25.0);
        let ta = coded(num(run, amb), 15.0, 30.0);
        let s = coded(num(run, sen), 36.0, 42.0);
        // Surface energy matters less at higher application temperature, with
        // more coat and with the polyolefin adhesive; hall temperature matters
        // most at high line speed.
        let s_eff = 0.65 * s * (1.0 - 0.45 * a - 0.25 * c + 0.2 * t);
        let t_eff = 0.35 * ta * (1.0 + 0.6 * d - 0.3 * h);
        let peel = 6.0 + 0.45 * t + 0.55 * a - 0.45 * a * a + 0.95 * c - 0.35 * d + 0.3 * p - 0.1 * h + 0.2 * c * p + s_eff + t_eff + 0.14 * rng.normal();
        let curl = 3.2 - 0.5 * t + 0.6 * c + 0.45 * a - 0.75 * h + 0.35 * d + 0.3 * h * h - 0.25 * a * h + 0.25 * ta * (1.0 + 0.4 * c) + 0.1 * s + 0.22 * rng.normal();
        run.responses.insert(y_peel, rnd(peel.max(0.5), 2));
        run.responses.insert(y_curl, rnd(curl.max(0.1), 1));
        run.status = RunStatus::Done;
    }
    e.project.runs[31].responses.remove(&y_curl);
    e.project.runs[31].note = "Sheet cut from a creased part of the roll; curl not measured".into();
    e.project.runs[58].status = RunStatus::Excluded;
    e.project.runs[58].note = "Web break at the nip after 30 m; roll discarded, data not representative".into();
    e.project.runs[7].note = "Hot-melt tank refilled before this roll".into();
    set_notes(
        &mut e,
        &format!(
            "{blank_notes}\n\nThe response values in this file are simulated; no film was laminated. \
In the simulation a low surface energy lowers the peel strength, and this effect is smaller at a higher application temperature, with a higher coat weight and with the polyolefin adhesive; \
a cold hall lowers the peel strength mostly at high line speed. Run 59 is excluded (web break) and the curl of run 32 is missing. \
The stored models contain main effects, squares and control x noise interactions, reduced by stepwise selection (AICc). \
The optimiser treats both noise factors as random (hall temperature 22 degrees C with SD 5, surface energy 39 mN/m with SD 2), so the settings it finds are robust to them."
        ),
    );
    for r in [&y_peel, &y_curl] {
        let id = r.to_string();
        call(&mut e, "model.preset", json!({"response": id, "preset": "quadratic"}));
        call(&mut e, "model.select", json!({"response": id, "method": "aicc"}));
    }
    call(
        &mut e,
        "optimize.set",
        json!({"env": {
            amb.to_string(): {"mode": "random", "mean": "22", "sd": "5"},
            sen.to_string(): {"mode": "random", "mean": "39", "sd": "2"},
        }}),
    );
    let data = save(&mut e, dir, "mfg-film-lamination-taguchi-data.sdoe");
    (blank, data)
}

// ---------------------------------------------------------------------------
// 4. Lettuce biostimulant: Taguchi L8 with an outer array of 4 noise factors
// ---------------------------------------------------------------------------

fn lettuce(dir: &Path) -> (PathBuf, PathBuf) {
    println!("Building lettuce biostimulant (Taguchi L8)");
    let mut e = Engine::new();
    call(&mut e, "project.set", json!({"title": "Indoor lettuce: robust cultivation settings with a seaweed biostimulant"}));
    let sys = factor(&mut e, "Growing system", "", "Categorical", "Controlled", None, Some("Hydroponic, Peat"), "");
    let ec = factor(&mut e, "Nutrient solution EC", "dS/m", "Continuous", "Controlled", Some((1.2, 2.4)), None, "Growing system != Peat");
    let dose = factor(&mut e, "Biostimulant dose", "mL/L", "Continuous", "Controlled", Some((0.0, 3.0)), None, "");
    let dens = factor(&mut e, "Planting density", "plants/m²", "Continuous", "Controlled", Some((25.0, 45.0)), None, "");
    let age = factor(&mut e, "Harvest age", "d", "Continuous", "Controlled", Some((28.0, 36.0)), None, "");
    let nt = factor(&mut e, "Night temperature", "°C", "Continuous", "Noise", Some((14.0, 20.0)), None, "");
    let light = factor(&mut e, "Light intensity", "µmol/m²/s", "Discrete", "Noise", None, Some("200, 300"), "");
    let rh = factor(&mut e, "Relative humidity", "%", "Continuous", "Noise", Some((50.0, 80.0)), None, "");
    let lot = factor(&mut e, "Seed lot", "", "Categorical", "Noise", None, Some("Lot 1, Lot 2"), "");
    let y_mass = response(&mut e, "Fresh mass", "g/plant", "Maximize", "70", "", "140", 1.0, 5.0);
    let y_no3 = response(&mut e, "Leaf nitrate", "mg/kg", "Minimize", "1500", "", "4500", 1.0, 2.0);
    let blank_notes = "Cultivation trial for butterhead lettuce in climate chambers (growing rooms with LED light), testing a seaweed-extract biostimulant. \
The grower wants cultivation settings that give a high fresh mass in every season of the year, whatever the room does. \
Controlled factors (inner array L8): growing system (hydroponic NFT channels or peat blocks in trays), nutrient solution EC (only applies to the hydroponic system; peat trays are fed with a fixed schedule, so the cell is empty there), \
biostimulant dose in the irrigation water, planting density and harvest age in days after sowing. \
Noise factors (outer array, a half fraction of the 16 combinations of 4 factors, 8 conditions): night temperature, light intensity (200 or 300 umol/m2/s PAR), relative humidity and seed lot. \
Each inner setting is grown under each of the 8 outer conditions: 64 runs; a run is one tray of 12 plants in one chamber. \
Fresh mass is the mean of the 6 centre plants of the tray, cut at the root collar and weighed at once. Leaf nitrate is measured on a pooled sample of the same 6 plants (ion chromatography); the EU limit for lettuce is 5000 mg/kg. \
Question: which settings give a high fresh mass that changes little with the noise factors? Analyse with Analysis > Robustness (larger-is-better for fresh mass).";
    set_notes(&mut e, blank_notes);
    let n = design(&mut e, "taguchi", json!({"levels": 2, "inner": "L8", "outer": "array"}), "replace", true, 808);
    println!("    {n} runs");
    let blank = save(&mut e, dir, "bio-lettuce-biostimulant-taguchi-blank.sdoe");

    let mut rng = Rng::new(5521);
    for run in e.project.runs.iter_mut() {
        let hydro = text(run, sys) == "Hydroponic";
        let h = if hydro { 1.0 } else { -1.0 };
        let c = coded(num(run, dose), 0.0, 3.0);
        let d = coded(num(run, dens), 25.0, 45.0);
        let g = coded(num(run, age), 28.0, 36.0);
        let ecc = if hydro { coded(num(run, ec), 1.2, 2.4) } else { 0.0 };
        let tn = coded(num(run, nt), 14.0, 20.0);
        let li = coded(num(run, light), 200.0, 300.0);
        let hu = coded(num(run, rh), 50.0, 80.0);
        let sl = if text(run, lot) == "Lot 1" { -1.0 } else { 1.0 };
        // The biostimulant makes the plants less sensitive to the night
        // temperature; the peat system is more sensitive to light.
        let t_eff = 6.0 * tn * (1.0 - 0.55 * (c + 1.0) / 2.0);
        let l_eff = (8.0 - 3.0 * h) * li;
        let mass = 98.0 + 11.0 * h + 8.0 * ecc + 5.5 * c - 9.0 * d + 13.0 * g + 2.0 * g * c + t_eff + l_eff + 3.0 * sl + 1.8 * hu - 2.5 * c * li + 3.2 * rng.normal();
        let no3 = 2700.0 + 650.0 * h + 320.0 * ecc - 330.0 * li - 140.0 * g + 90.0 * d - 80.0 * c + 60.0 * hu + 110.0 * rng.normal();
        run.responses.insert(y_mass, rnd(mass, 1));
        run.responses.insert(y_no3, rnd(no3.max(300.0), 0));
        run.status = RunStatus::Done;
    }
    e.project.runs[12].status = RunStatus::Excluded;
    e.project.runs[12].note = "Chamber 3 lost cooling overnight (air above 28 degrees C); tray not comparable".into();
    e.project.runs[40].responses.remove(&y_no3);
    e.project.runs[40].note = "Nitrate sample lost in the lab (vial broke in the autosampler)".into();
    e.project.runs[5].note = "Tip burn on 3 of 12 plants, mass recorded as measured".into();
    set_notes(
        &mut e,
        &format!(
            "{blank_notes}\n\nThe response values in this file are simulated; no plants were grown. \
In the simulation the hydroponic system, a higher EC (hydroponics only), a higher dose, a later harvest and a thinner stand all raise the fresh mass, \
light is the strongest noise factor, and the biostimulant dose reduces the effect of the night temperature on the mass, so the dose is the robustness factor. Leaf nitrate is higher in hydroponics and falls with light. \
Run 13 is excluded (chamber failure) and the nitrate value of run 41 is missing. \
The stored models are the 2-factor-interaction presets reduced by stepwise selection (AICc). The optimiser holds all four noise factors random around the chamber set points of the commercial farm."
        ),
    );
    for r in [&y_mass, &y_no3] {
        let id = r.to_string();
        call(&mut e, "model.preset", json!({"response": id, "preset": "2fi"}));
        call(&mut e, "model.select", json!({"response": id, "method": "aicc"}));
    }
    call(
        &mut e,
        "optimize.set",
        json!({"env": {
            nt.to_string(): {"mode": "random", "mean": "17", "sd": "2"},
            light.to_string(): {"mode": "random", "mean": "250", "sd": "50"},
            rh.to_string(): {"mode": "random", "mean": "65", "sd": "8"},
            lot.to_string(): {"mode": "random"},
        }}),
    );
    let data = save(&mut e, dir, "bio-lettuce-biostimulant-taguchi-data.sdoe");
    (blank, data)
}

// ---------------------------------------------------------------------------
// Taguchi inner arrays: throw-away previews
// ---------------------------------------------------------------------------

fn inner_array_checks() {
    println!("\n== Taguchi inner array previews ==");
    // (inner array, levels option, number of factors, factor kind, level list)
    let cases: [(&str, u32, usize, &str, &str); 5] = [
        ("L16b", 2, 5, "Categorical", "w, x, y, z"),
        ("L12", 2, 9, "Continuous", ""),
        ("L25", 2, 6, "Categorical", "p, q, r, s, t"),
        ("L27", 3, 8, "Continuous", ""),
        ("L32", 2, 17, "Continuous", ""),
    ];
    for (inner, levels, k, kind, lv) in cases {
        let mut e = Engine::new();
        for i in 0..k {
            let name = format!("Factor {}", i + 1);
            if kind == "Categorical" {
                factor(&mut e, &name, "", kind, "Controlled", None, Some(lv), "");
            } else {
                factor(&mut e, &name, "", kind, "Controlled", Some((0.0, 10.0)), None, "");
            }
        }
        // One two-level noise factor gives an outer array of 2 conditions.
        factor(&mut e, "Noise", "", "Continuous", "Noise", Some((0.0, 1.0)), None, "");
        match try_call(&mut e, "design.preview", json!({"method": "taguchi", "options": {"levels": levels, "inner": inner, "outer": "full"}})) {
            Ok(pv) => println!("   {inner}: {k} {kind} factors + 1 noise factor -> {} runs ({})", pv["runs"], pv["notes"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).next().unwrap_or("")).unwrap_or("")),
            Err(err) => println!("   {inner}: {k} {kind} factors -> error: {err}"),
        }
    }
}

// ---------------------------------------------------------------------------
// Verification
// ---------------------------------------------------------------------------

fn open(path: &Path) -> Engine {
    let text = std::fs::read_to_string(path).expect("read back");
    let mut e = Engine::new();
    call(&mut e, "project.open", json!({"text": text}));
    e
}

fn verify(path: &Path) {
    let mut e = open(path);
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
        for r in &e.project.runs {
            assert!(r.responses.is_empty(), "blank file holds response values");
        }
        return;
    }
    for r in call(&mut e, "responses.list", json!({})).as_array().unwrap() {
        let id = r["id"].as_str().unwrap();
        let fit = call(&mut e, "analysis.fit", json!({"response": id}));
        let idn: u64 = id.parse().unwrap();
        let vals: Vec<f64> = e.project.runs.iter().filter_map(|r| r.responses.get(&idn).copied()).collect();
        let (lo, hi) = vals.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| (a.0.min(*v), a.1.max(*v)));
        println!(
            "   {} observed {lo} .. {hi} ({} values)\n      ~ {}\n      R² {}  adj R² {}  pred R² {}  n {}",
            r["name"].as_str().unwrap(),
            vals.len(),
            fit["formula"].as_str().unwrap(),
            stat(&fit, "R²"),
            stat(&fit, "Adjusted R²"),
            stat(&fit, "Predicted R²"),
            stat(&fit, "Runs used")
        );
        for w in fit["warnings"].as_array().unwrap() {
            println!("      ! {}", w.as_str().unwrap());
        }
    }
    let opt = call(&mut e, "optimize.run", json!({}));
    println!("   optimum: d = {:.3}, values {}", opt["solutions"][0]["d"].as_f64().unwrap_or(0.0), opt["solutions"][0]["values"]);
    let html = call(&mut e, "export.report", json!({}))["html"].as_str().unwrap().len();
    println!("   report {html} bytes");
}

fn robustness(path: &Path, response: &str, sn: &str) {
    let mut e = open(path);
    let id = rid(&mut e, response);
    let res = call(&mut e, "analysis.robustness", json!({"response": id, "sn": sn}));
    println!("\n   robustness {response} ({sn}) in {}:", path.file_name().unwrap().to_string_lossy());
    println!("      keys: {}", res.as_object().unwrap().keys().cloned().collect::<Vec<_>>().join(", "));
    println!("      best: {}", res["best"]);
    if let Some(t) = res["table"].as_object() {
        println!("      table keys: {}", t.keys().cloned().collect::<Vec<_>>().join(", "));
    }
    println!("      table: {}", res["table"].to_string().chars().take(700).collect::<String>());
}

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("examples");
    std::fs::create_dir_all(&dir).expect("create examples directory");
    let pairs = [bread_blend(&dir), solvent_blend(&dir), lamination(&dir), lettuce(&dir)];
    for (b, d) in &pairs {
        println!("wrote {}\nwrote {}", b.display(), d.display());
    }
    for (b, d) in &pairs {
        verify(b);
        verify(d);
    }
    robustness(&pairs[2].1, "Peel strength", "nominal");
    robustness(&pairs[2].1, "Curl", "smaller");
    robustness(&pairs[3].1, "Fresh mass", "larger");
    inner_array_checks();
}
