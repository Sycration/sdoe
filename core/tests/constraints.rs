//! Constraints on the region: parsing, the constraints sheet, the project
//! file format, feasibility of every design, extreme vertices, design
//! evaluation over the feasible region, the optimiser and the next run.

mod common;
use common::*;
use sdoe::Engine;
use sdoe::constraint::{CodedConstraints, Constraint, LinOp, parse};
use sdoe::project::Project;
use serde_json::{Value, json};

fn proj(factors: Vec<Value>) -> Project {
    serde_json::from_value(project(factors)).unwrap()
}

/// A, B continuous 0..10, C categorical, D discrete, E environmental.
fn five() -> Vec<Value> {
    let mut e = cont(5, 0.0, 100.0);
    e["role"] = json!("environmental");
    vec![cont(1, 0.0, 10.0), cont(2, 0.0, 10.0), cat(3, &["Air", "Water", "Oil"]), disc(4, &[1.0, 2.0, 3.0]), e]
}

fn add(e: &mut Engine, text: &str) {
    let n = e.project.constraints.len();
    call(e, "sheet.set", json!({"sheet": "constraints", "row": n, "col": 0, "text": text}));
}

/// Actual settings of every run: factor id -> number or text.
fn runs(e: &mut Engine) -> Vec<Value> {
    let saved: Value = serde_json::from_str(call(e, "project.save", json!({}))["text"].as_str().unwrap()).unwrap();
    saved["runs"].as_array().unwrap().iter().map(|r| r["settings"].clone()).collect()
}

fn all_feasible(e: &Engine) -> bool {
    let p = &e.project;
    let cc = CodedConstraints::new(p);
    p.runs.iter().all(|r| cc.feasible(&p.coded_run(r)))
}

#[test]
fn parses_and_formats_linear_constraints() {
    let p = proj(five());
    let c = parse(&p, "2*A + B <= 20").unwrap();
    assert_eq!(c, Constraint::Linear { terms: vec![(1, 2.0), (2, 1.0)], op: LinOp::Le, rhs: 20.0 });
    assert_eq!(sdoe::constraint::format(&p, &c), "2*A + B <= 20");
    let c = parse(&p, "A - 0.5 B >= 1").unwrap();
    assert_eq!(sdoe::constraint::format(&p, &c), "A - 0.5*B >= 1");
    // Terms move to the left, constants to the right.
    let c = parse(&p, "A + 5 <= B").unwrap();
    assert_eq!(sdoe::constraint::format(&p, &c), "A - B <= -5");
    // Names in quotes, strict operators, a Unicode minus and ≤.
    assert_eq!(sdoe::constraint::format(&p, &parse(&p, "`F1` + F2 < 15").unwrap()), "A + B <= 15");
    assert_eq!(sdoe::constraint::format(&p, &parse(&p, "A \u{2212} B ≤ 2").unwrap()), "A - B <= 2");
    // The discrete factor is numeric.
    assert!(parse(&p, "A + D <= 10").is_ok());
    for (text, msg) in [
        ("A + B = 5", "use <= or >="),
        ("A*B <= 3", "two factors"),
        ("C + A <= 3", "categorical"),
        ("E + A <= 30", "environmental"),
        ("A + B <= 100", "does not restrict"),
        ("A + B <= -1", "no setting"),
        ("0 <= A + B <= 5", "one inequality"),
        ("X <= 3", "unknown factor 'X'"),
        ("A - A <= 3", "no factor"),
        ("A + B", "write a linear constraint"),
    ] {
        let err = parse(&p, text).unwrap_err();
        assert!(err.contains(msg), "{text}: {err}");
    }
}

