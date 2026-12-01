//! Model validation: cross-validation, validation and test runs, the
//! comparison of candidate models and model averaging. The R export
//! recomputes the cross-validated and validation errors with R's own refits.

mod common;
use common::*;
use sdoe::Engine;
use sdoe::model::validate;
use serde_json::{Value, json};

fn rscript() -> bool {
    std::process::Command::new("Rscript").arg("--version").output().is_ok_and(|o| o.status.success())
}

/// Runs the R export; every response must agree, including the validation
/// statistics `keys`.
fn agrees_in_r(e: &mut Engine, name: &str, responses: usize, keys: &[&str]) {
    let text = call(e, "export.r", json!({}))["text"].as_str().unwrap().to_string();
    for k in keys {
        assert!(text.contains(&format!("\"{k}\" = ")), "{name}: sdoe gives {k}");
    }
    if !rscript() {
        eprintln!("Rscript not found; R export checks skipped");
        return;
    }
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.R"));
    std::fs::write(&path, &text).unwrap();
    let out = std::process::Command::new("Rscript").arg(&path).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(out.status.success(), "{name}: R failed ({})\n{}", path.display(), String::from_utf8_lossy(&out.stderr));
    assert!(!stdout.contains("differ from sdoe"), "{name}: {}\n{stdout}", path.display());
    let agree = stdout.lines().filter(|l| l.contains("values agree with sdoe") && !l.starts_with("Design evaluation") && !l.starts_with("Constraints")).count();
    assert_eq!(agree, responses, "{name}: {}\n{stdout}", path.display());
}

fn stat(fit: &Value, label: &str) -> Option<String> {
    fit["stats"].as_array().unwrap().iter().find(|s| s[0] == json!(label)).map(|s| s[1].as_str().unwrap().to_string())
}

#[test]
fn validation_and_test_runs_agree_with_r() {
    // Linear models (one with a transform).
    let mut e = engine_with_example("mfg-epoxy-bonding-ccd-data.sdoe");
    let split = call(&mut e, "runs.validation_split", json!({"validation": 0.2, "test": 0.15}));
    assert!(split["validation"].as_u64().unwrap() > 0 && split["test"].as_u64().unwrap() > 0);
    agrees_in_r(&mut e, "validation_lm", 2, &["cv_loo", "cv_kfold", "validation_rmse", "validation_r2", "test_rmse", "test_r2"]);
    // A binomial GLM and a mixed model.
    let mut e = engine_with_example("bio-germination-binomial-data.sdoe");
    call(&mut e, "runs.validation_split", json!({"validation": 0.25}));
    agrees_in_r(&mut e, "validation_glm", 2, &["cv_loo", "cv_kfold", "validation_rmse"]);
    let mut e = engine_with_example("mfg-coating-splitplot-data.sdoe");
    call(&mut e, "runs.validation_split", json!({"validation": 0.2, "seed": 3}));
    agrees_in_r(&mut e, "validation_mixed", 2, &["cv_loo", "cv_kfold", "validation_rmse"]);
}

