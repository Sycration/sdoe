//! Design generators return errors instead of aborting, hanging or wrapping
//! around for very large requests; optimal designs handle block factors;
//! the reported I-criterion value is exact for box regions.

mod common;
use common::*;
use serde_json::{Value, json};

/// Factor with an explicit symbol (the helpers in `common` run out of
/// letters after 26 factors).
fn named(id: u64, symbol: &str, kind: Value) -> Value {
    json!({"id": id, "symbol": symbol, "name": format!("F{id}"), "units": "", "kind": kind, "role": "controlled"})
}

fn conts(n: u64) -> Vec<Value> {
    (1..=n).map(|i| named(i, &format!("X{i}"), json!({"type": "continuous", "low": -1.0, "high": 1.0}))).collect()
}

fn letters(n: u64) -> Vec<Value> {
    (1..=n).map(|i| cont(i, -1.0, 1.0)).collect()
}

fn preview_err(p: &Value, method: &str, options: Value) -> String {
    let mut e = engine_with_project(p);
    call_err(&mut e, "design.preview", json!({"method": method, "options": options}))
}

isolated_test!(fractional_with_generator_and_26_factors_errors, 60, 2048, {
    let err = preview_err(&project(letters(26)), "fractional_factorial", json!({"generators": "Z=ABC"}));
    assert!(err.contains("more than 100000"), "{err}");
});

isolated_test!(fractional_with_huge_run_count_errors, 60, 2048, {
    let err = preview_err(&project(letters(25)), "fractional_factorial", json!({"runs": "1048576"}));
    assert!(err.contains("more than 100000") || err.contains("run count"), "{err}");
});

isolated_test!(ccd_with_many_categorical_factors_errors, 60, 2048, {
    let mut f = conts(3);
    for i in 4..=21 {
        f.push(named(i, &format!("C{i}"), json!({"type": "categorical", "levels": ["a", "b"]})));
    }
    let err = preview_err(&project(f.clone()), "ccd", json!({}));
    assert!(err.contains("more than 100000"), "{err}");
    let err = preview_err(&project(f), "box_behnken", json!({}));
    assert!(err.contains("more than 100000"), "{err}");
});

isolated_test!(ccd_with_70_factors_does_not_wrap, 120, 2048, {
    // 2^70 runs: the old code wrapped the shift and returned 64 factorial runs.
    let err = preview_err(&project(conts(70)), "ccd", json!({}));
    assert!(err.contains("more than 100000"), "{err}");
    let err = preview_err(&project(conts(25)), "ccd", json!({"fraction": "full"}));
    assert!(err.contains("more than 100000"), "{err}");
});

isolated_test!(mixture_crossed_with_many_process_factors_errors, 60, 2048, {
    for (q, k) in [(3u64, 25u64), (2, 70), (3, 64)] {
        let mut f: Vec<Value> = (1..=q).map(|i| named(i, &format!("M{i}"), json!({"type": "mixture", "low": 0.0, "high": 1.0}))).collect();
        f.extend((q + 1..=q + k).map(|i| named(i, &format!("P{i}"), json!({"type": "continuous", "low": 0.0, "high": 1.0}))));
        let err = preview_err(&project(f), "simplex_lattice", json!({}));
        assert!(err.contains("more than 100000"), "q={q} k={k}: {err}");
    }
});

isolated_test!(resolution_three_search_is_fast_for_25_to_28_factors, 120, 2048, {
    for k in 25..=28u64 {
        let t = std::time::Instant::now();
        let mut e = engine_with_project(&project(conts(k)));
        let g = call(&mut e, "design.preview", json!({"method": "fractional_factorial", "options": {"resolution": 3}}));
        assert!(t.elapsed().as_secs_f64() < 20.0, "k={k} took {:?}", t.elapsed());
        assert_eq!(g["table"]["rows"].as_array().map(|r| r.len()), Some(32), "k={k}");
    }
});

#[test]
fn optimal_design_with_block_factor() {
    let mut f = letters(2);
    f.push(json!({"id": 3, "symbol": "C", "name": "Day", "units": "", "kind": {"type": "categorical", "levels": ["1", "2"]}, "role": "block"}));
    let mut e = engine_with_project(&project(f));
    for model in ["linear", "interactions", "quadratic"] {
        let g = call(&mut e, "design.preview", json!({"method": "optimal", "options": {"model": model, "runs": 14}}));
        let notes = g["notes"].to_string();
        assert!(notes.contains("Block factors (Day)"), "{model}: {notes}");
    }
}

/// Average prediction variance of a design over [-1, 1]^2 for the full
/// quadratic model, from the exact moments of the uniform distribution.
fn exact_i_value(points: &[(f64, f64)]) -> f64 {
    use sdoe::linalg::{Mat, inverse_spd};
    let f = |a: f64, b: f64| vec![1.0, a, b, a * b, a * a, b * b];
    let mut m = Mat::zeros(6, 6);
    for &(a, b) in points {
        let r = f(a, b);
        for i in 0..6 {
            for j in 0..6 {
                m[(i, j)] += r[i] * r[j];
            }
        }
    }
    // E[x^s] = 1/(s+1) for even s. Powers per column: (a, b).
    let pw = [(0, 0), (1, 0), (0, 1), (1, 1), (2, 0), (0, 2)];
    let mom = |s: u32| if s % 2 == 0 { 1.0 / (s + 1) as f64 } else { 0.0 };
    let mut w = Mat::zeros(6, 6);
    for i in 0..6 {
        for j in 0..6 {
            w[(i, j)] = mom(pw[i].0 + pw[j].0) * mom(pw[i].1 + pw[j].1);
        }
    }
    w.matmul(&inverse_spd(&m).unwrap()).trace()
}

#[test]
fn reported_i_value_is_exact_for_box_regions() {
    let mut e = engine_with_project(&project(letters(2)));
    let g = call(&mut e, "design.preview", json!({"method": "optimal", "options": {"model": "quadratic", "runs": 9, "criterion": "I"}}));
    let notes = g["notes"].to_string();
    let reported: f64 = notes
        .split("average prediction variance ")
        .nth(1)
        .and_then(|s| s.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == 'e' || c == '-')).next())
        .and_then(|s| s.trim_end_matches('.').parse().ok())
        .unwrap_or_else(|| panic!("no I value in {notes}"));
    // Table columns: run, point type, then the factors.
    let rows = g["table"]["rows"].as_array().expect("design rows");
    let cell = |r: &Value, i: usize| -> f64 { r[i].as_str().unwrap().parse().unwrap() };
    let points: Vec<(f64, f64)> = rows.iter().map(|r| (cell(r, 2), cell(r, 3))).collect();
    assert_eq!(points.len(), 9);
    let exact = exact_i_value(&points);
    assert!(((reported - exact) / exact).abs() < 1e-3, "reported {reported}, exact {exact}");
}

#[test]
fn conditional_options_carry_their_condition() {
    let mut e = engine_with_project(&project(letters(3)));
    let methods = call(&mut e, "design.methods", json!({}));
    let opt = |method: &str, key: &str| -> Value {
        let m = methods.as_array().unwrap().iter().find(|m| m["id"] == json!(method)).unwrap();
        m["options"].as_array().unwrap().iter().find(|o| o["key"] == json!(key)).unwrap().clone()
    };
    assert_eq!(opt("optimal", "formula")["when"], json!({"key": "model", "value": "custom"}));
    assert_eq!(opt("fractional_factorial", "resolution")["when"], json!({"key": "runs", "value": "auto"}));
    assert!(opt("optimal", "runs").get("when").is_none());
}
