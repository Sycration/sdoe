//! Generates manufacturing and materials example projects for sdoe, each as a
//! pair: a blank file (factors, responses and the planned design) and a data
//! file (the same runs with simulated responses, stored models and optimiser
//! settings).
//!
//! Run with `cargo run --release -p sdoe-core --example gen_manufacturing`.
//! The program writes `examples/mfg-*-blank.sdoe` and `examples/mfg-*-data.sdoe`
//! at the workspace root, reloads every file in a fresh engine and prints a
//! verification summary.
//!
//! All data are simulated from fixed seeds, so repeated runs produce
//! identical files.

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

/// Adds a factor through the factor sheet and returns its id.
/// `kind` is Continuous, Discrete, Categorical or Mixture; `levels` is used
/// by discrete and categorical factors, `lo`/`hi` by the others.
#[allow(clippy::too_many_arguments)]
fn factor(e: &mut Engine, name: &str, units: &str, kind: &str, role: &str, lo: f64, hi: f64, levels: &str) -> u64 {
    let row = e.project.factors.len();
    set(e, "factors", row, 1, name);
    set(e, "factors", row, 2, units);
    set(e, "factors", row, 3, kind);
    set(e, "factors", row, 4, role);
    match kind {
        "Continuous" | "Mixture" => {
            // High first: the default range is [-1, 1] (or [0, total] for mixtures).
            set(e, "factors", row, 6, &lo_hi_text(hi));
            set(e, "factors", row, 5, &lo_hi_text(lo));
        }
        _ => set(e, "factors", row, 7, levels),
    }
    e.project.factors[row].id
}

fn lo_hi_text(v: f64) -> String {
    format!("{v}")
}

/// Adds a response through the response sheet and returns its id.
/// Limits are given as text so that empty cells stay empty.
#[allow(clippy::too_many_arguments)]
fn response(e: &mut Engine, name: &str, units: &str, goal: &str, lower: &str, target: &str, upper: &str, weight: f64, importance: f64) -> u64 {
    let row = e.project.responses.len();
    set(e, "responses", row, 0, name);
    set(e, "responses", row, 1, units);
    set(e, "responses", row, 2, goal);
    set(e, "responses", row, 3, lower);
    set(e, "responses", row, 4, target);
    set(e, "responses", row, 5, upper);
    set(e, "responses", row, 6, &format!("{weight}"));
    set(e, "responses", row, 7, &format!("{importance}"));
    e.project.responses[row].id
}

fn apply_design(e: &mut Engine, method: &str, options: Json, seed: u64) -> usize {
    let pv = call(e, "design.preview", json!({"method": method, "options": options}));
    for n in pv["notes"].as_array().into_iter().flatten() {
        println!("    design note: {}", n.as_str().unwrap_or(""));
    }
    call(e, "design.apply", json!({"mode": "replace", "randomize": true, "seed": seed}));
    // Settings are rounded to 6 decimals (optimal mixture blends otherwise carry long fractions).
    for run in e.project.runs.iter_mut() {
        for v in run.settings.values_mut() {
            if let Value::Num(x) = v {
                *x = round(*x, 6);
            }
        }
    }
    e.project.runs.len()
}

fn save(e: &mut Engine, dir: &Path, file: &str) -> PathBuf {
    let text = call(e, "project.save", json!({}))["text"].as_str().unwrap().to_string();
    let path = dir.join(file);
    std::fs::write(&path, text).expect("write project file");
    path
}

// ---------------------------------------------------------------------------
// Numeric helpers
// ---------------------------------------------------------------------------

fn round(x: f64, decimals: i32) -> f64 {
    let s = 10f64.powi(decimals);
    let r = (x * s).round() / s;
    if r == 0.0 { 0.0 } else { r }
}

/// Rounds to the nearest multiple of `step` (e.g. 5 mm for slump readings).
fn round_step(x: f64, step: f64) -> f64 {
    (x / step).round() * step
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
        Value::Num(x) => format!("{x}"),
    }
}

/// Indices of the runs sorted by run order.
fn by_run_order(e: &Engine) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..e.project.runs.len()).collect();
    idx.sort_by_key(|&i| e.project.runs[i].run_order);
    idx
}


/// Builds the blank file (setup and design) and the data file (the same setup
/// and design, then `fill`), and checks that both hold identical runs.
fn pair<T>(
    dir: &Path,
    slug: &str,
    setup: impl Fn(&mut Engine, bool) -> T,
    design: impl Fn(&mut Engine, &T),
    fill: impl Fn(&mut Engine, &T),
) -> (PathBuf, PathBuf) {
    println!("Building {slug}");
    let mut e = Engine::new();
    let t = setup(&mut e, true);
    design(&mut e, &t);
    let planned = snapshot(&e);
    let blank = save(&mut e, dir, &format!("{slug}-blank.sdoe"));

    let mut e = Engine::new();
    let t = setup(&mut e, false);
    design(&mut e, &t);
    assert_eq!(planned, snapshot(&e), "blank and data designs differ");
    fill(&mut e, &t);
    let data = save(&mut e, dir, &format!("{slug}-data.sdoe"));
    (blank, data)
}

/// Settings of the controlled and noise factors of every run, in run order.
fn snapshot(e: &Engine) -> String {
    let ids: Vec<u64> = e.project.factors.iter().filter(|f| f.role != sdoe::project::Role::Environmental).map(|f| f.id).collect();
    e.project.runs.iter().map(|r| ids.iter().map(|id| format!("{:?}", r.settings.get(id))).collect::<Vec<_>>().join("|") + &format!("#{}", r.run_order)).collect::<Vec<_>>().join("\n")
}

// ---------------------------------------------------------------------------
// 1. Injection moulding: combined-array robust design
// ---------------------------------------------------------------------------

struct Moulding {
    melt: u64,
    hold: u64,
    cool: u64,
    mould: u64,
    lot: u64,
    hum: u64,
    shrink: u64,
    weight: u64,
    warp: u64,
}

