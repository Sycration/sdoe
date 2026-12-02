//! Runs the R export through R (when `Rscript` is installed) and checks that
//! R reproduces every statistic of every fitted response.

use sdoe::Engine;
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

fn reply(e: &mut Engine, m: &str, p: Value) -> Value {
    serde_json::from_str(&e.call(m, &p.to_string())).unwrap()
}

fn call(e: &mut Engine, m: &str, p: Value) -> Value {
    let out = reply(e, m, p);
    assert_eq!(out["ok"], json!(true), "{m} failed: {out}");
    out["result"].clone()
}

fn set(e: &mut Engine, sheet: &str, row: usize, col: usize, text: &str) {
    call(e, "sheet.set", json!({"sheet": sheet, "row": row, "col": col, "text": text}));
}

fn rscript() -> bool {
    let ok = Command::new("Rscript").arg("--version").output().is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("Rscript not found; R export checks skipped");
    }
    ok
}

/// Exports the project, runs the script and returns its text after checking
/// that every response sdoe can fit agrees with R.
fn check_in_r(e: &mut Engine, name: &str) -> String {
    check_in_r_output(e, name).0
}

/// As [`check_in_r`], also returning the output of R.
fn check_in_r_output(e: &mut Engine, name: &str) -> (String, String) {
    let ids: Vec<String> =
        call(e, "responses.list", json!({})).as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap().to_string()).collect();
    // Nonlinear and Gaussian-process models are not part of the scripts.
    let fitted = ids
        .iter()
        .filter(|id| {
            let r = reply(e, "analysis.fit", json!({"response": id}));
            r["ok"] == json!(true) && r["result"]["kind"] == json!("linear")
        })
        .count();
    let text = call(e, "export.r", json!({}))["text"].as_str().unwrap().to_string();
    // Firth fits need brglm2 in R.
    let firth = text.matches("# Firth correction: brglm2").count();
    let fitted = if brglm2() { fitted } else { fitted - firth };
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.R"));
    std::fs::write(&path, &text).unwrap();
    let out = Command::new("Rscript").arg(&path).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{name}: R failed ({})\n{stderr}", path.display());
    assert!(!stdout.contains("differ from sdoe"), "{name}: {}\n{stdout}", path.display());
    let agree = stdout.lines().filter(|l| l.contains("values agree with sdoe") && !l.starts_with("Design evaluation") && !l.starts_with("Constraints")).count();
    assert_eq!(agree, fitted, "{name}: {}\n{stdout}", path.display());
    // The design evaluation (with AlgDesign when installed) and the
    // constraint counts agree as well.
    if text.contains("\nsatisfies <- function(d)") {
        assert!(stdout.lines().any(|l| l.starts_with("Constraints: all")), "{name}: {}\n{stdout}", path.display());
    }
    if text.contains("\nsdoe_design <- list(") && !stdout.contains("Install the AlgDesign package") {
        assert!(stdout.lines().any(|l| l.starts_with("Design evaluation: all")), "{name}: {}\n{stdout}", path.display());
    }
    check_in_python(e, name, fitted + if brglm2() { 0 } else { firth } - firth);
    (text, stdout.to_string())
}

fn statsmodels() -> bool {
    static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OK.get_or_init(|| {
        let ok = Command::new("python3").args(["-c", "import numpy, scipy, pandas, statsmodels"]).output().is_ok_and(|o| o.status.success());
        if !ok {
            eprintln!("python3 with statsmodels not found; Python export checks skipped");
        }
        ok
    })
}

/// Runs the Python export (when python3 with statsmodels is installed) and
/// checks that `fitted` responses agree with sdoe (Firth fits are not
/// compared in Python), as well as the design evaluation and constraints.
fn check_in_python(e: &mut Engine, name: &str, fitted: usize) {
    if !statsmodels() {
        return;
    }
    let text = call(e, "export.python", json!({}))["text"].as_str().unwrap().to_string();
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.py"));
    std::fs::write(&path, &text).unwrap();
    let out = Command::new("python3").arg(&path).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{name}: Python failed ({})\n{stderr}", path.display());
    assert!(!stdout.contains("differ from sdoe"), "{name}: {}\n{stdout}", path.display());
    let agree = stdout.lines().filter(|l| l.contains("values agree with sdoe") && !l.starts_with("Design evaluation") && !l.starts_with("Constraints")).count();
    assert_eq!(agree, fitted, "{name}: {}\n{stdout}", path.display());
    if text.contains("\ndef satisfies(d):") {
        assert!(stdout.lines().any(|l| l.starts_with("Constraints: all")), "{name}: {}\n{stdout}", path.display());
    }
    if text.contains("\ndesign_columns = ") {
        assert!(stdout.lines().any(|l| l.starts_with("Design evaluation: all")), "{name}: {}\n{stdout}", path.display());
    }
}

