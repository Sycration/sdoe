//! Generates paired (blank and data) example projects for conditional factors,
//! mixture-plus-process optimal designs with augmentation, and a Latin
//! hypercube with a noise factor and an environmental factor.
//!
//! Run with `cargo run --release -p sdoe-core --example gen_pairs_optimal`.
//! The program writes `examples/*-blank.sdoe` and `examples/*-data.sdoe` at the
//! workspace root, then reloads every data file in a fresh engine and runs the
//! analyses as a check.
#![allow(dead_code)]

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

/// Smooth version of max(0, x) with transition width `t`.
fn softplus(x: f64, t: f64) -> f64 {
    let z = x / t;
    if z > 30.0 { x } else { t * (1.0 + z.exp()).ln() }
}

fn logistic(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}


/// Sets the condition (column 8 of the factors sheet) of the factor with `id`.
fn condition(e: &mut Engine, id: u64, text: &str) {
    let row = e.project.factors.iter().position(|f| f.id == id).expect("factor row");
    set(e, "factors", row, 8, text);
}

/// Numeric setting of a run, or `None` where the factor does not apply.
fn numo(run: &sdoe::project::Run, id: u64) -> Option<f64> {
    run.settings.get(&id).and_then(|v| v.as_num())
}

fn texto(run: &sdoe::project::Run, id: u64) -> Option<String> {
    run.settings.get(&id).map(|v| match v {
        Value::Text(t) => t.clone(),
        Value::Num(x) => x.to_string(),
    })
}

fn save(e: &mut Engine, dir: &Path, file: &str) -> PathBuf {
    let text = call(e, "project.save", json!({}))["text"].as_str().unwrap().to_string();
    let path = dir.join(file);
    std::fs::write(&path, text).expect("write project file");
    path
}

fn design(e: &mut Engine, method: &str, options: Json, randomize: bool, seed: u64) -> Json {
    let pv = call(e, "design.preview", json!({"method": method, "options": options}));
    call(e, "design.apply", json!({"mode": "replace", "randomize": randomize, "seed": seed}));
    pv
}

// ---------------------------------------------------------------------------
// 1. Winter tomato greenhouse: heating, assimilation lighting and venting
// ---------------------------------------------------------------------------

struct Gh {
    setpoint: u64,
    hours: u64,
    lamp: u64,
    dim: u64,
    vent: u64,
    tout: u64,
    y_yield: u64,
    y_energy: u64,
}

fn gh_setup(e: &mut Engine, blank: bool) -> Gh {
    let notes_common = "Greenhouse compartment study in winter (weeks 2 to 10): nine weeks with four identical 120 m² tomato compartments, so each run is one compartment over one week (36 runs, in calendar order, four compartments per week). \
The settings are the day heating setpoint, the daily hours of assimilation lighting, the lamp type, the lamp dimming level and the opening of the dehumidification vent. \
Lamp type only applies when lamps are on for 4, 8 or 12 h; dimming only applies to lamps that can be dimmed (LED and hybrid, not HPS); the dehumidification vent is only used when the setpoint is below 19 °C, because the warmer compartments dry out through the heating pipes. \
Cells of settings that do not apply are left blank. \
Outdoor temperature is the mean of the week as measured by the greenhouse weather station; the weekly forecast was used to plan the design, so each compartment of a week shares the forecast value. \
Yield is the harvested fruit mass of the week per m² of compartment; energy is heat (gas meter, converted to kWh) plus electricity of the lamps per m². \
Questions: how much lighting pays back its energy at each outdoor temperature, which lamp type is better, and is the dehumidification vent worth its heat loss when the setpoint is low?";
    let notes = if blank {
        format!(
            "{notes_common}\n\nPlan: an I-optimal design (best prediction over the whole region) for a custom model with all two-factor interactions, a quadratic term of the setpoint and the interactions of outdoor temperature with the settings. \
Record per run: the measured weekly mean outdoor temperature (overwrite the forecast), the harvest per week in kg/m² and the weekly gas and electricity use. Note any compartment fault in the run notes and set the run to Excluded."
        )
    } else {
        format!(
            "{notes_common}\n\nThe values in this file are simulated (generated from a plausible physical model with random noise); they are not measurements. \
Analysis: yield rises with lighting hours with diminishing returns and is highest near a 19.5 to 20 °C setpoint; LED and hybrid lamps give more yield per hour than HPS at the same hours. \
Energy is dominated by heating (setpoint minus outdoor temperature), partly offset by the heat of the lamps; each response has a stored custom model and the equations are given per region of the conditional factors. \
One compartment was excluded after a heating fault and one yield value is missing."
        )
    };
    call(e, "project.set", json!({"title": "Greenhouse tomato: heating, lighting and venting", "notes": notes}));
    let setpoint = factor(e, "Heating setpoint", "°C", "Continuous", "Controlled", Some((16.0, 22.0)), None);
    let hours = factor(e, "Lighting hours", "h/day", "Discrete", "Controlled", None, Some("0, 4, 8, 12"));
    let lamp = factor(e, "Lamp type", "", "Categorical", "Controlled", None, Some("HPS, LED, Hybrid"));
    condition(e, lamp, "Lighting hours = 4, 8, 12");
    let dim = factor(e, "Lamp dimming", "% of full power", "Continuous", "Controlled", Some((40.0, 100.0)), None);
    condition(e, dim, "Lamp type != HPS");
    let vent = factor(e, "Dehumidification vent", "% opening", "Continuous", "Controlled", Some((2.0, 15.0)), None);
    condition(e, vent, "Heating setpoint < 19");
    let tout = factor(e, "Outdoor temperature", "°C", "Continuous", "Environmental", Some((-8.0, 10.0)), None);
    let y_yield = response(e, "Fruit yield", "kg/m² per week", "Maximize", "0.15", "", "0.40", 1.0, 4.0);
    let y_energy = response(e, "Energy use", "kWh/m² per week", "Minimize", "8", "", "30", 1.0, 3.0);
    Gh { setpoint, hours, lamp, dim, vent, tout, y_yield, y_energy }
}