fn moulding_setup(e: &mut Engine, blank: bool) -> Moulding {
    let common = "Robust parameter study for an unfilled PA6 connector housing on a 110 t machine with a 2-cavity hot-runner mould. \
Four machine settings are varied: melt temperature, hold pressure, cooling time and mould temperature. Two noise factors vary in production and cannot be held constant: \
the resin lot (two lots with different viscosity) and the humidity at which the parts are conditioned. Both are set on purpose in the experiment. \
Each run is one machine condition with one resin lot and one conditioning humidity; five parts are collected after the process has stabilised and the recorded values are the averages. \
Shrinkage is measured on the 40 mm length after 24 h conditioning (target 1.20 %), weight on a 0.01 g balance and warpage as flatness deviation on the CMM. \
The question is which machine settings give a shrinkage close to target that changes little between resin lots and humidities.";
    let notes = if blank {
        format!(
            "{common}\n\nPlan: a combined-array design. A D-optimal design of 36 runs for a model with all main effects and two-factor interactions of the machine settings and the noise factors, \
squares of hold pressure and cooling time, so that the control × noise interactions (the way a machine setting changes the effect of a noise factor) can be estimated with fewer runs than a crossed array. \
Record the three responses of each run. Note any short shot in the run notes and set the run to Excluded."
        )
    } else {
        format!(
            "{common}\n\nThe values in this file are simulated (generated from a plausible moulding model with random noise); they are not measurements. \
The design is the 36-run combined array. Analysis: shrinkage falls with hold pressure and cooling time and rises with mould temperature; the lot-to-lot difference is smaller at high hold pressure and the humidity effect is smaller with a warm mould, \
so hold pressure and mould temperature are the settings that make the part robust. Weight depends mainly on hold pressure; warpage is lowest at a long cooling time. \
The optimiser averages over both noise factors. One run was a short shot (excluded) and one weight is missing."
        )
    };
    call(e, "project.set", json!({"title": "Injection moulding of a PA6 connector housing: robust parameter design", "notes": notes}));
    let melt = factor(e, "Melt temperature", "°C", "Continuous", "Controlled", 230.0, 270.0, "");
    let hold = factor(e, "Hold pressure", "bar", "Continuous", "Controlled", 400.0, 700.0, "");
    let cool = factor(e, "Cooling time", "s", "Continuous", "Controlled", 8.0, 16.0, "");
    let mould = factor(e, "Mould temperature", "°C", "Continuous", "Controlled", 50.0, 90.0, "");
    let lot = factor(e, "Resin lot", "", "Categorical", "Noise", 0.0, 0.0, "Lot 4471, Lot 4518");
    let hum = factor(e, "Conditioning humidity", "%RH", "Discrete", "Noise", 0.0, 0.0, "35, 65");
    let shrink = response(e, "Shrinkage", "%", "Target", "1.1", "1.2", "1.3", 1.0, 5.0);
    let weight = response(e, "Part weight", "g", "In range", "18.4", "", "18.9", 1.0, 2.0);
    let warp = response(e, "Warpage", "mm", "Minimize", "0.05", "", "0.25", 1.0, 3.0);
    Moulding { melt, hold, cool, mould, lot, hum, shrink, weight, warp }
}

fn moulding_design(e: &mut Engine, _m: &Moulding) {
    let formula = "(\"Melt temperature\" + \"Hold pressure\" + \"Cooling time\" + \"Mould temperature\" + \"Resin lot\" + \"Conditioning humidity\")^2 + \"Hold pressure\"^2 + \"Cooling time\"^2";
    let n = apply_design(e, "optimal", json!({"criterion": "D", "model": "custom", "formula": formula, "runs": 36, "starts": 60, "seed": 29}), 1207);
    println!("    {n} runs");
}

fn moulding_fill(e: &mut Engine, m: &Moulding) {
    let mut rng = Rng::new(4471);
    let order = by_run_order(e);
    // Short shot: the run with the lowest melt temperature and hold pressure
    // among those with the higher-viscosity lot at the higher humidity.
    let short = order
        .iter()
        .copied()
        .filter(|&i| {
            let r = &e.project.runs[i];
            text(r, m.lot) == "Lot 4518" && coded(num(r, m.hum), 35.0, 65.0) > 0.0
        })
        .min_by(|&x, &y| {
            let sc = |i: usize| {
                let r = &e.project.runs[i];
                coded(num(r, m.melt), 230.0, 270.0) + coded(num(r, m.hold), 400.0, 700.0)
            };
            sc(x).partial_cmp(&sc(y)).unwrap()
        })
        .expect("a run with lot 4518 at high humidity");
    for (k, &i) in order.iter().enumerate() {
        let run = &mut e.project.runs[i];
        let a = coded(num(run, m.melt), 230.0, 270.0);
        let b = coded(num(run, m.hold), 400.0, 700.0);
        let c = coded(num(run, m.cool), 8.0, 16.0);
        let d = coded(num(run, m.mould), 50.0, 90.0);
        let l = if text(run, m.lot) == "Lot 4471" { -1.0 } else { 1.0 };
        let h = coded(num(run, m.hum), 35.0, 65.0);
        // The lot-to-lot difference is smaller at higher hold pressure, and the
        // humidity sensitivity is smaller with a warmer mould.
        let lot_eff = 0.085 * l * (1.0 - 0.85 * (b + 1.0) / 2.0);
        let hum_eff = 0.050 * h * (1.0 - 0.6 * d);
        let s = 1.24 + 0.04 * a - 0.11 * b + 0.035 * b * b - 0.045 * c + 0.07 * d + 0.02 * a * d + lot_eff + hum_eff + 0.010 * rng.normal();
        let w = 18.62 + 0.05 * a + 0.13 * b - 0.04 * b * b + 0.03 * c - 0.02 * d + 0.035 * l + 0.025 * h + 0.012 * rng.normal();
        let wp = 0.13 - 0.045 * c + 0.02 * c * c + 0.03 * d + 0.012 * a - 0.015 * b + 0.012 * l * (1.0 - 0.5 * c) + 0.006 * h + 0.006 * rng.normal();
        run.status = RunStatus::Done;
        if i == short {
            run.status = RunStatus::Excluded;
            run.note = "Short shot: latch tip not filled on cavity 2; no parts measured".into();
            continue;
        }
        run.responses.insert(m.shrink, round(s, 3));
        run.responses.insert(m.warp, round(wp.max(0.02), 3));
        if k == 22 {
            run.note = "Balance out of calibration during this condition; weight not recorded".into();
        } else {
            run.responses.insert(m.weight, round(w, 2));
        }
    }
    for r in [m.shrink, m.weight, m.warp] {
        call(e, "model.preset", json!({"response": r.to_string(), "preset": "quadratic"}));
        let sel = call(e, "model.select", json!({"response": r.to_string(), "method": "aicc"}));
        println!("    reduced model: {}", sel["formula"].as_str().unwrap_or(""));
    }
    // Both noise factors are averaged over in the optimiser.
    call(e, "optimize.set", json!({"env": {m.lot.to_string(): {"mode": "random"}, m.hum.to_string(): {"mode": "random"}}}));
}

// ---------------------------------------------------------------------------
// 2. FDM 3D printing: I-optimal design with mixed factor types
// ---------------------------------------------------------------------------

