//! Generates paired (blank and data) example projects for field trials,
//! buildings/energy and digital experiments, where uncontrollable
//! environmental conditions dominate.
//!
//! Run with `cargo run --release -p sdoe-core --example gen_field`. The
//! program writes `examples/field-*-blank.sdoe` and `examples/field-*-data.sdoe`
//! at the workspace root, then reloads every file in a fresh engine and runs
//! the analyses as a check.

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

/// Calendar label for a 0-based day of year in 2026 (1 January 2026 is a Thursday).
fn date_2026(doy: usize) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [(&str, usize); 12] = [
        ("Jan", 31),
        ("Feb", 28),
        ("Mar", 31),
        ("Apr", 30),
        ("May", 31),
        ("Jun", 30),
        ("Jul", 31),
        ("Aug", 31),
        ("Sep", 30),
        ("Oct", 31),
        ("Nov", 30),
        ("Dec", 31),
    ];
    let mut d = doy;
    for (m, len) in MONTHS {
        if d < len {
            return format!("{} {} {} 2026", DAYS[doy % 7], d + 1, m);
        }
        d -= len;
    }
    unreachable!()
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
    // Settings are rounded to 6 decimals so that files hold no float noise.
    for run in e.project.runs.iter_mut() {
        for v in run.settings.values_mut() {
            if let Value::Num(x) = v {
                *x = rnd(*x, 6);
            }
        }
    }
    pv
}


// ---------------------------------------------------------------------------
// 1. Winter wheat agronomy trial on three fields
// ---------------------------------------------------------------------------

struct Crop {
    n: u64,
    irr: u64,
    dens: u64,
    var: u64,
    field: u64,
    moist: u64,
    nitrate: u64,
    y_yield: u64,
    y_prot: u64,
}

fn crop_setup(e: &mut Engine, blank: bool) -> Crop {
    let common = "Agronomy trial at a research station: 48 plots of 12 m × 2 m on three fields (North, River and Hill, 16 plots each), harvest 2026. \
Nitrogen rate (split into two dressings), irrigation level (drip, as % of crop evapotranspiration), seeding density and variety vary between plots. \
The fields differ in soil type, so the field enters the design as an environmental factor with known values. \
Soil moisture at sowing (TDR probe, 0–30 cm) and pre-plant soil mineral nitrate (0–90 cm cores) are measured on every plot before any treatment. \
Grain yield is reported at 15 % moisture; protein by NIR on a grain subsample. \
Questions: which nitrogen rate pays off on each field, and does the best rate depend on the residual soil nitrate?";
    let notes = if blank {
        format!(
            "{common}\n\nPlan: a D-optimal design of 48 plots for a quadratic model with environment × factor interactions, built with the field as known environmental values (16 plots per field). \
Record per plot the soil moisture and the soil nitrate before treatment, then yield and protein after harvest. Note damage to a plot in the run notes and set the plot to Excluded."
        )
    } else {
        format!(
            "{common}\n\nThe values in this file are simulated (generated from a plausible crop response model with random noise and spatial drift of the soil properties along each field); they are not measurements. \
Plot H-11 was hit by hail on 14 June and is excluded; one protein value and one soil nitrate value are missing. \
Analysis: yield follows a saturating response to the available nitrogen (applied rate plus part of the soil nitrate) with a lodging penalty at very high rates, a water-supply effect that depends on soil moisture, and a variety effect; protein rises with nitrogen and falls with yield. \
Each response has a stored quadratic model with environment interactions, reduced by stepwise selection (AICc). The optimiser holds soil moisture at 27 % and soil nitrate at 50 kg N/ha and averages over the three fields; the control law shows how the best nitrogen rate falls as the soil nitrate rises."
        )
    };
    call(e, "project.set", json!({"title": "Winter wheat N × irrigation × seeding trial", "notes": notes}));
    let n = factor(e, "Nitrogen rate", "kg N/ha", "Continuous", "Controlled", Some((0.0, 240.0)), None);
    let irr = factor(e, "Irrigation", "% ETc", "Continuous", "Controlled", Some((40.0, 100.0)), None);
    let dens = factor(e, "Seeding density", "seeds/m²", "Discrete", "Controlled", None, Some("250, 350, 450"));
    let var = factor(e, "Variety", "", "Categorical", "Controlled", None, Some("Arcadia, Brenton, Calder"));
    let field = factor(e, "Field", "", "Categorical", "Environmental", None, Some("North, River, Hill"));
    let moist = factor(e, "Soil moisture at sowing", "% vol", "Continuous", "Environmental", Some((15.0, 40.0)), None);
    let nitrate = factor(e, "Soil nitrate", "kg N/ha", "Continuous", "Environmental", Some((10.0, 100.0)), None);
    let y_yield = response(e, "Grain yield", "t/ha", "Maximize", "6", "", "11", 1.0, 4.0);
    let y_prot = response(e, "Grain protein", "%", "Maximize", "10.5", "", "13", 1.0, 2.0);
    Crop { n, irr, dens, var, field, moist, nitrate, y_yield, y_prot }
}

fn crop_design(e: &mut Engine, c: &Crop) {
    let fields: Vec<&str> = ["North", "River", "Hill"].iter().flat_map(|f| std::iter::repeat_n(*f, 16)).collect();
    let opts = json!({
        "criterion": "D", "model": "quadratic", "runs": 48, "starts": 30, "seed": 4,
        format!("env_{}", c.field): fields.join(", "),
    });
    design(e, "optimal", opts, true, 2026);
}

