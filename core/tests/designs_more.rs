//! Space-filling designs (Sobol and Halton sequences and the centred L2
//! discrepancy against scipy, uniform and fast flexible filling designs),
//! orthogonal and covering arrays, variance-component designs, Bayesian
//! D-optimal designs and the design recommendations.

mod common;
use common::*;
use sdoe::Engine;
use sdoe::design::filling;
use serde_json::{Value, json};

fn scipy() -> bool {
    let ok = std::process::Command::new("python3").args(["-c", "import scipy.stats.qmc"]).output().is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("python3 with scipy not found; scipy comparisons skipped");
    }
    ok
}

fn python(code: &str) -> Vec<Vec<f64>> {
    let out = std::process::Command::new("python3").args(["-c", code]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).lines().map(|l| l.split_whitespace().map(|x| x.parse().unwrap()).collect()).collect()
}

#[test]
fn sequences_and_discrepancy_agree_with_scipy() {
    if !scipy() {
        return;
    }
    for (d, n, skip) in [(5, 64, 0), (12, 37, 5), (40, 16, 0)] {
        let ours = filling::sobol(n, d, skip).unwrap();
        let theirs = python(&format!(
            "from scipy.stats import qmc\nimport numpy as np\ns = qmc.Sobol({d}, scramble=False)\nif {skip}: s.fast_forward({skip})\nnp.savetxt(__import__('sys').stdout, s.random({n}), fmt='%.17g')"
        ));
        assert_eq!(ours, theirs, "Sobol d={d} n={n} skip={skip}");
        let ours = filling::halton(n, d.min(10), skip);
        let theirs = python(&format!(
            "from scipy.stats import qmc\nimport numpy as np\nh = qmc.Halton({}, scramble=False)\nif {skip}: h.fast_forward({skip})\nnp.savetxt(__import__('sys').stdout, h.random({n}), fmt='%.17g')",
            d.min(10)
        ));
        for (a, b) in ours.iter().zip(&theirs) {
            for (x, y) in a.iter().zip(b) {
                assert!((x - y).abs() < 1e-15, "Halton {x} {y}");
            }
        }
        let cd = filling::centred_l2(&ours);
        let want = python(&format!(
            "from scipy.stats import qmc\nimport numpy as np\nh = qmc.Halton({}, scramble=False)\nif {skip}: h.fast_forward({skip})\nprint(repr(qmc.discrepancy(h.random({n}), method='CD')))",
            d.min(10)
        ))[0][0];
        assert!((cd - want).abs() <= 1e-12 * want.abs(), "CD {cd} {want}");
    }
}

/// Coded settings of the preview runs of a design, per factor symbol.
fn preview(e: &mut Engine, method: &str, options: Value) -> (Value, Vec<Vec<String>>) {
    let r = call(e, "design.preview", json!({"method": method, "options": options}));
    let rows: Vec<Vec<String>> = r["table"]["rows"].as_array().unwrap().iter().map(|row| row.as_array().unwrap().iter().map(|c| c.as_str().unwrap_or("").to_string()).collect()).collect();
    (r, rows)
}

fn factor_columns(r: &Value, symbols: &[&str]) -> Vec<usize> {
    let cols = r["table"]["columns"].as_array().unwrap();
    symbols.iter().map(|s| cols.iter().position(|c| c.as_str().unwrap().starts_with(&format!("{s}:")) || c.as_str().unwrap() == *s).unwrap_or_else(|| panic!("{s} in {cols:?}"))).collect()
}