#[test]
fn parses_excluded_combinations() {
    let p = proj(five());
    let c = parse(&p, "not (C = Air and D = 3)").unwrap();
    assert!(matches!(&c, Constraint::Exclude { clauses } if clauses.len() == 2));
    assert_eq!(sdoe::constraint::format(&p, &c), "not (C = Air and D = 3)");
    let c = parse(&p, "NOT C = Oil, Water & A > 5").unwrap();
    assert_eq!(sdoe::constraint::format(&p, &c), "not (C = Oil, Water and A > 5)");
    for (text, msg) in [("not (C = Gas)", "not a level"), ("not ()", "write the combination"), ("not (E > 5)", "environmental")] {
        let err = parse(&p, text).map(|_| ()).unwrap_err();
        assert!(err.contains(msg), "{text}: {err}");
    }
    // Coded test: C = Oil (level 2) with A = 8 is excluded, A = 2 is not.
    let mut p2 = p.clone();
    p2.constraints.push(parse(&p, "not (C = Oil and A > 5)").unwrap());
    let cc = CodedConstraints::new(&p2);
    let pt = |a: f64, c: usize| {
        let mut v = vec![None; 5];
        v[0] = p2.code(0, &sdoe::project::Value::Num(a));
        v[2] = Some(sdoe::project::Coded::Level(c));
        v
    };
    assert!(!cc.feasible(&pt(8.0, 2)));
    assert!(cc.feasible(&pt(2.0, 2)));
    assert!(cc.feasible(&pt(8.0, 1)));
}

#[test]
fn constraints_sheet_follows_factor_edits() {
    let mut e = engine_with_project(&project(five()));
    add(&mut e, "2*A + B <= 20");
    add(&mut e, "not (C = Air and D = 3)");
    let s = call(&mut e, "sheet.get", json!({"sheet": "constraints"}));
    assert_eq!(s["rows"].as_array().unwrap().len(), 3);
    assert_eq!(s["rows"][0][0]["text"], json!("2*A + B <= 20"));
    assert_eq!(s["rows"][1][1]["text"], json!("Excluded combination"));
    assert_eq!(s["rows"][0][2]["text"], json!("0"));
    assert_eq!(call(&mut e, "project.state", json!({}))["constraints"], json!(2));
    // Symbol and level renames show up in the text.
    call(&mut e, "sheet.set", json!({"sheet": "factors", "row": 0, "col": 0, "text": "T"}));
    call(&mut e, "sheet.set", json!({"sheet": "factors", "row": 2, "col": 7, "text": "Argon, Water, Oil"}));
    let s = call(&mut e, "sheet.get", json!({"sheet": "constraints"}));
    assert_eq!(s["rows"][0][0]["text"], json!("2*T + B <= 20"));
    assert_eq!(s["rows"][1][0]["text"], json!("not (C = Argon and D = 3)"));
    // Bad text is an error and changes nothing.
    call_err(&mut e, "sheet.set", json!({"sheet": "constraints", "row": 0, "col": 0, "text": "T + Q <= 3"}));
    call_err(&mut e, "sheet.insert_row", json!({"sheet": "constraints", "row": 0}));
    // Deleting B removes the linear constraint; a type change of D to
    // continuous removes the combination (= needs levels).
    call(&mut e, "sheet.delete_rows", json!({"sheet": "factors", "rows": [1]}));
    assert_eq!(e.project.constraints.len(), 1);
    call(&mut e, "sheet.set", json!({"sheet": "factors", "row": 2, "col": 3, "text": "Continuous"}));
    assert!(e.project.constraints.is_empty());
    // Clearing the text removes a constraint; undo brings it back.
    add(&mut e, "T <= 8");
    add(&mut e, "T >= 1");
    call(&mut e, "sheet.clear", json!({"sheet": "constraints", "top": 0, "left": 0, "bottom": 1, "right": 0}));
    assert!(e.project.constraints.is_empty());
    call(&mut e, "edit.undo", json!({}));
    assert_eq!(e.project.constraints.len(), 2);
}