struct Fdm {
    layer: u64,
    mat: u64,
    temp: u64,
    speed: u64,
    moist: u64,
    ts: u64,
    de: u64,
}

fn fdm_setup(e: &mut Engine, blank: bool) -> Fdm {
    let common = "ISO 527-2 type 1A tensile bars printed flat (XY, ±45° raster, 3 perimeters) on an enclosed FDM printer with a 0.4 mm \
nozzle. Nozzle temperature is set as an offset from each material's datasheet value (PLA 210 °C, PETG 240 °C, ABS 250 °C). \
Spools stay on the printer between prints, so the filament moisture content rises over the campaign; it is measured with a \
moisture analyser before each print and recorded as an environmental factor. Tensile strength is the mean of three bars per run; dimensional error is the mean absolute deviation \
of three 20.00 mm reference features printed on the same plate.";
    let notes = if blank {
        format!(
            "{common}\n\nPlan: an I-optimal design of 34 runs for a quadratic model in layer height, material, nozzle temperature offset and print speed. \
Measure the filament moisture before each print and enter it in the environmental column. If a spool is dried during the campaign, write it in the run notes."
        )
    } else {
        format!(
            "{common}\n\nThe values in this file are simulated (generated from a plausible printing model with random noise); they are not measurements. \
The PETG spool was dried once during the campaign (see run notes), so its moisture drops part-way through. \
Analysis: strength falls with layer height, print speed and moisture, the moisture effect is larger at a higher nozzle temperature, and PLA is stronger than PETG and ABS; \
dimensional error grows with layer height and speed and is largest for ABS. The stored strength model includes the moisture interactions. One ABS print warped off the bed (excluded) and one strength value is missing."
        )
    };
    call(e, "project.set", json!({"title": "FDM tensile bars: layer height, material, nozzle temperature and print speed", "notes": notes}));
    let layer = factor(e, "Layer height", "mm", "Discrete", "Controlled", 0.0, 0.0, "0.1, 0.15, 0.2, 0.3");
    let mat = factor(e, "Material", "", "Categorical", "Controlled", 0.0, 0.0, "PLA, PETG, ABS");
    let temp = factor(e, "Nozzle temperature offset", "°C", "Continuous", "Controlled", -15.0, 15.0, "");
    let speed = factor(e, "Print speed", "mm/s", "Continuous", "Controlled", 30.0, 90.0, "");
    let moist = factor(e, "Filament moisture", "%", "Continuous", "Environmental", 0.05, 0.35, "");
    let ts = response(e, "Tensile strength", "MPa", "Maximize", "30", "", "55", 1.0, 4.0);
    let de = response(e, "Dimensional error", "mm", "Minimize", "0.03", "", "0.20", 1.0, 3.0);
    Fdm { layer, mat, temp, speed, moist, ts, de }
}

fn fdm_design(e: &mut Engine, _f: &Fdm) {
    let n = apply_design(e, "optimal", json!({"criterion": "I", "model": "quadratic", "runs": 34, "starts": 30, "seed": 17}), 3301);
    println!("    {n} runs");
}

fn fdm_fill(e: &mut Engine, f: &Fdm) {
    let mut rng = Rng::new(3302);
    let order = by_run_order(e);
    // Moisture of each spool (% w/w): starting value and uptake per print (about 1.5 h).
    let mut spool: std::collections::BTreeMap<&str, f64> = [("PLA", 0.09), ("PETG", 0.11), ("ABS", 0.13)].into_iter().collect();
    let uptake: std::collections::BTreeMap<&str, f64> = [("PLA", 0.006), ("PETG", 0.016), ("ABS", 0.009)].into_iter().collect();
    let mut petg_dried = false;
    for (k, &i) in order.iter().enumerate() {
        let run = &mut e.project.runs[i];
        let m_name = text(run, f.mat);
        let key: &str = match m_name.as_str() {
            "PLA" => "PLA",
            "PETG" => "PETG",
            _ => "ABS",
        };
        if key == "PETG" && !petg_dried && k >= 18 {
            spool.insert("PETG", 0.05);
            petg_dried = true;
            run.note = "PETG spool dried 6 h at 65 °C before this print".into();
        }
        let m_true = spool[key];
        let m_meas = round((m_true + 0.008 * rng.normal()).max(0.02), 2);
        spool.insert(key, m_true + uptake[key] * (0.8 + 0.4 * rng.uniform()));
        run.settings.insert(f.moist, Value::Num(m_meas));

        let lh = (num(run, f.layer) - 0.2) / 0.1;
        let tc = coded(num(run, f.temp), -15.0, 15.0);
        let sp = coded(num(run, f.speed), 30.0, 90.0);
        let mc = m_true - 0.25;
        let base = match key {
            "PLA" => 52.0,
            "PETG" => 45.0,
            _ => 37.0,
        };
        // Strength decreases with moisture, more so at higher nozzle temperature (hydrolysis, steam voids).
        let strength = base - 3.2 * lh - 1.0 * lh * lh + 2.4 * tc - 1.6 * tc * tc - 2.1 * sp + 0.9 * tc * sp - 11.0 * mc - 13.0 * mc * tc + 0.9 * rng.normal();
        let mat_err = match key {
            "PLA" => 0.0,
            "PETG" => 0.015,
            _ => 0.045,
        };
        let err = 0.085 + mat_err + 0.030 * lh + 0.022 * sp + 0.014 * sp * sp + 0.012 * tc + 0.06 * mc + 0.006 * rng.normal();
        run.status = RunStatus::Done;
        if key == "ABS" && sp > 0.5 && lh < -0.4 && run.note.is_empty() {
            run.status = RunStatus::Excluded;
            run.note = "Bar corner lifted from the bed (warping); print aborted at 60 %".into();
            continue;
        }
        if k == 9 {
            run.note = "One bar slipped in the grips; strength of this run not recorded".into();
        } else {
            run.responses.insert(f.ts, round(strength, 1));
        }
        run.responses.insert(f.de, round(err.max(0.015), 3));
    }
    // Strength model: quadratic in the printed factors with moisture and its
    // interactions, reduced by stepwise AICc.
    call(e, "model.select", json!({"response": f.ts.to_string(), "method": "aicc", "pool": "quadratic", "env_interactions": true}));
    call(e, "model.select", json!({"response": f.de.to_string(), "method": "aicc", "pool": "quadratic", "env_interactions": false}));
    // Prints are planned for a dry spool.
    call(e, "optimize.set", json!({"env": {f.moist.to_string(): {"mode": "fixed", "value": "0.1"}}}));
}

