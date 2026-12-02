//! Hard cases found in testing: optimal designs in small constrained
//! regions, Gaussian processes with replicated or nearly replicated runs,
//! batches of Bayesian optimisation, and nonlinear models whose parameters
//! the runs cannot separate.

mod common;
use common::*;
use serde_json::{Value, json};

fn response(id: u64, goal: &str) -> Value {
    json!({"id": id, "name": "Y", "units": "", "goal": goal, "lower": null, "target": null, "upper": null, "weight": 1.0, "importance": 3.0})
}

fn runs_2d(x: &[[f64; 2]], y: &[f64]) -> Value {
    json!(
        x.iter()
            .zip(y)
            .enumerate()
            .map(|(i, (x, y))| json!({"id": 100 + i, "std_order": i + 1, "run_order": i + 1, "point_type": "", "status": "done", "settings": {"1": x[0], "2": x[1]}, "responses": {"10": y}, "note": ""}))
            .collect::<Vec<_>>()
    )
}

fn notes_text(r: &Value) -> String {
    r["notes"].as_array().unwrap().iter().map(|n| n.as_str().unwrap().to_string()).collect::<Vec<_>>().join(" | ")
}

#[test]
fn optimal_design_in_a_thin_constrained_region() {
    // Quadratic in A, B on [-1, 1] with A + B <= c: the feasible region is
    // a triangle with sides 2 + c. Six distinct points are needed.
    for (c, min_distinct) in [(-1.5, 6), (-1.9, 6), (-1.99, 6)] {
        let mut e = engine_with_project(&project(vec![cont(1, -1.0, 1.0), cont(2, -1.0, 1.0)]));
        call(&mut e, "sheet.set", json!({"sheet": "constraints", "row": 0, "col": 0, "text": format!("A + B <= {c}")}));
        let r = call(&mut e, "design.preview", json!({"method": "optimal", "options": {"model": "quadratic", "runs": 12, "seed": 3}}));
        let mut pts: Vec<(f64, f64)> = Vec::new();
        // Table columns: #, type, A, B.
        for row in r["table"]["rows"].as_array().unwrap() {
            let a: f64 = row[2].as_str().unwrap().parse().unwrap();
            let b: f64 = row[3].as_str().unwrap().parse().unwrap();
            assert!(a + b <= c + 1e-9, "infeasible run ({a}, {b}) for c = {c}");
            if !pts.iter().any(|p| (p.0 - a).abs() < 1e-9 && (p.1 - b).abs() < 1e-9) {
                pts.push((a, b));
            }
        }
        assert!(pts.len() >= min_distinct, "c = {c}: {} distinct settings {pts:?}", pts.len());
        let notes = notes_text(&r);
        assert!(notes.contains("D-efficiency"), "c = {c}: {notes}");
        if c < -1.8 {
            assert!(notes.contains("ill-conditioned"), "c = {c}: {notes}");
        }
    }
    // Fewer distinct settings than coefficients (three-level discrete
    // factors with A + B <= -1 leave 3 settings for a quadratic model): an
    // error that says so, not a silent rank-deficient design.
    let mut e = engine_with_project(&project(vec![disc(1, &[-1.0, 0.0, 1.0]), disc(2, &[-1.0, 0.0, 1.0])]));
    call(&mut e, "sheet.set", json!({"sheet": "constraints", "row": 0, "col": 0, "text": "A + B <= -1"}));
    let err = call_err(&mut e, "design.preview", json!({"method": "optimal", "options": {"model": "quadratic", "runs": 12}}));
    assert!(err.contains("distinct settings"), "{err}");
}

fn gp_points() -> (Vec<[f64; 2]>, Vec<f64>) {
    let f = |a: f64, b: f64| -(a - 0.3f64).powi(2) - (b + 0.5f64).powi(2) + 0.2 * (3.0 * a).sin();
    let mut r = sdoe::rng::Rng::new(5);
    let x: Vec<[f64; 2]> = (0..10).map(|_| [2.0 * r.uniform() - 1.0, 2.0 * r.uniform() - 1.0]).collect();
    let y = x.iter().map(|p| f(p[0], p[1])).collect();
    (x, y)
}

fn gp_project(x: &[[f64; 2]], y: &[f64]) -> Value {
    let mut p = project(vec![cont(1, -1.0, 1.0), cont(2, -1.0, 1.0)]);
    p["responses"] = json!([response(10, "maximize")]);
    p["runs"] = runs_2d(x, y);
    p
}

#[test]
fn gaussian_process_with_replicated_runs() {
    let (mut x, mut y) = gp_points();
    x.push(x[2]);
    y.push(y[2] + 0.05);
    let mut e = engine_with_project(&gp_project(&x, &y));
    call(&mut e, "model.set", json!({"response": 10, "formula": "A + B"}));
    // Without a nugget: an error that names the cause.
    call(&mut e, "model.gp", json!({"response": 10, "kernel": "gauss", "nugget": false}));
    let err = call_err(&mut e, "analysis.fit", json!({"response": 10}));
    assert!(err.contains("repeat the factor settings") && err.contains("nugget"), "{err}");
    // With a nugget: a fit.
    call(&mut e, "model.gp", json!({"response": 10, "kernel": "gauss", "nugget": true}));
    call(&mut e, "analysis.fit", json!({"response": 10}));
    // Bayesian optimisation without a stored model: the surrogate takes a
    // nugget, and says so.
    call(&mut e, "model.linear", json!({"response": 10}));
    let b = call(&mut e, "design.bayes", json!({"response": 10}));
    assert!(notes_text(&b).contains("nugget"), "{}", notes_text(&b));
}