#[test]
fn uniform_and_flexible_filling_designs() {
    let mut e = engine_with_project(&project(vec![cont(1, 0.0, 10.0), cont(2, 0.0, 10.0), cont(3, 0.0, 10.0)]));
    let (r, _) = preview(&mut e, "uniform", json!({"runs": 15, "seed": 3}));
    assert_eq!(r["runs"], json!(15));
    let cd = |r: &Value| -> f64 { r["notes"][1].as_str().unwrap().split("(squared) ").nth(1).unwrap().split(',').next().unwrap().parse().unwrap() };
    let (r0, _) = preview(&mut e, "uniform", json!({"runs": 15, "seed": 3, "iterations": 0}));
    assert!(cd(&r) < cd(&r0), "{} {}", cd(&r), cd(&r0));
    // Fast flexible filling inside a constrained region with a categorical
    // factor: every run is feasible and the runs are spread out.
    let mut p = project(vec![cont(1, 0.0, 10.0), cont(2, 0.0, 10.0), cat(3, &["X", "Y", "Z"])]);
    p["constraints"] = json!([{"type": "linear", "terms": [[1, 1.0], [2, 1.0]], "op": "<=", "rhs": 12.0}]);
    let mut e = engine_with_project(&p);
    let (r, rows) = preview(&mut e, "fff", json!({"runs": 18, "seed": 2}));
    assert_eq!(r["runs"], json!(18));
    let c = factor_columns(&r, &["A", "B", "C"]);
    let mut levels = std::collections::HashMap::new();
    for row in &rows {
        let (a, b): (f64, f64) = (row[c[0]].parse().unwrap(), row[c[1]].parse().unwrap());
        assert!(a + b <= 12.0 + 1e-9, "{a} + {b}");
        *levels.entry(row[c[2]].clone()).or_insert(0) += 1;
    }
    assert_eq!(levels.len(), 3, "{levels:?}");
    assert!(r["notes"].as_array().unwrap().iter().all(|n| !n.as_str().unwrap().contains("left out")));
}

#[test]
fn orthogonal_and_covering_arrays() {
    // 2, 3, 4 and 6 levels.
    let mut e = engine_with_project(&project(vec![cat(1, &["a", "b"]), cat(2, &["a", "b", "c"]), cat(3, &["a", "b", "c", "d"]), cat(4, &["1", "2", "3", "4", "5", "6"]), cont(5, 0.0, 1.0)]));
    let (r, rows) = preview(&mut e, "orthogonal_array", json!({"levels": 2}));
    let c = factor_columns(&r, &["A", "B", "C", "D", "E"]);
    let n = rows.len();
    for i in 0..5 {
        for j in (i + 1)..5 {
            let mut counts: std::collections::HashMap<(String, String), usize> = std::collections::HashMap::new();
            for row in &rows {
                *counts.entry((row[c[i]].clone(), row[c[j]].clone())).or_default() += 1;
            }
            let first = *counts.values().next().unwrap();
            assert!(counts.values().all(|&v| v == first), "columns {i} {j}: {counts:?}");
            let li: std::collections::HashSet<&String> = rows.iter().map(|r| &r[c[i]]).collect();
            let lj: std::collections::HashSet<&String> = rows.iter().map(|r| &r[c[j]]).collect();
            assert_eq!(counts.len(), li.len() * lj.len());
            assert_eq!(first * counts.len(), n);
        }
    }
    assert!(r["notes"][0].as_str().unwrap().starts_with("Orthogonal array OA("), "{}", r["notes"][0]);
    // Covering arrays of strength 2 and 3: every combination appears.
    let mut e = engine_with_project(&project((1..=8).map(|i| cat(i, &["on", "off"])).chain([cat(9, &["x", "y", "z"])]).collect()));
    for t in [2usize, 3] {
        let (r, rows) = preview(&mut e, "covering_array", json!({"strength": t}));
        let syms = ["A", "B", "C", "D", "E", "F", "G", "H", "I"];
        let c = factor_columns(&r, &syms);
        let levels: Vec<std::collections::HashSet<&String>> = c.iter().map(|&k| rows.iter().map(|r| &r[k]).collect()).collect();
        let mut combos = 0;
        let idx: Vec<usize> = (0..9).collect();
        let mut stack = vec![(vec![], 0usize)];
        while let Some((pick, start)) = stack.pop() {
            if pick.len() == t {
                let seen: std::collections::HashSet<Vec<&String>> = rows.iter().map(|r| pick.iter().map(|&k: &usize| &r[c[k]]).collect()).collect();
                let all: usize = pick.iter().map(|&k: &usize| levels[k].len()).product();
                assert_eq!(seen.len(), all, "strength {t}, factors {pick:?}");
                combos += 1;
                continue;
            }
            for &k in &idx[start..] {
                let mut q = pick.clone();
                q.push(k);
                stack.push((q, k + 1));
            }
        }
        assert!(combos > 0);
        assert!(rows.len() < 2usize.pow(8) * 3);
        if t == 2 {
            assert!(rows.len() <= 9, "{} runs", rows.len());
        }
    }
}

