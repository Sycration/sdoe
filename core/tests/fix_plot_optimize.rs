mod common;
use common::*;
use sdoe::plot::{Axis, Heatmap, Plot, contours, data_axis, nice_axis, surface_3d};
use serde_json::{Value, json};
use std::sync::mpsc;
use std::time::Duration;

/// Runs `f` on another thread and panics when it does not finish in 10 s.
fn finishes<T: Send + 'static>(what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| panic!("{what}: no result within 10 s"))
}

fn check_axis(a: &Axis, what: &str) {
    assert!(a.ticks.len() <= 1000, "{what}: {} ticks", a.ticks.len());
    assert!(a.ticks.iter().all(|t| t.v.is_finite()), "{what}: non-finite tick");
}

#[test]
fn nice_axis_finishes_for_huge_bounds() {
    for (lo, hi) in [(0.0, 1e308), (-1e308, 0.0), (-1e308, 1e308), (1e308, 1.7e308), (-1.7e308, 1.7e308)] {
        for expand in [false, true] {
            let a = finishes("nice_axis", move || nice_axis(lo, hi, 6, expand));
            check_axis(&a, &format!("nice_axis({lo}, {hi}, expand {expand})"));
            assert!(!a.ticks.is_empty());
        }
    }
}

#[test]
fn data_axis_finishes_for_degenerate_data() {
    for data in [vec![1e308], vec![-1e308, 1e308], vec![f64::NAN, f64::NAN], vec![3.0], vec![f64::MAX, -f64::MAX], vec![]] {
        let d = data.clone();
        let a = finishes("data_axis", move || data_axis(&d, 6));
        check_axis(&a, &format!("data_axis({data:?})"));
        assert!(a.min.is_finite() && a.max.is_finite());
    }
}

fn segs(s: &sdoe::plot::Series) -> Vec<[(f64, f64); 2]> {
    let mut out: Vec<[(f64, f64); 2]> = (0..s.x.len() / 2)
        .map(|k| {
            let (a, b) = ((s.x[2 * k], s.y[2 * k]), (s.x[2 * k + 1], s.y[2 * k + 1]));
            if a <= b { [a, b] } else { [b, a] }
        })
        .collect();
    out.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap());
    out
}

fn assert_segs(got: Vec<[(f64, f64); 2]>, want: Vec<[(f64, f64); 2]>) {
    assert_eq!(got.len(), want.len(), "{got:?}");
    for (g, w) in got.iter().zip(&want) {
        for k in 0..2 {
            assert!((g[k].0 - w[k].0).abs() < 1e-9 && (g[k].1 - w[k].1).abs() < 1e-9, "{got:?} vs {want:?}");
        }
    }
}

#[test]
fn contour_saddle_connects_the_correct_corners() {
    let (xs, ys) = ([0.0, 1.0], [0.0, 1.0]);
    let grid = vec![vec![0.0, 1.0], vec![1.0, 0.0]];
    let (s, _) = contours(&xs, &ys, &grid, &[0.9, 0.1]);
    // Level 0.9: the centre (0.5) is low, so the two high corners are cut off.
    assert_segs(segs(&s[0]), vec![[(0.0, 0.9), (0.1, 1.0)], [(0.9, 0.0), (1.0, 0.1)]]);
    // Level 0.1: the centre is high, so the two low corners are cut off.
    assert_segs(segs(&s[1]), vec![[(0.0, 0.1), (0.1, 0.0)], [(0.9, 1.0), (1.0, 0.9)]]);
}

#[test]
fn all_nan_grid_has_default_value_range() {
    let grid = vec![vec![f64::NAN; 3]; 3];
    let xs = [0.0, 1.0, 2.0];
    let p = surface_3d(&xs, &xs, &grid, 30.0, 30.0, ("x", "y", "z"));
    assert_eq!(p.value_range, Some((0.0, 1.0)));
    assert_eq!(sdoe::plot::finite_range(&[f64::NAN, f64::INFINITY]), (0.0, 1.0));
    assert_eq!(sdoe::plot::finite_range(&[2.0, f64::NAN, 5.0]), (2.0, 5.0));
}