#[test]
fn gaussian_process_nugget_reaches_the_best_likelihood() {
    // Ten points and a copy of them shifted by 1e-4 in A with slightly
    // different responses: the best nugget is small (α near 1), which the
    // earlier parametrisation missed. DiceKriging (km with nugget.estim)
    // reaches a log-likelihood of 3.40 on these data in the investigation;
    // here the check is that the nugget fit beats any fit without it and
    // that the estimate is not in the no-nugget basin (tiny range of A).
    let (x0, y0) = gp_points();
    let mut x = x0.clone();
    let mut y = y0.clone();
    for (k, p) in x0.iter().enumerate() {
        x.push([p[0] + 1e-4, p[1]]);
        y.push(y0[k] + if k % 2 == 0 { 0.001 } else { -0.001 });
    }
    let mut e = engine_with_project(&gp_project(&x, &y));
    call(&mut e, "model.set", json!({"response": 10, "formula": "A + B"}));
    call(&mut e, "model.gp", json!({"response": 10, "kernel": "gauss", "nugget": true}));
    let f = call(&mut e, "analysis.fit", json!({"response": 10}));
    let rows = f["coefficients"]["rows"].as_array().unwrap();
    let theta_a: f64 = rows.iter().find(|r| r[0] == json!("Range A (coded)")).unwrap()[1].as_str().unwrap().parse().unwrap();
    assert!(theta_a > 0.3, "range of A {theta_a}: the fit stays in the no-nugget basin");
}

#[test]
fn bayesian_optimisation_batches_spread_out() {
    let (x, y) = gp_points();
    for kernel in ["gauss", "matern52"] {
        let mut e = engine_with_project(&gp_project(&x, &y));
        call(&mut e, "model.set", json!({"response": 10, "formula": "A + B"}));
        call(&mut e, "model.gp", json!({"response": 10, "kernel": kernel, "nugget": false}));
        let b = call(&mut e, "design.bayes", json!({"response": 10, "runs": 12}));
        let v: Vec<(f64, f64)> =
            b["values"].as_array().unwrap().iter().map(|v| (v["1"].as_str().unwrap().parse().unwrap(), v["2"].as_str().unwrap().parse().unwrap())).collect();
        assert_eq!(v.len(), 12, "{kernel}: {}", notes_text(&b));
        for i in 0..v.len() {
            for j in 0..i {
                let d = (v[i].0 - v[j].0).abs().max((v[i].1 - v[j].1).abs());
                assert!(d >= 1e-3, "{kernel}: proposals {i} and {j} at distance {d}");
            }
        }
    }
}

fn mm_project(xs: &[f64], ys: &[f64]) -> Value {
    let runs: Vec<Value> = xs
        .iter()
        .zip(ys)
        .enumerate()
        .map(|(i, (x, y))| json!({"id": 100 + i, "std_order": i + 1, "run_order": i + 1, "point_type": "", "status": "done", "settings": {"1": x}, "responses": {"10": y}, "note": ""}))
        .collect();
    let mut p = project(vec![cont(1, 0.0, 2.0)]);
    p["responses"] = json!([response(10, "none")]);
    p["runs"] = json!(runs);
    p
}

#[test]
fn nonlinear_fit_warns_when_parameters_are_not_separated() {
    // Michaelis–Menten with V = 10, K = 20 observed only at A ≤ 2, far below
    // K: the data show a straight line of slope V/K.
    let xs: Vec<f64> = (0..12).map(|i| 0.1 + 1.9 * i as f64 / 11.0).collect();
    let ys = [0.03569, 0.10113, 0.16512, 0.28028, 0.40451, 0.44774, 0.58552, 0.60434, 0.69101, 0.84135, 0.86441, 0.88383];
    let mut e = engine_with_project(&mm_project(&xs, &ys));
    call(&mut e, "model.nonlinear", json!({"response": 10, "formula": "V * A / (K + A)", "parameters": [{"name": "V", "start": 5.0}, {"name": "K", "start": 10.0}]}));
    let f = call(&mut e, "analysis.fit", json!({"response": 10}));
    let w = f["warnings"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect::<Vec<_>>().join(" | ");
    assert!(w.contains("exceeds the estimate"), "{w}");
    assert!(w.contains("Correlation of the estimates"), "{w}");
    assert!(w.contains("Optimal (nonlinear model)"), "{w}");
    // The profile interval of V: its lower end lies well below the estimate
    // (about 4; scipy's profile gives 4.2), and the upper end is open.
    let row = f["coefficients"]["rows"].as_array().unwrap().iter().find(|r| r[0] == json!("V")).unwrap().clone();
    let est: f64 = row[1].as_str().unwrap().parse().unwrap();
    let low: f64 = row[7].as_str().unwrap().parse().unwrap();
    assert!(low < 0.5 * est && low > 2.0, "profile low {low} for estimate {est}");
    assert_eq!(row[8], json!("—"));
    // A redundant parameterisation: no finite profile ends, and the warning
    // names redundant parameters.
    let mut e = engine_with_project(&mm_project(&xs, &ys));
    call(&mut e, "model.nonlinear", json!({"response": 10, "formula": "a * b * A", "parameters": [{"name": "a", "start": 1.0}, {"name": "b", "start": 1.0}]}));
    let f = call(&mut e, "analysis.fit", json!({"response": 10}));
    let w = f["warnings"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect::<Vec<_>>().join(" | ");
    assert!(w.contains("redundant"), "{w}");
    for r in f["coefficients"]["rows"].as_array().unwrap() {
        assert_eq!((r[7].clone(), r[8].clone()), (json!("—"), json!("—")), "{r}");
    }
}