#[test]
fn variance_component_designs() {
    let mut p = project(vec![cat(1, &["1", "2"]), cat(2, &["1", "2"])]);
    p["factors"][0]["name"] = json!("Batch");
    p["factors"][0]["role"] = json!("whole_plot");
    p["factors"][1]["name"] = json!("Sample");
    p["factors"][1]["role"] = json!("whole_plot");
    let mut e = engine_with_project(&p);
    let (r, rows) = preview(&mut e, "variance_components", json!({"structure": "nested", "replicates": 2, "levels_1": 4, "levels_2": 3}));
    assert_eq!(r["runs"], json!(24));
    let notes = r["notes"].as_array().unwrap().iter().map(|n| n.as_str().unwrap().to_string()).collect::<Vec<_>>().join(" ");
    assert!(notes.contains("Batch 3, Sample 8, residual 12"), "{notes}");
    let c = factor_columns(&r, &["A", "B"]);
    // Each sample lies within one batch; samples are numbered 1..12.
    let mut batch_of = std::collections::HashMap::new();
    for row in &rows {
        let prev = batch_of.insert(row[c[1]].clone(), row[c[0]].clone());
        assert!(prev.is_none_or(|b| b == row[c[0]]));
    }
    assert_eq!(batch_of.len(), 12);
    call(&mut e, "design.apply", json!({}));
    let f = call(&mut e, "factors.list", json!({}));
    assert_eq!(f[0]["levels"].as_array().unwrap().len(), 4);
    assert_eq!(f[1]["levels"].as_array().unwrap().len(), 12);
    // Crossed: every combination.
    let (r, _) = preview(&mut e, "variance_components", json!({"structure": "crossed", "replicates": 3, "levels_1": 5, "levels_2": 2}));
    assert_eq!(r["runs"], json!(30));
    // Without random factors the method is unavailable.
    let mut e = engine_with_project(&project(vec![cont(1, 0.0, 1.0)]));
    let m = call(&mut e, "design.methods", json!({}));
    let vc = m.as_array().unwrap().iter().find(|x| x["id"] == json!("variance_components")).unwrap();
    assert_eq!(vc["available"], json!(false));
}

/// Sum of squared correlations between main-effect and two-factor
/// interaction columns of coded two-level settings (the size of the alias
/// matrix).
fn aliasing(rows: &[Vec<f64>]) -> f64 {
    let k = rows[0].len();
    let n = rows.len() as f64;
    let col = |f: &dyn Fn(&Vec<f64>) -> f64| -> Vec<f64> {
        let v: Vec<f64> = rows.iter().map(f).collect();
        let m = v.iter().sum::<f64>() / n;
        v.iter().map(|x| x - m).collect()
    };
    let corr = |a: &[f64], b: &[f64]| -> f64 {
        let ab: f64 = a.iter().zip(b).map(|(x, y)| x * y).sum();
        let aa: f64 = a.iter().map(|x| x * x).sum();
        let bb: f64 = b.iter().map(|x| x * x).sum();
        if aa * bb > 0.0 { ab * ab / (aa * bb) } else { 1.0 }
    };
    let mut s = 0.0;
    for i in 0..k {
        let me = col(&|r| r[i]);
        for a in 0..k {
            for b in (a + 1)..k {
                if a != i && b != i {
                    s += corr(&me, &col(&|r| r[a] * r[b]));
                }
            }
        }
    }
    s
}