#[test]
fn report_heatmap_cells_are_centred_on_the_nodes() {
    let p = Plot {
        kind: "xy",
        x: Axis { min: 0.0, max: 1.0, ..Default::default() },
        y: Axis { min: 0.0, max: 1.0, ..Default::default() },
        heatmap: Some(Heatmap { nx: 3, ny: 1, x0: 0.0, x1: 1.0, y0: 0.0, y1: 1.0, values: vec![0.0, 0.5, 1.0], vmin: 0.0, vmax: 1.0, ..Default::default() }),
        ..Default::default()
    };
    let svg = sdoe::report::svg(&p, 400.0, 300.0);
    let rects: Vec<(f64, f64)> = svg
        .split("<rect ")
        .skip(1)
        .filter(|r| !r.contains("fill=\"none\""))
        .filter_map(|r| {
            let x = r.split("x=\"").nth(1)?.split('"').next()?.parse().ok()?;
            let w = r.split("width=\"").nth(1)?.split('"').next()?.parse().ok()?;
            Some((x, w))
        })
        .collect();
    // The plot is 320 wide with nodes at 64, 224 and 384 (cells 160 wide).
    // The edge cells are clipped to the plot (80 wide plus the 0.5 overlap)
    // and the middle cell is centred on its node.
    assert_eq!(rects.len(), 3, "{svg}");
    assert!((rects[0].0 - 64.0).abs() < 0.2 && (rects[0].1 - 80.5).abs() < 0.2, "{rects:?}");
    assert!((rects[1].0 - 144.0).abs() < 0.2 && (rects[1].1 - 160.5).abs() < 0.2, "{rects:?}");
}

fn y_project(goal: &str, lower: Value, target: Value, upper: Value) -> Value {
    let mut p = project(vec![cont(1, 0.0, 10.0)]);
    p["responses"] = json!([{"id": 5, "name": "Yield", "units": "", "goal": goal, "lower": lower, "target": target, "upper": upper, "weight": 1.0, "importance": 3.0}]);
    let runs: Vec<Value> = [(0.0, 1.0), (5.0, 2.0), (5.0, 2.1), (10.0, 3.0)]
        .into_iter()
        .enumerate()
        .map(|(i, (x, y))| json!({"id": 10 + i, "std_order": i + 1, "run_order": i + 1, "point_type": "factorial", "status": "done", "settings": {"1": x}, "responses": {"5": y}, "note": ""}))
        .collect();
    p["runs"] = json!(runs);
    p
}

#[test]
fn defaulted_limits_that_conflict_are_rejected_with_the_response_name() {
    // Lower 1000 with the default upper (observed maximum 3).
    let mut e = engine_with_project(&y_project("maximize", json!(1000.0), json!(null), json!(null)));
    let err = call_err(&mut e, "optimize.run", json!({}));
    assert!(err.contains("Yield") && err.contains("lower"), "{err}");
    // Target 50 with default limits 1 to 3.
    let mut e = engine_with_project(&y_project("target", json!(null), json!(50.0), json!(null)));
    let err = call_err(&mut e, "optimize.run", json!({}));
    assert!(err.contains("Yield") && err.contains("target"), "{err}");
    // Consistent limits still run.
    let mut e = engine_with_project(&y_project("maximize", json!(1.0), json!(null), json!(null)));
    call(&mut e, "optimize.run", json!({}));
}

#[test]
fn missing_models_are_named_in_the_error() {
    let mut p = y_project("maximize", json!(null), json!(null), json!(null));
    p["runs"] = json!([]);
    let mut e = engine_with_project(&p);
    let err = call_err(&mut e, "optimize.run", json!({}));
    assert!(err.contains("model") && !err.contains("set a goal"), "{err}");
}

#[test]
fn fixed_discrete_value_must_be_a_level() {
    let mut e = engine_with_example("field-ml-hyperparameter-grid-data.sdoe");
    let list = call(&mut e, "factors.list", json!({}));
    let f = list.as_array().unwrap().iter().find(|f| f["id"] == json!("2")).unwrap().clone();
    let name = f["name"].as_str().unwrap().to_string();
    let err = call_err(&mut e, "optimize.run", json!({"fixed": {"2": "100"}}));
    assert!(err.contains(&name) && err.contains("32") && err.contains("128"), "{err}");
    // A level still works.
    call(&mut e, "optimize.run", json!({"fixed": {"2": "128"}}));
}