#[test]
fn project_format_with_migration() {
    // A format 1 file loads and saves in the current format.
    let mut e = engine_with_project(&project(five()));
    let saved: Value = serde_json::from_str(call(&mut e, "project.save", json!({}))["text"].as_str().unwrap()).unwrap();
    assert_eq!(saved["format"], json!(sdoe::project::FORMAT_VERSION));
    assert!(saved.get("constraints").is_none());
    add(&mut e, "A + B <= 15");
    add(&mut e, "not (C = Oil and A > 5)");
    let text = call(&mut e, "project.save", json!({}))["text"].as_str().unwrap().to_string();
    let saved: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(saved["constraints"][0], json!({"type": "linear", "terms": [[1, 1.0], [2, 1.0]], "op": "<=", "rhs": 15.0}));
    assert_eq!(saved["constraints"][1]["type"], json!("exclude"));
    let mut e2 = engine_with_text(&text);
    assert_eq!(e2.project.constraints, e.project.constraints);
    // A newer format and a constraint on a missing factor are errors.
    let mut newer = project(five());
    newer["format"] = json!(sdoe::project::FORMAT_VERSION + 1);
    assert!(call_err(&mut Engine::new(), "project.open", json!({"text": newer.to_string()})).contains("newer version"));
    let mut bad = saved.clone();
    bad["constraints"][0]["terms"][0][0] = json!(77);
    assert!(call_err(&mut Engine::new(), "project.open", json!({"text": bad.to_string()})).contains("constraint 1"));
    let _ = call(&mut e2, "project.state", json!({}));
}

#[test]
fn classical_designs_leave_out_infeasible_runs() {
    let mut e = engine_with_project(&project(vec![cont(1, 0.0, 10.0), cont(2, 0.0, 10.0)]));
    add(&mut e, "A + B <= 15");
    let pv = call(&mut e, "design.preview", json!({"method": "full_factorial", "options": {"levels": 3}}));
    // Of the 9 points, (10, 10) breaks the constraint: 5+10, 10+5 hold (=15).
    assert_eq!(pv["runs"], json!(8));
    let notes = pv["notes"].to_string();
    assert!(notes.contains("1 of the 9 runs break the constraints"), "{notes}");
    call(&mut e, "design.apply", json!({}));
    assert!(all_feasible(&e));
    // A Box-Behnken or CCD keeps only feasible points too.
    let pv = call(&mut e, "design.preview", json!({"method": "ccd", "options": {}}));
    assert!(pv["notes"].to_string().contains("break the constraints"), "{}", pv["notes"]);
}

/// log det of X'X for the linear model in two factors over coded points.
fn logdet_linear(pts: &[(f64, f64)]) -> f64 {
    let mut m = [[0.0; 3]; 3];
    for &(a, b) in pts {
        let f = [1.0, a, b];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += f[i] * f[j];
            }
        }
    }
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    det.ln()
}

#[test]
fn d_optimal_design_in_a_constrained_square_matches_exhaustive_search() {
    // A, B on [-1, 1] with A + B <= 1: a pentagon with vertices
    // (-1,-1), (1,-1), (1,0), (0,1), (-1,1). For the linear model the
    // D-optimal design lies on the vertices; the best 6-run multiset of
    // vertices comes from enumeration.
    let verts = [(-1.0, -1.0), (1.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 1.0)];
    let n = 6;
    fn search(verts: &[(f64, f64)], from: usize, left: usize, cur: &mut Vec<(f64, f64)>, best: &mut f64) {
        if left == 0 {
            *best = best.max(logdet_linear(cur));
            return;
        }
        for i in from..verts.len() {
            cur.push(verts[i]);
            search(verts, i, left - 1, cur, best);
            cur.pop();
        }
    }
    let mut best = f64::NEG_INFINITY;
    search(&verts, 0, n, &mut Vec::new(), &mut best);
    let mut e = engine_with_project(&project(vec![cont(1, -1.0, 1.0), cont(2, -1.0, 1.0)]));
    add(&mut e, "A + B <= 1");
    call(&mut e, "design.preview", json!({"method": "optimal", "options": {"model": "linear", "runs": n, "starts": 30}}));
    call(&mut e, "design.apply", json!({}));
    assert!(all_feasible(&e));
    let pts: Vec<(f64, f64)> = runs(&mut e).iter().map(|s| (s["1"].as_f64().unwrap(), s["2"].as_f64().unwrap())).collect();
    let got = logdet_linear(&pts);
    assert!((got - best).abs() < 1e-9, "engine {got}, exhaustive {best}, points {pts:?}");
    // The unconstrained optimum (the corner (1, 1)) is not used.
    assert!(pts.iter().all(|&(a, b)| a + b <= 1.0 + 1e-9));
}