fn brglm2() -> bool {
    Command::new("Rscript").args(["-e", "quit(status = !requireNamespace('brglm2', quietly = TRUE))"]).output().is_ok_and(|o| o.status.success())
}

fn algdesign() -> bool {
    Command::new("Rscript").args(["-e", "quit(status = !requireNamespace('AlgDesign', quietly = TRUE))"]).output().is_ok_and(|o| o.status.success())
}

/// The design evaluation with AlgDesign: a categorical factor and a
/// conditional factor, a constrained mixture with a process factor, and a
/// design that cannot estimate its model.
#[test]
fn design_evaluation_agrees_with_algdesign() {
    if !rscript() || !algdesign() {
        eprintln!("AlgDesign not installed; design evaluation checks skipped");
        return;
    }
    let run_r = |e: &mut Engine, name: &str| check_in_r_output(e, name).1;
    // Categorical (3 levels) and conditional factors, optimal design.
    let mut e = Engine::new();
    for (i, (name, kind, levels, cond)) in
        [("Temp", "Continuous", "", ""), ("Gas", "Categorical", "Air, N2, Ar", ""), ("Flow", "Continuous", "", "Gas != Air")].iter().enumerate()
    {
        set(&mut e, "factors", i, 1, name);
        set(&mut e, "factors", i, 3, kind);
        if !levels.is_empty() {
            set(&mut e, "factors", i, 7, levels);
        }
        if !cond.is_empty() {
            set(&mut e, "factors", i, 8, cond);
        }
    }
    set(&mut e, "constraints", 0, 0, "not (Gas = Ar and Temp > 0.5)");
    call(&mut e, "design.preview", json!({"method": "optimal", "options": {"model": "quadratic", "runs": 18}}));
    call(&mut e, "design.apply", json!({}));
    let out = run_r(&mut e, "design_categorical");
    assert!(out.contains("Design evaluation: all") && out.contains("Constraints: all 1 values agree"), "{out}");
    assert!(out.contains("D-efficiency: these runs"), "{out}");
    // A constrained mixture with a process factor.
    let mut e = Engine::new();
    for (i, (name, kind, lo, hi)) in [("P", "Mixture", "0.2", "0.7"), ("Q", "Mixture", "0.1", "0.6"), ("R", "Mixture", "0.1", "0.5"), ("T", "Continuous", "10", "30")].iter().enumerate() {
        set(&mut e, "factors", i, 1, name);
        set(&mut e, "factors", i, 3, kind);
        set(&mut e, "factors", i, 6, hi);
        set(&mut e, "factors", i, 5, lo);
    }
    set(&mut e, "constraints", 0, 0, "Q + R <= 0.7");
    call(&mut e, "design.preview", json!({"method": "optimal", "options": {"model": "custom", "formula": "A + B + C + A*B + A*C + B*C + A*D + B*D", "runs": 16}}));
    call(&mut e, "design.apply", json!({}));
    let out = run_r(&mut e, "design_mixture");
    assert!(out.contains("Design evaluation: all") && out.contains("D-efficiency: these runs"), "{out}");
    // Runs that cannot estimate the model: no evaluation, a comment.
    let mut e = Engine::new();
    for (i, name) in ["X1", "X2", "X3"].iter().enumerate() {
        set(&mut e, "factors", i, 1, name);
    }
    call(&mut e, "design.preview", json!({"method": "plackett_burman", "options": {}}));
    call(&mut e, "design.apply", json!({}));
    call(&mut e, "design.preview", json!({"method": "full_factorial", "options": {}}));
    let text = call(&mut e, "export.r", json!({}))["text"].as_str().unwrap().to_string();
    assert!(text.contains("design_model <- ~ A + B + C"), "{text}");
    let _ = run_r(&mut e, "design_pb");
}

