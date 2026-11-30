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

/// Continuous factors with NaN or infinite bounds are rejected.
#[test]
fn non_finite_continuous_bounds_are_rejected() {
    for (lo, hi) in [(f64::NAN, 1.0), (0.0, f64::NAN), (0.0, f64::INFINITY), (f64::NEG_INFINITY, 1.0)] {
        let mut p: sdoe::project::Project = serde_json::from_value(project(vec![cont(1, 0.0, 1.0), cont(2, 0.0, 1.0)])).unwrap();
        p.factors[0].kind = sdoe::project::FactorKind::Continuous { low: lo, high: hi };
        let r = sdoe::design::generate(&p, "full_factorial", &serde_json::Map::new());
        assert!(r.is_err(), "bounds {lo}, {hi} accepted");
    }
}

/// Mixture components with a negative low bound, a high bound above the total, or bounds that cannot sum to the total are rejected.
#[test]
fn mixture_bounds_are_validated() {
    let bad = [
        vec![mix(1, -0.1, 1.0), mix(2, 0.0, 1.0)],
        vec![mix(1, 0.0, 1.5), mix(2, 0.0, 1.0)],
        vec![mix(1, 0.0, 0.3), mix(2, 0.0, 0.3), mix(3, 0.0, 0.3)],
        vec![mix(1, 0.6, 0.9), mix(2, 0.5, 0.9)],
    ];
    for fs in bad {
        let err = preview(fs.clone(), "simplex_lattice", json!({})).expect_err(&format!("accepted {fs:?}"));
        assert!(!err.is_empty());
    }
    assert!(preview(vec![mix(1, 0.0, 1.0), mix(2, 0.0, 1.0)], "simplex_lattice", json!({})).is_ok());
}

/// The Taguchi `levels` option accepts only 2 and 3 and names the supported values in its error.
#[test]
fn taguchi_levels_option_is_parsed_strictly() {
    for bad in ["abc", "7", "1", "0", ""] {
        let fs = vec![cont(1, 0.0, 1.0), cont(2, 0.0, 1.0), cont(3, 0.0, 1.0)];
        let err = preview(fs, "taguchi", json!({"levels": bad})).expect_err(&format!("levels {bad:?} accepted"));
        assert!(err.contains("2 or 3"), "{err}");
    }
    for good in [json!("2"), json!(3)] {
        let fs = vec![cont(1, 0.0, 1.0), cont(2, 0.0, 1.0), cont(3, 0.0, 1.0)];
        preview(fs, "taguchi", json!({"levels": good})).unwrap();
    }
}

/// A discrete factor with a repeated level counts its distinct levels, so levels [1, 1, 2] fit the 4-run array and the two levels are balanced.
#[test]
fn taguchi_counts_distinct_discrete_levels() {
    // Project files with duplicate levels are rejected on load, so the
    // project is built directly to check the generator on its own.
    let fs = vec![cont(1, 0.0, 1.0), cont(2, 0.0, 1.0), disc(3, &[1.0, 1.0, 2.0])];
    let p: sdoe::project::Project = serde_json::from_value(project(fs)).unwrap();
    let g = sdoe::design::generate(&p, "taguchi", &serde_json::Map::new()).unwrap();
    assert_eq!(g.runs.len(), 4);
    let values: Vec<f64> = g.runs.iter().map(|r| match p.decode(2, r.coded[2].unwrap()) { sdoe::project::Value::Num(x) => x, other => panic!("{other:?}") }).collect();
    assert_eq!(values.iter().filter(|&&v| v == 1.0).count(), 2, "{values:?}");
    assert_eq!(values.iter().filter(|&&v| v == 2.0).count(), 2, "{values:?}");
}

/// The defining relation is listed with the words that have the fewest factors first, whatever the length of the factor symbols.
#[test]
fn defining_relation_is_sorted_by_number_of_factors() {
    let mut fs = vec![cont(1, 0.0, 1.0), cont(2, 0.0, 1.0), cont(3, 0.0, 1.0), cont(4, 0.0, 1.0), cont(5, 0.0, 1.0), cont(6, 0.0, 1.0)];
    fs[4]["symbol"] = json!("EEEE");
    fs[5]["symbol"] = json!("FFFF");
    let r = preview(fs, "fractional_factorial", json!({"generators": "EEEE=A*B*C, FFFF=A*B*C*D"})).unwrap();
    let notes: Vec<&str> = r["notes"].as_array().unwrap().iter().map(|n| n.as_str().unwrap()).collect();
    let line = notes.iter().find(|n| n.starts_with("Defining relation")).unwrap_or_else(|| panic!("{notes:?}"));
    let words: Vec<&str> = line.trim_start_matches("Defining relation: I = ").split(" = ").collect();
    let sizes: Vec<usize> = words.iter().map(|w| w.matches('*').count() + 1).collect();
    assert!(sizes.windows(2).all(|w| w[0] <= w[1]), "{line}: {sizes:?}");
}

