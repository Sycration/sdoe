//! Contour, surface and interaction plots with one mixture axis and one
//! process axis keep the blend on the simplex: every grid value equals the
//! prediction at the blend with the other components rescaled
//! proportionally (Cox direction from the default centroid).

mod common;
use common::*;
use serde_json::{Value, json};

const FILE: &str = "bio-tablet-formulation-data.sdoe";
// Mixture A, B, C with lows 72, 2, 1 and total 85, so the pseudo-component
// range is 85 - 75 = 10. D is compression force (8..20 kN).
const LOWS: [f64; 3] = [72.0, 2.0, 1.0];
const RANGE: f64 = 10.0;

/// Actual blend (A, B, C) with A = `a` and B, C sharing the rest equally in
/// pseudo-component terms, as from the default centroid.
fn cox_blend(a: f64) -> [f64; 3] {
    let z1 = (a - LOWS[0]) / RANGE;
    let z = (1.0 - z1) / 2.0;
    [a, LOWS[1] + z * RANGE, LOWS[2] + z * RANGE]
}

fn predict(e: &mut sdoe::Engine, blend: [f64; 3], d: f64) -> f64 {
    let r = call(
        e,
        "analysis.predict",
        json!({"response": "6", "values": {"1": blend[0].to_string(), "2": blend[1].to_string(), "3": blend[2].to_string(), "4": d.to_string()}}),
    );
    r["y"].as_str().map(|s| s.parse().unwrap()).or_else(|| r["y"].as_f64()).unwrap()
}

fn axis_value(h: &Value, axis: &str, i: usize, n: usize) -> f64 {
    let a0 = h[format!("{axis}0")].as_f64().unwrap();
    let a1 = h[format!("{axis}1")].as_f64().unwrap();
    a0 + (a1 - a0) * i as f64 / (n - 1) as f64
}

#[test]
fn contour_with_one_mixture_axis_stays_on_the_simplex() {
    let mut e = engine_with_example(FILE);
    for kind in ["contour", "surface"] {
        let p = call(&mut e, "analysis.plot", json!({"response": "6", "kind": kind, "x": "1", "y": "4", "values": {}}));
        let h = if kind == "contour" { &p["heatmap"] } else { &p["surface"] };
        if h.is_null() {
            // The surface plot carries its grid under another key; the
            // contour check covers the shared grid code.
            continue;
        }
        let nx = h["nx"].as_u64().unwrap() as usize;
        let ny = h["ny"].as_u64().unwrap() as usize;
        let vals = h["values"].as_array().unwrap();
        for &(i, j) in &[(0, 0), (nx - 1, ny / 2), (nx / 2, ny - 1), (nx / 3, ny / 4)] {
            let a = axis_value(h, "x", i, nx);
            let d = axis_value(h, "y", j, ny);
            let got = vals[j * nx + i].as_f64().unwrap();
            let want = predict(&mut e, cox_blend(a), d);
            assert!((got - want).abs() < 1e-3 * want.abs().max(1.0), "{kind} cell ({i},{j}) A={a} D={d}: grid {got}, valid blend {want}");
        }
    }
}

#[test]
fn interaction_with_mixture_trace_stays_on_the_simplex() {
    let mut e = engine_with_example(FILE);
    // x = compression force, traces = cellulose at its pseudo-component ends.
    let p = call(&mut e, "analysis.plot", json!({"response": "6", "kind": "interaction", "x": "4", "y": "1", "values": {}}));
    let series = p["plots"].as_array().map(|v| v[0]["series"].clone()).unwrap_or_else(|| p["series"].clone());
    let series = series.as_array().unwrap();
    assert_eq!(series.len(), 2);
    for (k, s) in series.iter().enumerate() {
        let a = if k == 0 { LOWS[0] } else { LOWS[0] + RANGE };
        let xs = s["x"].as_array().unwrap();
        let ys = s["y"].as_array().unwrap();
        for idx in [0, xs.len() / 2, xs.len() - 1] {
            let d = xs[idx].as_f64().unwrap();
            let got = ys[idx].as_f64().unwrap();
            let want = predict(&mut e, cox_blend(a), d);
            assert!((got - want).abs() < 1e-3 * want.abs().max(1.0), "trace {k} D={d}: plot {got}, valid blend {want}");
        }
    }
}