#[test]
fn bayesian_d_optimal_designs() {
    let mut e = engine_with_project(&project((1..=6).map(|i| cont(i, -1.0, 1.0)).collect()));
    let syms = ["A", "B", "C", "D", "E", "F"];
    let read = |r: &Value, rows: &[Vec<String>]| -> Vec<Vec<f64>> {
        let c = factor_columns(r, &syms);
        rows.iter().map(|row| c.iter().map(|&k| row[k].parse().unwrap()).collect()).collect()
    };
    let opts = json!({"criterion": "D", "model": "linear", "runs": 12, "starts": 30});
    let (r, rows) = preview(&mut e, "optimal", opts.clone());
    let plain = read(&r, &rows);
    let mut b = opts.clone();
    b["potential"] = json!("(A+B+C+D+E+F)^2");
    let (rb, rows) = preview(&mut e, "optimal", b);
    let bayes = read(&rb, &rows);
    assert_eq!(bayes.len(), 12);
    assert!(rb["notes"][0].as_str().unwrap().contains("15 potential ones"), "{}", rb["notes"][0]);
    // The Bayesian design keeps the main effects far less aliased with the
    // interactions.
    assert!(aliasing(&bayes) < 0.7 * aliasing(&plain), "{} {}", aliasing(&bayes), aliasing(&plain));
    let err = call_err(&mut e, "design.preview", json!({"method": "optimal", "options": {"criterion": "I", "model": "linear", "potential": "A*B"}}));
    assert!(err.contains("D criterion"), "{err}");
    let err = call_err(&mut e, "design.preview", json!({"method": "optimal", "options": {"model": "2fi", "potential": "A*B"}}));
    assert!(err.contains("already"), "{err}");
}

#[test]
fn recommendations_follow_the_goal_and_budget() {
    let first = |e: &mut Engine, goal: &str, budget: Value| -> Value {
        let r = call(e, "design.recommend", json!({"goal": goal, "budget": budget}));
        r["recommendations"][0].clone()
    };
    // Eight numeric factors: definitive screening for screening, and a
    // Bayesian design for interactions on a small budget.
    let mut e = engine_with_project(&project((1..=8).map(|i| cont(i, 0.0, 1.0)).collect()));
    assert_eq!(first(&mut e, "screening", json!(null))["method"], json!("dsd"));
    let r = first(&mut e, "interactions", json!(16));
    assert_eq!(r["method"], json!("optimal"));
    assert!(r["options"]["potential"].as_str().unwrap().contains("A*B"));
    assert_eq!(r["runs"], json!(16));
    assert_eq!(first(&mut e, "configuration", json!(null))["method"], json!("covering_array"));
    // Three numeric factors: central composite for optimisation.
    let mut e = engine_with_project(&project((1..=3).map(|i| cont(i, 0.0, 1.0)).collect()));
    assert_eq!(first(&mut e, "optimisation", json!(null))["method"], json!("ccd"));
    let r = call(&mut e, "design.recommend", json!({"goal": "optimisation", "budget": 15}));
    for rec in r["recommendations"].as_array().unwrap() {
        if rec["within_budget"] == json!(true) {
            assert!(rec["runs"].as_u64().unwrap() <= 15);
        }
    }
    // A constrained region: fast flexible filling for space filling.
    let mut p = project(vec![cont(1, 0.0, 10.0), cont(2, 0.0, 10.0)]);
    p["constraints"] = json!([{"type": "linear", "terms": [[1, 1.0], [2, 1.0]], "op": "<=", "rhs": 12.0}]);
    let mut e = engine_with_project(&p);
    assert_eq!(first(&mut e, "space_filling", json!(null))["method"], json!("fff"));
    let r = call(&mut e, "design.recommend", json!({"goal": "variance"}));
    assert!(r["recommendations"].as_array().unwrap().is_empty());
    assert!(r["notes"][0].as_str().unwrap().contains("random factors"));
    assert!(call_err(&mut e, "design.recommend", json!({"goal": "nonsense"})).contains("unknown goal"));
    assert_eq!(call(&mut e, "design.goals", json!({})).as_array().unwrap().len(), 8);
}