fn crop_trial(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let c = crop_setup(&mut e, true);
    crop_design(&mut e, &c);
    let blank = save(&mut e, dir, "field-crop-nitrogen-trial-blank.sdoe");

    let mut e = Engine::new();
    let c = crop_setup(&mut e, false);
    crop_design(&mut e, &c);
    let Crop { n, irr, dens, var, field, moist, nitrate, y_yield, y_prot } = c;

    // Field properties: mean moisture, mean nitrate, yield offset, plot code prefix.
    let props = |f: &str| match f {
        "North" => (27.0, 42.0, 0.25, "N"),
        "River" => (31.0, 55.0, 0.05, "R"),
        _ => (23.0, 30.0, -0.35, "H"),
    };
    let mut rng = Rng::new(1931);
    // Plot layout order within each field follows the standard order; the
    // soil properties drift along the row of plots (spatial autocorrelation).
    let mut order: Vec<usize> = (0..e.project.runs.len()).collect();
    order.sort_by_key(|&i| e.project.runs[i].std_order);
    for fname in ["North", "River", "Hill"] {
        let (m_mean, n_mean, f_eff, code) = props(fname);
        let (mut ar_m, mut ar_n) = (0.0f64, 0.0f64);
        let mut plot = 0;
        for &i in &order {
            if text(&e.project.runs[i], field) != fname {
                continue;
            }
            plot += 1;
            ar_m = 0.65 * ar_m + 1.9 * rng.normal();
            ar_n = 0.45 * ar_n + 17.0 * rng.normal();
            let m = (m_mean + ar_m).clamp(12.0, 42.0);
            let no3 = (n_mean + ar_n).max(6.0);
            let run = &mut e.project.runs[i];
            run.settings.insert(moist, Value::Num(rnd(m, 1)));
            run.settings.insert(nitrate, Value::Num(rnd(no3, 0)));
            let nr = num(run, n);
            let ir = num(run, irr);
            let d = num(run, dens);
            let v = text(run, var);
            let (ymax, nscale, p_base) = match v.as_str() {
                "Arcadia" => (10.3, 100.0, 11.7),
                "Brenton" => (11.0, 125.0, 11.0),
                _ => (9.8, 95.0, 12.9),
            };
            let navail = 55.0 + nr + 0.8 * no3;
            // Lodging and disease at high available N, worse in dense stands.
            let lodging = if navail > 250.0 { 0.12 * ((navail - 250.0) / 100.0).powi(2) * (1.0 + 0.5 * (d - 350.0) / 100.0) } else { 0.0 };
            let f_n = 1.0 - (-navail / nscale).exp() - lodging;
            let water = ir + 2.2 * (m - 27.0);
            let mut f_w = 1.0 - 0.30 * ((100.0 - water.min(100.0)) / 60.0).powi(2);
            if water > 108.0 {
                f_w -= 0.025 * (water - 108.0) / 10.0;
            }
            let f_d = 1.0 - 0.06 * ((d - 370.0) / 100.0).powi(2);
            let y = ymax * f_n * f_w.max(0.3) * f_d + f_eff + 0.38 * rng.normal();
            let prot = p_base + 0.0095 * (navail - 200.0) - 0.32 * (y - 8.5) + 0.22 * rng.normal();
            run.responses.insert(y_yield, rnd(y, 2));
            run.responses.insert(y_prot, rnd(prot, 1));
            run.status = RunStatus::Done;
            run.note = format!("Plot {code}-{plot:02}");
            if fname == "Hill" && plot == 11 {
                run.status = RunStatus::Excluded;
                let lost = run.responses[&y_yield] * 0.62;
                run.responses.insert(y_yield, rnd(lost, 2));
                run.note = format!("Plot {code}-{plot:02}: hail damage on 14 June, about 40 % of the plot lodged");
            }
            if fname == "River" && plot == 6 {
                run.responses.remove(&y_prot);
                run.note = format!("Plot {code}-{plot:02}: NIR subsample lost in the lab");
            }
            if fname == "North" && plot == 13 {
                run.settings.remove(&nitrate);
                run.note = format!("Plot {code}-{plot:02}: soil core not analysed (sample bag split)");
            }
        }
    }
    // Stored models: quadratic with environment interactions, reduced by AICc.
    for r in [y_yield, y_prot] {
        call(&mut e, "model.preset", json!({"response": r.to_string(), "preset": "quadratic", "env_interactions": true}));
        call(&mut e, "model.select", json!({"response": r.to_string(), "method": "aicc"}));
    }
    call(
        &mut e,
        "optimize.set",
        json!({"env": {
            field.to_string(): {"mode": "random"},
            moist.to_string(): {"mode": "fixed", "value": "27"},
            nitrate.to_string(): {"mode": "fixed", "value": "50"},
        }}),
    );
    let data = save(&mut e, dir, "field-crop-nitrogen-trial-data.sdoe");
    (blank, data)
}

// ---------------------------------------------------------------------------
// 2. Heat pump heating curve: a factorial first phase, then sequential days
// ---------------------------------------------------------------------------

struct Hp {
    sup: u64,
    fan: u64,
    pre: u64,
    tout: u64,
    sol: u64,
    y_el: u64,
    y_dis: u64,
}

fn hp_setup(e: &mut Engine, blank: bool) -> Hp {
    let common = "Two-storey office (about 900 m², 24 fan-coil units) heated by an air-to-water heat pump. \
Over a stretch of working days in January and February 2026 the building management system applies one combination of supply water temperature, \
fan-coil speed and preheat start per working day, so each run is one working day. \
The Outdoor temperature column holds the measured daily mean and Solar irradiation the measured daily global horizontal total; both are recorded at each run. \
Electricity covers the heat pump, the fan coils and the circulation pumps (sub-meter). Discomfort is the sum of degree-hours below 20.5 °C over all zone sensors during occupancy (07:00–18:00), averaged over zones. \
Goal: a heating curve (supply temperature as a function of outdoor temperature) and fan speed that keep discomfort low at the lowest electricity use.";
    let notes = if blank {
        format!(
            "{common}\n\nPlan: a sequential study. Phase 1 is a two-level full factorial over the three controlled factors with 2 centre points (10 working days, in random order). \
Phase 2 follows day by day: each morning enter the day-ahead forecast of the outdoor temperature and the solar irradiation in Next run (mode Info) to get the settings with the largest prediction variance, \
run the day with them and add the result as a run; near the end of the study a few days use Next run in mode Best, so the building runs on the settings that the data predict to be best."
        )
    } else {
        format!(
            "{common}\n\nThe values in this file are simulated (generated from a plausible building model with random noise and a cold spell in the third week); they are not measurements. \
Phase 1 (runs 1 to 10, point types factorial and centre) is the two-level factorial. Phase 2 has 14 days with settings from Next run in mode Info at the day-ahead forecast (point type sequential), \
followed by 4 days with settings from Next run in mode Best (point type operation); the run notes give the date and the forecast values used. \
Analysis: electricity falls with a lower supply temperature (the heat pump runs at a better COP) and rises with the fan speed; discomfort rises when the supply temperature is low on cold days and when the preheat starts late, so the best supply temperature depends on the outdoor temperature. \
Each response has a stored model with environment interactions (automatic search). The optimiser averages over a cold-winter distribution of the outdoor temperature (mean 1.5 °C, SD 4 K); the control law gives the heating curve. \
Electricity is missing on one day (sub-meter logger restarted) and one day is excluded (building closed in the afternoon)."
        )
    };
    call(e, "project.set", json!({"title": "Office heat pump: supply temperature and fan-coil study", "notes": notes}));
    let sup = factor(e, "Supply temperature", "°C", "Continuous", "Controlled", Some((30.0, 50.0)), None);
    let fan = factor(e, "Fan speed", "%", "Continuous", "Controlled", Some((30.0, 100.0)), None);
    let pre = factor(e, "Preheat start", "h", "Continuous", "Controlled", Some((0.5, 3.5)), None);
    let tout = factor(e, "Outdoor temperature", "°C", "Continuous", "Environmental", Some((-10.0, 12.0)), None);
    let sol = factor(e, "Solar irradiation", "kWh/m²", "Continuous", "Environmental", Some((0.2, 3.5)), None);
    let y_el = response(e, "Electricity", "kWh", "Minimize", "50", "", "250", 1.0, 3.0);
    let y_dis = response(e, "Discomfort", "K·h", "Minimize", "0", "", "6", 1.0, 4.0);
    Hp { sup, fan, pre, tout, sol, y_el, y_dis }
}