#[test]
fn held_out_runs_are_left_out_of_the_fit_and_predicted() {
    let mut e = engine_with_example("mfg-epoxy-bonding-ccd-data.sdoe");
    let before = call(&mut e, "analysis.fit", json!({"response": "5"}));
    let n0: usize = stat(&before, "Runs used").unwrap().parse().unwrap();
    assert!(stat(&before, "Validation RMSE").is_none());
    let r = call(&mut e, "runs.validation_split", json!({"validation": 0.2, "test": 0.1}));
    let (nv, nt) = (r["validation"].as_u64().unwrap() as usize, r["test"].as_u64().unwrap() as usize);
    let after = call(&mut e, "analysis.fit", json!({"response": "5"}));
    let n1: usize = stat(&after, "Runs used").unwrap().parse().unwrap();
    assert_eq!(n1 + nv + nt, n0);
    assert_eq!(stat(&after, "Validation runs").unwrap(), nv.to_string());
    assert_eq!(stat(&after, "Test runs").unwrap(), nt.to_string());
    // The validation RMSE is that of the predictions of analysis.predict.
    let f = sdoe::results::fit_for(&e.project, 5).unwrap();
    let mut sse = 0.0;
    let mut k = 0;
    for run in e.project.runs.iter().filter(|r| r.status == sdoe::project::RunStatus::Validation) {
        let y = run.responses[&5];
        let pr = f.predict_point(&e.project.coded_run(run), 0.05).unwrap().y;
        sse += (y - pr).powi(2);
        k += 1;
    }
    let want = (sse / k as f64).sqrt();
    let got: f64 = stat(&after, "Validation RMSE").unwrap().parse().unwrap();
    assert!((got - want).abs() < 1e-4 * want, "{got} {want}");
    // The predicted-vs-actual plot shows them.
    let plot = call(&mut e, "analysis.plot", json!({"response": "5", "kind": "pred_actual"}));
    let names: Vec<&str> = plot["series"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"Validation") && names.contains(&"Test"), "{names:?}");
    // Planned and excluded runs keep their status; a split of 0 restores Done.
    let excluded = e.project.runs.iter().filter(|r| r.status == sdoe::project::RunStatus::Excluded).count();
    call(&mut e, "runs.validation_split", json!({}));
    assert_eq!(e.project.runs.iter().filter(|r| r.status.is_held_out()).count(), 0);
    assert_eq!(e.project.runs.iter().filter(|r| r.status == sdoe::project::RunStatus::Excluded).count(), excluded);
    assert!(call_err(&mut e, "runs.validation_split", json!({"validation": 0.6, "test": 0.5})).contains("no runs"));
    // The status column takes the new values.
    assert!(call(&mut e, "sheet.get", json!({"sheet": "runs"}))["columns"][3]["choices"].as_array().unwrap().contains(&json!("Validation")));
}

#[test]
fn folds_are_balanced_reproducible_and_keep_groups_together() {
    let e = engine_with_example("bio-bread-ccd-data.sdoe");
    let f = sdoe::results::fit_for(&e.project, 5).unwrap();
    let folds = validate::kfold(&f.input, 5).unwrap();
    let mut sizes = [0; 5];
    for &k in &folds {
        sizes[k] += 1;
    }
    assert!(sizes.iter().max().unwrap() - sizes.iter().min().unwrap() <= 1, "{sizes:?}");
    assert_eq!(folds, validate::kfold(&f.input, 5).unwrap());
    // Mixed model: the runs of a whole plot share a fold.
    let e = engine_with_example("mfg-coating-splitplot-data.sdoe");
    let f = sdoe::results::fit_for(&e.project, 5).unwrap();
    let folds = validate::kfold(&f.input, 5).unwrap();
    let (units, _) = validate::units(&f.input);
    for i in 0..folds.len() {
        for j in 0..folds.len() {
            if units[i] == units[j] {
                assert_eq!(folds[i], folds[j]);
            }
        }
    }
}

#[test]
fn closed_form_leave_one_out_equals_refits() {
    let e = engine_with_example("mfg-epoxy-bonding-ccd-data.sdoe");
    let (terms, tr) = sdoe::analysis::model_for(&e.project, 6);
    let f = sdoe::results::fit_for(&e.project, 6).unwrap();
    assert_ne!(tr, sdoe::project::Transform::None, "a transformed response");
    let loo = validate::loo_folds(&f.input).unwrap();
    let closed = validate::cross_validate(&e.project, 6, &terms, tr, &f, &loo).unwrap();
    // Leave-one-out by refits, run by run.
    let n = loo.len();
    let mut q = e.project.clone();
    let mut sse = 0.0;
    for (j, &ri) in f.input.rows.iter().enumerate() {
        q.runs[ri].status = sdoe::project::RunStatus::Excluded;
        let g = sdoe::model::fit::fit(sdoe::model::fit::gather(&q, 6, &terms, tr)).unwrap();
        let pr = validate::predict_run(&q, &g, ri);
        sse += (f.input.y_raw[j] - pr).powi(2);
        q.runs[ri].status = e.project.runs[ri].status;
    }
    let want = (sse / n as f64).sqrt();
    assert!((closed.rmse - want).abs() < 1e-9 * want, "{} {want}", closed.rmse);
}

