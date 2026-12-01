//! Variance models (double generalised linear models): REML fits against
//! statmod::remlscore in R, predictions with the variance of each point,
//! and the optimiser on the probability of meeting the goals.

mod common;
use common::*;
use sdoe::Engine;
use serde_json::{Value, json};

const EXAMPLE: &str = "mfg-tablet-press-variance-data.sdoe";

fn rscript() -> bool {
    std::process::Command::new("Rscript").arg("--version").output().is_ok_and(|o| o.status.success())
}

fn agrees_in_r(e: &mut Engine, name: &str, responses: usize) -> Option<String> {
    let text = call(e, "export.r", json!({}))["text"].as_str().unwrap().to_string();
    assert!(text.contains("analyse_dglm("), "{name}: a variance model in the script");
    if !rscript() {
        eprintln!("Rscript not found; R export checks skipped");
        return None;
    }
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.R"));
    std::fs::write(&path, &text).unwrap();
    let out = std::process::Command::new("Rscript").arg(&path).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(out.status.success(), "{name}: R failed ({})\n{}", path.display(), String::from_utf8_lossy(&out.stderr));
    assert!(!stdout.contains("differ from sdoe"), "{name}: {}\n{stdout}", path.display());
    let agree = stdout.lines().filter(|l| l.contains("values agree with sdoe") && !l.starts_with("Design evaluation") && !l.starts_with("Constraints")).count();
    assert_eq!(agree, responses, "{name}: {}\n{stdout}", path.display());
    Some(stdout)
}

#[test]
fn variance_model_agrees_with_statmod() {
    let mut e = engine_with_example(EXAMPLE);
    if let Some(out) = agrees_in_r(&mut e, "variance_example", 2) {
        assert!(out.contains("var:A"), "{out}");
    }
    // A transform, a quadratic variance model and a goal (p_goal).
    let mut e = engine_with_example(EXAMPLE);
    call(&mut e, "model.set", json!({"response": "4", "transform": "ln", "dispersion": "A + B + A^2"}));
    agrees_in_r(&mut e, "variance_ln", 2);
}

fn fit(e: &mut Engine) -> Value {
    call(e, "analysis.fit", json!({"response": "4"}))
}

#[test]
fn variance_model_settings_and_tables() {
    let mut e = engine_with_example(EXAMPLE);
    let m = call(&mut e, "model.get", json!({"response": "4"}));
    assert_eq!(m["dispersion"], json!("A + B"));
    let f = fit(&mut e);
    assert_eq!(f["anova"]["columns"], json!(["Source", "df", "Chi-square", "p"]));
    assert_eq!(f["coefficients"]["columns"][3], json!("z"));
    let d = &f["dispersion"];
    assert_eq!(d["formula"], json!("A + B"));
    assert_eq!(d["coefficients"]["rows"].as_array().unwrap().len(), 3);
    assert!(f["stats"].as_array().unwrap().iter().any(|s| s[0] == json!("REML criterion")));
    assert!(f["stats"].as_array().unwrap().iter().any(|s| s[0] == json!("RMSE (5-fold)")));
    // An empty variance model is a constant variance.
    call(&mut e, "model.set", json!({"response": "4", "dispersion": ""}));
    let f = fit(&mut e);
    assert!(f["dispersion"].is_null());
    assert_eq!(f["anova"]["columns"][1], json!("Sum of squares"));
    // Not with another distribution, block or whole-plot factors, or random
    // effects.
    let err = call_err(&mut e, "model.set", json!({"response": "4", "distribution": "Gamma", "dispersion": "A"}));
    assert!(err.contains("normal distribution"), "{err}");
    let mut e = engine_with_example("mfg-coating-splitplot-data.sdoe");
    let err = call_err(&mut e, "model.set", json!({"response": "5", "dispersion": "E"}));
    assert!(err.contains("whole-plot"), "{err}");
    call(&mut e, "model.set", json!({"response": "5", "dispersion": "A"}));
    let err = call_err(&mut e, "analysis.fit", json!({"response": "5"}));
    assert!(err.contains("random effects"), "{err}");
    // A distribution other than normal clears the variance model.
    let mut e = engine_with_example(EXAMPLE);
    call(&mut e, "model.set", json!({"response": "4", "distribution": "Gamma"}));
    assert_eq!(call(&mut e, "model.get", json!({"response": "4"}))["dispersion"], json!(""));
}

