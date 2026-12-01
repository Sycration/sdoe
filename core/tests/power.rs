//! Power, detectable effect, replication and sample size of design
//! evaluation. Reference values come from R (base `pf`/`qf` with `ncp`, and
//! `model.matrix` with `contr.sum` for categorical factors).

mod common;
use common::*;
use sdoe::Engine;
use sdoe::design::evaluate::{EvalOptions, evaluate};
use sdoe::design::power::{lambda_for_power, power_at};
use sdoe::model::terms::parse_formula;
use sdoe::project::{Coded, Project, Value};
use serde_json::{Value as Json, json};

fn proj(factors: Vec<Json>) -> Project {
    serde_json::from_value(project(factors)).unwrap()
}

/// Coded points from actual values; categorical values are level indices.
fn points(p: &Project, pts: &[&[f64]]) -> Vec<Vec<Option<Coded>>> {
    pts.iter()
        .map(|x| {
            x.iter()
                .enumerate()
                .map(|(i, v)| if p.factors[i].is_categorical() { Some(Coded::Level(*v as usize)) } else { p.code(i, &Value::Num(*v)) })
                .collect()
        })
        .collect()
}

fn close(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol * b.abs().max(1.0), "{a} vs {b}");
}

fn cube(k: usize) -> Vec<Vec<f64>> {
    (0..1usize << k).map(|i| (0..k).map(|j| if i >> j & 1 == 1 { 1.0 } else { -1.0 }).collect()).collect()
}

#[test]
fn power_and_noncentrality_match_r() {
    // 1 - pf(qf(.95, 1, 4), 1, 4, ncp = 8)
    close(power_at(8.0, 1.0, 4.0, 0.05), 0.571609458437339, 1e-9);
    close(power_at(8.0, 2.0, 6.0, 0.05), 0.485784907358193, 1e-9);
    // uniroot on the same function, target 0.8 and 0.9 (alpha 0.1)
    close((lambda_for_power(0.8, 1.0, 4.0, 0.05) / 2.0).sqrt(), 2.65947071244121, 1e-8);
    close((lambda_for_power(0.9, 1.0, 4.0, 0.1) / 2.0).sqrt(), 2.54553948093521, 1e-8);
    assert!(power_at(8.0, 1.0, 0.0, 0.05).is_nan());
}

#[test]
fn numeric_terms_of_a_factorial() {
    let p = proj(vec![cont(1, -1.0, 1.0), cont(2, -1.0, 1.0), cont(3, -1.0, 1.0)]);
    let c = cube(3);
    let rows: Vec<&[f64]> = c.iter().map(|r| r.as_slice()).collect();
    let terms = parse_formula(&p, "A + B + C").unwrap();
    let e = evaluate(&p, &points(&p, &rows), &terms, &EvalOptions::default()).unwrap();
    assert_eq!(e.term_power.len(), 3, "the intercept has no power row");
    for t in &e.term_power {
        assert_eq!(t.df, 1);
        close(t.power, 0.571609458437339, 1e-9);
        close(t.detectable, 2.65947071244121, 1e-8);
    }
    // Detectable effect at another target and level.
    let o = EvalOptions { alpha: 0.1, target: 0.9, ..Default::default() };
    let e = evaluate(&p, &points(&p, &rows), &terms, &o).unwrap();
    close(e.term_power[0].detectable, 2.54553948093521, 1e-8);
    // No replicates: all residual df are lack of fit.
    assert_eq!(e.pure_error_df, 0.0);
    assert_eq!(e.lack_of_fit_df, 4.0);
    assert!(e.warnings.iter().any(|w| w.contains("No replicated runs")), "{:?}", e.warnings);
}

#[test]
fn categorical_terms_are_tested_jointly() {
    // Balanced: 3 levels x 2-level A, two replicates; C and C*A have 2 df
    // and noncentrality 8 at Effect / sigma = 2.
    let p = proj(vec![cat(1, &["a", "b", "c"]), cont(2, -1.0, 1.0)]);
    let mut rows = Vec::new();
    for _ in 0..2 {
        for l in 0..3 {
            for a in [-1.0, 1.0] {
                rows.push(vec![l as f64, a]);
            }
        }
    }
    let rr: Vec<&[f64]> = rows.iter().map(|r| r.as_slice()).collect();
    let terms = parse_formula(&p, "A + B + A*B").unwrap();
    let e = evaluate(&p, &points(&p, &rr), &terms, &EvalOptions::default()).unwrap();
    let c = e.term_power.iter().find(|t| t.label == "A").unwrap();
    assert_eq!(c.df, 2);
    close(c.power, 0.485784907358193, 1e-9);
    close(c.detectable, 2.87936000414733, 1e-8);
    let ca = e.term_power.iter().find(|t| t.label == "A*B").unwrap();
    assert_eq!(ca.df, 2);
    close(ca.power, 0.485784907358193, 1e-9);
    // Six distinct points, each twice.
    assert_eq!(e.pure_error_df, 6.0);
    assert_eq!(e.lack_of_fit_df, 0.0);
}