#[test]
fn model_comparison_ranks_candidates_and_applies_one() {
    let mut e = engine_with_example("bio-bread-ccd-data.sdoe");
    let r = call(&mut e, "model.compare", json!({"response": "5"}));
    assert_eq!(r["rank"], json!("cv"));
    let t = &r["table"];
    let cols: Vec<&str> = t["columns"].as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect();
    assert!(!cols.contains(&"Validation RMSE"));
    let k = cols.iter().position(|c| *c == "RMSE (5-fold)").unwrap();
    let cv: Vec<f64> = t["rows"].as_array().unwrap().iter().filter_map(|row| row[k].as_str().unwrap().parse().ok()).collect();
    assert!(cv.windows(2).all(|w| w[0] <= w[1]), "{cv:?}");
    let cands = r["candidates"].as_array().unwrap();
    assert_eq!(cands.iter().filter(|c| c["current"] == json!(true)).count(), 1);
    assert!(call_err(&mut e, "model.compare", json!({"response": "5", "rank": "validation"})).contains("validation runs"));
    // Ranked by AICc within one transform the order follows AICc.
    let r = call(&mut e, "model.compare", json!({"response": "5", "rank": "aicc"}));
    let a = r["table"]["columns"].as_array().unwrap().iter().position(|c| c == "AICc").unwrap();
    let aicc: Vec<f64> = r["table"]["rows"].as_array().unwrap().iter().filter_map(|row| row[a].as_str().unwrap().parse().ok()).collect();
    assert!(aicc.windows(2).all(|w| w[0] <= w[1]));
    // Applying the best candidate makes it the current model.
    let best = &r["candidates"][0];
    call(&mut e, "model.set", json!({"response": "5", "formula": best["formula"], "transform": best["transform"]}));
    let again = call(&mut e, "model.compare", json!({"response": "5", "rank": "aicc"}));
    assert_eq!(again["candidates"][0]["current"], json!(true));
    // With validation runs the automatic ranking uses them.
    call(&mut e, "runs.validation_split", json!({"validation": 0.25}));
    let r = call(&mut e, "model.compare", json!({"response": "5"}));
    assert_eq!(r["rank"], json!("validation"));
}

#[test]
fn model_average_weights_the_candidates_by_aicc() {
    let mut e = engine_with_example("bio-bread-ccd-data.sdoe");
    let set = validate::averaging_set(&e.project, 5).unwrap();
    assert!(set.len() > 1);
    let wsum: f64 = set.iter().map(|s| s.1).sum();
    assert!((wsum - 1.0).abs() < 1e-12);
    let best = set.iter().map(|s| s.0.aicc).fold(f64::INFINITY, f64::min);
    for (f, w, _) in &set {
        let raw: f64 = set.iter().map(|(g, _, _)| (-(g.aicc - best) / 2.0).exp()).sum();
        assert!((w - (-(f.aicc - best) / 2.0).exp() / raw).abs() < 1e-12);
    }
    let pt = sdoe::analysis::center_point(&e.project);
    let avg = validate::average_point(&set, &pt, 0.05).unwrap();
    let preds: Vec<f64> = set.iter().map(|(f, _, _)| f.predict_point(&pt, 0.05).unwrap().y).collect();
    let want: f64 = set.iter().zip(&preds).map(|((_, w, _), y)| w * y).sum();
    assert!((avg.y - want).abs() < 1e-9 * want.abs());
    // The unconditional interval is at least as wide as the weighted
    // conditional ones.
    let hw: f64 = set.iter().map(|(f, w, _)| {
        let p = f.predict_point(&pt, 0.05).unwrap();
        w * (p.ci.1 - p.ci.0) / 2.0
    }).sum();
    assert!((avg.ci.1 - avg.ci.0) / 2.0 >= hw - 1e-9);
    // Through the profiler.
    let r = call(&mut e, "analysis.plot", json!({"response": "5", "kind": "profiler", "average": true}));
    assert_eq!(r["prediction"]["average"]["models"], json!(set.len()));
    let y: f64 = r["prediction"]["y"].as_str().unwrap().parse().unwrap();
    assert!((y - avg.y).abs() < 1e-4 * avg.y.abs());
}