#[test]
fn predictions_use_the_variance_of_the_point() {
    let mut e = engine_with_example(EXAMPLE);
    let f = sdoe::results::fit_for(&e.project, 4).unwrap();
    let dm = f.dispersion.as_ref().unwrap();
    let z = sdoe::stats::normal_quantile(0.975);
    for v in [json!({"1": "20", "2": "40", "3": "12"}), json!({"1": "60", "2": "10", "3": "12"})] {
        let pt = sdoe::analysis::point_from_json(&e.project, Some(&v)).unwrap();
        let pr = f.predict_point(&pt, 0.05).unwrap();
        let (lv, _) = dm.log_var(&pt).unwrap();
        let half = z * (pr.se_fit * pr.se_fit + lv.exp()).sqrt();
        assert!(((pr.pi.1 - pr.pi.0) / 2.0 - half).abs() < 1e-9 * half);
        // Simulated runs (run-to-run variation only) have that spread.
        let r = call(&mut e, "optimize.simulate", json!({"values": v, "sd": {}, "coefficients": false, "error": true, "runs": 40000}));
        let row = r["table"]["rows"].as_array().unwrap().iter().find(|r| r[0] == json!("Tablet weight")).unwrap().clone();
        let sd: f64 = row[2].as_str().unwrap().parse().unwrap();
        assert!((sd / (lv / 2.0).exp() - 1.0).abs() < 0.02, "{sd} {}", (lv / 2.0).exp());
    }
}

#[test]
fn optimiser_maximises_the_probability_of_meeting_the_goals() {
    let mut e = engine_with_example(EXAMPLE);
    let d = call(&mut e, "optimize.run", json!({"criterion": "desirability"}));
    let p = call(&mut e, "optimize.run", json!({"criterion": "probability"}));
    let (pd, pp) = (d["solutions"][0]["p_all"].as_f64().unwrap(), p["solutions"][0]["p_all"].as_f64().unwrap());
    assert!(pp > pd + 0.05, "{pp} {pd}");
    assert!(d["solutions"][0]["d"].as_f64().unwrap() >= p["solutions"][0]["d"].as_f64().unwrap());
    assert!(p["notes"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().contains("probability")));
    assert_eq!(call(&mut e, "optimize.get", json!({}))["criterion"], json!("probability"));
    let cols = p["table"]["columns"].as_array().unwrap();
    assert!(cols.contains(&json!("Tablet weight run SD")));
    // The profile has a row of the run SD with a confidence band.
    let prof = call(&mut e, "optimize.profile", json!({"values": p["solutions"][0]["values"], "band": "ci"}));
    let rows = prof["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 4, "weight, hardness, weight SD, desirability");
    assert!(rows[2][0]["y_label"].as_str().unwrap().contains("run SD"));
    assert!(rows[2][0]["series"].as_array().unwrap().iter().any(|s| s["kind"] == json!("band")));
    // The Analysis profiler adds plots of the run SD along the factors of
    // the variance model.
    let r = call(&mut e, "analysis.plot", json!({"response": "4", "kind": "profiler", "values": p["solutions"][0]["values"]}));
    let sd_plots = r["plots"].as_array().unwrap().iter().filter(|pl| pl["y_label"].as_str().unwrap().starts_with("Run SD")).count();
    assert_eq!(sd_plots, 2);
    assert!(r["prediction"]["sd"].is_string());
    // The criterion is saved with the project.
    let saved = call(&mut e, "project.save", json!({}))["text"].as_str().unwrap().to_string();
    assert!(saved.contains("\"criterion\": \"probability\"") || saved.contains("\"criterion\":\"probability\""));
}