// ---------------------------------------------------------------------------
// 3. Face milling: rotatable CCD with tool wear as environmental factor
// ---------------------------------------------------------------------------

struct Milling {
    vc: u64,
    fz: u64,
    ap: u64,
    ae: u64,
    vb: u64,
    ra: u64,
    pw: u64,
}

fn milling_setup(e: &mut Engine, blank: bool) -> Milling {
    let common = "Face milling of quenched and tempered 42CrMo4 (approx. 300 HB) blocks on a 5-axis machining centre with a Ø50 mm \
face mill, 4 coated carbide inserts, emulsion coolant. Each run machines one 200 mm long pass. Flank wear VB of the leading \
insert is measured with a tool microscope before each run and recorded as an environmental factor; the insert set is replaced \
when VB exceeds 0.25 mm (see run notes). Ra is the mean of three profilometer traces across the feed marks (λc = 0.8 mm); \
spindle power is the mean cutting power from the spindle drive minus the idle power at the same speed.";
    let notes = if blank {
        format!(
            "{common}\n\nPlan: a rotatable central composite design in the four machining parameters. The ranges entered are the factorial levels; the axial runs lie beyond them (α = 2), \
at 120 to 280 m/min, 0.06 to 0.14 mm per tooth, 0.5 to 2.5 mm depth and 10 to 90 % engagement, which are all within what the machine and tool allow. Measure the flank wear before each run."
        )
    } else {
        format!(
            "{common}\n\nThe values in this file are simulated (generated from a cutting model with random noise); they are not measurements. \
The design is a rotatable central composite design (16 factorial, 8 axial and 7 centre runs); the axial runs lie beyond the ranges entered. \
Analysis: Ra rises with feed per tooth and with wear, and the wear × feed interaction is clear; spindle power follows the removal rate and is modelled on a log scale. \
One run had chatter (excluded; its Ra was recorded but is not representative) and one Ra reading is missing because the stylus was damaged."
        )
    };
    call(e, "project.set", json!({"title": "Face milling of 42CrMo4: surface roughness and spindle power", "notes": notes}));
    // Factorial levels of the central composite design (axial runs go beyond them).
    let vc = factor(e, "Cutting speed", "m/min", "Continuous", "Controlled", 160.0, 240.0, "");
    let fz = factor(e, "Feed per tooth", "mm", "Continuous", "Controlled", 0.08, 0.12, "");
    let ap = factor(e, "Axial depth of cut", "mm", "Continuous", "Controlled", 1.0, 2.0, "");
    let ae = factor(e, "Radial engagement", "%", "Continuous", "Controlled", 30.0, 70.0, "");
    let vb = factor(e, "Flank wear VB", "mm", "Continuous", "Environmental", 0.0, 0.3, "");
    let ra = response(e, "Surface roughness Ra", "µm", "Minimize", "0.4", "", "1.6", 1.0, 4.0);
    let pw = response(e, "Spindle power", "kW", "Maximize", "0.5", "", "2.5", 1.0, 2.0);
    Milling { vc, fz, ap, ae, vb, ra, pw }
}

fn milling_design(e: &mut Engine, _m: &Milling) {
    let n = apply_design(e, "ccd", json!({}), 5150);
    println!("    {n} runs");
}

fn milling_fill(e: &mut Engine, m: &Milling) {
    let mut rng = Rng::new(5151);
    let order = by_run_order(e);
    let mut wear = 0.03;
    let mut insert_set = 1;
    for (k, &i) in order.iter().enumerate() {
        let run = &mut e.project.runs[i];
        let v = num(run, m.vc);
        let f = num(run, m.fz);
        let d = num(run, m.ap);
        let w = num(run, m.ae);
        if wear > 0.25 {
            wear = 0.02 + 0.01 * rng.uniform();
            insert_set += 1;
            run.note = format!("New insert set (set {insert_set}) mounted before this run");
        }
        let vb_meas = round((wear + 0.006 * rng.normal()).max(0.0), 2);
        run.settings.insert(m.vb, Value::Num(vb_meas));

        // Coding relative to the ranges of the earlier face-centred study keeps
        // the response surface the same size over the wider axial region.
        let a = coded(v, 150.0, 250.0);
        let b = coded(f, 0.06, 0.14);
        let c = coded(d, 0.5, 2.0);
        let dd = coded(w, 30.0, 70.0);
        let wc = wear - 0.13;
        // Feed marks are larger with a worn edge: wear × feed interaction.
        let r = 0.62 + 0.30 * b + 0.07 * b * b - 0.10 * a + 0.06 * a * a + 0.04 * c + 0.03 * dd - 0.04 * a * b + 1.5 * wc + 1.6 * wc * b;
        let r = r * (1.0 + 0.04 * rng.normal()) + 0.015 * rng.normal();

        // Cutting power from the specific cutting force (kc1.1 = 2100 N/mm², mc = 0.25).
        let dia = 50.0;
        let z = 4.0;
        let n_rpm = v * 1000.0 / (std::f64::consts::PI * dia);
        let vf = f * z * n_rpm;
        let ae_mm = w / 100.0 * dia;
        let hm = f * (ae_mm / dia).sqrt();
        let kc = 2100.0 * hm.powf(-0.25);
        let p = d * ae_mm * vf * kc / 6.0e7 * (1.0 + 0.5 * wear);
        let p = p * (1.0 + 0.025 * rng.normal());

        wear += 0.0045 * (v / 200.0).powi(3) * (0.6 + 0.4 * d / 1.25) * (0.7 + 0.3 * w / 50.0) * (0.9 + 0.2 * rng.uniform()) + 0.004;

        run.status = RunStatus::Done;
        run.responses.insert(m.pw, round(p, 2));
        if c > 0.5 && dd > 0.5 && a > 0.5 && b < -0.4 {
            run.status = RunStatus::Excluded;
            run.note = "Chatter marks over the whole pass; values recorded but not representative".into();
            run.responses.insert(m.ra, round(r * 2.4, 2));
            continue;
        }
        if k == 14 {
            if run.note.is_empty() {
                run.note = "Profilometer stylus damaged; Ra not measured".into();
            }
        } else {
            run.responses.insert(m.ra, round(r.max(0.15), 2));
        }
    }
    call(e, "model.select", json!({"response": m.ra.to_string(), "method": "aicc", "pool": "quadratic", "env_interactions": true}));
    call(e, "model.set", json!({"response": m.pw.to_string(), "formula": "(A+B+C+D)^2 + A^2 + B^2 + C^2 + D^2 + E", "transform": "Ln"}));
    call(e, "model.select", json!({"response": m.pw.to_string(), "method": "backward", "alpha": 0.05}));
    // Optimise for a half-worn insert.
    call(e, "optimize.set", json!({"env": {m.vb.to_string(): {"mode": "fixed", "value": "0.1"}}}));
}

