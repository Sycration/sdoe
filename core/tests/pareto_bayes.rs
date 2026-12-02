//! Pareto fronts against a front known in closed form, the expected
//! improvement against numerical integration, and Bayesian optimisation of a
//! known function.

mod common;
use common::*;
use serde_json::{Value, json};

fn resp(id: u64, name: &str, goal: &str) -> Value {
    json!({"id": id, "name": name, "units": "", "goal": goal, "lower": null, "target": null, "upper": null, "weight": 1.0, "importance": 3.0})
}

/// Runs on a 3 x 3 grid in A and B (coded = actual on [-1, 1]) with the
/// responses given by `f`.
fn grid_project(responses: Vec<Value>, f: &dyn Fn(f64, f64) -> Vec<f64>) -> Value {
    let ids: Vec<u64> = responses.iter().map(|r| r["id"].as_u64().unwrap()).collect();
    let mut runs = Vec::new();
    let mut k = 0;
    for a in [-1.0, 0.0, 1.0] {
        for b in [-1.0, 0.0, 1.0] {
            let ys = f(a, b);
            let mut rv = serde_json::Map::new();
            for (id, y) in ids.iter().zip(&ys) {
                rv.insert(id.to_string(), json!(y));
            }
            runs.push(json!({"id": 100 + k, "std_order": k + 1, "run_order": k + 1, "point_type": "", "status": "done", "settings": {"1": a, "2": b}, "responses": rv, "note": ""}));
            k += 1;
        }
    }
    let mut p = project(vec![cont(1, -1.0, 1.0), cont(2, -1.0, 1.0)]);
    p["responses"] = json!(responses);
    p["runs"] = json!(runs);
    p
}

fn num(v: &Value) -> f64 {
    v.as_str().unwrap().parse().unwrap()
}