fn hp_design(e: &mut Engine) {
    // Run order follows the calendar, so the 10 days of phase 1 are in random order.
    let pv = design(e, "full_factorial", json!({"levels": 2, "center_points": 2}), true, 2026);
    println!("heat pump design notes: {}", pv["notes"]);
    assert_eq!(e.project.runs.len(), 10);
}

/// Electricity and discomfort of one day with the settings of `run`.
fn hp_sim(run: &sdoe::project::Run, h: &Hp, to: f64, es: f64, rng: &mut Rng) -> (f64, f64) {
    let ua = 1.25; // kW/K
    let a = num(run, h.sup);
    let b = num(run, h.fan);
    let c = num(run, h.pre);
    // Heat delivered over the day.
    let q = (ua * (21.0 - to) * 24.0 * 0.62 + 6.0 * c - 20.0 * es - 40.0).max(20.0) * (1.0 + 0.006 * (a - 40.0));
    let cop = 0.42 * (a + 3.0 + 273.15) / (a + 3.0 - (to - 6.0));
    let hours = 11.0 + c;
    let fan_kwh = 2.9 * (b / 100.0).powf(2.5) * hours;
    let aux = 18.0 + 1.2 * c;
    let el = (q / cop + fan_kwh + aux) * (1.0 + 0.025 * rng.normal());
    // Comfort: emitter capacity against the occupied-hours load, plus the
    // morning recovery after the night setback.
    let cap = 52.0 * ((a - 23.0) / 27.0).max(0.01).powf(1.2) * (0.35 + 0.65 * (b / 100.0).powf(0.8));
    let p_req = ua * (21.0 - to + 2.0) - 2.5 * es - 4.0;
    // Indoor temperature deficit during occupancy; thermal mass and
    // internal gains limit how far the zones fall below the setpoint.
    let deficit = 4.5 * (1.0 - (-softplus((p_req - cap) / (3.0 * ua), 0.3) / 4.5).exp());
    let steady = 0.6 * 11.0 * deficit;
    let dt_night = 0.18 * (21.0 - to);
    let rec_h = dt_night * 6.0 / (cap - 0.8 * p_req).max(1.0);
    let morning = 0.5 * dt_night * softplus(rec_h - c, 0.3).min(5.0);
    let dis = (steady + morning + 0.25 * rng.normal()).max(0.0);
    (el, dis)
}

fn hvac(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    hp_setup(&mut e, true);
    hp_design(&mut e);
    let blank = save(&mut e, dir, "field-heat-pump-sequential-blank.sdoe");

    let mut e = Engine::new();
    let h = hp_setup(&mut e, false);
    hp_design(&mut e);

    // Daily weather over 56 calendar days from Monday 5 January (day of year 4).
    let mut rng = Rng::new(20260105);
    let days = 56;
    let mut t_true = Vec::new();
    let mut solar = Vec::new();
    let mut anom = 1.5f64;
    let mut cloud = 0.0f64;
    for d in 0..days {
        let clim = 0.6 + 2.6 * d as f64 / days as f64;
        anom = 0.75 * anom + 2.5 * rng.normal();
        // A cold spell in the third week (continental high pressure).
        let spell = if (15..22).contains(&d) { -5.5 * (1.0 - ((d as f64 - 18.0) / 4.0).powi(2)).max(0.0) } else { 0.0 };
        let t = clim + anom + spell;
        t_true.push(t);
        // Cold anomalies come with clearer skies here (anticyclonic weather).
        cloud = 0.55 * cloud + 0.9 * rng.normal();
        let clearness = logistic(cloud - 0.35 * (anom + spell) / 3.0 - 0.6);
        let clear_sky = 1.25 + 1.75 * d as f64 / days as f64;
        solar.push(clear_sky * (0.18 + 0.82 * clearness));
    }
    let weekdays: Vec<usize> = (0..days).filter(|d| d % 7 < 5).collect();
    let n1 = e.project.runs.len();
    let n_info = 14;
    let n_best = 4;
    let mut rng = Rng::new(777);

    // Phase 1: the factorial days.
    for k in 0..n1 {
        let d = weekdays[k];
        let to = rnd(t_true[d], 1);
        let es = rnd(solar[d], 2);
        let run = &mut e.project.runs[k];
        run.settings.insert(h.tout, Value::Num(to));
        run.settings.insert(h.sol, Value::Num(es));
        let (el, dis) = hp_sim(run, &h, to, es, &mut rng);
        run.responses.insert(h.y_el, rnd(el, 1));
        run.responses.insert(h.y_dis, rnd(dis, 1));
        run.status = RunStatus::Done;
        run.note = format!("{}; phase 1 factorial run", date_2026(4 + d));
    }
    // Phase 2: sequential days. Each day takes the settings from Next run at that day's forecast.
    for j in 0..(n_info + n_best) {
        let d = weekdays[n1 + j];
        let fc_t = rnd(t_true[d] + 0.9 * rng.normal(), 1);
        let fc_s = rnd((solar[d] * (1.0 + 0.12 * rng.normal())).clamp(0.2, 3.5), 2);
        let best = j >= n_info;
        let nr = call(
            &mut e,
            "design.next_run",
            json!({"env": {h.tout.to_string(): fc_t.to_string(), h.sol.to_string(): fc_s.to_string()}, "mode": if best { "best" } else { "info" },
                // The quadratic model the study aims at: with the factorial's
                // own model, every informative day would be a corner and the
                // squares could not be separated.
                "formula": "(A+B+C)^2 + A^2 + B^2 + C^2 + D + E + A*D + B*D + C*D"}),
        );
        let mut values = nr["values"].as_object().unwrap().clone();
        values.insert(h.tout.to_string(), json!(fc_t.to_string()));
        values.insert(h.sol.to_string(), json!(fc_s.to_string()));
        let row = call(&mut e, "design.add_run", json!({"values": values, "type": if best { "operation" } else { "sequential" }}))["row"].as_u64().unwrap() as usize;
        let to = rnd(t_true[d], 1);
        let es = rnd(solar[d], 2);
        let run = &mut e.project.runs[row];
        // Settings from the engine carry long fractions; the building system applies whole units.
        for id in [h.sup, h.fan, h.pre] {
            let x = num(run, id);
            run.settings.insert(id, Value::Num(rnd(x, if id == h.pre { 1 } else { 0 })));
        }
        run.settings.insert(h.tout, Value::Num(to));
        run.settings.insert(h.sol, Value::Num(es));
        let (el, dis) = hp_sim(run, &h, to, es, &mut rng);
        run.responses.insert(h.y_el, rnd(el, 1));
        run.responses.insert(h.y_dis, rnd(dis, 1));
        run.status = RunStatus::Done;
        run.note = format!(
            "{}; forecast {fc_t} °C and {fc_s} kWh/m²; {}",
            date_2026(4 + d),
            if best { "Next run, mode Best" } else { "Next run, mode Info" }
        );
    }
    // Data problems on two days.
    let r = &mut e.project.runs[13];
    r.responses.remove(&h.y_el);
    r.note = format!("{}; electricity sub-meter logger restarted, no daily total", r.note);
    let r = &mut e.project.runs[22];
    r.status = RunStatus::Excluded;
    r.note = format!("{}; building closed in the afternoon for a staff event, occupancy not representative", r.note);
    for r in [h.y_el, h.y_dis] {
        let m = call(&mut e, "model.auto", json!({"response": r.to_string(), "env_interactions": true}));
        println!("   heat pump model {}: {} [{}]", r, m["formula"], m["transform"]);
    }
    call(&mut e, "optimize.set", json!({"env": {h.tout.to_string(): {"mode": "random", "mean": "1.5", "sd": "4"}, h.sol.to_string(): {"mode": "fixed", "value": "1.5"}}}));
    let data = save(&mut e, dir, "field-heat-pump-sequential-data.sdoe");
    (blank, data)
}