// ---------------------------------------------------------------------------
// 4. Concrete binder: constrained mixture, D-optimal
// ---------------------------------------------------------------------------

struct Concrete {
    cem: u64,
    fa: u64,
    sl: u64,
    sf: u64,
    tf: u64,
    s7: u64,
    s28: u64,
    slump: u64,
}

fn concrete_setup(e: &mut Engine, blank: bool) -> Concrete {
    let common = "Binder composition study for a C40/50 structural concrete with 400 kg/m³ total binder, water/binder ratio 0.42, \
1780 kg/m³ aggregate (0/4 sand and 4/16 crushed limestone) and a fixed PCE superplasticiser dosage of 0.8 % of binder. \
The four binder components are dosed in kg/m³ and always add up to 400 kg/m³; the component limits are based on EN 206 practice \
and plant silo capacity; the design blends are rounded to whole kilograms for batching. Mixes are cast in a 60 L laboratory pan mixer, four per day, slump is read to the nearest 5 mm, \
and strength is the mean of three 150 mm cubes cured in water at 20 °C. The fresh concrete temperature is measured after \
mixing and recorded as an environmental factor.";
    let notes = if blank {
        format!(
            "{common}\n\nPlan: a D-optimal design of 24 blends for a quadratic Scheffé model, in the order of casting (four per day). \
Record the fresh concrete temperature and the three responses of each mix."
        )
    } else {
        format!(
            "{common}\n\nThe values in this file are simulated (generated from a plausible binder model with random noise); they are not measurements. \
The mixing room warms over the week, so the fresh concrete temperature rises from about 17 °C to 25 °C and slightly raises the early strength. \
Analysis: silica fume and cement carry the strength, fly ash lowers it but raises the slump, slag is in between, and a cement-silica fume interaction is clear at 28 days. \
Each response has a reduced Scheffé model from stepwise AICc. One 7-day strength was discarded after a damaged cube."
        )
    };
    call(e, "project.set", json!({"title": "Blended-cement concrete: binder composition for C40/50", "mixture_total": 400.0, "notes": notes}));
    let cem = factor(e, "Portland cement CEM I 52.5 R", "kg/m³", "Mixture", "Controlled", 200.0, 400.0, "");
    let fa = factor(e, "Fly ash", "kg/m³", "Mixture", "Controlled", 0.0, 120.0, "");
    let sl = factor(e, "Ground granulated slag", "kg/m³", "Mixture", "Controlled", 0.0, 180.0, "");
    let sf = factor(e, "Silica fume", "kg/m³", "Mixture", "Controlled", 0.0, 40.0, "");
    let tf = factor(e, "Fresh concrete temperature", "°C", "Continuous", "Environmental", 15.0, 28.0, "");
    let s7 = response(e, "7-day compressive strength", "MPa", "Maximize", "30", "", "45", 1.0, 2.0);
    let s28 = response(e, "28-day compressive strength", "MPa", "Maximize", "50", "", "65", 1.0, 5.0);
    let slump = response(e, "Slump", "mm", "In range", "80", "", "140", 1.0, 3.0);
    Concrete { cem, fa, sl, sf, tf, s7, s28, slump }
}

fn concrete_design(e: &mut Engine, c: &Concrete) {
    let n = apply_design(e, "optimal", json!({"criterion": "D", "model": "quadratic", "runs": 24, "starts": 40, "seed": 23}), 4020);
    println!("    {n} runs");
    // Batching precision is 1 kg: the supplementary materials are rounded and
    // cement is set to the remainder, so every blend still adds up to 400 kg/m³.
    for run in e.project.runs.iter_mut() {
        let mut rest = 400.0;
        for id in [c.fa, c.sl, c.sf] {
            let v = num(run, id).round();
            rest -= v;
            run.settings.insert(id, Value::Num(v));
        }
        run.settings.insert(c.cem, Value::Num(rest));
    }
}

fn concrete_fill(e: &mut Engine, c: &Concrete) {
    let mut rng = Rng::new(4021);
    let order = by_run_order(e);
    for (k, &i) in order.iter().enumerate() {
        let run = &mut e.project.runs[i];
        let x1 = num(run, c.cem) / 400.0;
        let x2 = num(run, c.fa) / 400.0;
        let x3 = num(run, c.sl) / 400.0;
        let x4 = num(run, c.sf) / 400.0;
        // Mixing day (4 mixes per day): mornings cooler, slow warming over the week.
        let day = (k / 4) as f64;
        let slot = (k % 4) as f64;
        let t_true = 17.0 + 0.9 * day + 1.3 * slot + 0.4 * rng.normal();
        run.settings.insert(c.tf, Value::Num(round(t_true, 1)));
        let dt = t_true - 20.0;
        let s28v = 49.0 * x1 + 24.0 * x2 + 41.0 * x3 + 98.0 * x4 + 34.0 * x1 * x3 + 150.0 * x1 * x4 + 22.0 * x1 * x2 + 0.18 * dt + 1.3 * rng.normal();
        let s7v = 38.0 * x1 + 9.0 * x2 + 17.0 * x3 + 75.0 * x4 + 12.0 * x1 * x3 + 70.0 * x1 * x4 + 0.45 * dt + 1.1 * rng.normal();
        let sl_v = 92.0 * x1 + 185.0 * x2 + 128.0 * x3 - 260.0 * x4 + 120.0 * x2 * x3 - 1.6 * dt + 7.0 * rng.normal();
        run.status = RunStatus::Done;
        run.responses.insert(c.s28, round(s28v, 1));
        run.responses.insert(c.slump, round_step(sl_v.max(10.0), 5.0));
        if k == 6 {
            run.note = "One 7-day cube damaged during demoulding and the remaining two differ by 18 %; 7-day result discarded".into();
        } else {
            run.responses.insert(c.s7, round(s7v, 1));
        }
    }
    // Reduced Scheffé models from stepwise AICc selection.
    for rid in [c.s7, c.s28, c.slump] {
        let r = call(e, "model.select", json!({"response": rid.to_string(), "method": "aicc"}));
        println!("    reduced model: {}", r["formula"].as_str().unwrap_or(""));
    }
    // Optimise at the usual casting temperature.
    call(e, "optimize.set", json!({"env": {c.tf.to_string(): {"mode": "fixed", "value": "20"}}}));
}

// ---------------------------------------------------------------------------
// 5. Laser welding: resolution V fractional factorial
// ---------------------------------------------------------------------------