/// Sets every response of every run from `f(row, factor cell texts)`;
/// None leaves the value empty.
fn fill(e: &mut Engine, f: impl Fn(usize, &[String]) -> Vec<Option<f64>>) {
    let nf = call(e, "factors.list", json!({})).as_array().unwrap().len();
    let sheet = call(e, "sheet.get", json!({"sheet": "runs"}));
    let rows = sheet["rows"].as_array().unwrap();
    for (i, row) in rows.iter().enumerate().take(rows.len() - 1) {
        let cells: Vec<String> = (0..nf).map(|j| row[4 + j]["text"].as_str().unwrap().to_string()).collect();
        for (k, v) in f(i, &cells).into_iter().enumerate() {
            if let Some(v) = v {
                set(e, "runs", i, 4 + nf + k, &v.to_string());
            }
        }
    }
}

/// Deterministic noise in [-0.5, 0.5).
fn noise(i: usize, k: usize) -> f64 {
    (((i * 7919 + k * 104729) % 1000) as f64) / 1000.0 - 0.5
}

#[test]
fn examples_agree_with_r() {
    if !rscript() {
        return;
    }
    for name in ["reactor", "blend"] {
        let mut e = Engine::new();
        call(&mut e, "project.example", json!({"name": name}));
        check_in_r(&mut e, name);
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples");
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()).collect();
    files.sort();
    for path in files.iter().filter(|p| p.extension().is_some_and(|x| x == "sdoe")) {
        let mut e = Engine::new();
        call(&mut e, "project.open", json!({"text": std::fs::read_to_string(path).unwrap()}));
        check_in_r(&mut e, path.file_stem().unwrap().to_str().unwrap());
    }
}

/// Chained conditions, a 3-level categorical factor, discrete powers, an
/// environmental factor with a missing value, an excluded run, every
/// transform and non-hierarchical models.
#[test]
fn conditions_and_transforms_agree_with_r() {
    if !rscript() {
        return;
    }
    let mut e = Engine::new();
    let factors = [
        ("T", "Temperature", "Continuous", "-20", "20", "", ""),
        ("M", "Thawing", "Categorical", "", "", "Slow, Fast", "T < 0"),
        ("Z", "Zone", "Categorical", "", "", "Low, Mid, High", "M = Fast"),
        ("N", "Passes", "Discrete", "", "", "1, 2, 3, 4", ""),
        ("E", "Humidity", "Continuous", "0", "10", "", ""),
    ];
    for (i, (sym, name, kind, lo, hi, levels, cond)) in factors.iter().enumerate() {
        set(&mut e, "factors", i, 1, name);
        set(&mut e, "factors", i, 0, sym);
        set(&mut e, "factors", i, 3, kind);
        if !lo.is_empty() {
            set(&mut e, "factors", i, 6, hi);
            set(&mut e, "factors", i, 5, lo);
        }
        if !levels.is_empty() {
            set(&mut e, "factors", i, 7, levels);
        }
        if !cond.is_empty() {
            set(&mut e, "factors", i, 8, cond);
        }
    }
    set(&mut e, "factors", 4, 4, "Environmental");
    let responses = ["Y", "Root", "Inverse", "Power", "Log10", "Ln"];
    for (i, r) in responses.iter().enumerate() {
        set(&mut e, "responses", i, 0, r);
    }
    call(&mut e, "design.preview", json!({"method": "optimal", "options": {"model": "quadratic", "runs": 40}}));
    call(&mut e, "design.apply", json!({"mode": "replace", "randomize": false}));
    fill(&mut e, |i, c| {
        let t: f64 = c[0].parse().unwrap();
        let n: f64 = c[3].parse().unwrap();
        let thaw = match c[1].as_str() {
            "Fast" => 3.0,
            "Slow" => -3.0,
            _ => 0.0,
        };
        let zone = match c[2].as_str() {
            "Low" => -2.0,
            "High" => 1.5,
            _ => 0.0,
        };
        let y = 40.0 + 0.2 * t + thaw + zone + 2.0 * n - 0.4 * n * n + 0.05 * t * n;
        (0..responses.len()).map(|k| Some(y + 1.5 * noise(i, k))).collect()
    });
    // Humidity: measured in every run but one.
    let runs = call(&mut e, "project.state", json!({}))["runs"].as_u64().unwrap() as usize;
    for i in 1..runs {
        set(&mut e, "runs", i, 8, &format!("{}", (i * 37 % 101) as f64 / 10.0));
    }
    call(&mut e, "runs.set_status", json!({"rows": [3], "status": "Excluded"}));
    set(&mut e, "runs", 5, 9, "");

    let ids: Vec<String> =
        call(&mut e, "responses.list", json!({})).as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap().to_string()).collect();
    let models = [
        ("T + M + Z + N + E + T*N + M*N + N^2 + N^3", "none"),
        ("T*N + N^2 + Z + T*Z", "sqrt"),
        ("T + M + Z + N + E + N^2", "inverse"),
        ("T + M + Z + N + T*M + N^2", "Power 0.5"),
        ("T + Z + N + E + M*E", "log10"),
        ("T + M + Z + N + N^2", "Power -1.5"),
    ];
    for (id, (formula, tr)) in ids.iter().zip(models) {
        call(&mut e, "model.set", json!({"response": id, "formula": formula, "transform": tr}));
    }
    let text = check_in_r(&mut e, "conditions");
    assert!(text.contains("a_Z <- ifelse(a_M, is_in(d$M, c(\"Fast\")), FALSE)"), "{text}");
}