// ---------------------------------------------------------------------------
// 3. Hyperparameter grid search on a shared GPU cluster
// ---------------------------------------------------------------------------

struct Ml {
    lr: u64,
    bs: u64,
    dr: u64,
    opt: u64,
    gpu: u64,
    io: u64,
    y_acc: u64,
    y_time: u64,
}

fn ml_setup(e: &mut Engine, blank: bool) -> Ml {
    let common = "ResNet-18 trained from scratch for 30 epochs on a 100-class image set (120 000 training images, 10 000 validation images) on the shared GPU cluster. \
A grid search of 54 runs: three levels of learning rate (entered as log10, e.g. −3 = 0.001) and of dropout, crossed with two batch sizes and three optimizers; each run is one training job with a fixed random seed. \
The scheduler assigns each job to whichever GPU node type is free, and the shared storage throughput (mean read rate logged by the data loader) varies with cluster load over the day; both are recorded as environmental factors. \
Jobs whose loss became NaN are stopped and set to Excluded. Goal: highest validation top-1 accuracy at a reasonable training time.";
    let notes = if blank {
        format!(
            "{common}\n\nPlan: full factorial with 3 levels for the continuous hyperparameters (learning rate, dropout), run in random order and submitted about every 1.5 hours. \
Record per job the node type and the mean storage throughput, then the final validation accuracy and the wall-clock training time."
        )
    } else {
        format!(
            "{common}\n\nThe values in this file are simulated (generated from a plausible training model with random noise); they are not measurements. \
Analysis: each optimizer has its own best learning rate (SGD needs a much higher one than AdamW and RMSprop), which moves up with the batch size; dropout has a mild optimum near 0.2. \
RMSprop at batch size 32 and the highest learning rate diverged (loss became NaN) and these jobs are excluded. \
Training time is multiplicative in its causes (node speed, batch size, storage throughput), so its model uses a Ln transform; one wall-clock time is missing after a job was requeued. \
Models come from the automatic search (accuracy) and from the automatic search with the transform fixed to Ln (training time)."
        )
    };
    call(e, "project.set", json!({"title": "Image classifier hyperparameter grid search", "notes": notes}));
    let lr = factor(e, "Learning rate", "log10", "Continuous", "Controlled", Some((-4.0, -1.5)), None);
    let bs = factor(e, "Batch size", "", "Discrete", "Controlled", None, Some("32, 128"));
    let dr = factor(e, "Dropout", "", "Continuous", "Controlled", Some((0.0, 0.5)), None);
    let opt = factor(e, "Optimizer", "", "Categorical", "Controlled", None, Some("AdamW, SGD, RMSprop"));
    let gpu = factor(e, "GPU node", "", "Categorical", "Environmental", None, Some("A100, V100, L4"));
    let io = factor(e, "Storage throughput", "GB/s", "Continuous", "Environmental", Some((0.3, 2.5)), None);
    let y_acc = response(e, "Validation accuracy", "%", "Maximize", "70", "", "80", 1.0, 4.0);
    let y_time = response(e, "Training time", "min", "Minimize", "25", "", "120", 1.0, 2.0);
    Ml { lr, bs, dr, opt, gpu, io, y_acc, y_time }
}