/// Generators accept `*` and juxtaposition together when the symbols have one character; longer symbols need `*`.
#[test]
fn generators_mix_star_and_juxtaposition() {
    use sdoe::design::factorial::parse_generators;
    let syms: Vec<String> = "ABCDE".chars().map(String::from).collect();
    let want = parse_generators("E=A*B*C", &syms).unwrap();
    for text in ["E=AB*C", "E=A*BC", "E=ABC", "E=A*B*C"] {
        assert_eq!(parse_generators(text, &syms).unwrap(), want, "{text}");
    }
    let syms: Vec<String> = ["A", "B", "C", "AA", "D"].iter().map(|s| s.to_string()).collect();
    assert!(parse_generators("D=AA*B", &syms).is_ok());
    let err = parse_generators("D=AAB", &syms).unwrap_err();
    assert!(err.contains('*'), "{err}");
}

/// Mixture designs cross numeric process factors at -1 and +1 and categorical ones at every level, whether or not a categorical factor is present.
#[test]
fn mixture_crossing_is_consistent_for_discrete_factors() {
    let comps = || vec![mix(1, 0.0, 1.0), mix(2, 0.0, 1.0), mix(3, 0.0, 1.0)];
    let crossed = |extra: Vec<Value>| -> usize {
        let mut fs = comps();
        fs.extend(extra);
        let r = preview(fs, "simplex_lattice", json!({})).unwrap();
        let note = r["notes"].as_array().unwrap().iter().map(|n| n.as_str().unwrap()).find(|n| n.starts_with("Crossed with")).unwrap().to_string();
        note.split_whitespace().nth(2).unwrap().parse().unwrap()
    };
    assert_eq!(crossed(vec![disc(4, &[1.0, 2.0, 3.0, 4.0])]), 2);
    assert_eq!(crossed(vec![disc(4, &[1.0, 2.0, 3.0, 4.0]), cat(5, &["a", "b", "c"])]), 6);
}

/// Central composite and Box-Behnken designs do not repeat a run when discrete factors are snapped to their levels.
#[test]
fn rsm_designs_with_discrete_factors_have_no_duplicate_runs() {
    let cases: Vec<(&str, Vec<Value>, Value)> = vec![
        ("ccd", vec![cont(1, 0.0, 1.0), disc(2, &[1.0, 2.0, 3.0])], json!({"alpha": "face"})),
        ("ccd", vec![cont(1, 0.0, 1.0), disc(2, &[1.0, 2.0, 3.0])], json!({})),
        ("ccd", vec![cont(1, 0.0, 1.0), disc(2, &[1.0, 2.0, 3.0, 4.0])], json!({"alpha": "face"})),
        ("ccd", vec![disc(1, &[1.0, 2.0, 3.0]), disc(2, &[1.0, 2.0, 3.0])], json!({"alpha": "face"})),
        ("ccd", vec![cont(1, 0.0, 1.0), disc(2, &[1.0, 2.0])], json!({"alpha": "face"})),
        ("box_behnken", vec![cont(1, 0.0, 1.0), cont(2, 0.0, 1.0), disc(3, &[1.0, 2.0, 3.0])], json!({})),
        ("box_behnken", vec![cont(1, 0.0, 1.0), cont(2, 0.0, 1.0), disc(3, &[1.0, 2.0, 3.0, 4.0])], json!({})),
    ];
    for (method, fs, opts) in cases {
        match preview(fs, method, opts.clone()) {
            Ok(r) => {
                let t = rows(&r);
                let mut seen = std::collections::HashSet::new();
                for x in &t {
                    // Center points repeat on purpose; every other run must be unique.
                    if x[1] != "center" {
                        assert!(seen.insert(x[2..].to_vec()), "{method} {opts}: duplicate run {x:?} in {t:?}");
                    }
                }
            }
            Err(e) => assert!(!e.is_empty()),
        }
    }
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