#[test]
fn optimal_mixture_process_design_with_constraints() {
    let mut f = vec![mix(1, 0.1, 0.6), mix(2, 0.1, 0.6), mix(3, 0.1, 0.5), cont(4, 150.0, 200.0), cat(5, &["X", "Y"])];
    f[3]["name"] = json!("Temperature");
    let mut e = engine_with_project(&project(f));
    add(&mut e, "A + B <= 0.8");
    add(&mut e, "0.01*D + A <= 2.3");
    add(&mut e, "not (E = Y and D > 190)");
    for crit in ["D", "I"] {
        let pv = call(&mut e, "design.preview", json!({"method": "optimal", "options": {"criterion": crit, "model": "quadratic", "runs": 24, "starts": 4}}));
        call(&mut e, "design.apply", json!({}));
        assert!(all_feasible(&e), "{crit}: {}", pv["notes"]);
        for s in runs(&mut e) {
            let (a, b, c, d) = (s["1"].as_f64().unwrap(), s["2"].as_f64().unwrap(), s["3"].as_f64().unwrap(), s["4"].as_f64().unwrap());
            assert!((a + b + c - 1.0).abs() < 1e-9, "{s}");
            assert!(a + b <= 0.8 + 1e-9 && 0.01 * d + a <= 2.3 + 1e-9, "{s}");
            assert!(!(s["5"] == json!("Y") && d > 190.0 + 1e-9), "{s}");
        }
    }
    // The design notes report no left-out runs.
    let pv = call(&mut e, "design.preview", json!({"method": "optimal", "options": {"model": "linear", "runs": 10, "starts": 2}}));
    assert!(!pv["notes"].to_string().contains("left out"), "{}", pv["notes"]);
}

#[test]
fn extreme_vertices_of_a_bounded_mixture() {
    let mut e = engine_with_project(&project(vec![mix(1, 0.1, 0.6), mix(2, 0.1, 0.6), mix(3, 0.1, 0.5)]));
    let pv = call(&mut e, "design.preview", json!({"method": "extreme_vertices", "options": {"edges": false, "centroid": 0}}));
    assert_eq!(pv["runs"], json!(6));
    call(&mut e, "design.apply", json!({"randomize": false}));
    let mut got: Vec<[i64; 3]> = runs(&mut e).iter().map(|s| [1, 2, 3].map(|k| (s[k.to_string()].as_f64().unwrap() * 100.0).round() as i64)).collect();
    got.sort();
    // By hand: two components at a bound, the third from the total.
    let mut want = vec![[10, 60, 30], [60, 10, 30], [10, 40, 50], [60, 30, 10], [40, 10, 50], [30, 60, 10]];
    want.sort();
    assert_eq!(got, want);
    // With A + B <= 0.8 (C >= 0.2) the two vertices with C = 0.1 give way to
    // (0.6, 0.2, 0.2) and (0.2, 0.6, 0.2).
    add(&mut e, "A + B <= 0.8");
    let pv = call(&mut e, "design.preview", json!({"method": "extreme_vertices", "options": {}}));
    assert_eq!(pv["runs"], json!(6 + 6 + 1), "{}", pv["notes"]);
    call(&mut e, "design.apply", json!({"randomize": false}));
    let mut got: Vec<[i64; 3]> = runs(&mut e)
        .iter()
        .zip(&e.project.runs)
        .filter(|(_, r)| r.point_type == "vertex")
        .map(|(s, _)| [1, 2, 3].map(|k| (s[k.to_string()].as_f64().unwrap() * 100.0).round() as i64))
        .collect();
    got.sort();
    let mut want = vec![[10, 60, 30], [60, 10, 30], [10, 40, 50], [40, 10, 50], [60, 20, 20], [20, 60, 20]];
    want.sort();
    assert_eq!(got, want);
    assert!(all_feasible(&e));
}

#[test]
fn extreme_vertices_cross_other_factors_and_need_a_region() {
    let mut e = engine_with_project(&project(vec![cont(1, 0.0, 10.0), cont(2, 0.0, 10.0), disc(3, &[1.0, 2.0])]));
    let m = call(&mut e, "design.methods", json!({}));
    let ev = m.as_array().unwrap().iter().find(|x| x["id"] == json!("extreme_vertices")).unwrap();
    assert_eq!(ev["available"], json!(false));
    add(&mut e, "A + B <= 15");
    // Pentagon: 5 vertices, 5 edges, centroid; crossed with 2 levels of C.
    let pv = call(&mut e, "design.preview", json!({"method": "extreme_vertices", "options": {}}));
    assert_eq!(pv["runs"], json!(2 * 11));
}