struct Laser {
    power: u64,
    speed: u64,
    focus: u64,
    flow: u64,
    gas: u64,
    osc: u64,
    gap: u64,
    hum: u64,
    pen: u64,
    por: u64,
    ten: u64,
    bead: u64,
}

fn laser_setup(e: &mut Engine, blank: bool) -> Laser {
    let common = "Study of autogenous fibre laser welding of 6 mm 6082-T6 aluminium butt joints welded from one side with partial penetration (6 kW fibre laser, \
Ø0.3 mm fibre, 200 mm welds, coupons cleaned and degreased within 4 h before welding). Each run is one weld. \
Joint gap is measured with feeler gauges at three positions per coupon and the ambient humidity in the cell is read from the logger at the start of each weld; \
both are recorded as environmental factors. Penetration and porosity come from one metallographic cross-section at mid-length, tensile strength \
from two transverse specimens per weld (ISO 4136); the top bead width is recorded for information. \
The aim is a penetration of 3.0 to 3.6 mm with low porosity and a high strength.";
    let notes = if blank {
        format!(
            "{common}\n\nPlan: a resolution V fractional factorial in the six controlled factors (32 welds). Main effects and all two-factor interactions are estimable and are not aliased with each other. \
Measure the joint gap and read the humidity for each weld, and enter both before analysing."
        )
    } else {
        format!(
            "{common}\n\nThe values in this file are simulated (generated from a plausible welding model with random noise); they are not measurements. \
The design is the 32-weld resolution V fraction (2^(6-1)). Analysis: penetration rises with laser power and falls with welding speed and joint gap, helium gives deeper penetration than argon, \
and the power × speed interaction is clear; porosity grows with humidity and gap and falls with gas flow and beam oscillation; strength follows porosity and is higher at a higher welding speed. \
The stored models are the two-factor-interaction model reduced by AICc. One weld was interrupted by the laser safety interlock (excluded) and one tensile result is missing."
        )
    };
    call(e, "project.set", json!({"title": "Fibre laser welding of 6082-T6 butt joints: fractional factorial", "notes": notes}));
    let power = factor(e, "Laser power", "kW", "Continuous", "Controlled", 2.5, 4.5, "");
    let speed = factor(e, "Welding speed", "m/min", "Continuous", "Controlled", 2.0, 6.0, "");
    let focus = factor(e, "Focal position", "mm", "Continuous", "Controlled", -2.0, 1.0, "");
    let flow = factor(e, "Shielding gas flow", "L/min", "Continuous", "Controlled", 10.0, 25.0, "");
    let gas = factor(e, "Shielding gas", "", "Categorical", "Controlled", 0.0, 0.0, "Argon, Helium");
    let osc = factor(e, "Beam oscillation amplitude", "mm", "Continuous", "Controlled", 0.0, 1.0, "");
    let gap = factor(e, "Joint gap", "mm", "Continuous", "Environmental", 0.0, 0.3, "");
    let hum = factor(e, "Ambient humidity", "%RH", "Continuous", "Environmental", 25.0, 75.0, "");
    let pen = response(e, "Penetration depth", "mm", "In range", "3.0", "", "3.6", 1.0, 5.0);
    let por = response(e, "Porosity", "% area", "Minimize", "0.2", "", "1.5", 1.0, 4.0);
    let ten = response(e, "Tensile strength", "MPa", "Maximize", "180", "", "240", 1.0, 3.0);
    let bead = response(e, "Top bead width", "mm", "None", "", "", "", 1.0, 1.0);
    Laser { power, speed, focus, flow, gas, osc, gap, hum, pen, por, ten, bead }
}

fn laser_design(e: &mut Engine, _l: &Laser) {
    let n = apply_design(e, "fractional_factorial", json!({"runs": "auto", "resolution": "5", "center_points": 0}), 6082);
    println!("    {n} runs");
}

fn laser_fill(e: &mut Engine, l: &Laser) {
    let mut rng = Rng::new(6083);
    let order = by_run_order(e);
    // The interrupted weld is the one with the highest power and speed.
    let trip = order
        .iter()
        .copied()
        .max_by(|&x, &y| {
            let sc = |i: usize| {
                let r = &e.project.runs[i];
                coded(num(r, l.power), 2.5, 4.5) + coded(num(r, l.speed), 2.0, 6.0) + if text(r, l.gas) == "Helium" { 0.5 } else { 0.0 }
            };
            sc(x).partial_cmp(&sc(y)).unwrap()
        })
        .unwrap();
    for (k, &i) in order.iter().enumerate() {
        let run = &mut e.project.runs[i];
        // Joint gap from the fit-up of each coupon pair; humidity follows the weather over the campaign.
        let gap = round((0.12 + 0.06 * rng.normal()).clamp(0.01, 0.29), 2);
        let hum = round((48.0 + 14.0 * (k as f64 / 32.0 * 5.0).sin() + 4.0 * rng.normal()).clamp(26.0, 74.0), 0);
        run.settings.insert(l.gap, Value::Num(gap));
        run.settings.insert(l.hum, Value::Num(hum));
        let a = coded(num(run, l.power), 2.5, 4.5);
        let b = coded(num(run, l.speed), 2.0, 6.0);
        let c = coded(num(run, l.focus), -2.0, 1.0);
        let d = coded(num(run, l.flow), 10.0, 25.0);
        let g = if text(run, l.gas) == "Helium" { 1.0 } else { -1.0 };
        let o = coded(num(run, l.osc), 0.0, 1.0);
        let gc = (gap - 0.12) / 0.06;
        let hc = (hum - 48.0) / 14.0;
        let pen = 3.3 + 0.85 * a - 0.65 * b - 0.18 * c + 0.18 * g - 0.22 * o - 0.12 * gc - 0.20 * a * b + 0.08 * a * g + 0.09 * rng.normal();
        let por = (0.75 + 0.14 * a + 0.10 * b + 0.08 * c - 0.20 * d - 0.28 * o + 0.20 * gc + 0.28 * hc - 0.10 * hc * d + 0.10 * a * b - 0.06 * g + 0.07 * rng.normal()).max(0.05);
        let ten = 212.0 - 15.0 * (por - 0.75) + 6.0 * b + 3.5 * o + 3.0 * (pen - 3.3) + 2.5 * rng.normal();
        let bead = 3.0 + 0.50 * a - 0.55 * b + 0.60 * o + 0.15 * c + 0.20 * gc + 0.08 * rng.normal();
        run.status = RunStatus::Done;
        if i == trip {
            run.status = RunStatus::Excluded;
            run.note = "Laser safety interlock tripped at 6 s; weld incomplete".into();
            continue;
        }
        run.responses.insert(l.pen, round(pen, 2));
        run.responses.insert(l.por, round(por, 2));
        run.responses.insert(l.bead, round(bead, 2));
        if k == 11 {
            run.note = "Both tensile specimens broke at the machined notch; strength not recorded".into();
        } else {
            run.responses.insert(l.ten, round(ten, 0));
        }
    }
    // The two-factor-interaction model, reduced by AICc.
    for r in [l.pen, l.por, l.ten, l.bead] {
        call(e, "model.preset", json!({"response": r.to_string(), "preset": "2fi"}));
        let sel = call(e, "model.select", json!({"response": r.to_string(), "method": "aicc"}));
        println!("    reduced model: {}", sel["formula"].as_str().unwrap_or(""));
    }
    // Typical fit-up and a dry cell are assumed for the optimum.
    call(e, "optimize.set", json!({"env": {l.gap.to_string(): {"mode": "fixed", "value": "0.1"}, l.hum.to_string(): {"mode": "fixed", "value": "40"}}}));
}

