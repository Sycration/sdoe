//! Split-plot analysis with REML against nlme::lme (R), and Satterthwaite
//! degrees of freedom against the exact split-plot df of a balanced design.

mod common;
use common::*;
use sdoe::Engine;
use serde_json::{Value, json};

const Y: [f64; 24] = [
    9.32, 9.89, 8.65, 9.47, 10.12, 12.72, 9.45, 11.84, 9.01, 9.43, 7.99, 8.78, 9.72, 12.09, 8.66, 11.18, 8.85, 10.11, 8.47, 9.11, 10.74, 12.69, 10.06, 12.07,
];

/// 6 whole plots of 4 runs: A (hard to change) constant in a whole plot,
/// B and C a 2^2 factorial in each.
fn split_plot() -> Engine {
    let mut runs = Vec::new();
    for i in 0..24usize {
        let w = i / 4;
        let a = if w % 2 == 0 { -1.0 } else { 1.0 };
        let b = if i % 2 == 0 { -1.0 } else { 1.0 };
        let c = if (i / 2) % 2 == 0 { -1.0 } else { 1.0 };
        runs.push(json!({"id": 100 + i, "std_order": i + 1, "run_order": i + 1, "point_type": "x", "status": "done",
            "settings": {"1": a, "2": b, "3": c, "4": (w + 1).to_string()}, "responses": {"50": Y[i]}, "note": ""}));
    }
    let mut wp = cat(4, &["1", "2", "3", "4", "5", "6"]);
    wp["role"] = json!("whole_plot");
    let mut a = cont(1, -1.0, 1.0);
    a["hard_to_change"] = json!(true);
    let mut pj = project(vec![a, cont(2, -1.0, 1.0), cont(3, -1.0, 1.0), wp]);
    pj["runs"] = json!(runs);
    pj["responses"] = json!([{"id": 50, "name": "Y", "units": "", "goal": "none", "lower": null, "target": null, "upper": null, "weight": 1.0, "importance": 3.0}]);
    let mut e = engine_with_project(&pj);
    call(&mut e, "model.set", json!({"response": "50", "formula": "A + B + C + A*B"}));
    e
}

fn close(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol * b.abs().max(1e-3), "{what}: {a} vs {b}");
}

#[test]
fn balanced_split_plot_matches_nlme() {
    let mut e = split_plot();
    let f = sdoe::results::fit_for(&e.project, 50).unwrap();
    let mx = f.mixed.as_ref().expect("a mixed model");
    // nlme::lme(y ~ A + B + C + A:B, random = ~1 | wp, method = "REML").
    let coef = [10.017500000000002, 0.927500000000001, 0.764166666666668, -0.373333333333334, 0.389166666666667];
    let se = [0.1623685365662535, 0.1623685365662535, 0.0375462677535628, 0.0375462677535628, 0.0375462677535628];
    for i in 0..5 {
        close(f.coef[i], coef[i], 1e-9, &format!("coefficient {i}"));
        close(f.se[i], se[i], 1e-5, &format!("se {i}"));
    }
    close(mx.fit.sigma2, 0.0338333333333334, 1e-5, "residual variance");
    close(mx.fit.gammas[0] * mx.fit.sigma2, 0.1497229166666674, 1e-5, "whole-plot variance");
    // Exact split-plot df: 6 whole plots - 2 for A, 24 - 6 - 3 for the
    // subplot terms; Satterthwaite reproduces them in a balanced design.
    let df = [mx.coef_df[1], mx.coef_df[2], mx.coef_df[3], mx.coef_df[4]];
    close(df[0], 4.0, 1e-4, "df of A");
    for d in &df[1..] {
        close(*d, 15.0, 1e-4, "df of a subplot term");
    }
    let fa = f.anova.iter().find(|r| r.source == "A").unwrap();
    close(fa.f, 32.63052669011, 1e-5, "F of A");
    close(fa.den_df, 4.0, 1e-4, "den df of A");
    let fab = f.anova.iter().find(|r| r.source == "A*B").unwrap();
    close(fab.f, 107.43300492611, 1e-5, "F of A*B");
    // The tables.
    let fit = call(&mut e, "analysis.fit", json!({"response": "50"}));
    assert_eq!(fit["coefficients"]["columns"][3], json!("df"));
    assert_eq!(fit["anova"]["columns"], json!(["Source", "Num df", "Den df", "F", "p"]));
    let stats: Vec<String> = fit["stats"].as_array().unwrap().iter().map(|s| s[0].as_str().unwrap().to_string()).collect();
    assert!(stats.contains(&"F4 variance".to_string()), "{stats:?}");
}

#[test]
fn whole_plot_factors_stay_out_of_fixed_models() {
    let mut e = split_plot();
    let err = call_err(&mut e, "model.set", json!({"response": "50", "formula": "A + D"}));
    assert!(err.contains("whole plot") || err.contains("random"), "{err}");
    let terms: Vec<String> = sdoe::model::terms::preset_terms(&e.project, sdoe::model::terms::Preset::Quadratic, false)
        .iter()
        .map(|t| sdoe::model::terms::term_label(&e.project, t))
        .collect();
    assert!(!terms.iter().any(|t| t.contains('D')), "{terms:?}");
    let _: Value = call(&mut e, "analysis.fit", json!({"response": "50"}));
}