#[test]
fn unbalanced_categorical_term_uses_the_least_favourable_pair() {
    // Level counts 2, 3, 5; R: minimum of b' (V_CC)^-1 b over the level
    // pairs is 1.225 at Effect / sigma = 1.
    let p = proj(vec![cont(1, -1.0, 1.0), cat(2, &["a", "b", "c"])]);
    let a = [-1.0, 1.0, -1.0, 0.0, 1.0, -1.0, -0.5, 0.0, 0.5, 1.0];
    let c = [0.0, 0.0, 1.0, 1.0, 1.0, 2.0, 2.0, 2.0, 2.0, 2.0];
    let rows: Vec<Vec<f64>> = (0..10).map(|i| vec![a[i], c[i]]).collect();
    let rr: Vec<&[f64]> = rows.iter().map(|r| r.as_slice()).collect();
    let terms = parse_formula(&p, "A + B").unwrap();
    let e = evaluate(&p, &points(&p, &rr), &terms, &EvalOptions::default()).unwrap();
    let tb = e.term_power.iter().find(|t| t.label == "B").unwrap();
    close(tb.lambda_unit, 1.225, 1e-10);
    close(tb.power, 0.319549304794291, 1e-9);
    close(tb.detectable, 3.67911125769572, 1e-8);
    let ta = e.term_power.iter().find(|t| t.label == "A").unwrap();
    close(ta.power, 0.569772468306367, 1e-9);
}

#[test]
fn mixture_linear_terms_have_no_power_row() {
    let p = proj(vec![mix(1, 0.0, 1.0), mix(2, 0.0, 1.0), mix(3, 0.0, 1.0)]);
    let pts = points(
        &p,
        &[&[1.0, 0.0, 0.0], &[0.0, 1.0, 0.0], &[0.0, 0.0, 1.0], &[0.5, 0.5, 0.0], &[0.5, 0.0, 0.5], &[0.0, 0.5, 0.5], &[1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0], &[1.0, 0.0, 0.0]],
    );
    let terms = parse_formula(&p, "A + B + C + A*B + A*C + B*C").unwrap();
    let e = evaluate(&p, &pts, &terms, &EvalOptions::default()).unwrap();
    let labels: Vec<&str> = e.term_power.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(labels, ["A*B", "A*C", "B*C"]);
}

#[test]
fn half_width_fraction_of_design_space() {
    let p = proj(vec![cont(1, -1.0, 1.0), cont(2, -1.0, 1.0)]);
    let mut rows = cube(2);
    rows.extend([vec![0.0, 0.0], vec![0.0, 0.0], vec![0.0, 0.0]]);
    let rr: Vec<&[f64]> = rows.iter().map(|r| r.as_slice()).collect();
    let terms = parse_formula(&p, "A + B").unwrap();
    // With 7 runs and the linear model, x'M^-1 x = 1/7 + (a^2 + b^2)/4.
    // Half-width t(.975, 4) sqrt(v) <= d.
    let d = 1.5;
    let o = EvalOptions { half_width: Some(d), ..Default::default() };
    let e = evaluate(&p, &points(&p, &rr), &terms, &o).unwrap();
    let t = sdoe::stats::t_quantile(0.975, 4.0);
    close(e.spv_limit, 7.0 * (d / t).powi(2), 1e-12);
    // Fraction of the square with 1/7 + r^2/4 <= (d/t)^2: a disc of radius
    // r0 inside the square [-1, 1]^2 (r0 < 1), area pi r0^2 / 4.
    let r0 = (4.0 * ((d / t).powi(2) - 1.0 / 7.0)).sqrt();
    assert!(r0 < 1.0);
    let expect = std::f64::consts::PI * r0 * r0 / 4.0;
    assert!((e.fds_fraction - expect).abs() < 0.03, "{} vs {expect}", e.fds_fraction);
    // 3 centre runs give 2 pure-error df.
    assert_eq!(e.pure_error_df, 2.0);
    assert!(e.warnings.iter().any(|w| w.contains("pure-error df")), "{:?}", e.warnings);
}