// ---------------------------------------------------------------------------
// 6. Heat treatment: Latin hypercube
// ---------------------------------------------------------------------------

struct Heat {
    ta: u64,
    soak: u64,
    medium: u64,
    tt: u64,
    time: u64,
    bath: u64,
    hrc: u64,
    kv: u64,
    runout: u64,
}

fn heat_setup(e: &mut Engine, blank: bool) -> Heat {
    let common = "Hardening and tempering study on Ø40 mm 42CrMo4 shafts in a sealed-quench furnace. Each run is one shaft. \
The austenitising temperature, soak time, quench medium, tempering temperature and tempering time are varied over wide ranges, so the design fills the space instead of fixing a few levels. \
The quench bath temperature drifts with the load sequence (the bath warms with each quench until it is cooled) and is recorded for each shaft as an environmental factor. \
Hardness is measured at mid-radius (HRC, mean of five indents), impact energy with Charpy V specimens at -20 °C (mean of three), distortion as total runout between centres.";
    let notes = if blank {
        format!(
            "{common}\n\nPlan: a Latin hypercube design of 50 shafts (ten per controlled factor, the default in the Design page), a maximin arrangement; the discrete and categorical factors are balanced over their levels. \
Measure the bath temperature at the moment of the quench and enter it with the three responses."
        )
    } else {
        format!(
            "{common}\n\nThe values in this file are simulated (generated from a tempering model with random noise); they are not measurements. \
Analysis: hardness is governed by the tempering parameter (temperature and time together) and falls with it; polymer quenchants give a slightly softer core than oil, and a warm bath softens the core a little. \
Impact energy rises as hardness falls, and a higher austenitising temperature lowers it through grain growth. Runout is largest for oil quenching and with a cold bath. \
Each response has the model chosen by the automatic search. One shaft cracked in the quench (excluded) and one Charpy result is missing."
        )
    };
    call(e, "project.set", json!({"title": "Quench and temper of 42CrMo4 shafts", "notes": notes}));
    let ta = factor(e, "Austenitising temperature", "°C", "Continuous", "Controlled", 830.0, 880.0, "");
    let soak = factor(e, "Soak time", "min", "Continuous", "Controlled", 30.0, 90.0, "");
    let medium = factor(e, "Quench medium", "", "Categorical", "Controlled", 0.0, 0.0, "Oil, Polymer 10 %, Polymer 20 %");
    let tt = factor(e, "Tempering temperature", "°C", "Continuous", "Controlled", 450.0, 650.0, "");
    let time = factor(e, "Tempering time", "h", "Discrete", "Controlled", 0.0, 0.0, "1, 2, 4");
    let bath = factor(e, "Quench bath temperature", "°C", "Continuous", "Environmental", 30.0, 70.0, "");
    let hrc = response(e, "Hardness", "HRC", "Target", "30", "32", "34", 1.0, 5.0);
    let kv = response(e, "Charpy impact energy", "J", "Maximize", "40", "", "100", 1.0, 4.0);
    let runout = response(e, "Runout", "mm", "Minimize", "0.03", "", "0.15", 1.0, 3.0);
    Heat { ta, soak, medium, tt, time, bath, hrc, kv, runout }
}

fn heat_design(e: &mut Engine, _h: &Heat) {
    let n = apply_design(e, "lhs", json!({"runs": 50, "iterations": 2000, "seed": 42}), 4240);
    println!("    {n} runs");
}

fn heat_fill(e: &mut Engine, h: &Heat) {
    let mut rng = Rng::new(4242);
    let order = by_run_order(e);
    let n = order.len();
    // Cracked shaft: the oil-quenched shaft with the highest austenitising temperature.
    let cracked = order
        .iter()
        .copied()
        .filter(|&i| text(&e.project.runs[i], h.medium) == "Oil")
        .max_by(|&x, &y| num(&e.project.runs[x], h.ta).partial_cmp(&num(&e.project.runs[y], h.ta)).unwrap())
        .expect("an oil-quenched shaft");
    for (k, &i) in order.iter().enumerate() {
        let run = &mut e.project.runs[i];
        // The bath warms by about 3 °C per quench and is cooled every 12 shafts.
        let t_bath = 32.0 + 3.1 * (k % 12) as f64 + 1.2 * rng.normal();
        let t_bath = round(t_bath.clamp(31.0, 69.0), 1);
        run.settings.insert(h.bath, Value::Num(t_bath));
        if k % 12 == 0 && k > 0 {
            run.note = "Quench bath cooled to 32 °C before this shaft".into();
        }
        let ta = num(run, h.ta);
        let soak = num(run, h.soak);
        let med = text(run, h.medium);
        let tt = num(run, h.tt);
        let th = num(run, h.time);
        // Hollomon-Jaffe tempering parameter (in thousands).
        let p = (tt + 273.0) * (20.0 + th.log10()) / 1000.0;
        let med_soft = match med.as_str() {
            "Oil" => 0.0,
            "Polymer 10 %" => 1.2,
            _ => 2.5,
        };
        let hrc = 45.0 - 4.2 * (p - 14.5) - med_soft + 0.03 * (ta - 855.0) + 0.012 * (soak - 60.0) - 0.05 * (t_bath - 50.0) + 0.5 * rng.normal();
        let kv = (195.6 - 3.68 * hrc - 0.30 * (ta - 855.0) - 0.04 * (soak - 60.0)) * (1.0 + 0.04 * rng.normal());
        let med_dist = match med.as_str() {
            "Oil" => 0.030,
            "Polymer 10 %" => 0.0,
            _ => -0.015,
        };
        let runout = 0.075 + med_dist + 0.0009 * (ta - 855.0) + 0.0007 * (50.0 - t_bath) + 0.0003 * (soak - 60.0) - 0.00008 * (tt - 550.0) + 0.007 * rng.normal();
        run.status = RunStatus::Done;
        if i == cracked {
            run.status = RunStatus::Excluded;
            run.note = "Shaft cracked in the quench (quench crack at the keyway); no measurements".into();
            continue;
        }
        run.responses.insert(h.hrc, round(hrc, 1));
        run.responses.insert(h.runout, round(runout.max(0.015), 3));
        if k == n / 3 {
            run.note = "Charpy specimens mixed up in the cold bath; impact energy not recorded".into();
        } else {
            run.responses.insert(h.kv, round(kv.clamp(8.0, 160.0), 0));
        }
    }
    for r in [h.hrc, h.kv, h.runout] {
        let auto = call(e, "model.auto", json!({"response": r.to_string()}));
        println!("    auto model: {}", auto["formula"].as_str().unwrap_or(""));
    }
    // Optimise for a bath at its usual working temperature.
    call(e, "optimize.set", json!({"env": {h.bath.to_string(): {"mode": "fixed", "value": "50"}}}));
}