const GH_FORECAST: [f64; 9] = [3.5, 1.2, -2.8, -4.1, 0.5, 2.2, 5.1, 6.4, 3.0];

fn gh_design(e: &mut Engine, g: &Gh) {
    let fc: Vec<String> = GH_FORECAST.iter().flat_map(|v| std::iter::repeat_n(v.to_string(), 4)).collect();
    let formula = "(\"Heating setpoint\" + \"Lighting hours\" + \"Lamp type\" + \"Lamp dimming\" + \"Dehumidification vent\")^2 + \"Heating setpoint\"^2";
    let opts = json!({
        "criterion": "I", "model": "custom", "formula": formula, "runs": 36, "starts": 60, "seed": 17,
        "env_interactions": true,
        format!("env_{}", g.tout): fc.join(", "),
    });
    // Run order follows the calendar (four compartments per week), so no randomisation.
    let pv = design(e, "optimal", opts, false, 1);
    println!("greenhouse design notes: {}", pv["notes"]);
    assert_eq!(e.project.runs.len(), 36);
}

fn greenhouse(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let g = gh_setup(&mut e, true);
    gh_design(&mut e, &g);
    let blank = save(&mut e, dir, "field-greenhouse-conditional-blank.sdoe");

    // Data file: same project with the extended notes.
    let mut e = Engine::new();
    let g = gh_setup(&mut e, false);
    gh_design(&mut e, &g);
    let mut rng = Rng::new(31415);
    for (k, run) in e.project.runs.iter_mut().enumerate() {
        let week = k / 4;
        let comp = k % 4 + 1;
        let to = rnd(GH_FORECAST[week] + 0.8 * rng.normal(), 1);
        run.settings.insert(g.tout, Value::Num(to));
        let s = numo(run, g.setpoint).unwrap();
        let h = numo(run, g.hours).unwrap();
        let lamp = texto(run, g.lamp);
        let dim = numo(run, g.dim);
        let vent = numo(run, g.vent);
        let dimf = dim.unwrap_or(100.0) / 100.0;
        // Lamp electricity (kW/m²) and the share of its heat that reaches the crop zone.
        let (kw, eff, heat_share) = match lamp.as_deref() {
            Some("LED") => (0.034, 1.12, 0.35),
            Some("Hybrid") => (0.040, 1.05, 0.55),
            Some("HPS") => (0.046, 1.0, 0.85),
            _ => (0.0, 0.0, 0.0),
        };
        let lamp_kwh = 7.0 * h * kw * if lamp.as_deref() == Some("HPS") { 1.0 } else { 0.25 + 0.75 * dimf };
        let light_in = 0.35 + 0.012 * (to + 4.0) + h / 12.0 * 0.95 * eff * if lamp.as_deref() == Some("HPS") { 1.0 } else { 0.3 + 0.7 * dimf };
        let f_light = 1.0 - (-light_in / 0.8).exp();
        let f_temp = 1.0 - 0.0085 * (s - 19.7).powi(2) * (1.0 + 0.04 * (to - 2.0).abs());
        // Humidity: cool compartments are wet; the vent dries them out.
        let wet = (19.0 - s).max(0.0) / 3.0;
        let f_hum = 1.0 - 0.07 * wet * (1.0 - vent.map(|v| (v - 2.0) / 13.0).unwrap_or(0.0) * 0.9);
        let y = (0.06 + 0.40 * f_light) * f_temp.max(0.5) * f_hum + 0.010 * rng.normal();
        let heat = 0.78 * (s - to) * (1.0 + 0.035 * vent.unwrap_or(0.0) * ((19.0 - s) / 3.0).max(0.2)) - heat_share * lamp_kwh * 0.9;
        let energy = (heat.max(4.0) + lamp_kwh) * (1.0 + 0.03 * rng.normal());
        run.responses.insert(g.y_yield, rnd(y.max(0.02), 3));
        run.responses.insert(g.y_energy, rnd(energy, 1));
        run.status = RunStatus::Done;
        run.note = format!("Week {} (week {} of the study), compartment {comp}", week + 2, week + 1);
    }
    let r = &mut e.project.runs[9];
    r.responses.remove(&g.y_yield);
    r.note = format!("{}; harvest scale failed, no weekly yield", r.note);
    let r = &mut e.project.runs[22];
    r.status = RunStatus::Excluded;
    r.note = format!("{}; boiler valve stuck open for two days, compartment overheated", r.note);

    // Stored models: one custom formula per response, set through model.set.
    let yield_formula = "\"Heating setpoint\" + \"Heating setpoint\"^2 + \"Lighting hours\" + \"Lighting hours\"^2 + \"Lamp type\" + \"Lamp dimming\" + \"Dehumidification vent\" + \"Outdoor temperature\" + \"Lighting hours\"*\"Lamp type\" + \"Lamp dimming\"*\"Lighting hours\" + \"Outdoor temperature\"*\"Lighting hours\" + \"Outdoor temperature\"*\"Heating setpoint\" + \"Heating setpoint\"*\"Dehumidification vent\"";
    let energy_formula = "\"Heating setpoint\" + \"Lighting hours\" + \"Lamp type\" + \"Lamp dimming\" + \"Dehumidification vent\" + \"Outdoor temperature\" + \"Lighting hours\"*\"Lamp type\" + \"Lamp dimming\"*\"Lighting hours\" + \"Heating setpoint\"*\"Dehumidification vent\" + \"Heating setpoint\"*\"Outdoor temperature\"";
    call(&mut e, "model.set", json!({"response": g.y_yield.to_string(), "formula": yield_formula, "hierarchy": true}));
    call(&mut e, "model.set", json!({"response": g.y_energy.to_string(), "formula": energy_formula, "hierarchy": true}));
    let eq = call(&mut e, "analysis.equation", json!({"response": g.y_yield.to_string()}));
    println!("greenhouse yield equations: {}", eq["count"]);
    let eq = call(&mut e, "analysis.equation", json!({"response": g.y_energy.to_string()}));
    println!("greenhouse energy equations: {}", eq["count"]);
    let data = save(&mut e, dir, "field-greenhouse-conditional-data.sdoe");
    (blank, data)
}