/// A 2^(4-1) fraction with a two-factor-interaction model: aliased terms
/// stay out of the R formula.
#[test]
fn aliased_terms_agree_with_r() {
    if !rscript() {
        return;
    }
    let mut e = Engine::new();
    for (i, s) in ["A", "B", "C", "D"].iter().enumerate() {
        set(&mut e, "factors", i, 1, &format!("Factor {s}"));
    }
    set(&mut e, "responses", 0, 0, "Strength (MPa)");
    call(&mut e, "design.preview", json!({"method": "fractional_factorial", "options": {"runs": "8", "center_points": 3}}));
    call(&mut e, "design.apply", json!({"mode": "replace", "randomize": false}));
    fill(&mut e, |i, c| {
        let x: Vec<f64> = c.iter().map(|v| v.parse().unwrap()).collect();
        vec![Some(10.0 + 2.0 * x[0] - x[1] + 0.5 * x[0] * x[1] + noise(i, 0))]
    });
    let id = call(&mut e, "responses.list", json!({}))[0]["id"].as_str().unwrap().to_string();
    call(&mut e, "model.preset", json!({"response": id, "preset": "2fi"}));
    let text = check_in_r(&mut e, "aliased");
    assert!(text.contains("# Left out (aliased with these runs):"), "{text}");
    assert!(text.contains("Strength_MPa ~ "), "{text}");
}

/// Mixture components with a process factor in a model without an
/// intercept.
#[test]
fn mixture_process_agrees_with_r() {
    if !rscript() {
        return;
    }
    let mut e = Engine::new();
    for (i, s) in ["A", "B", "C"].iter().enumerate() {
        set(&mut e, "factors", i, 1, &format!("Component {s}"));
        set(&mut e, "factors", i, 3, "Mixture");
        set(&mut e, "factors", i, 6, "0.8");
        set(&mut e, "factors", i, 5, "0.1");
    }
    set(&mut e, "factors", 3, 1, "Cure");
    set(&mut e, "responses", 0, 0, "Y");
    call(&mut e, "design.preview", json!({"method": "optimal", "options": {"model": "custom", "formula": "A + B + C + A*B + A*D + B*D + C*D", "runs": 16}}));
    call(&mut e, "design.apply", json!({"mode": "replace", "randomize": false}));
    fill(&mut e, |i, c| {
        let x: Vec<f64> = c.iter().map(|v| v.parse().unwrap()).collect();
        vec![Some(5.0 * x[0] + 8.0 * x[1] + 3.0 * x[2] + 6.0 * x[0] * x[1] + x[3] * (x[0] - x[2]) + 0.3 * noise(i, 0))]
    });
    let id = call(&mut e, "responses.list", json!({}))[0]["id"].as_str().unwrap().to_string();
    call(&mut e, "model.set", json!({"response": id, "formula": "A + B + C + A*B + D + A*D + B*D"}));
    check_in_r(&mut e, "mixture_process");
}

