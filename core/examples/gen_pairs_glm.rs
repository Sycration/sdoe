//! Generates two blank/data example pairs for generalised linear models: a
//! seed germination study with a binomial response (germinated seeds out of
//! the seeds sown on each tray; logit link) and a solder reflow study with a
//! count response (defects per board; Poisson, then negative binomial).
//!
//! Run with `cargo run --release -p sdoe-core --example gen_pairs_glm`.
//! The program writes `examples/*-blank.sdoe` and `examples/*-data.sdoe` at the
//! workspace root, then reloads every file in a fresh engine and fits the
//! responses of the data files as a check.

use sdoe::Engine;
use sdoe::project::{RunStatus, Value};
use sdoe::rng::Rng;
use serde_json::{Value as Json, json};
use std::path::{Path, PathBuf};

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

fn factor(e: &mut Engine, name: &str, units: &str, kind: &str, range: Option<(f64, f64)>, levels: Option<&str>) -> u64 {
    let row = e.project.factors.len();
    set(e, "factors", row, 1, name);
    set(e, "factors", row, 2, units);
    set(e, "factors", row, 3, kind);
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

fn coded(run: &sdoe::project::Run, id: u64, lo: f64, hi: f64) -> f64 {
    (run.settings[&id].as_num().expect("numeric setting") - (lo + hi) / 2.0) / ((hi - lo) / 2.0)
}

fn binomial(rng: &mut Rng, n: u32, p: f64) -> f64 {
    (0..n).filter(|_| rng.uniform() < p).count() as f64
}

/// Poisson draw by inversion of the cumulative distribution.
fn poisson(rng: &mut Rng, mean: f64) -> f64 {
    let u = rng.uniform();
    let (mut k, mut pk) = (0.0, (-mean).exp());
    let mut cdf = pk;
    while u > cdf && k < 10_000.0 {
        k += 1.0;
        pk *= mean / k;
        cdf += pk;
    }
    k
}

/// Gamma draw with integer shape (sum of exponentials) for the extra
/// variation of negative binomial counts.
fn gamma_int(rng: &mut Rng, shape: u32, scale: f64) -> f64 {
    (0..shape).map(|_| -rng.uniform().max(1e-300).ln()).sum::<f64>() * scale
}

fn save(e: &mut Engine, dir: &Path, file: &str) -> PathBuf {
    let text = call(e, "project.save", json!({}))["text"].as_str().unwrap().to_string();
    let path = dir.join(file);
    std::fs::write(&path, text).expect("write project file");
    path
}

fn set_notes(e: &mut Engine, title: &str, notes: &str) {
    call(e, "project.set", json!({"title": title, "notes": notes}));
}

// ---------------------------------------------------------------------------
// 1. Seed germination: binomial with trials
// ---------------------------------------------------------------------------

fn germination(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Seed germination: binomial response with trials";
    let temp = factor(&mut e, "Temperature", "°C", "Continuous", Some((15.0, 30.0)), None);
    let prime = factor(&mut e, "Priming time", "h", "Continuous", Some((0.0, 24.0)), None);
    let ga = factor(&mut e, "Gibberellin", "mg/L", "Continuous", Some((0.0, 100.0)), None);
    // A binomial model predicts the proportion germinated, so the limits of
    // the goal are proportions.
    let germ = response(&mut e, "Germinated", "seeds", "Maximize", "0.5", "", "0.95");
    let sown = response(&mut e, "Seeds sown", "seeds", "None", "", "", "");
    call(&mut e, "design.preview", json!({"method": "ccd", "options": {"alpha": "face", "center_points": 4}}));
    call(&mut e, "design.apply", json!({"randomize": true, "seed": 3030}));
    let gid = germ.to_string();
    call(&mut e, "model.set", json!({"response": gid, "distribution": "Binomial", "trials": sown.to_string()}));
    let plan = "Germination of a wildflower seed lot on agar trays in growth chambers. One run is one tray; the seeds sown per tray vary between 40 and 60 because the seed lot is scarce. \
Factors: chamber temperature, hydro-priming time before sowing and gibberellic acid in the agar. Design: face-centred central composite, 18 trays. \
Record for each tray: the number of seeds sown and, after 21 days, the number germinated. \
Analysis: binomial distribution (Analysis page, distribution Binomial) with Seeds sown as the trials, logit link: the model predicts the germination probability, \
and the deviance table tests each term by likelihood ratio.";
    set_notes(&mut e, title, plan);
    // The trials are known before the experiment: the blank file has them.
    let mut rng = Rng::new(707);
    for run in e.project.runs.iter_mut() {
        let n = 40 + rng.below(21) as u32;
        run.responses.insert(sown, n as f64);
    }
    let blank = save(&mut e, dir, "bio-germination-binomial-blank.sdoe");
    for run in e.project.runs.iter_mut() {
        let (t, pr, g) = (coded(run, temp, 15.0, 30.0), coded(run, prime, 0.0, 24.0), coded(run, ga, 0.0, 100.0));
        let eta = 0.9 + 0.5 * t + 0.6 * pr + 0.4 * g - 0.9 * t * t - 0.3 * pr * pr + 0.25 * pr * g;
        let p = 1.0 / (1.0 + (-eta).exp());
        let n = run.responses[&sown] as u32;
        run.responses.insert(germ, binomial(&mut rng, n, p));
        run.status = RunStatus::Done;
    }
    call(&mut e, "model.preset", json!({"response": gid, "preset": "quadratic"}));
    call(&mut e, "model.select", json!({"response": gid, "method": "aicc", "pool": "current"}));
    set_notes(
        &mut e,
        title,
        &format!(
            "{plan} \
DATA ARE SIMULATED for this example. The planted model on the logit scale: germination rises with priming time and gibberellin (with an interaction) and is highest at a medium temperature. \
Stored model: quadratic, reduced by stepwise AICc on the binomial likelihood. The optimiser maximises the germination probability."
        ),
    );
    let data = save(&mut e, dir, "bio-germination-binomial-data.sdoe");
    (blank, data)
}

// ---------------------------------------------------------------------------
// 2. Solder reflow: counts
// ---------------------------------------------------------------------------

fn solder(dir: &Path) -> (PathBuf, PathBuf) {
    let mut e = Engine::new();
    let title = "Solder reflow defects: count response";
    let peak = factor(&mut e, "Peak temperature", "°C", "Continuous", Some((235.0, 255.0)), None);
    let speed = factor(&mut e, "Conveyor speed", "cm/min", "Continuous", Some((60.0, 90.0)), None);
    let paste = factor(&mut e, "Paste", "", "Categorical", None, Some("SAC305, LowAg"));
    let defects = response(&mut e, "Defects", "per board", "Minimize", "2", "", "30");
    call(&mut e, "design.preview", json!({"method": "full_factorial", "options": {"levels": 3, "replicates": 2}}));
    call(&mut e, "design.apply", json!({"randomize": true, "seed": 4545}));
    let did = defects.to_string();
    call(&mut e, "model.set", json!({"response": did, "distribution": "Poisson"}));
    let plan = "Reflow soldering of a test board with 320 joints. One run is one board; the response is the number of defective joints found by automated optical inspection. \
Factors: peak temperature of the reflow profile, conveyor speed and the solder paste. Design: 3 × 3 × 2 full factorial, run twice (36 boards). \
Analysis: counts follow a Poisson distribution when defects occur independently (Analysis page, distribution Poisson, log link). \
When the Pearson chi-square is much larger than its degrees of freedom (overdispersion: boards vary more than the Poisson allows), use the negative binomial distribution or an estimated dispersion.";
    set_notes(&mut e, title, plan);
    let blank = save(&mut e, dir, "mfg-solder-defects-counts-blank.sdoe");
    let mut rng = Rng::new(9191);
    for run in e.project.runs.iter_mut() {
        let (t, s) = (coded(run, peak, 235.0, 255.0), coded(run, speed, 60.0, 90.0));
        let low = matches!(run.settings.get(&paste), Some(Value::Text(p)) if p == "LowAg");
        let eta = 2.3 - 0.35 * t + 0.25 * s + 0.6 * t * t + if low { 0.3 } else { 0.0 } + if low { 0.2 * t } else { 0.0 };
        // Extra variation between boards: the mean varies by a gamma factor
        // with shape 8 (negative binomial counts).
        let mean = eta.exp() * gamma_int(&mut rng, 8, 0.125);
        run.responses.insert(defects, poisson(&mut rng, mean));
        run.status = RunStatus::Done;
    }
    call(&mut e, "model.preset", json!({"response": did, "preset": "quadratic"}));
    let pois = call(&mut e, "analysis.fit", json!({"response": did}));
    println!("solder Poisson warnings: {}", pois["warnings"]);
    call(&mut e, "model.set", json!({"response": did, "distribution": "Negative binomial"}));
    call(&mut e, "model.preset", json!({"response": did, "preset": "quadratic"}));
    call(&mut e, "model.select", json!({"response": did, "method": "aicc", "pool": "current"}));
    set_notes(
        &mut e,
        title,
        &format!(
            "{plan} \
DATA ARE SIMULATED for this example. The planted model on the log scale: defects fall with peak temperature towards the middle of the range and rise again (curvature), rise with conveyor speed, \
and are higher with the low-silver paste; boards vary more than a Poisson distribution allows. With the Poisson distribution the Analysis page reports overdispersion; \
the stored model uses the negative binomial distribution with a quadratic model reduced by stepwise AICc. The optimiser minimises the expected defects."
        ),
    );
    let data = save(&mut e, dir, "mfg-solder-defects-counts-data.sdoe");
    (blank, data)
}

fn verify(path: &PathBuf) {
    let text = std::fs::read_to_string(path).unwrap();
    let mut e = Engine::new();
    call(&mut e, "project.open", json!({"text": text}));
    let st = call(&mut e, "project.state", json!({}));
    println!("\n== {} ==\n   {} runs ({} done)", path.file_name().unwrap().to_string_lossy(), st["runs"], st["done"]);
    if st["done"].as_u64().unwrap() == 0 {
        return;
    }
    for r in call(&mut e, "responses.list", json!({})).as_array().unwrap() {
        let Ok(fit) = try_call(&mut e, "analysis.fit", json!({"response": r["id"]})) else { continue };
        let stat = |k: &str| fit["stats"].as_array().unwrap().iter().find(|s| s[0] == json!(k)).map(|s| s[1].clone()).unwrap_or(json!(""));
        println!("   {} ~ {}  [{}]  deviance R² {}", r["name"].as_str().unwrap(), fit["formula"].as_str().unwrap(), stat("Distribution"), stat("Deviance R²"));
        for w in fit["warnings"].as_array().unwrap() {
            println!("      ! {}", w.as_str().unwrap());
        }
    }
    let res = call(&mut e, "optimize.run", json!({}));
    println!("   optimum: d = {:.3}, values {}", res["solutions"][0]["d"].as_f64().unwrap(), res["solutions"][0]["values"]);
}

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("examples");
    std::fs::create_dir_all(&dir).expect("create examples directory");
    let mut files = Vec::new();
    for (blank, data) in [germination(&dir), solder(&dir)] {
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