fn ml_grid(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    ml_setup(&mut e, true);
    design(&mut e, "full_factorial", json!({"levels": 3, "replicates": 1}), true, 77);
    assert_eq!(e.project.runs.len(), 54);
    let blank = save(&mut e, dir, "field-ml-hyperparameter-grid-blank.sdoe");

    let mut e = Engine::new();
    let m = ml_setup(&mut e, false);
    design(&mut e, "full_factorial", json!({"levels": 3, "replicates": 1}), true, 77);
    let Ml { lr, bs, dr, opt, gpu, io, y_acc, y_time } = m;

    let mut rng = Rng::new(4242);
    let mut ar = 0.0f64;
    for (k, run) in e.project.runs.iter_mut().enumerate() {
        // Jobs start about every 1.5 h from 09:00 on day 1.
        let hour = (9.0 + 1.5 * k as f64) % 24.0;
        let busy = (-((hour - 14.0) / 4.0).powi(2)).exp();
        ar = 0.6 * ar + 0.13 * rng.normal();
        let thr = (1.75 - 1.05 * busy + ar).clamp(0.32, 2.45);
        let u = rng.uniform();
        let node = if u < 0.45 { "A100" } else if u < 0.8 { "V100" } else { "L4" };
        run.settings.insert(gpu, Value::Text(node.into()));
        run.settings.insert(io, Value::Num(rnd(thr, 2)));
        let l = num(run, lr);
        let b = num(run, bs);
        let p = num(run, dr);
        let o = text(run, opt);
        let lb = (b / 32.0).log2();
        let (lr_opt, acc_max, diverge_at, step_cost) = match o.as_str() {
            "AdamW" => (-3.0 + 0.25 * lb, 79.4, -1.0 + 0.1 * lb, 1.06),
            "SGD" => (-1.65 + 0.3 * lb, 80.3, 9.0, 1.0),
            _ => (-3.3 + 0.2 * lb, 77.6, -1.55 + 0.15 * lb, 1.04),
        };
        let dl = l - lr_opt;
        let lr_pen = if dl > 0.0 { 2.6 * dl * dl } else { 1.7 * dl * dl };
        let acc = acc_max - lr_pen - 8.0 * (p - 0.18).powi(2) - 0.3 * (b / 16.0).log2() + 0.2 * rng.normal();
        // Training time: GPU-bound and I/O-bound phases partly overlap.
        let peak = match node {
            "A100" => 2600.0,
            "V100" => 1500.0,
            _ => 1100.0,
        };
        let gpu_rate = peak * b / (b + 20.0) / step_cost;
        let io_rate = thr * 1e9 / 600e3;
        let images = 120_000.0 * 30.0;
        let t_gpu = images / gpu_rate;
        let t_io = images / io_rate;
        let secs = t_gpu.max(t_io) + 0.2 * t_gpu.min(t_io) + 30.0 * 15.0;
        let minutes = secs / 60.0 * (1.0 + 0.03 * rng.normal());
        run.status = RunStatus::Done;
        run.note = format!("Job {}", k + 1);
        if l > diverge_at {
            let epoch = 2 + rng.below(3);
            run.responses.insert(y_acc, 1.0);
            run.responses.insert(y_time, rnd(minutes * epoch as f64 / 30.0, 1));
            run.status = RunStatus::Excluded;
            run.note = format!("Job {}: loss became NaN in epoch {epoch}; job stopped", k + 1);
        } else {
            run.responses.insert(y_acc, rnd(acc, 2));
            run.responses.insert(y_time, rnd(minutes, 1));
        }
        if k == 31 {
            run.responses.remove(&y_time);
            run.note = format!("Job {}: requeued after node maintenance; wall-clock time not comparable", k + 1);
        }
    }
    call(&mut e, "model.auto", json!({"response": y_acc.to_string(), "env_interactions": true}));
    let mt = call(&mut e, "model.auto", json!({"response": y_time.to_string(), "env_interactions": true}));
    println!("   ml time model by auto search: {} [{}]", mt["formula"], mt["transform"]);
    call(&mut e, "model.set", json!({"response": y_time.to_string(), "transform": "Ln"}));
    let data = save(&mut e, dir, "field-ml-hyperparameter-grid-data.sdoe");
    (blank, data)
}

// ---------------------------------------------------------------------------
// 4. Data centre cooling: historical operating log for sequential runs
// ---------------------------------------------------------------------------

struct Dc {
    chw: u64,
    fan: u64,
    wb: u64,
    load: u64,
    y_pue: u64,
    y_inlet: u64,
}

fn dc_setup(e: &mut Engine, blank: bool) -> Dc {
    let common = "Operating log of an 800 kW data hall with chillers, a waterside economizer and computer-room air handlers (CRAH). \
Each run is one day: the chilled-water supply setpoint and CRAH fan speed the operators chose, the daily mean outdoor wet-bulb temperature and the mean IT load. \
PUE is the daily facility energy divided by IT energy; the inlet column is the highest 15-minute rack inlet temperature of the day (limit 27 °C). \
The settings are not designed; the operators change them by judgement, often lowering the setpoint on warm days, so settings and weather are correlated.";
    let notes = if blank {
        format!(
            "{common}\n\nThis file holds the factors and responses with no runs, because an observational log has no design to plan. \
To log a day, add a run in the Design page (Add run) with the setpoint and fan speed the operators used, the day's wet-bulb temperature and IT load, and the date in the run note; enter PUE and the maximum rack inlet temperature when the day has ended and set the run to Done. \
After about ten days, use Next run with today's wet-bulb forecast and IT load to choose an informative or the best predicted setting for the next day, then add the result to the table."
        )
    } else {
        format!(
            "{common}\n\nThe values in this file are simulated (generated from a plausible plant model with random noise); they are not measurements. \
18 days from 11 May to 28 May 2026 were logged with the point type historical. The setpoint was raised from 9 to 13 °C during the period while the fan speed went up from 75 to 90 %. \
Analysis: PUE falls with a higher setpoint (more hours on the economizer, better chiller COP) and rises with the fan speed (fan power grows with its cube); the rack inlet temperature follows the setpoint and the IT load and falls with the fan speed. \
Because the operators moved the setpoint with the weather, the effects of setpoint and wet-bulb are partly confounded in these data; Next run in mode Info proposes settings that reduce this. \
One PUE value is missing (power meter offline) and a hot-aisle alarm on day 17 explains the fan speed change on day 18. Each response has a stored model from the automatic search; the optimiser holds the wet-bulb at 15 °C and the IT load at 750 kW."
        )
    };
    call(e, "project.set", json!({"title": "Data centre chilled-water setpoint log", "notes": notes}));
    let chw = factor(e, "Chilled-water setpoint", "°C", "Continuous", "Controlled", Some((7.0, 16.0)), None);
    let fan = factor(e, "CRAH fan speed", "%", "Continuous", "Controlled", Some((50.0, 100.0)), None);
    let wb = factor(e, "Outdoor wet-bulb", "°C", "Continuous", "Environmental", Some((0.0, 22.0)), None);
    let load = factor(e, "IT load", "kW", "Continuous", "Environmental", Some((550.0, 900.0)), None);
    let y_pue = response(e, "PUE", "", "Minimize", "1.15", "", "1.45", 1.0, 3.0);
    let y_inlet = response(e, "Max rack inlet", "°C", "Minimize", "24", "", "27", 1.0, 5.0);
    Dc { chw, fan, wb, load, y_pue, y_inlet }
}