/// Inverse transform whose prediction interval at the centre crosses the pole
/// at 0: sdoe and R both report an unbounded interval.
#[test]
fn inverse_transform_pole_agrees_with_r() {
    if !rscript() {
        return;
    }
    let data = [(-1.0, 1.0), (-0.5, 2.0), (0.0, 4.0), (0.5, 3.0), (1.0, 6.0), (0.2, 2.5)];
    let runs: Vec<Value> = data
        .iter()
        .enumerate()
        .map(|(i, (a, y))| {
            json!({"id": 10 + i, "std_order": i + 1, "run_order": i + 1, "point_type": "", "status": "done",
                   "settings": {"1": a}, "responses": {"2": y}, "note": ""})
        })
        .collect();
    let project = json!({
        "format": 1, "title": "pole", "notes": "",
        "factors": [{"id": 1, "symbol": "A", "name": "A", "units": "", "kind": {"type": "continuous", "low": -1.0, "high": 1.0}, "role": "controlled"}],
        "responses": [{"id": 2, "name": "Y", "units": "", "goal": "none", "lower": null, "target": null, "upper": null, "weight": 1.0, "importance": 3.0}],
        "runs": runs,
        "models": {"2": {"terms": [[], [[1, 1]]], "transform": {"type": "inverse"}}},
        "next_id": 100
    });
    let mut e = Engine::new();
    call(&mut e, "project.open", json!({"text": project.to_string()}));
    let pred = call(&mut e, "analysis.predict", json!({"response": "2", "values": {"1": "0"}}));
    assert!(pred["pi"].to_string().contains("inf") || pred["pi"].to_string().contains("∞"), "expected an unbounded PI: {pred}");
    check_in_r(&mut e, "inverse_pole");
}

/// Every distribution and link of the generalised linear models, through
/// glm() and MASS::glm.nb().
#[test]
fn generalised_linear_models_agree_with_r() {
    if !rscript() {
        return;
    }
    let a = [-1.0, -1.0, -1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.5];
    let b = [-1.0, 1.0, -0.5, 0.5, -1.0, 1.0, -0.5, 0.5, -1.0, 1.0, -0.5, 0.5, 0.0, -0.2];
    let trials = [20.0, 25.0, 30.0, 20.0, 22.0, 24.0, 26.0, 28.0, 20.0, 21.0, 23.0, 25.0, 24.0, 22.0];
    let succ = [3.0, 10.0, 9.0, 12.0, 8.0, 15.0, 12.0, 20.0, 12.0, 16.0, 15.0, 22.0, 13.0, 14.0];
    let count = [2.0, 5.0, 3.0, 9.0, 4.0, 7.0, 6.0, 12.0, 9.0, 14.0, 10.0, 25.0, 6.0, 8.0];
    let time = [1.2, 2.5, 1.9, 3.8, 2.2, 3.1, 2.9, 4.4, 3.5, 5.2, 4.1, 6.3, 2.8, 3.0];
    let pass = [0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0, 1.0];
    let mut e = Engine::new();
    for (i, name) in ["Temp", "Speed"].iter().enumerate() {
        set(&mut e, "factors", i, 1, name);
    }
    for (i, name) in ["Successes", "Trials", "Count", "Time", "Pass", "Quasi"].iter().enumerate() {
        set(&mut e, "responses", i, 0, name);
    }
    for i in 0..a.len() {
        let vals = [a[i], b[i], succ[i], trials[i], count[i], time[i], pass[i], succ[i]];
        for (c, v) in vals.iter().enumerate() {
            set(&mut e, "runs", i, 4 + c, &v.to_string());
        }
    }
    let rid: Vec<String> = call(&mut e, "responses.list", json!({})).as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap().to_string()).collect();
    for r in [0, 2, 3, 4, 5] {
        call(&mut e, "model.set", json!({"response": rid[r], "formula": "A + B + A*B"}));
    }
    call(&mut e, "model.set", json!({"response": rid[4], "formula": "A + B"}));
    call(&mut e, "model.set", json!({"response": rid[0], "distribution": "Binomial", "trials": rid[1]}));
    call(&mut e, "model.set", json!({"response": rid[5], "distribution": "Binomial", "trials": rid[1], "quasi": true}));
    call(&mut e, "model.set", json!({"response": rid[3], "distribution": "Gamma"}));
    call(&mut e, "model.set", json!({"response": rid[4], "distribution": "Binomial"}));
    for (link, count_dist) in [("Logit", ("Poisson", false)), ("Probit", ("Poisson", true)), ("Complementary log-log", ("Negative binomial", false))] {
        call(&mut e, "model.set", json!({"response": rid[0], "link": link}));
        call(&mut e, "model.set", json!({"response": rid[2], "distribution": count_dist.0}));
        if count_dist.1 {
            call(&mut e, "model.set", json!({"response": rid[2], "quasi": true}));
        }
        let text = check_in_r(&mut e, &format!("glm_{}", link.replace(' ', "_")));
        assert!(text.contains("analyse_glm(fit_Successes"), "{text}");
    }
    // Firth fits through brglm2 (compared when it is installed).
    call(&mut e, "model.set", json!({"response": rid[4], "firth": true}));
    call(&mut e, "model.set", json!({"response": rid[0], "link": "Logit", "firth": true}));
    call(&mut e, "model.set", json!({"response": rid[2], "distribution": "Poisson", "firth": true}));
    let (text, out) = check_in_r_output(&mut e, "glm_firth");
    assert!(text.contains("brglm2::brglmFit"));
    if brglm2() {
        for name in ["Successes", "Count", "Pass"] {
            assert!(out.contains(&format!("{name}: all")), "{name}: {out}");
        }
    }
}