// ---------------------------------------------------------------------------
// 2. Water-based wood coating: mixture with dispersion speed and thickener
// ---------------------------------------------------------------------------

struct Coat {
    binder: u64,
    pigment: u64,
    water: u64,
    coal: u64,
    speed: u64,
    thick: u64,
    y_gloss: u64,
    y_visc: u64,
    y_hard: u64,
}

fn coat_setup(e: &mut Engine, blank: bool) -> Coat {
    let common = "Development of a white water-based coating for interior wood. Each run is one 1 kg laboratory batch made in the dissolver. \
The four main components (percent by weight of the batch, adding to 100) are the acrylic binder dispersion (50 % solids), the white pigment paste, water and the coalescent (texanol-type solvent). \
Each component has a lower and an upper limit set by the formulation rules (minimum binder for film formation, maximum pigment paste for cost, minimum water for application), so the region is a constrained part of the simplex. \
Dispersion speed (dissolver tip speed setting in rpm, 10 min) and the type of associative thickener (HEUR or HASE) are set per batch. \
Gloss is measured at 60° on a 150 µm drawdown on glass after 7 days; viscosity is the low-shear viscosity of the wet paint at 23 °C (Brookfield, 10 rpm); hardness is the König pendulum hardness of the same film after 7 days. \
Goals: gloss and hardness as high as possible with a viscosity between 2000 and 4000 mPa·s, which suits brush application.";
    let notes = if blank {
        format!(
            "{common}\n\nPlan: phase 1 is an A-optimal design of 30 batches for a cubic model in the mixture components, with the process variable and the thickener type (a cubic model needs the extra batches that a quadratic one does not). \
Record gloss, viscosity and hardness per batch; mixing order and batch size are fixed. A second phase can be added later with Augment in the Design page."
        )
    } else {
        format!(
            "{common}\n\nThe values in this file are simulated (generated from a plausible formulation model with random noise); they are not measurements. \
Phase 1 is the 30-batch A-optimal design; phase 2 adds 8 batches chosen by a D-optimal augmentation to improve the fit near the viscosity window. \
Viscosity is modelled with a Power -0.5 transform (the inverse square root of viscosity is close to linear in the blend). \
Analysis: binder raises viscosity, hardness and gloss, water lowers viscosity, the coalescent mainly lifts gloss, and the HASE thickener gives a higher viscosity than HEUR. One batch is excluded (pigment settled during storage) and one hardness value is missing."
        )
    };
    call(e, "project.set", json!({"title": "Water-based wood coating: blend and dispersion", "notes": notes, "mixture_total": 100.0}));
    let binder = factor(e, "Acrylic binder", "% w/w", "Mixture", "Controlled", Some((35.0, 55.0)), None);
    let pigment = factor(e, "Pigment paste", "% w/w", "Mixture", "Controlled", Some((15.0, 30.0)), None);
    let water = factor(e, "Water", "% w/w", "Mixture", "Controlled", Some((18.0, 40.0)), None);
    let coal = factor(e, "Coalescent", "% w/w", "Mixture", "Controlled", Some((2.0, 6.0)), None);
    let speed = factor(e, "Dispersion speed", "rpm", "Continuous", "Controlled", Some((800.0, 2400.0)), None);
    let thick = factor(e, "Thickener", "", "Categorical", "Controlled", None, Some("HEUR, HASE"));
    let y_gloss = response(e, "Gloss 60°", "GU", "Maximize", "55", "", "85", 1.0, 4.0);
    let y_visc = response(e, "Viscosity", "mPa·s", "In range", "2000", "", "4000", 1.0, 3.0);
    let y_hard = response(e, "König hardness", "s", "Maximize", "40", "", "90", 1.0, 3.0);
    Coat { binder, pigment, water, coal, speed, thick, y_gloss, y_visc, y_hard }
}