#[test]
fn evaluation_integrates_over_the_feasible_region() {
    // Feasible region: the triangle A + B <= 0 of the square [-1, 1]^2, with
    // E[1, a, b] = (1, -1/3, -1/3), E[a^2] = E[b^2] = 1/3, E[ab] = 0 (second
    // moments of a uniform triangle: (sum v v' + s s') / 12).
    let mut e = engine_with_project(&project(vec![cont(1, -1.0, 1.0), cont(2, -1.0, 1.0)]));
    add(&mut e, "A + B <= 0");
    let pts = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (0.0, 0.0), (-0.5, -0.5)];
    for (i, (a, b)) in pts.iter().enumerate() {
        call(&mut e, "sheet.set", json!({"sheet": "runs", "row": i, "col": 4, "text": a.to_string()}));
        call(&mut e, "sheet.set", json!({"sheet": "runs", "row": i, "col": 5, "text": b.to_string()}));
    }
    let ev = call(&mut e, "evaluate.run", json!({"formula": "A + B"}));
    let stat = |k: &str| ev["stats"].as_array().unwrap().iter().find(|s| s[0] == json!(k)).unwrap()[1].as_str().unwrap().parse::<f64>().unwrap();
    // trace(M^-1 W) by hand.
    let mut m = [[0.0; 3]; 3];
    for &(a, b) in &pts {
        let f = [1.0, a, b];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += f[i] * f[j];
            }
        }
    }
    let w = [[1.0, -1.0 / 3.0, -1.0 / 3.0], [-1.0 / 3.0, 1.0 / 3.0, 0.0], [-1.0 / 3.0, 0.0, 1.0 / 3.0]];
    let mi = inv3(m);
    let mut tr = 0.0;
    for i in 0..3 {
        for j in 0..3 {
            tr += mi[i][j] * w[j][i];
        }
    }
    let got = stat("Average prediction variance");
    assert!((got - tr).abs() < 0.03 * tr, "engine {got}, exact {tr}");
    assert!(!ev["warnings"].to_string().contains("break the constraints"));
    // A run outside the region is reported.
    call(&mut e, "sheet.set", json!({"sheet": "runs", "row": 5, "col": 4, "text": "1"}));
    call(&mut e, "sheet.set", json!({"sheet": "runs", "row": 5, "col": 5, "text": "1"}));
    let ev = call(&mut e, "evaluate.run", json!({"formula": "A + B"}));
    assert!(ev["warnings"].to_string().contains("break the constraints (row 6)"), "{}", ev["warnings"]);
    // The runs sheet marks the cells of the broken constraint.
    let s = call(&mut e, "sheet.get", json!({"sheet": "runs"}));
    assert_eq!(s["rows"][5][4]["state"], json!("warn"));
    assert_eq!(s["rows"][0][4]["state"], json!("normal"));
    let s = call(&mut e, "sheet.get", json!({"sheet": "constraints"}));
    assert_eq!(s["rows"][0][2]["text"], json!("1"));
}

fn inv3(m: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let c = |r1: usize, c1: usize, r2: usize, c2: usize| m[r1][c1] * m[r2][c2] - m[r1][c2] * m[r2][c1];
    [
        [c(1, 1, 2, 2) / det, -c(0, 1, 2, 2) / det, c(0, 1, 1, 2) / det],
        [-c(1, 0, 2, 2) / det, c(0, 0, 2, 2) / det, -c(0, 0, 1, 2) / det],
        [c(1, 0, 2, 1) / det, -c(0, 0, 2, 1) / det, c(0, 0, 1, 1) / det],
    ]
}