// ---------------------------------------------------------------------------
// Verification
// ---------------------------------------------------------------------------

fn stat(fit: &Json, name: &str) -> String {
    fit["stats"].as_array().unwrap().iter().find(|s| s[0] == json!(name)).map(|s| s[1].as_str().unwrap().to_string()).unwrap_or_default()
}

fn verify(path: &Path) {
    let text = std::fs::read_to_string(path).expect("read back");
    let mut e = Engine::new();
    call(&mut e, "project.open", json!({"text": text}));
    let st = call(&mut e, "project.state", json!({}));
    println!(
        "\n== {} ==\n   \"{}\"\n   factors {}, responses {}, runs {}, done {}, design {}",
        path.file_name().unwrap().to_string_lossy(),
        st["title"].as_str().unwrap_or(""),
        st["factors"],
        st["responses"],
        st["runs"],
        st["done"],
        st["design"]["method"]
    );
    let factors = call(&mut e, "factors.list", json!({}));
    for f in factors.as_array().unwrap() {
        println!("   {} {} [{}] {} {}", f["symbol"].as_str().unwrap(), f["name"].as_str().unwrap(), f["units"].as_str().unwrap(), f["kind"].as_str().unwrap(), f["role"].as_str().unwrap());
    }
    let blank = path.file_name().unwrap().to_string_lossy().ends_with("-blank.sdoe");
    if blank {
        // A blank file has no values, models or optimiser settings, and every run is planned.
        assert!(e.project.models.is_empty(), "blank file holds models");
        assert_eq!(e.project.optimize, sdoe::project::OptimizeSettings::default(), "blank file holds optimiser settings");
        assert!(e.project.runs.iter().all(|r| r.status == RunStatus::Planned && r.responses.is_empty()), "blank file holds values");
        let env: Vec<u64> = e.project.factors.iter().filter(|f| f.role == sdoe::project::Role::Environmental).map(|f| f.id).collect();
        assert!(e.project.runs.iter().all(|r| !env.iter().any(|id| r.settings.contains_key(id))), "blank file holds environmental values");
        println!("   blank: {} planned runs, no values, models or optimiser settings", e.project.runs.len());
    } else {
        assert!(!e.project.models.is_empty(), "data file holds no models");
        assert!(!e.project.optimize.env.is_empty() || !e.project.optimize.fixed.is_empty(), "data file holds no optimiser settings");
        let responses = call(&mut e, "responses.list", json!({}));
        for r in responses.as_array().unwrap() {
            let rid = r["id"].as_str().unwrap().to_string();
            let name = r["name"].as_str().unwrap();
            let fit = call(&mut e, "analysis.fit", json!({"response": rid}));
            println!(
                "   response {name}: n={} R²={} adjR²={} predR²={} sd={}  transform {}\n     formula {}",
                stat(&fit, "Runs used"),
                stat(&fit, "R²"),
                stat(&fit, "Adjusted R²"),
                stat(&fit, "Predicted R²"),
                stat(&fit, "Std. deviation"),
                fit["transform"].as_str().unwrap_or(""),
                fit["formula"].as_str().unwrap_or("")
            );
            let co = &fit["coefficients"];
            let sig: Vec<String> = co["rows"]
                .as_array()
                .unwrap()
                .iter()
                .zip(co["emphasis"].as_array().unwrap())
                .filter(|(_, em)| em.as_str() == Some("good"))
                .map(|(row, _)| format!("{} (p {})", row[0].as_str().unwrap(), row[4].as_str().unwrap()))
                .collect();
            println!("     significant (p<0.05): {}", sig.join(", "));
            for w in fit["warnings"].as_array().unwrap() {
                println!("     warning: {}", w.as_str().unwrap());
            }
            let idn: u64 = rid.parse().unwrap();
            let vals: Vec<f64> = e.project.runs.iter().filter(|r| r.status != RunStatus::Excluded).filter_map(|r| r.responses.get(&idn).copied()).collect();
            let (lo, hi) = vals.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| (a.0.min(*v), a.1.max(*v)));
            println!("     observed {lo} .. {hi} ({} values)", vals.len());
        }
        let opt = call(&mut e, "optimize.run", json!({}));
        println!("   optimum: d = {:.3}, values {}", opt["solutions"][0]["d"].as_f64().unwrap_or(0.0), opt["solutions"][0]["values"]);
    }
    // Report and CSV export must work for every file.
    call(&mut e, "export.csv", json!({}));
    call(&mut e, "export.report", json!({}));
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("workspace root").to_path_buf();
    let dir = root.join("examples");
    std::fs::create_dir_all(&dir).expect("create examples directory");

    let mut files = Vec::new();
    for (b, d) in [
        pair(&dir, "mfg-injection-molding-robust", moulding_setup, moulding_design, moulding_fill),
        pair(&dir, "mfg-fdm-tensile-optimal", fdm_setup, fdm_design, fdm_fill),
        pair(&dir, "mfg-face-milling-ccd", milling_setup, milling_design, milling_fill),
        pair(&dir, "mfg-concrete-binder-mixture", concrete_setup, concrete_design, concrete_fill),
        pair(&dir, "mfg-laser-welding-fractional", laser_setup, laser_design, laser_fill),
        pair(&dir, "mfg-heat-treatment", heat_setup, heat_design, heat_fill),
    ] {
        files.push(b);
        files.push(d);
    }
    println!("\nVerification");
    for f in &files {
        verify(f);
    }
}