fn coat_simulate(e: &mut Engine, c: &Coat, rows: std::ops::Range<usize>, rng: &mut Rng) {
    for i in rows {
        let run = &mut e.project.runs[i];
        let b = num(run, c.binder);
        let p = num(run, c.pigment);
        let w = num(run, c.water);
        let co = num(run, c.coal);
        let sp = (num(run, c.speed) - 1600.0) / 800.0;
        let hase = text(run, c.thick) == "HASE";
        // Gloss: binder and coalescent raise it, pigment loading lowers it, fast dispersion helps.
        let gloss = 72.0 + 0.6 * (b - 45.0) - 0.85 * (p - 22.0) + 2.0 * (co - 4.0) - 0.012 * (w - 28.0).powi(2) + 3.0 * sp - 1.2 * sp * sp + 0.04 * (b - 45.0) * (co - 4.0) + 1.0 * rng.normal();
        // Inverse square root of viscosity, linear in the blend (lambda = -0.5).
        let z = 0.0190 + 0.00030 * (w - 28.0) - 0.00024 * (b - 45.0) - 0.00022 * (p - 22.0) - 0.00010 * (co - 4.0) + 0.00012 * sp - if hase { 0.0016 } else { 0.0 } + 0.0000075 * (b - 45.0) * (w - 28.0) + 0.00020 * rng.normal();
        let visc = 1.0 / z.max(0.009).powi(2);
        let hard = 35.0 + 0.62 * b + 0.15 * p - 0.28 * w - 0.9 * co + 2.0 * sp + if hase { -2.5 } else { 0.0 } + 0.012 * (b - 45.0) * (p - 22.0) + 1.1 * rng.normal();
        run.responses.insert(c.y_gloss, rnd(gloss, 1));
        run.responses.insert(c.y_visc, rnd(visc, 0));
        run.responses.insert(c.y_hard, rnd(hard, 1));
        run.status = RunStatus::Done;
    }
}