/// A nested variance-component design (batches, samples within batches,
/// duplicate tests) analysed as a mixed model with random batches and
/// samples, in R (nlme) and Python (statsmodels).
#[test]
fn variance_component_design_agrees_with_r() {
    if !rscript() {
        return;
    }
    let mut e = Engine::new();
    for (i, name) in ["Batch", "Sample"].iter().enumerate() {
        set(&mut e, "factors", i, 1, name);
        set(&mut e, "factors", i, 3, "Categorical");
        set(&mut e, "factors", i, 7, "1, 2");
        set(&mut e, "factors", i, 4, "Whole plot");
    }
    set(&mut e, "responses", 0, 0, "Assay");
    call(&mut e, "design.preview", json!({"method": "variance_components", "options": {"structure": "nested", "levels_1": 6, "levels_2": 3, "replicates": 2}}));
    call(&mut e, "design.apply", json!({"randomize": false}));
    let rows = call(&mut e, "sheet.get", json!({"sheet": "runs"}))["rows"].as_array().unwrap().len() - 1;
    assert_eq!(rows, 36);
    let s = call(&mut e, "sheet.get", json!({"sheet": "runs"}));
    let cols = s["columns"].as_array().unwrap();
    let (cb, cs, cy) = (
        cols.iter().position(|c| c["title"].as_str().unwrap().contains("Batch")).unwrap(),
        cols.iter().position(|c| c["title"].as_str().unwrap().contains("Sample")).unwrap(),
        cols.iter().position(|c| c["title"] == json!("Assay")).unwrap(),
    );
    for r in 0..rows {
        let b: f64 = s["rows"][r][cb]["text"].as_str().unwrap().parse().unwrap();
        let sm: f64 = s["rows"][r][cs]["text"].as_str().unwrap().parse().unwrap();
        let y = 50.0 + 2.0 * noise(b as usize, 1) + 1.0 * noise(sm as usize, 2) + 0.5 * noise(r, 3);
        set(&mut e, "runs", r, cy, &format!("{:.3}", y));
    }
    let id = call(&mut e, "responses.list", json!({}))[0]["id"].as_str().unwrap().to_string();
    let fit = call(&mut e, "analysis.fit", json!({"response": id}));
    assert!(fit["stats"].as_array().unwrap().iter().any(|s| s[0].as_str().unwrap().contains("Batch")), "{}", fit["stats"]);
    check_in_r(&mut e, "variance_components");
}
