mod common;
use common::*;
use serde_json::{Value, json};

fn preview(factors: Vec<Value>, method: &str, options: Value) -> Result<Value, String> {
    let mut e = engine_with_project(&project(factors));
    let out = reply(&mut e, "design.preview", json!({"method": method, "options": options}));
    if out["ok"] == json!(true) { Ok(out["result"].clone()) } else { Err(out["error"].as_str().unwrap().to_string()) }
}

fn rows(r: &Value) -> Vec<Vec<String>> {
    r["table"]["rows"].as_array().unwrap().iter().map(|x| x.as_array().unwrap().iter().map(|c| c.as_str().unwrap().to_string()).collect()).collect()
}

/// A definitive screening design with a two-level categorical factor is rejected, because the main effects would not be orthogonal.
#[test]
fn dsd_rejects_two_level_categorical_factor() {
    let fs = vec![cont(1, 0.0, 1.0), cont(2, 0.0, 1.0), cont(3, 0.0, 1.0), cat(4, &["a", "b"])];
    let err = preview(fs, "dsd", json!({})).expect_err("categorical factor accepted");
    assert!(err.contains("categorical"), "{err}");
}

/// A definitive screening design with a two-level discrete factor is rejected, because it has no centre level.
#[test]
fn dsd_rejects_two_level_discrete_factor() {
    let fs = vec![cont(1, 0.0, 1.0), cont(2, 0.0, 1.0), cont(3, 0.0, 1.0), disc(4, &[1.0, 2.0])];
    let err = preview(fs, "dsd", json!({})).expect_err("two-level discrete factor accepted");
    assert!(err.contains("discrete"), "{err}");
}

/// A three-level discrete factor keeps the design orthogonal and keeps the centre run.
#[test]
fn dsd_with_three_level_discrete_is_orthogonal_with_center() {
    let fs = vec![cont(1, 0.0, 1.0), cont(2, 0.0, 1.0), cont(3, 0.0, 1.0), disc(4, &[1.0, 2.0, 3.0])];
    let r = preview(fs, "dsd", json!({})).unwrap();
    assert_eq!(r["runs"], json!(9));
    let t = rows(&r);
    assert!(t.iter().any(|x| x[1] == "center"), "{t:?}");
    let cols: Vec<Vec<f64>> = (2..6)
        .map(|j| t.iter().map(|x| x[j].parse::<f64>().unwrap()).collect::<Vec<f64>>())
        .map(|c| {
            let m = c.iter().sum::<f64>() / c.len() as f64;
            c.iter().map(|x| x - m).collect()
        })
        .collect();
    for a in 0..4 {
        for b in a + 1..4 {
            let dot: f64 = cols[a].iter().zip(&cols[b]).map(|(x, y)| x * y).sum();
            assert!(dot.abs() < 1e-9, "columns {a},{b}: {dot}");
        }
    }
}

/// The full-factorial model has squared terms only for numeric factors with 3 or more levels in the design.
#[test]
fn full_factorial_model_squares_only_factors_with_three_levels() {
    let fs = vec![cont(1, 0.0, 1.0), cont(2, 0.0, 1.0), cat(3, &["a", "b", "c"])];
    let r = preview(fs, "full_factorial", json!({})).unwrap();
    let m = r["model"].to_string();
    assert!(!m.contains("^2"), "unestimable squared terms in {m}");
    let fs = vec![cont(1, 0.0, 1.0), cont(2, 0.0, 1.0), disc(3, &[1.0, 2.0, 3.0])];
    let r = preview(fs, "full_factorial", json!({})).unwrap();
    let m = r["model"].to_string();
    assert!(!m.contains("A^2") && !m.contains("B^2") && m.contains("C^2"), "wrong squared terms in {m}");
    let r = preview(vec![cont(1, 0.0, 1.0), cont(2, 0.0, 1.0)], "full_factorial", json!({"levels": 3})).unwrap();
    let m = r["model"].to_string();
    assert!(m.contains("A^2") && m.contains("B^2"), "no squared terms in {m}");
}

/// The run counts of the definitive screening designs for 3 to 12 factors follow 2m + 1, with m the order of the conference matrix.
#[test]
fn dsd_run_counts_for_3_to_12_factors() {
    let expected = [9, 9, 13, 13, 17, 17, 25, 25, 25, 25];
    for (i, want) in expected.iter().enumerate() {
        let k = i + 3;
        let fs: Vec<Value> = (1..=k as u64).map(|id| cont(id, 0.0, 1.0)).collect();
        let r = preview(fs, "dsd", json!({})).unwrap();
        assert_eq!(r["runs"], json!(want), "k = {k}");
    }
}