fn three_factor_engine() -> Engine {
    engine_with_project(&project(vec![cont(1, -1.0, 1.0), cont(2, -1.0, 1.0), cont(3, -1.0, 1.0)]))
}

#[test]
fn evaluate_run_reports_power_table_and_options() {
    let mut e = three_factor_engine();
    call(&mut e, "design.preview", json!({"method": "full_factorial", "options": {}}));
    let r = call(&mut e, "evaluate.run", json!({"source": "preview", "preset": "linear", "half_width": "1"}));
    let pw = &r["power"];
    assert_eq!(pw["columns"], json!(["Term", "df", "Power", "Detectable effect / σ (80.0 % power)"]));
    assert_eq!(pw["rows"][0], json!(["A", "1", "57.2 %", "2.659"]));
    assert_eq!(pw["emphasis"][0], json!("muted"));
    assert_eq!(r["table"]["columns"], json!(["Term", "Std. error / σ", "VIF"]));
    let stats: Vec<String> = r["stats"].as_array().unwrap().iter().map(|s| s[0].as_str().unwrap().to_string()).collect();
    for s in ["Pure error df", "Lack-of-fit df", "Fraction of design space with half-width ≤ 1 σ"] {
        assert!(stats.iter().any(|x| x == s), "{s} in {stats:?}");
    }
    // Options are checked.
    for (k, v) in [("snr", "0"), ("alpha", "0.7"), ("power", "1"), ("half_width", "-1"), ("snr", "x")] {
        let err = call_err(&mut e, "evaluate.run", json!({"source": "preview", k: v}));
        assert!(err.contains(&format!("'{k}'")), "{err}");
    }
    // An empty half-width is no target.
    let r = call(&mut e, "evaluate.run", json!({"source": "preview", "half_width": ""}));
    assert_eq!(r["fds"]["series"].as_array().unwrap().len(), 1);
}

#[test]
fn sample_size_table() {
    let mut e = three_factor_engine();
    call(&mut e, "design.preview", json!({"method": "full_factorial", "options": {}}));
    let r = call(&mut e, "evaluate.sample_size", json!({"source": "preview", "preset": "linear", "snr": 2}));
    let t = &r["table"];
    assert_eq!(t["columns"], json!(["Design", "Runs", "Residual df", "Lowest power", "Runs for 80.0 % power", "Note"]));
    let rows = t["rows"].as_array().unwrap();
    // The previewed 2^3 factorial needs 2 replicates (R: 57.2 % with 8
    // runs and 4 residual df; 95.6 % with 16 runs and 12 residual df).
    assert_eq!(rows[0][0], json!("Design preview"));
    assert_eq!(rows[0][3], json!("57.2 %"));
    assert_eq!(rows[0][4], json!("16 (2 × 8)"));
    close(power_at(16.0, 1.0, 12.0, 0.05), 0.955775755705579, 1e-9);
    // A D-optimal row with the smallest run count reaching the target.
    let opt = rows.iter().find(|r| r[0].as_str().unwrap().starts_with("Optimal (D)")).expect("optimal row");
    let n: usize = opt[1].as_str().unwrap().parse().unwrap();
    let low: f64 = opt[3].as_str().unwrap().trim_end_matches(" %").parse().unwrap();
    assert!(low >= 80.0, "{opt}");
    // The same search with one run fewer stays below the target.
    let opts = json!({"criterion": "D", "model": "custom", "formula": "A + B + C", "runs": n - 1, "starts": 5, "seed": 1});
    call(&mut e, "design.preview", json!({"method": "optimal", "options": opts}));
    let ev = call(&mut e, "evaluate.run", json!({"source": "preview"}));
    assert!(ev["power"]["emphasis"].as_array().unwrap().contains(&json!("muted")), "n = {n}: {}", ev["power"]);
    call(&mut e, "design.preview", json!({"method": "full_factorial", "options": {}}));
    // Other methods appear as rows; Plackett-Burman supports the linear model.
    assert!(rows.iter().any(|r| r[0] == json!("Plackett-Burman")), "{rows:?}");
    // With a half-width target, a column and an I-optimal row.
    let r = call(&mut e, "evaluate.sample_size", json!({"source": "preview", "preset": "linear", "half_width": 1}));
    assert_eq!(r["table"]["columns"][5], json!("Half-width ≤ 1 σ"));
    assert!(r["table"]["rows"].as_array().unwrap().iter().any(|r| r[0].as_str().unwrap().starts_with("Optimal (I)")));
}