/// Hard-to-change A and B, easy C and D.
fn hard_easy() -> Engine {
    let mut a = cont(1, -1.0, 1.0);
    a["hard_to_change"] = json!(true);
    let mut b = cont(2, -1.0, 1.0);
    b["hard_to_change"] = json!(true);
    let mut pj = project(vec![a, b, cont(3, -1.0, 1.0), cont(4, -1.0, 1.0)]);
    pj["responses"] = json!([{"id": 50, "name": "Y", "units": "", "goal": "none", "lower": null, "target": null, "upper": null, "weight": 1.0, "importance": 3.0}]);
    engine_with_project(&pj)
}

#[test]
fn split_plot_design_keeps_hard_factors_constant_in_whole_plots() {
    let mut e = hard_easy();
    call(&mut e, "design.preview", json!({"method": "split_plot", "options": {"model": "2fi", "whole_plots": 8, "runs_per_plot": 4, "seed": 3}}));
    call(&mut e, "design.apply", json!({"seed": 9}));
    let p = &e.project;
    assert_eq!(p.runs.len(), 32);
    let wp = p.factors.iter().position(|f| f.role == sdoe::project::Role::WholePlot).expect("a whole-plot factor");
    let wid = p.factors[wp].id;
    // Runs of a whole plot are consecutive in run order and share A and B.
    let mut seen: Vec<String> = Vec::new();
    let mut last = String::new();
    for r in &p.runs {
        let w = match &r.settings[&wid] {
            sdoe::project::Value::Text(t) => t.clone(),
            v => panic!("{v:?}"),
        };
        if w != last {
            assert!(!seen.contains(&w), "whole plot {w} is split in the run order");
            seen.push(w.clone());
            last = w;
        }
    }
    assert_eq!(seen.len(), 8);
    for w in &seen {
        let runs: Vec<_> = p.runs.iter().filter(|r| r.settings[&wid] == sdoe::project::Value::Text(w.clone())).collect();
        assert_eq!(runs.len(), 4);
        for f in [1u64, 2] {
            assert!(runs.iter().all(|r| r.settings[&f] == runs[0].settings[&f]), "factor {f} changes in whole plot {w}");
        }
    }
    // Both hard factors take both ends of their range; the easy factors
    // vary within whole plots.
    for f in [1u64, 2] {
        let vals: Vec<f64> = p.runs.iter().map(|r| r.settings[&f].as_num().unwrap()).collect();
        assert!(vals.iter().any(|&v| v == -1.0) && vals.iter().any(|&v| v == 1.0));
    }
    let varies = seen.iter().filter(|w| {
        let c: Vec<f64> = p.runs.iter().filter(|r| r.settings[&wid] == sdoe::project::Value::Text((*w).clone())).map(|r| r.settings[&3].as_num().unwrap()).collect();
        c.iter().any(|&v| v != c[0])
    });
    assert!(varies.count() >= 6);
    // Re-randomising keeps the whole plots together.
    call(&mut e, "runs.randomize", json!({"seed": 4}));
    let p = &e.project;
    let mut blocks = 0;
    let mut last = None;
    for r in &p.runs {
        let w = r.settings[&wid].clone();
        if Some(&w) != last.as_ref() {
            blocks += 1;
            last = Some(w);
        }
    }
    assert_eq!(blocks, 8);
}

#[test]
fn split_plot_fit_recovers_simulated_effects() {
    let mut e = hard_easy();
    call(&mut e, "design.preview", json!({"method": "split_plot", "options": {"model": "linear", "whole_plots": 10, "runs_per_plot": 4, "seed": 2}}));
    call(&mut e, "design.apply", json!({"randomize": false}));
    let wid = e.project.factors[4].id;
    // y = 5 + 2A - B + 1.5C + 0.5D + whole-plot effect + residual.
    let mut rng = 12345u64;
    let mut noise = || {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((rng >> 11) as f64 / (1u64 << 53) as f64) - 0.5
    };
    let wpe: Vec<f64> = (0..10).map(|_| 2.0 * noise()).collect();
    for r in e.project.runs.iter_mut() {
        let v = |f: u64| r.settings[&f].as_num().unwrap();
        let w: usize = match &r.settings[&wid] {
            sdoe::project::Value::Text(t) => t.parse::<usize>().unwrap() - 1,
            _ => unreachable!(),
        };
        let y = 5.0 + 2.0 * v(1) - v(2) + 1.5 * v(3) + 0.5 * v(4) + wpe[w] + 0.4 * noise();
        r.responses.insert(50, y);
        r.status = sdoe::project::RunStatus::Done;
    }
    call(&mut e, "model.set", json!({"response": "50", "formula": "A + B + C + D"}));
    let f = sdoe::results::fit_for(&e.project, 50).unwrap();
    let mx = f.mixed.as_ref().unwrap();
    for (i, want) in [5.0, 2.0, -1.0, 1.5, 0.5].iter().enumerate() {
        assert!((f.coef[i] - want).abs() < 4.0 * f.se[i] + 0.05, "coefficient {i}: {} ± {}", f.coef[i], f.se[i]);
    }
    // Whole-plot terms have fewer df than subplot terms.
    assert!(mx.coef_df[1] < 9.0 && mx.coef_df[3] > 20.0, "{:?}", mx.coef_df);
    assert!(mx.fit.gammas[0] > 1.0);
}