fn coat_phase1(e: &mut Engine) {
    let opts = json!({"criterion": "A", "model": "cubic", "runs": 30, "starts": 40, "seed": 8});
    let pv = design(e, "optimal", opts, true, 2027);
    println!("coating phase 1: {} runs, model {}", e.project.runs.len(), pv["model"]);
}

fn coating(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    coat_setup(&mut e, true);
    coat_phase1(&mut e);
    let blank = save(&mut e, dir, "chem-wood-coating-mixture-blank.sdoe");

    let mut e = Engine::new();
    let c = coat_setup(&mut e, false);
    coat_phase1(&mut e);
    let mut rng = Rng::new(9001);
    let n1 = e.project.runs.len();
    coat_simulate(&mut e, &c, 0..n1, &mut rng);
    for (i, run) in e.project.runs.iter_mut().enumerate() {
        run.note = format!("Phase 1, batch {}", i + 1);
    }
    // Phase 2: D-optimal augmentation.
    let opts = json!({"criterion": "D", "model": "cubic", "augment": true, "runs": 8, "starts": 40, "seed": 9});
    call(&mut e, "design.preview", json!({"method": "optimal", "options": opts}));
    call(&mut e, "design.apply", json!({"mode": "append", "randomize": true, "seed": 77}));
    let n2 = e.project.runs.len();
    assert_eq!(n2, n1 + 8);
    coat_simulate(&mut e, &c, n1..n2, &mut rng);
    for (j, run) in e.project.runs[n1..n2].iter_mut().enumerate() {
        run.note = format!("Phase 2, batch {}", j + 1);
    }
    let r = &mut e.project.runs[11];
    r.status = RunStatus::Excluded;
    r.note = format!("{}; pigment had settled in the can before the viscosity reading", r.note);
    let r = &mut e.project.runs[19];
    r.responses.remove(&c.y_hard);
    r.note = format!("{}; film cracked on the pendulum test panel, no hardness", r.note);
    // Stored models.
    call(&mut e, "model.preset", json!({"response": c.y_visc.to_string(), "preset": "cubic"}));
    call(&mut e, "model.set", json!({"response": c.y_visc.to_string(), "transform": "Power -0.5"}));
    for r in [c.y_gloss, c.y_hard] {
        call(&mut e, "model.preset", json!({"response": r.to_string(), "preset": "quadratic"}));
    }
    let data = save(&mut e, dir, "chem-wood-coating-mixture-data.sdoe");
    (blank, data)
}

// ---------------------------------------------------------------------------
// 3. Container vertical farm: lettuce light recipe
// ---------------------------------------------------------------------------

struct Farm {
    ppfd: u64,
    ec: u64,
    photo: u64,
    recipe: u64,
    seed: u64,
    hall: u64,
    y_mass: u64,
    y_energy: u64,
    y_tip: u64,
}