fn datacentre(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    dc_setup(&mut e, true);
    let blank = save(&mut e, dir, "field-datacentre-cooling-log-blank.sdoe");

    let mut e = Engine::new();
    let Dc { chw, fan, wb, load, y_pue, y_inlet } = dc_setup(&mut e, false);
    // Operator settings over 18 days (setpoint °C, fan %).
    let settings: [(f64, f64); 18] = [
        (9.0, 75.0),
        (9.0, 75.0),
        (9.0, 75.0),
        (9.0, 75.0),
        (9.0, 80.0),
        (9.5, 80.0),
        (10.0, 80.0),
        (11.0, 80.0),
        (11.0, 85.0),
        (11.0, 85.0),
        (9.5, 85.0),
        (12.0, 85.0),
        (12.0, 85.0),
        (12.0, 90.0),
        (13.0, 90.0),
        (12.0, 90.0),
        (12.5, 70.0),
        (11.0, 95.0),
    ];
    let mut rng = Rng::new(510);
    let mut anom = 0.5f64;
    let start = 130; // 11 May 2026 (day of year, 0-based)
    for (d, &(a, b)) in settings.iter().enumerate() {
        anom = 0.7 * anom + 1.8 * rng.normal();
        // Warm spell around day 10 that led the operators to lower the setpoint.
        let warm = if (9..12).contains(&d) { 4.0 } else { 0.0 };
        let w = 8.5 + 0.22 * d as f64 + anom + warm;
        let doy = start + d;
        // doy % 7: 0 = Thursday, 2 = Saturday, 3 = Sunday.
        let weekend = matches!(doy % 7, 2 | 3);
        let it = 700.0 + 2.0 * d as f64 - if weekend { 45.0 } else { 0.0 } + 12.0 * rng.normal();
        let mut vals = serde_json::Map::new();
        vals.insert(chw.to_string(), json!(a.to_string()));
        vals.insert(fan.to_string(), json!(b.to_string()));
        vals.insert(wb.to_string(), json!(rnd(w, 1).to_string()));
        vals.insert(load.to_string(), json!(rnd(it, 0).to_string()));
        let row = call(&mut e, "design.add_run", json!({"values": vals, "type": "historical"}))["row"].as_u64().unwrap() as usize;
        let run = &mut e.project.runs[row];
        let w = num(run, wb);
        let it = num(run, load);
        let q = it;
        let cop = 5.5 + 0.25 * (a - 10.0) - 0.12 * (w - 12.0);
        let ff = logistic((a - 4.0 - w) / 1.5);
        let chiller = (1.0 - ff) * q / cop + ff * q * 0.03;
        let fans = 42.0 * (b / 100.0).powi(3);
        let towers = 15.0 + 0.5 * w.max(0.0);
        let other = 0.06 * it + 20.0;
        let pue = (it + chiller + fans + towers + other) / it + 0.006 * rng.normal();
        let inlet = a + 8.0 + 14.0 * (1.0 - b / 100.0).powf(1.1) * (it / 700.0) + 0.8 * (it - 700.0) / 100.0 + 0.3 * rng.normal();
        run.responses.insert(y_pue, rnd(pue, 3));
        run.responses.insert(y_inlet, rnd(inlet, 1));
        run.status = RunStatus::Done;
        run.note = date_2026(doy);
        if d == 6 {
            run.responses.remove(&y_pue);
            run.note = format!("{}; facility power meter offline 03:00–15:00, no daily PUE", run.note);
        }
        if d == 16 {
            run.note = format!("{}; hot-aisle alarm in row C at 14:20, fan speed raised the next day", run.note);
        }
    }
    for r in [y_pue, y_inlet] {
        call(&mut e, "model.auto", json!({"response": r.to_string()}));
    }
    call(&mut e, "optimize.set", json!({"env": {wb.to_string(): {"mode": "fixed", "value": "15"}, load.to_string(): {"mode": "fixed", "value": "750"}}}));
    let data = save(&mut e, dir, "field-datacentre-cooling-log-data.sdoe");
    (blank, data)
}

// ---------------------------------------------------------------------------
// 5. Landing page test: planned, then run
// ---------------------------------------------------------------------------

struct Page {
    head: u64,
    col: u64,
    price: u64,
    wd: u64,
    paid: u64,
    y_conv: u64,
    y_rev: u64,
}

fn page_setup(e: &mut Engine, blank: bool) -> Page {
    let common = "Time-sliced test of the SaaS pricing page: the content system serves a single page version to all visitors on a given day, \
so each run is one calendar day with one combination of headline, button colour and price display. \
Full factorial (12 combinations) in 3 replicates over 36 days in random order. \
For each day, record the weekday and the share of visitors from paid campaigns (web analytics), then the conversion rate (trial sign-ups per visitor) and revenue per visitor after 30 days.";
    let notes = if blank {
        common.to_string()
    } else {
        format!(
            "{common}\n\nThe values in this file are simulated (generated from a plausible conversion model with random noise); they are not measurements. \
The 36 days run from Monday 2 March 2026 in the order of the table. \
Analysis: the social-proof headline converts best and the question headline worst; annual price display lowers the conversion rate but raises the revenue per visitor because the plans are worth more, and social proof reduces the loss from annual display. \
Weekends convert less, and a larger paid traffic share lowers the conversion rate (visitors from campaigns have less intent). The button colour has a small effect. \
The stored models are the two-factor-interaction preset with the environmental factors, reduced by stepwise selection (AICc). One day is excluded (analytics outage) and one revenue value is missing."
        )
    };
    call(e, "project.set", json!({"title": "Pricing page multivariate test", "notes": notes}));
    let head = factor(e, "Headline", "", "Categorical", "Controlled", None, Some("Benefit, Question, Social proof"));
    let col = factor(e, "Button colour", "", "Categorical", "Controlled", None, Some("Green, Orange"));
    let price = factor(e, "Price display", "", "Categorical", "Controlled", None, Some("Monthly, Annual"));
    let wd = factor(e, "Weekday", "", "Categorical", "Environmental", None, Some("Mon, Tue, Wed, Thu, Fri, Sat, Sun"));
    let paid = factor(e, "Paid traffic share", "%", "Continuous", "Environmental", Some((10.0, 60.0)), None);
    let y_conv = response(e, "Conversion rate", "%", "Maximize", "2", "", "4", 1.0, 4.0);
    let y_rev = response(e, "Revenue per visitor", "EUR", "Maximize", "0.8", "", "1.6", 1.0, 3.0);
    Page { head, col, price, wd, paid, y_conv, y_rev }
}