#[test]
fn pareto_front_of_a_linear_trade_off() {
    // Maximise Y1 = A, minimise Y2 = A + B: the front is B = -1, A free,
    // with Y2 = Y1 - 1.
    let p = grid_project(vec![resp(10, "Y1", "maximize"), resp(11, "Y2", "minimize")], &|a, b| vec![a, a + b]);
    let mut e = engine_with_project(&p);
    call(&mut e, "model.set", json!({"response": 10, "formula": "A + B"}));
    call(&mut e, "model.set", json!({"response": 11, "formula": "A + B"}));
    let r = call(&mut e, "optimize.pareto", json!({"candidates": 1500, "refine": 15}));
    let rows = r["table"]["rows"].as_array().unwrap();
    assert!(rows.len() >= 10, "{} points on the front", rows.len());
    let cols: Vec<&str> = r["table"]["columns"].as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect();
    let ia = cols.iter().position(|c| *c == "F1").unwrap();
    let ib = cols.iter().position(|c| *c == "F2").unwrap();
    let (iy1, iy2) = (cols.iter().position(|c| *c == "Y1").unwrap(), cols.iter().position(|c| *c == "Y2").unwrap());
    let mut a_seen = Vec::new();
    for row in rows {
        let (a, b, y1, y2) = (num(&row[ia]), num(&row[ib]), num(&row[iy1]), num(&row[iy2]));
        assert!(b < -0.97, "front point with B = {b}");
        assert!((y2 - (y1 - 1.0)).abs() < 0.03, "Y2 {y2} vs Y1 - 1 = {}", y1 - 1.0);
        a_seen.push(a);
    }
    let (lo, hi) = (a_seen.iter().cloned().fold(f64::INFINITY, f64::min), a_seen.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
    assert!(lo < -0.8 && hi > 0.8, "the front covers A from {lo} to {hi}");
    // The plot holds every evaluated setting and the front.
    let s = r["plot"]["series"].as_array().unwrap();
    assert_eq!(s[2]["x"].as_array().unwrap().len(), rows.len());
    // Errors.
    call(&mut e, "sheet.set", json!({"sheet": "responses", "row": 1, "col": 2, "text": "None"}));
    assert!(call_err(&mut e, "optimize.pareto", json!({})).contains("at least two responses"));
}

#[test]
fn expected_improvement_matches_integration() {
    for &(mu, sd, best, max) in &[(1.0, 0.5, 1.2, true), (0.3, 2.0, -1.0, true), (2.0, 0.7, 1.5, false), (5.0, 0.0, 4.0, true)] {
        let ei = sdoe::optimize::expected_improvement(mu, sd, best, max, 0.0);
        let mut num = 0.0;
        if sd > 0.0 {
            // ∫ max(gain, 0) φ over ±12 sd, trapezoid rule.
            let n = 200_000;
            let h = 24.0 * sd / n as f64;
            for i in 0..=n {
                let y = mu - 12.0 * sd + i as f64 * h;
                let gain = if max { y - best } else { best - y };
                let dens = (-0.5 * ((y - mu) / sd).powi(2)).exp() / (sd * (2.0 * std::f64::consts::PI).sqrt());
                let w = if i == 0 || i == n { 0.5 } else { 1.0 };
                num += w * gain.max(0.0) * dens * h;
            }
        } else {
            num = if max { (mu - best).max(0.0) } else { (best - mu).max(0.0) };
        }
        assert!((ei - num).abs() < 1e-7, "EI({mu}, {sd}, {best}, {max}) = {ei}, integral {num}");
    }
}

#[test]
fn bayesian_optimisation_finds_the_maximum() {
    let f = |a: f64, b: f64| -(a - 0.3).powi(2) - (b + 0.5).powi(2);
    let p = grid_project(vec![resp(10, "Y", "maximize")], &|a, b| vec![f(a, b)]);
    let mut e = engine_with_project(&p);
    call(&mut e, "model.set", json!({"response": 10, "formula": "A + B"}));
    // A batch of three distinct runs.
    let b = call(&mut e, "design.bayes", json!({"response": 10, "runs": 3}));
    let vals = b["values"].as_array().unwrap();
    assert_eq!(vals.len(), 3);
    let pts: Vec<(f64, f64)> = vals.iter().map(|v| (num(&v["1"]), num(&v["2"]))).collect();
    for i in 0..3 {
        for j in (i + 1)..3 {
            assert!((pts[i].0 - pts[j].0).abs() + (pts[i].1 - pts[j].1).abs() > 0.05, "{pts:?}");
        }
    }
    // Sequential: propose, run, repeat.
    let mut best = f64::NEG_INFINITY;
    for _ in 0..6 {
        let b = call(&mut e, "design.bayes", json!({"response": 10}));
        let v = &b["values"][0];
        let (a, bb) = (num(&v["1"]), num(&v["2"]));
        let row = call(&mut e, "design.add_run", json!({"values": {"1": a.to_string(), "2": bb.to_string()}, "type": "bayes"}))["row"].as_u64().unwrap();
        let y = f(a, bb);
        best = best.max(y);
        let col = call(&mut e, "sheet.get", json!({"sheet": "runs"}))["columns"].as_array().unwrap().iter().position(|c| c["title"].as_str().is_some_and(|t| t.starts_with('Y'))).unwrap();
        call(&mut e, "sheet.set", json!({"sheet": "runs", "row": row, "col": col, "text": format!("{y:.10}")}));
        call(&mut e, "sheet.set", json!({"sheet": "runs", "row": row, "col": 3, "text": "Done"}));
    }
    assert!(best > -0.01, "best after 6 proposals: {best}");
    // A response without a goal of Maximize or Minimize.
    call(&mut e, "sheet.set", json!({"sheet": "responses", "row": 0, "col": 2, "text": "Target"}));
    assert!(call_err(&mut e, "design.bayes", json!({"response": 10})).contains("Maximize or Minimize"));
}