fn farm_setup(e: &mut Engine, blank: bool) -> Farm {
    let common = "Light and nutrient recipe study in a containerised vertical farm growing butterhead lettuce. Each run is one tray of 30 plants over a 28-day grow cycle (14 days of seedling stage are common to all trays), \
placed on one of the shelves of the container. 40 runs from a Latin hypercube over light intensity (PPFD), nutrient strength (EC), photoperiod and nutrient recipe. \
The seed lot is a noise factor: the farm buys seed from three lots and cannot choose the lot in production, so the lots are spread evenly over the design. \
The container sits in a hall without temperature control, so the mean hall temperature of the cycle is measured per tray as an environmental factor. \
Fresh mass is the mean head mass at harvest (trimmed, g per plant); electricity is the container meter (lamps, HVAC and pumps) over the cycle divided by the harvested mass; tipburn is the share of heads with leaf-edge necrosis graded at harvest. \
Goals: heavy heads at low electricity per kg with few tipburn heads.";
    let notes = if blank {
        format!(
            "{common}\n\nPlan: record the hall temperature of the cycle (logger mean) and the three responses for each tray. Further check trays at the standard recipe can be brought in from the farm controller's CSV export with the Import page (append)."
        )
    } else {
        format!(
            "{common}\n\nThe values in this file are simulated (generated from a plausible growth and energy model with random noise); they are not measurements. \
Six extra check trays at a standard recipe (240 µmol/m²/s, 16 h, EC 1.8, Standard recipe) were exported from the farm controller as CSV and brought in with Import (append, mapped to the existing factors and responses). \
Analysis: head mass rises with the daily light integral with diminishing returns and drops at high hall temperature; electricity per kg is lowest at moderate light because a high PPFD gives little extra mass per kWh; tipburn rises with light, EC and temperature. \
Seed lot changes mass by a few percent. The optimiser holds the nutrient recipe at Standard, fixes the hall at 23 °C and averages over the seed lots; the control law gives the settings to use as the hall temperature changes. One tray is excluded (pump failure) and one tipburn grade is missing."
        )
    };
    call(e, "project.set", json!({"title": "Vertical farm lettuce: light and nutrient recipe", "notes": notes}));
    let ppfd = factor(e, "Light intensity", "µmol/m²/s", "Continuous", "Controlled", Some((150.0, 350.0)), None);
    let ec = factor(e, "Nutrient EC", "mS/cm", "Continuous", "Controlled", Some((1.2, 2.4)), None);
    let photo = factor(e, "Photoperiod", "h/day", "Discrete", "Controlled", None, Some("12, 14, 16, 18"));
    let recipe = factor(e, "Nutrient recipe", "", "Categorical", "Controlled", None, Some("Standard, High-K, Low-N"));
    let seed = factor(e, "Seed lot", "", "Categorical", "Noise", None, Some("Lot 1, Lot 2, Lot 3"));
    let hall = factor(e, "Hall temperature", "°C", "Continuous", "Environmental", Some((16.0, 30.0)), None);
    let y_mass = response(e, "Fresh mass", "g/plant", "Maximize", "90", "", "160", 1.0, 4.0);
    let y_energy = response(e, "Electricity", "kWh/kg", "Minimize", "12", "", "28", 1.0, 3.0);
    let y_tip = response(e, "Tipburn", "% of heads", "Minimize", "0", "", "10", 1.0, 2.0);
    Farm { ppfd, ec, photo, recipe, seed, hall, y_mass, y_energy, y_tip }
}

fn farm_design(e: &mut Engine) {
    let pv = design(e, "lhs", json!({"runs": 40, "iterations": 5000, "seed": 21}), true, 515);
    println!("farm design notes: {}", pv["notes"]);
}

fn farm_sim(run: &sdoe::project::Run, f: &Farm, rng: &mut Rng) -> (f64, f64, f64) {
    let p = num(run, f.ppfd);
    let ecv = num(run, f.ec);
    let h = num(run, f.photo);
    let rec = text(run, f.recipe);
    let lot = text(run, f.seed);
    let t = num(run, f.hall);
    let dli = p * 3600.0 * h / 1e6;
    let rec_f = match rec.as_str() {
        "Standard" => 1.0,
        "High-K" => 1.04,
        _ => 0.93,
    };
    let lot_f = match lot.as_str() {
        "Lot 1" => 1.0,
        "Lot 2" => 0.96,
        _ => 1.03,
    };
    let f_dli = 1.0 - (-dli / 11.0).exp();
    let f_ec = 1.0 - 0.14 * ((ecv - 1.85) / 0.6).powi(2);
    let f_t = 1.0 - 0.0028 * (t - 21.5).powi(2) - if t > 26.0 { 0.01 * (t - 26.0).powi(2) } else { 0.0 };
    let mass = 178.0 * f_dli * f_ec * f_t * rec_f * lot_f * (1.0 + 0.03 * rng.normal());
    // Electricity: lamps at 2.6 umol/J plus HVAC load that grows with the lamp heat and the hall temperature.
    let lamp_w = p / 2.6;
    let lamp_kwh = lamp_w * h * 28.0 / 1000.0;
    let hvac = lamp_kwh * (0.22 + 0.012 * (t - 20.0).max(0.0)) + 3.2;
    let kg = mass * 25.0 / 1000.0;
    let kwh_kg = (lamp_kwh + hvac) / kg * (1.0 + 0.02 * rng.normal());
    let tip = logistic(-4.6 + 0.16 * (dli - 14.0) + 1.5 * (ecv - 1.8) + 0.12 * (t - 22.0) + if rec == "High-K" { -0.5 } else { 0.0 } + 0.25 * rng.normal()) * 100.0;
    (mass, kwh_kg, tip)
}

fn farm_models(e: &mut Engine, f: &Farm) {
    for r in [f.y_mass, f.y_energy, f.y_tip] {
        call(e, "model.auto", json!({"response": r.to_string(), "env_interactions": true}));
    }
}