fn landing_page(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    page_setup(&mut e, true);
    design(&mut e, "full_factorial", json!({"replicates": 3}), true, 3131);
    let blank = save(&mut e, dir, "field-pricing-page-test-blank.sdoe");

    let mut e = Engine::new();
    let p = page_setup(&mut e, false);
    design(&mut e, "full_factorial", json!({"replicates": 3}), true, 3131);
    let mut rng = Rng::new(8080);
    const WD: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    for (k, run) in e.project.runs.iter_mut().enumerate() {
        let doy = 60 + k; // Monday 2 March 2026
        let wd = WD[doy % 7];
        let weekend = wd == "Sat" || wd == "Sun";
        let share = (if weekend { 22.0 } else { 36.0 } + 9.0 * rng.normal()).clamp(11.0, 58.0);
        run.settings.insert(p.wd, Value::Text(wd.into()));
        run.settings.insert(p.paid, Value::Num(rnd(share, 0)));
        let h = text(run, p.head);
        let c = text(run, p.col);
        let pr = text(run, p.price);
        let annual = pr == "Annual";
        let mut conv = 2.6 + match h.as_str() {
            "Benefit" => 0.0,
            "Question" => -0.35,
            _ => 0.45,
        };
        if c == "Orange" {
            conv += 0.15;
        }
        if annual {
            conv -= 0.30;
            if h == "Social proof" {
                conv += 0.25;
            }
        }
        conv += match wd {
            "Sat" => -0.5,
            "Sun" => -0.35,
            _ => 0.0,
        };
        conv -= 0.018 * (rnd(share, 0) - 30.0);
        conv += 0.14 * rng.normal();
        let arpu = if annual { 55.0 } else { 38.0 } * (1.0 + 0.03 * rng.normal());
        run.responses.insert(p.y_conv, rnd(conv, 2));
        run.responses.insert(p.y_rev, rnd(conv / 100.0 * arpu, 2));
        run.status = RunStatus::Done;
        run.note = date_2026(doy);
        if k == 21 {
            run.status = RunStatus::Excluded;
            run.note = format!("{}; web analytics outage from 10:00, visitor counts incomplete", run.note);
        }
        if k == 8 {
            run.responses.remove(&p.y_rev);
            run.note = format!("{}; billing export for the 30-day revenue not available", run.note);
        }
    }
    for r in [p.y_conv, p.y_rev] {
        call(&mut e, "model.preset", json!({"response": r.to_string(), "preset": "2fi", "env_interactions": true}));
        call(&mut e, "model.select", json!({"response": r.to_string(), "method": "aicc"}));
    }
    let data = save(&mut e, dir, "field-pricing-page-test-data.sdoe");
    (blank, data)
}

// ---------------------------------------------------------------------------
// 6. PV soiling study: optimal design with recorded environment
// ---------------------------------------------------------------------------

struct Pv {
    interval: u64,
    method: u64,
    coat: u64,
    rain: u64,
    pm: u64,
    temp: u64,
    y_pr: u64,
    y_soil: u64,
    y_water: u64,
}

fn pv_setup(e: &mut Engine, blank: bool) -> Pv {
    let common = "Field study at a ground-mounted PV plant in a dusty, semi-arid location over one dry season. \
Each run is one string of modules over one cleaning cycle. Cleaning interval, cleaning method and an anti-soiling coating are set per string; \
rainfall since the last cleaning, mean PM10 concentration and mean module temperature are recorded from the on-site weather station for each run. \
Performance ratio and soiling loss come from the string monitoring compared with a reference string cleaned daily; water use is the metered water per kWp of the string over the cycle.";
    let notes = if blank {
        format!(
            "{common}\n\nPlan: a D-optimal design of 36 strings for a model with all two-factor interactions and the environment × factor interactions. The weather is not known in advance, so its values are recorded at each run and enter the analysis afterwards. \
Record rainfall, PM10 and module temperature per string, then the three responses."
        )
    } else {
        format!(
            "{common}\n\nThe values in this file are simulated (generated from a plausible soiling model with random noise); they are not measurements. \
Analysis: soiling loss grows with the cleaning interval and the dust level, falls with rain (a few millimetres wash off part of the dust) and is about 40 % lower with the anti-soiling coating; dry brushing leaves a residual layer, so it is the weakest method. \
Performance ratio falls with soiling and with module temperature. Water use depends on the method (water rinse is the only large user) and on the number of cleanings, so it rises as the interval gets shorter. \
Each response has a stored model (two-factor-interaction preset with environment interactions, reduced by AICc). The optimiser holds PM10 at 60 µg/m³, rainfall at 5 mm and module temperature at 45 °C. \
One string is excluded (inverter fault) and one soiling value is missing."
        )
    };
    call(e, "project.set", json!({"title": "PV soiling and cleaning study", "notes": notes}));
    let interval = factor(e, "Cleaning interval", "days", "Discrete", "Controlled", None, Some("7, 14, 28, 56"));
    let method = factor(e, "Cleaning method", "", "Categorical", "Controlled", None, Some("Water rinse, Dry brush, Robot"));
    let coat = factor(e, "Coating", "", "Categorical", "Controlled", None, Some("None, Anti-soiling"));
    let rain = factor(e, "Rainfall since cleaning", "mm", "Continuous", "Environmental", Some((0.0, 80.0)), None);
    let pm = factor(e, "PM10", "µg/m³", "Continuous", "Environmental", Some((5.0, 120.0)), None);
    let temp = factor(e, "Module temperature", "°C", "Continuous", "Environmental", Some((15.0, 65.0)), None);
    let y_pr = response(e, "Performance ratio", "%", "Maximize", "78", "", "88", 1.0, 4.0);
    let y_soil = response(e, "Soiling loss", "%", "Minimize", "0.5", "", "6", 1.0, 3.0);
    let y_water = response(e, "Water use", "L/kWp", "Minimize", "0", "", "4", 1.0, 2.0);
    Pv { interval, method, coat, rain, pm, temp, y_pr, y_soil, y_water }
}

fn pv_design(e: &mut Engine) {
    let opts = json!({"criterion": "D", "model": "2fi", "env_interactions": true, "runs": 36, "starts": 40, "seed": 5});
    let pv = design(e, "optimal", opts, true, 909);
    println!("pv design notes: {}", pv["notes"]);
}