#[test]
fn optimiser_and_next_run_stay_inside_the_region() {
    // Y = A + B with a little noise; maximised under A + B <= 12.
    let noise = [0.05, -0.04, 0.03, -0.02, 0.01, 0.0, -0.03, 0.02, 0.04];
    let mut runs_json = Vec::new();
    let mut k = 0;
    for a in [0.0, 5.0, 10.0] {
        for b in [0.0, 5.0, 10.0] {
            runs_json.push(json!({"id": 100 + k, "std_order": k + 1, "run_order": k + 1, "point_type": "factorial", "status": "done",
                "settings": {"1": a, "2": b}, "responses": {"50": a + b + noise[k as usize]}, "note": ""}));
            k += 1;
        }
    }
    let mut pj = project(vec![cont(1, 0.0, 10.0), cont(2, 0.0, 10.0)]);
    pj["runs"] = json!(runs_json);
    pj["responses"] = json!([{"id": 50, "name": "Y", "units": "", "goal": "maximize", "lower": 0.0, "target": null, "upper": 20.0, "weight": 1.0, "importance": 3.0}]);
    let mut e = engine_with_project(&pj);
    call(&mut e, "model.set", json!({"response": "50", "formula": "A + B"}));
    let free = call(&mut e, "optimize.run", json!({}));
    let v = &free["solutions"][0]["values"];
    assert!(v["1"].as_str().unwrap().parse::<f64>().unwrap() > 9.9, "{v}");
    add(&mut e, "A + B <= 12");
    let res = call(&mut e, "optimize.run", json!({}));
    for s in res["solutions"].as_array().unwrap() {
        let a: f64 = s["values"]["1"].as_str().unwrap().parse().unwrap();
        let b: f64 = s["values"]["2"].as_str().unwrap().parse().unwrap();
        assert!(a + b <= 12.0 + 1e-6, "{s}");
    }
    let a: f64 = res["solutions"][0]["values"]["1"].as_str().unwrap().parse().unwrap();
    let b: f64 = res["solutions"][0]["values"]["2"].as_str().unwrap().parse().unwrap();
    assert!(a + b > 11.9, "best solution {a} + {b} is not on the boundary");
    // Holding A at 10 leaves B <= 2.
    call(&mut e, "optimize.set", json!({"fixed": {"1": "10"}}));
    let res = call(&mut e, "optimize.run", json!({}));
    let b: f64 = res["solutions"][0]["values"]["2"].as_str().unwrap().parse().unwrap();
    assert!(b <= 2.0 + 1e-6 && b > 1.9, "{b}");
    call(&mut e, "optimize.set", json!({"fixed": {}}));
    // Next run (most informative) is feasible.
    let nr = call(&mut e, "design.next_run", json!({"mode": "info"}));
    let a: f64 = nr["values"]["1"].as_str().unwrap().parse().unwrap();
    let b: f64 = nr["values"]["2"].as_str().unwrap().parse().unwrap();
    assert!(a + b <= 12.0 + 1e-9, "{a} {b}");
}

/// An excluded combination with one comparison on a continuous factor
/// bounds the region of the combinations it applies to.
#[test]
fn extreme_vertices_follow_excluded_combinations() {
    let mut e = engine_with_project(&project(vec![cont(1, 120.0, 200.0), cont(2, 5.0, 25.0), cat(3, &["Pd", "Ni"])]));
    add(&mut e, "A + 4*B <= 260");
    add(&mut e, "not (C = Ni and A < 150)");
    let pv = call(&mut e, "design.preview", json!({"method": "extreme_vertices", "options": {"edges": false, "centroid": 0}}));
    assert!(!pv["notes"].to_string().contains("left out"), "{}", pv["notes"]);
    call(&mut e, "design.apply", json!({"randomize": false}));
    assert!(all_feasible(&e));
    let mut ni: Vec<(i64, i64)> = runs(&mut e)
        .iter()
        .filter(|s| s["3"] == json!("Ni"))
        .map(|s| (s["1"].as_f64().unwrap().round() as i64, s["2"].as_f64().unwrap().round() as i64))
        .collect();
    ni.sort();
    // Pentagon cut at A = 150: (150, 5), (150, 25) is outside A + 4B <= 260
    // (150 + 100 = 250 <= 260, inside), (160, 25), (200, 5), (200, 15).
    assert_eq!(ni, vec![(150, 5), (150, 25), (160, 25), (200, 5), (200, 15)]);
    let pd = runs(&mut e).iter().filter(|s| s["3"] == json!("Pd")).count();
    assert_eq!(pd, 5);
}