fn farm(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    farm_setup(&mut e, true);
    farm_design(&mut e);
    let blank = save(&mut e, dir, "field-vertical-farm-lhs-blank.sdoe");

    let mut e = Engine::new();
    let f = farm_setup(&mut e, false);
    farm_design(&mut e);
    let mut rng = Rng::new(2718);
    for (k, run) in e.project.runs.iter_mut().enumerate() {
        // Hall temperature follows the season: slow drift plus random scatter.
        let t = 20.5 + 3.8 * (k as f64 / 40.0 * 3.4).sin() + 1.2 * rng.normal() + 0.05 * k as f64;
        run.settings.insert(f.hall, Value::Num(rnd(t.clamp(16.5, 29.5), 1)));
        // Seed lots are assigned by the design (noise factor); no change.
        let (m, en, tip) = farm_sim(run, &f, &mut rng);
        run.responses.insert(f.y_mass, rnd(m, 0));
        run.responses.insert(f.y_energy, rnd(en, 1));
        run.responses.insert(f.y_tip, rnd(tip, 1));
        run.status = RunStatus::Done;
        run.note = format!("Tray {}, shelf {}", k + 1, k % 8 + 1);
    }
    let r = &mut e.project.runs[17];
    r.responses.remove(&f.y_tip);
    r.note = format!("{}; harvest grading sheet lost", r.note);
    let r = &mut e.project.runs[28];
    r.status = RunStatus::Excluded;
    r.note = format!("{}; nutrient pump failed on day 19, tray ran dry for 9 h", r.note);

    // Extra check trays imported from the controller's CSV export.
    let ids = [f.ppfd, f.ec, f.photo, f.recipe, f.seed, f.hall, f.y_mass, f.y_energy, f.y_tip];
    let csv = "Tray,PPFD,EC,Photoperiod,Recipe,Seed lot,Hall temperature,Fresh mass,Electricity,Tipburn,Comment\n\
C1,240,1.8,16,Standard,Lot 1,19.8,129,13.6,3.2,Check tray\n\
C2,240,1.8,16,Standard,Lot 2,21.6,121,14.3,4.0,Check tray\n\
C3,240,1.8,16,Standard,Lot 3,23.0,131,14.0,5.6,Check tray\n\
C4,240,1.8,16,Standard,Lot 1,24.4,124,14.9,7.9,Check tray\n\
C5,240,1.8,16,Standard,Lot 2,22.1,120,14.2,4.4,Check tray\n\
C6,240,1.8,16,Standard,Lot 3,20.3,134,13.4,3.4,Check tray\n";
    let pv = call(&mut e, "import.preview", json!({"text": csv}));
    println!("import preview: delimiter {} columns {}", pv["delimiter"], pv["columns"].as_array().unwrap().len());
    let mut mapping: Vec<String> = vec!["ignore".into()];
    for (i, id) in ids.iter().enumerate() {
        mapping.push(if i < 6 { format!("factor:{id}") } else { format!("response:{id}") });
    }
    mapping.push("meta:note".into());
    let before = e.project.runs.len();
    let res = call(&mut e, "import.apply", json!({"text": csv, "mapping": mapping, "mode": "append"}));
    println!("import apply: {} messages {} skipped {}", res["runs"], res["messages"], res["skipped_cells"]);
    assert_eq!(e.project.runs.len(), before + 6);
    for run in e.project.runs[before..].iter_mut() {
        run.status = RunStatus::Done;
    }

    farm_models(&mut e, &f);
    // Optimiser: seed lot random, hall temperature fixed, recipe held at Standard.
    call(
        &mut e,
        "optimize.set",
        json!({
            "env": {f.seed.to_string(): {"mode": "random"}, f.hall.to_string(): {"mode": "fixed", "value": "23"}},
            "fixed": {f.recipe.to_string(): "Standard"},
        }),
    );
    let data = save(&mut e, dir, "field-vertical-farm-lhs-data.sdoe");
    (blank, data)
}

fn stat(fit: &Json, name: &str) -> String {
    fit["stats"].as_array().unwrap().iter().find(|s| s[0] == json!(name)).map(|s| s[1].as_str().unwrap().to_string()).unwrap_or_default()
}