#[test]
fn sample_size_leaves_out_environmental_terms_for_generated_designs() {
    let mut f = project(vec![cont(1, -1.0, 1.0), cont(2, -1.0, 1.0), cont(3, 0.0, 10.0)]);
    f["factors"][2]["role"] = json!("environmental");
    let c = cube(2);
    let runs: Vec<Json> = (0..8)
        .map(|i| {
            let x = &c[i % 4];
            json!({"id": 100 + i, "std_order": i + 1, "run_order": i + 1, "point_type": "added", "status": "planned",
                   "settings": {"1": x[0], "2": x[1], "3": i as f64}, "responses": {}, "note": ""})
        })
        .collect();
    f["runs"] = json!(runs);
    let mut e = engine_with_project(&f);
    let r = call(&mut e, "evaluate.sample_size", json!({"formula": "A + B"}));
    assert!(r["notes"].as_array().unwrap().is_empty(), "{r}");
    let r = call(&mut e, "evaluate.sample_size", json!({"formula": "A + B + C"}));
    assert!(r["notes"][0].as_str().unwrap().contains("environmental"), "{r}");
    assert_eq!(r["design_formula"], json!("A + B"));
    assert_eq!(r["table"]["rows"][0][0], json!("Current runs"));
}

/// Power for a GLM response: the information of the design times the
/// working weight at the baseline mean; the Wald chi-square test. R:
/// 1 - pchisq(qchisq(0.95, 1), 1, ncp = lambda).
#[test]
fn glm_power_uses_the_working_weight() {
    close(sdoe::stats::noncentral_chisq_sf(7.5, 2.0, 4.2), 0.31839389374928595, 1e-10);
    close(sdoe::stats::chisq_quantile(0.95, 3.0), 7.8147279032511792, 1e-10);
    let mut e = three_factor_engine();
    call(&mut e, "design.preview", json!({"method": "full_factorial", "options": {}}));
    // Poisson, baseline mean 10, effect 0.5 on the log scale across the
    // range: beta = 0.25, w = 10, lambda = 0.25^2 * 8 * 10 = 5.
    let r = call(&mut e, "evaluate.run", json!({"source": "preview", "preset": "linear", "distribution": "Poisson", "baseline": 10, "snr": 0.5}));
    assert_eq!(r["power"]["columns"][3], json!("Detectable effect, link scale (80.0 % power)"));
    assert_eq!(r["power"]["rows"][0][2], json!("60.9 %"));
    assert_eq!(r["power"]["rows"][0][3], json!("0.6265"));
    let f = sdoe::design::evaluate::GlmPower {
        distribution: sdoe::project::Distribution::Poisson,
        link: sdoe::project::Link::Log,
        baseline: 10.0,
        trials: 1.0,
        theta: 1.0,
        cv: 0.3,
    };
    let o = EvalOptions { snr: 0.5, glm: Some(f), ..Default::default() };
    let p = proj(vec![cont(1, -1.0, 1.0), cont(2, -1.0, 1.0), cont(3, -1.0, 1.0)]);
    let c = cube(3);
    let rows: Vec<&[f64]> = c.iter().map(|r| r.as_slice()).collect();
    let terms = parse_formula(&p, "A + B + C").unwrap();
    let ev = evaluate(&p, &points(&p, &rows), &terms, &o).unwrap();
    close(ev.term_power[0].power, 0.608779484645457, 1e-8);
    close(ev.term_power[0].detectable, 0.62645273202877, 1e-7);
    // Binomial, logit, baseline 0.3 with 20 trials, effect 1:
    // w = 20 * 0.3 * 0.7 = 4.2, lambda = 0.5^2 * 8 * 4.2 = 8.4.
    let b = sdoe::design::evaluate::GlmPower { distribution: sdoe::project::Distribution::Binomial, link: sdoe::project::Link::Logit, baseline: 0.3, trials: 20.0, ..f };
    let o = EvalOptions { snr: 1.0, glm: Some(b), ..Default::default() };
    let ev = evaluate(&p, &points(&p, &rows), &terms, &o).unwrap();
    close(ev.term_power[0].power, 0.825958381651925, 1e-7);
    // Errors and the sample-size table.
    let err = call_err(&mut e, "evaluate.run", json!({"source": "preview", "distribution": "Binomial", "baseline": 1.5}));
    assert!(err.contains("'baseline'"), "{err}");
    let s = call(&mut e, "evaluate.sample_size", json!({"source": "preview", "preset": "linear", "distribution": "Poisson", "baseline": 10, "snr": 0.5}));
    assert_eq!(s["table"]["rows"][0][3], json!("60.9 %"));
}