fn pv_soiling(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    pv_setup(&mut e, true);
    pv_design(&mut e);
    let blank = save(&mut e, dir, "field-pv-soiling-blank.sdoe");

    let mut e = Engine::new();
    let p = pv_setup(&mut e, false);
    pv_design(&mut e);
    let mut rng = Rng::new(6502);
    let n = e.project.runs.len();
    for (k, run) in e.project.runs.iter_mut().enumerate() {
        let i = num(run, p.interval);
        // The strings run through the season in the order of the table: dust and heat rise with time.
        let season = k as f64 / n as f64;
        let pm = (35.0 + 55.0 * season + 14.0 * rng.normal()).clamp(8.0, 118.0);
        let temp = (33.0 + 16.0 * season + 3.5 * rng.normal()).clamp(18.0, 63.0);
        // Rain in a cycle: longer cycles collect more of the rare showers.
        let rain = (if rng.uniform() < 0.35 { 0.6 * i * rng.uniform() * 2.0 } else { 0.3 * rng.uniform() }).clamp(0.0, 78.0);
        run.settings.insert(p.pm, Value::Num(rnd(pm, 0)));
        run.settings.insert(p.temp, Value::Num(rnd(temp, 1)));
        run.settings.insert(p.rain, Value::Num(rnd(rain, 1)));
        let m = text(run, p.method);
        let coated = text(run, p.coat) == "Anti-soiling";
        let (residual, per_clean) = match m.as_str() {
            "Water rinse" => (0.12, 0.5),
            "Dry brush" => (0.30, 0.0),
            _ => (0.18, 0.08),
        };
        // Mean soiling loss over the cycle: linear accumulation, washed off in part by rain.
        let rate = 0.0021 * pm * if coated { 0.6 } else { 1.0 };
        let wash = 1.0 - 0.55 * rain / (rain + 12.0);
        let soil = (rate * i / 2.0 * wash + residual * 1.2 + 0.1 * rng.normal()).max(0.2);
        let pr = 87.0 - 0.14 * (temp - 25.0) * 0.5 - soil + 0.3 * rng.normal();
        let water = ((56.0 / i) * per_clean * (1.0 + 0.06 * rng.normal())).max(0.0);
        run.responses.insert(p.y_pr, rnd(pr, 1));
        run.responses.insert(p.y_soil, rnd(soil, 2));
        run.responses.insert(p.y_water, rnd(water, 2));
        run.status = RunStatus::Done;
        run.note = format!("String {} of the plant block, cycle {}", k % 12 + 1, k / 12 + 1);
        if k == 14 {
            run.status = RunStatus::Excluded;
            run.note = format!("{}; inverter fault, string disconnected for 6 days", run.note);
        }
        if k == 25 {
            run.responses.remove(&p.y_soil);
            run.note = format!("{}; reference string logger gap, no soiling loss", run.note);
        }
    }
    for r in [p.y_pr, p.y_soil, p.y_water] {
        call(&mut e, "model.preset", json!({"response": r.to_string(), "preset": "2fi", "env_interactions": true}));
        call(&mut e, "model.select", json!({"response": r.to_string(), "method": "aicc"}));
    }
    call(
        &mut e,
        "optimize.set",
        json!({"env": {
            p.pm.to_string(): {"mode": "fixed", "value": "60"},
            p.rain.to_string(): {"mode": "fixed", "value": "5"},
            p.temp.to_string(): {"mode": "fixed", "value": "45"},
        }}),
    );
    let data = save(&mut e, dir, "field-pv-soiling-data.sdoe");
    (blank, data)
}

// ---------------------------------------------------------------------------
// Verification
// ---------------------------------------------------------------------------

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
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    if name.ends_with("-blank.sdoe") {
        let with_values = e.project.runs.iter().filter(|r| !r.responses.is_empty()).count();
        assert_eq!(with_values, 0, "blank file holds response values");
        assert!(e.project.models.is_empty(), "blank file holds models");
        assert!(e.project.optimize == sdoe::project::OptimizeSettings::default(), "blank file holds optimiser settings");
        // Settings of environmental factors that are not known in advance stay empty.
        for f in e.project.factors.iter() {
            let filled = e.project.runs.iter().filter(|r| r.settings.contains_key(&f.id)).count();
            println!("   {}: {} of {} runs have a setting", f.name, filled, e.project.runs.len());
        }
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
    if name.contains("heat-pump") {
        let t = fid(&mut e, "Outdoor temperature");
        for temp in ["-6", "2", "9"] {
            let res = call(&mut e, "optimize.run", json!({"env": {t.clone(): {"mode": "fixed", "value": temp}}}));
            let sol = &res["solutions"][0];
            println!("   optimum at {temp} °C: d = {:.3}, values {}", sol["d"].as_f64().unwrap(), sol["values"]);
        }
        let law = call(&mut e, "optimize.control_law", json!({"factor": t}));
        for f in law["formulas"].as_array().unwrap() {
            println!("   law: {}", f.as_str().unwrap());
        }
        let pts: Vec<String> = e.project.runs.iter().map(|r| r.point_type.clone()).collect();
        println!("   point types: {}", pts.join(","));
    }
    if name.contains("crop") {
        let res = call(&mut e, "optimize.run", json!({}));
        println!("   optimum: d = {:.3}, values {}", res["solutions"][0]["d"].as_f64().unwrap(), res["solutions"][0]["values"]);
        let no3 = fid(&mut e, "Soil nitrate");
        for v in ["20", "80"] {
            let res = call(&mut e, "optimize.run", json!({"env": {no3.clone(): {"mode": "fixed", "value": v}}}));
            println!("   optimum at soil nitrate {v}: values {}", res["solutions"][0]["values"]);
        }
    }
    if name.contains("ml-") || name.contains("pv-") || name.contains("pricing") {
        let res = call(&mut e, "optimize.run", json!({}));
        println!("   optimum: d = {:.3}, values {}", res["solutions"][0]["d"].as_f64().unwrap(), res["solutions"][0]["values"]);
    }
    if name.contains("datacentre") {
        let w = fid(&mut e, "Outdoor wet-bulb");
        let l = fid(&mut e, "IT load");
        let nr = call(&mut e, "design.next_run", json!({"env": {w.clone(): "15.5", l.clone(): "730"}, "mode": "info"}));
        println!("   next run (info) at wet-bulb 15.5, load 730: {}", nr["values"]);
        let nb = call(&mut e, "design.next_run", json!({"env": {w.clone(): "15.5", l.clone(): "730"}, "mode": "best"}));
        println!("   next run (best): {}", nb["values"]);
        call(&mut e, "design.add_run", json!({"values": nb["values"]}));
    }
    let html = call(&mut e, "export.report", json!({}))["html"].as_str().unwrap().len();
    let csv = call(&mut e, "export.csv", json!({}))["text"].as_str().unwrap().lines().count();
    println!("   report {html} bytes, CSV {csv} lines");
}

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("examples");
    std::fs::create_dir_all(&dir).expect("create examples directory");
    let mut files = Vec::new();
    for (b, d) in [crop_trial(&dir), hvac(&dir), ml_grid(&dir), datacentre(&dir), landing_page(&dir), pv_soiling(&dir)] {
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