#[test]
fn evaluation_of_split_plot_runs_uses_gls_and_containment_df() {
    let mut e = split_plot();
    let ev = call(&mut e, "evaluate.run", json!({"source": "runs", "formula": "A + B + C + A*B", "ratio": 1.0}));
    // Balanced, orthogonal +-1 columns: Var(A) = (1 + m eta) / n, Var(B) = 1 / n.
    let se: Vec<f64> = ev["table"]["rows"].as_array().unwrap().iter().map(|r| r[1].as_str().unwrap().parse().unwrap()).collect();
    assert!((se[1] - (5.0f64 / 24.0).sqrt()).abs() < 1e-4, "{se:?}");
    assert!((se[2] - (1.0f64 / 24.0).sqrt()).abs() < 1e-4, "{se:?}");
    let stats = ev["stats"].to_string();
    assert!(stats.contains("Whole-plot error df") && stats.contains("\"4\"") && stats.contains("\"15\""), "{stats}");
    let err = call_err(&mut e, "evaluate.sample_size", json!({"source": "runs", "formula": "A + B"}));
    assert!(err.contains("whole plots"), "{err}");
}

/// Runs the R export (when Rscript is installed) and returns R's output
/// after checking that every fitted response agrees with sdoe.
fn agrees_in_r(e: &mut Engine, name: &str, responses: usize) -> Option<String> {
    let ok = std::process::Command::new("Rscript").arg("--version").output().is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("Rscript not found; R export checks skipped");
        return None;
    }
    let text = call(e, "export.r", json!({}))["text"].as_str().unwrap().to_string();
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
fn balanced_split_plot_agrees_with_r() {
    let mut e = split_plot();
    if let Some(out) = agrees_in_r(&mut e, "mixed_balanced", 1) {
        assert!(out.contains("F tests (Satterthwaite"), "{out}");
    }
}

/// Unbalanced whole plots (runs left out), a three-level categorical
/// subplot factor (an F test on 2 df), a log transform, and random blocks
/// with whole plots nested in them: 3 days of 4 whole plots of 3 runs.
#[test]
fn unbalanced_split_plot_with_blocks_agrees_with_r() {
    let mut rng = 987654321u64;
    let mut noise = || {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((rng >> 11) as f64 / (1u64 << 53) as f64) - 0.5
    };
    let day_eff = [0.4, -0.3, 0.05];
    let wp_eff: Vec<f64> = (0..12).map(|_| 0.2 * noise()).collect();
    let levels = ["x", "y", "z"];
    let mut runs = Vec::new();
    for i in 0..36usize {
        let w = i / 3;
        let a = [-1.0, 1.0, 0.0, 1.0, -1.0, 0.0][w % 6];
        let b = [-1.0, 0.0, 1.0][(i + w) % 3];
        let c = levels[(i * 2 + w) % 3];
        let y = 20.0 * (0.1 * (a + 0.5 * b + [0.0, 0.6, -0.4][(i * 2 + w) % 3] + 0.3 * a * b + day_eff[w / 4] + wp_eff[w] + 0.15 * noise())).exp();
        let status = if [4, 17, 18, 30].contains(&i) { "excluded" } else { "done" };
        runs.push(json!({"id": 100 + i, "std_order": i + 1, "run_order": i + 1, "point_type": "x", "status": status,
            "settings": {"1": a, "2": b, "3": c, "4": (w + 1).to_string(), "5": (w / 4 + 1).to_string()}, "responses": {"50": y}, "note": ""}));
    }
    let mut a = cont(1, -1.0, 1.0);
    a["hard_to_change"] = json!(true);
    let mut wp = cat(4, &["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12"]);
    wp["role"] = json!("whole_plot");
    let mut day = cat(5, &["1", "2", "3"]);
    day["role"] = json!("block");
    let mut pj = project(vec![a, cont(2, -1.0, 1.0), cat(3, &levels), wp, day]);
    pj["runs"] = json!(runs);
    pj["responses"] = json!([{"id": 50, "name": "Y", "units": "", "goal": "none", "lower": null, "target": null, "upper": null, "weight": 1.0, "importance": 3.0}]);
    let mut e = engine_with_project(&pj);
    call(&mut e, "model.set", json!({"response": "50", "formula": "A + B + C + A*B", "transform": "log", "random_blocks": true}));
    let f = sdoe::results::fit_for(&e.project, 50).unwrap();
    let mx = f.mixed.as_ref().expect("a mixed model");
    assert_eq!(mx.factors.len(), 2, "{:?}", mx.factors);
    let fc = f.anova.iter().find(|r| r.source == "C").unwrap();
    assert_eq!(fc.df, 2.0);
    agrees_in_r(&mut e, "mixed_unbalanced", 1);
}