fn fid(e: &mut Engine, name: &str) -> String {
    let list = call(e, "factors.list", json!({}));
    list.as_array().unwrap().iter().find(|f| f["name"] == json!(name)).unwrap_or_else(|| panic!("factor {name}"))["id"].as_str().unwrap().to_string()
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
    let roles: Vec<String> = call(&mut e, "factors.list", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .map(|f| format!("{}={} ({}, {})", f["symbol"].as_str().unwrap(), f["name"].as_str().unwrap(), f["kind"].as_str().unwrap(), f["role"].as_str().unwrap()))
        .collect();
    println!("   factors: {}", roles.join("; "));
    if st["done"].as_u64().unwrap() == 0 {
        return;
    }
    let resp = call(&mut e, "responses.list", json!({}));
    for r in resp.as_array().unwrap() {
        let rid = r["id"].as_str().unwrap();
        let fit = call(&mut e, "analysis.fit", json!({"response": rid}));
        let idn: u64 = rid.parse().unwrap();
        let vals: Vec<f64> = e.project.runs.iter().filter_map(|r| r.responses.get(&idn).copied()).collect();
        let (lo, hi) = vals.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| (a.0.min(*v), a.1.max(*v)));
        println!("   {} observed {lo} .. {hi} ({} values)", r["name"].as_str().unwrap(), vals.len());
        println!(
            "   {} ~ {}\n      R² {}  adj R² {}  pred R² {}  n {}",
            r["name"].as_str().unwrap(),
            fit["formula"].as_str().unwrap(),
            stat(&fit, "R²"),
            stat(&fit, "Adjusted R²"),
            stat(&fit, "Predicted R²"),
            stat(&fit, "Runs used")
        );
        for w in fit["warnings"].as_array().unwrap() {
            println!("      ! {}", w.as_str().unwrap());
        }
        let hint = fit["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().contains("Environment × factor interactions"));
        if hint {
            // Model with environment interactions: the adjusted R² comparison.
            let mut e2 = Engine::new();
            call(&mut e2, "project.open", json!({"text": text}));
            call(&mut e2, "model.preset", json!({"response": rid, "preset": "quadratic", "env_interactions": true}));
            call(&mut e2, "model.select", json!({"response": rid, "method": "aicc"}));
            let f2 = call(&mut e2, "analysis.fit", json!({"response": rid}));
            println!(
                "      with env interactions + AICc: {}\n      R² {}  adj R² {}  pred R² {}",
                f2["formula"].as_str().unwrap(),
                stat(&f2, "R²"),
                stat(&f2, "Adjusted R²"),
                stat(&f2, "Predicted R²")
            );
        }
        // Coefficient table of the significant terms.
        let coefs = &fit["coefficients"];
        if let Some(rows) = coefs["rows"].as_array() {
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
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    if name.contains("farm") {
        let res = call(&mut e, "optimize.run", json!({}));
        for n in res["notes"].as_array().unwrap() {
            println!("   note: {}", n.as_str().unwrap());
        }
        println!("   optimum: d = {:.3}, values {}", res["solutions"][0]["d"].as_f64().unwrap(), res["solutions"][0]["values"]);
        let t = fid(&mut e, "Hall temperature");
        let law = call(&mut e, "optimize.control_law", json!({"factor": t}));
        for f in law["formulas"].as_array().unwrap() {
            println!("   law: {}", f.as_str().unwrap());
        }
    }
    if name.contains("coating") {
        let res = call(&mut e, "optimize.run", json!({}));
        println!("   optimum: d = {:.3}, values {}", res["solutions"][0]["d"].as_f64().unwrap(), res["solutions"][0]["values"]);
    }
    if name.contains("greenhouse") {
        for r in call(&mut e, "responses.list", json!({})).as_array().unwrap() {
            let eq = call(&mut e, "analysis.equation", json!({"response": r["id"].as_str().unwrap()}));
            println!("   {}: {} equations", r["name"].as_str().unwrap(), eq["count"]);
        }
    }
    let html = call(&mut e, "export.report", json!({}))["html"].as_str().unwrap().len();
    let csv = call(&mut e, "export.csv", json!({}))["text"].as_str().unwrap().lines().count();
    println!("   report {html} bytes, CSV {csv} lines");
}

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("examples");
    std::fs::create_dir_all(&dir).expect("create examples directory");
    let mut data_files = Vec::new();
    let mut all = Vec::new();
    for (b, d) in [greenhouse(&dir), coating(&dir), farm(&dir)] {
        println!("wrote {}\nwrote {}", b.display(), d.display());
        all.push(b);
        data_files.push(d.clone());
        all.push(d);
    }
    for f in &all {
        verify(f);
    }
}
