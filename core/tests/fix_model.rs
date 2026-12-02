//! Tests for the model, analysis and evaluation fixes of the 2026-11-30 review.
mod common;
use common::*;
use sdoe::model::equation::{Syntax, equations, sanitize_ident};
use sdoe::project::{Coded, FactorKind, Project, Value};
use serde_json::{Value as Json, json};

const RID: u64 = 100;

fn response() -> Json {
    json!({"id": RID, "name": "Y", "units": "", "goal": "none", "lower": null, "target": null, "upper": null, "weight": 1.0, "importance": 3.0})
}

/// Project with the given factors and one run per `(settings, y)` row; settings are in actual units.
fn build(factors: Vec<Json>, data: &[(Vec<f64>, f64)]) -> Json {
    let mut p = project(factors);
    p["responses"] = json!([response()]);
    let runs: Vec<Json> = data
        .iter()
        .enumerate()
        .map(|(i, (x, y))| {
            let mut settings = serde_json::Map::new();
            for (k, v) in x.iter().enumerate() {
                settings.insert((k as u64 + 1).to_string(), json!(v));
            }
            json!({"id": 200 + i, "std_order": i + 1, "run_order": i + 1, "point_type": "", "status": "done",
                   "settings": settings, "responses": {RID.to_string(): y}, "note": ""})
        })
        .collect();
    p["runs"] = json!(runs);
    p
}

fn set_model(e: &mut sdoe::Engine, formula: &str, transform: Option<&str>) {
    let mut p = json!({"response": "100", "formula": formula});
    if let Some(t) = transform {
        p["transform"] = json!(t);
    }
    call(e, "model.set", p);
}

fn rows(table: &Json) -> Vec<Vec<String>> {
    table["rows"].as_array().unwrap().iter().map(|r| r.as_array().unwrap().iter().map(|c| c.as_str().unwrap().to_string()).collect()).collect()
}

fn col(table: &Json, name: &str) -> usize {
    table["columns"].as_array().unwrap().iter().position(|c| c == name).unwrap_or_else(|| panic!("no column {name} in {table}"))
}

fn stat(fit: &Json, label: &str) -> String {
    fit["stats"].as_array().unwrap().iter().find(|s| s[0] == label).unwrap_or_else(|| panic!("no stat {label}"))[1].as_str().unwrap().to_string()
}

fn row_of(table: &Json, label: &str) -> Vec<String> {
    rows(table).into_iter().find(|r| r[0] == label).unwrap_or_else(|| panic!("no row {label} in {table}"))
}

// ---------------------------------------------------------------------------
// A small evaluator for the code syntaxes of the equations (Python).
// ---------------------------------------------------------------------------

struct Eval<'a> {
    s: &'a [u8],
    i: usize,
    vars: &'a [(String, f64)],
}

impl Eval<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i] == b' ' {
            self.i += 1;
        }
    }
    fn eat(&mut self, t: &str) -> bool {
        self.ws();
        if self.s[self.i..].starts_with(t.as_bytes()) {
            self.i += t.len();
            true
        } else {
            false
        }
    }
    fn expr(&mut self) -> f64 {
        let mut v = self.term();
        loop {
            if self.eat("+") {
                v += self.term();
            } else if self.eat("-") {
                v -= self.term();
            } else {
                return v;
            }
        }
    }
    fn term(&mut self) -> f64 {
        let mut v = self.unary();
        loop {
            self.ws();
            if self.s[self.i..].starts_with(b"**") {
                return v;
            }
            if self.eat("*") {
                v *= self.unary();
            } else if self.eat("/") {
                v /= self.unary();
            } else {
                return v;
            }
        }
    }
    fn unary(&mut self) -> f64 {
        if self.eat("-") { -self.unary() } else { self.pow() }
    }
    fn pow(&mut self) -> f64 {
        let b = self.primary();
        if self.eat("**") { b.powf(self.unary()) } else { b }
    }
    fn primary(&mut self) -> f64 {
        self.ws();
        if self.eat("(") {
            let v = self.expr();
            assert!(self.eat(")"), "missing )");
            return v;
        }
        if self.eat("math.exp") {
            assert!(self.eat("("));
            let v = self.expr();
            assert!(self.eat(")"));
            return v.exp();
        }
        let c = self.s[self.i];
        if c.is_ascii_digit() || c == b'.' {
            let st = self.i;
            while self.i < self.s.len() {
                let c = self.s[self.i];
                let exp_sign = (c == b'-' || c == b'+') && matches!(self.s[self.i - 1], b'e' | b'E') && self.i > st;
                if c.is_ascii_digit() || c == b'.' || c == b'e' || c == b'E' || exp_sign {
                    self.i += 1;
                } else {
                    break;
                }
            }
            return std::str::from_utf8(&self.s[st..self.i]).unwrap().parse().unwrap();
        }
        let st = self.i;
        while self.i < self.s.len() && (self.s[self.i].is_ascii_alphanumeric() || self.s[self.i] == b'_') {
            self.i += 1;
        }
        let name = std::str::from_utf8(&self.s[st..self.i]).unwrap();
        self.vars.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("unknown variable {name}")).1
    }
}

/// Value of the right-hand side of a Python equation line.
fn eval_python(line: &str, vars: &[(String, f64)]) -> f64 {
    let rhs = line.split_once(" = ").unwrap().1;
    let mut e = Eval { s: rhs.as_bytes(), i: 0, vars };
    let v = e.expr();
    e.ws();
    assert_eq!(e.i, rhs.len(), "trailing text in {rhs}");
    v
}

/// Largest relative disagreement between the printed actual-unit equations (6 significant digits
/// requested) and `predict_point`, over the runs, their midpoints and the centre of the box.
fn equation_error(p: &Project, rid: u64) -> Option<f64> {
    let fit = sdoe::results::fit_for(p, rid).ok()?;
    // The equation of a nonlinear model is its formula; a Gaussian process
    // has none.
    if fit.nonlinear.is_some() || fit.gp.is_some() {
        return None;
    }
    let name = &p.responses[p.response_index(rid).unwrap()].name;
    let eqs = equations(p, &fit, name, true, Syntax::Python, 6);
    if eqs.iter().any(|e| e.text.starts_with('#')) {
        return None;
    }
    // Conditions of categorical factors in the form "Name = Level".
    let mut conds: Vec<Vec<(usize, String)>> = Vec::new();
    for e in &eqs {
        let mut v = Vec::new();
        if !e.condition.is_empty() {
            for part in e.condition.split(", ") {
                let (n, l) = part.split_once(" = ")?;
                let fi = p.factors.iter().position(|f| f.name == n && f.is_categorical())?;
                v.push((fi, l.to_string()));
            }
        }
        conds.push(v);
    }
    let pts: Vec<Vec<Option<Coded>>> = {
        let runs: Vec<Vec<Option<Coded>>> = fit.input.rows.iter().map(|&r| p.coded_run(&p.runs[r])).collect();
        let mut v = runs.clone();
        for w in runs.windows(2) {
            let mid: Vec<Option<Coded>> = w[0]
                .iter()
                .zip(&w[1])
                .map(|(a, b)| match (a, b) {
                    (Some(Coded::Num(x)), Some(Coded::Num(y))) => Some(Coded::Num((x + y) / 2.0)),
                    _ => *a,
                })
                .collect();
            v.push(mid);
        }
        v
    };
    let mut worst = 0.0f64;
    let mut checked = Vec::new();
    for pt in &pts {
        let Some(pr) = fit.predict_point(pt, 0.05) else { continue };
        if !pr.y.is_finite() {
            continue;
        }
        let level = |fi: usize| match pt[fi] {
            Some(Coded::Level(l)) => p.factors[fi].cat_levels()[l].clone(),
            _ => String::new(),
        };
        let matching: Vec<usize> = (0..eqs.len()).filter(|&k| conds[k].iter().all(|(fi, l)| level(*fi) == *l)).collect();
        let [k] = matching[..] else { return None };
        let vars: Vec<(String, f64)> = (0..p.factors.len())
            .filter_map(|fi| {
                // Linear decoding, so that midpoints of discrete factors are not snapped to a level.
                let Some(Coded::Num(x)) = pt[fi] else { return None };
                let f = &p.factors[fi];
                let v = match f.kind {
                    FactorKind::Mixture { low, .. } => low + x * p.mixture_coding().span(),
                    _ => {
                        let (c, h) = f.center_half();
                        c + x * h
                    }
                };
                Some((sanitize_ident(&f.name), v))
            })
            .collect();
        checked.push((eval_python(&eqs[k].text, &vars), pr.y));
    }
    let scale = checked.iter().map(|c| c.1.abs()).sum::<f64>() / checked.len().max(1) as f64;
    for (printed, y) in checked {
        worst = worst.max((printed - y).abs() / y.abs().max(scale));
    }
    Some(worst)
}

fn two_factor_project() -> Project {
    serde_json::from_value(project(vec![cont(1, -1.0, 1.0), cont(2, -1.0, 1.0)])).unwrap()
}

fn linear_data(ys: &[f64]) -> Vec<(Vec<f64>, f64)> {
    let n = ys.len();
    ys.iter().enumerate().map(|(i, y)| (vec![-1.0 + 2.0 * i as f64 / (n - 1) as f64], *y)).collect()
}

fn block_project() -> Json {
    // 2^3 full factorial; C is a block factor with a small effect.
    let mut f3 = cat(3, &["1", "2"]);
    f3["role"] = json!("block");
    let mut data = Vec::new();
    for r in 0..8u32 {
        let (a, b) = (if r & 1 == 1 { 1.0 } else { -1.0 }, if r & 2 == 2 { 1.0 } else { -1.0 });
        let c = r >> 2 & 1;
        let cs = if c == 1 { -1.0 } else { 1.0 };
        let y = 5.0 + 0.5 * a + 0.6 * b + 0.7 * a * b + 0.1 * cs;
        data.push((vec![a, b, 0.0], y, c));
    }
    let mut p = build(vec![cont(1, -1.0, 1.0), cont(2, -1.0, 1.0), f3], &data.iter().map(|d| (vec![d.0[0], d.0[1]], d.1)).collect::<Vec<_>>());
    for (i, d) in data.iter().enumerate() {
        p["runs"][i]["settings"]["3"] = json!(if d.2 == 0 { "1" } else { "2" });
    }
    p
}

// ---------------------------------------------------------------------------
// Evaluation
// ---------------------------------------------------------------------------

fn eval_project(factors: Vec<Json>) -> Project {
    serde_json::from_value(project(factors)).unwrap()
}

fn coded(p: &Project, pts: &[&[f64]]) -> Vec<Vec<Option<Coded>>> {
    pts.iter().map(|x| x.iter().enumerate().map(|(i, v)| p.code(i, &Value::Num(*v))).collect()).collect()
}

// ---------------------------------------------------------------------------
// Conditions
// ---------------------------------------------------------------------------

fn condition_project() -> Project {
    let mut f1 = cont(1, -10.0, 10.0);
    f1["name"] = json!("P<Q");
    let mut p = project(vec![f1, cont(2, 0.0, 1.0), cont(3, 0.0, 1.0)]);
    p["factors"][1]["name"] = json!("Temp");
    serde_json::from_value(p).unwrap()
}

/// With a factor at 1000..1010 and the model A + A^2, the printed coefficients at 6 digits
/// cancelled and the equation was 0.4 % off.
#[test]
fn actual_unit_equation_matches_predict_for_a_large_factor_centre() {
    let data: Vec<(Vec<f64>, f64)> = (0..12)
        .map(|i| {
            let a = 1000.0 + 10.0 * i as f64 / 11.0;
            let z = a - 1005.0;
            (vec![a], 13.0 + 0.5 * z + 0.1 * z * z + 0.01 * ((i * 7 % 5) as f64 - 2.0))
        })
        .collect();
    let mut e = engine_with_project(&build(vec![cont(1, 1000.0, 1010.0)], &data));
    set_model(&mut e, "A + A^2", None);
    let err = equation_error(&e.project, RID).unwrap();
    assert!(err < 1e-9, "relative difference {err:e}");
    let text = call(&mut e, "analysis.equation", json!({"response": "100", "units": "actual", "syntax": "python"}))["text"].as_str().unwrap().to_string();
    assert!(text.contains("F1"), "{text}");
}

/// The printed actual-unit equation of every example response reproduces predict_point.
#[test]
fn actual_unit_equations_of_all_examples_match_predict() {
    let dir = format!("{}/../examples", env!("CARGO_MANIFEST_DIR"));
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| n.ends_with("-data.sdoe")).collect();
    names.sort();
    assert!(names.len() >= 30);
    let mut compared = 0;
    for n in names {
        let p = sdoe::io::load_project(&example_text(&n)).unwrap();
        for r in &p.responses {
            if let Some(err) = equation_error(&p, r.id) {
                assert!(err < 1e-9, "{n} {}: relative difference {err:e}", r.name);
                compared += 1;
            }
        }
    }
    assert!(compared >= 50, "only {compared} responses compared");
}

/// The "too many combinations" message was returned as equation text, which is not code.
#[test]
fn too_many_combinations_message_is_a_comment_in_code_syntaxes() {
    let mut e = engine_with_example("field-pricing-page-test-data.sdoe");
    let rids: Vec<String> = e.project.responses.iter().map(|r| r.id.to_string()).collect();
    let mut seen = 0;
    for rid in rids {
        let plain = call(&mut e, "analysis.equation", json!({"response": rid, "units": "actual", "syntax": "plain"}))["text"].as_str().unwrap().to_string();
        if !plain.contains("Too many") {
            continue;
        }
        seen += 1;
        for (syn, start) in [("python", "# "), ("c", "// "), ("latex", "% "), ("excel", "=NA()")] {
            let t = call(&mut e, "analysis.equation", json!({"response": rid, "units": "actual", "syntax": syn}))["text"].as_str().unwrap().to_string();
            assert!(t.starts_with(start), "{syn}: {t}");
            assert!(t.contains("Too many"), "{syn}: {t}");
        }
    }
    assert!(seen > 0, "no response of the example triggers the message");
}

/// `A*1` dropped A because 1 was the empty set of terms; `1` is the identity of a product, as in R.
#[test]
fn one_is_the_identity_in_a_formula_product() {
    use sdoe::model::terms::{format_formula, parse_formula};
    let p = two_factor_project();
    let f = |s: &str| format_formula(&p, &parse_formula(&p, s).unwrap());
    assert_eq!(f("A*1"), f("A"));
    assert_eq!(f("A + B*1"), f("A + B"));
    assert_eq!(f("1*A*B"), f("A*B"));
    assert_eq!(f("A*(1+B)"), f("A + A*B"));
    assert_eq!(f("(1+A)^2"), f("A"));
    // 0 is accepted as "no term" (R's "+ 0"), other numbers get a message.
    assert_eq!(f("A + 0"), f("A"));
    let err = parse_formula(&p, "A + 2").unwrap_err();
    assert!(err.contains("not a term"), "{err}");
}

/// A constant response gave an intercept t of inf.
#[test]
fn constant_response_has_blank_t_p_and_press() {
    let mut e = engine_with_project(&build(vec![cont(1, -1.0, 1.0)], &linear_data(&[5.0; 6])));
    set_model(&mut e, "A", None);
    let fit = call(&mut e, "analysis.fit", json!({"response": "100"}));
    let c = &fit["coefficients"];
    for r in rows(c) {
        assert_eq!(r[col(c, "t")], "", "t of {}: {r:?}", r[0]);
        assert_eq!(r[col(c, "p")], "", "p of {}: {r:?}", r[0]);
    }
    assert_eq!(stat(&fit, "PRESS"), "");
}

/// A saturated fit printed rounding noise (3e-30) as the residual SS at df 0.
#[test]
fn saturated_fit_prints_zero_residual_ss() {
    let mut e = engine_with_project(&build(vec![cont(1, -1.0, 1.0)], &[(vec![-1.0], 0.1), (vec![1.0], 0.3)]));
    set_model(&mut e, "A", None);
    let fit = call(&mut e, "analysis.fit", json!({"response": "100"}));
    let a = &fit["anova"];
    let r = row_of(a, "Residual");
    assert_eq!(r[col(a, "df")], "0");
    assert_eq!(r[col(a, "Sum of squares")], "0");
}

/// With exact replicates and a real lack of fit, F was blank while p read "< 0.0001".
#[test]
fn lack_of_fit_with_zero_pure_error_shows_f_and_p_together() {
    let data = [(-1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, 1.0), (1.0, 0.0), (1.0, 0.0)].map(|(a, y)| (vec![a], y));
    let mut e = engine_with_project(&build(vec![cont(1, -1.0, 1.0)], &data));
    set_model(&mut e, "A", None);
    let fit = call(&mut e, "analysis.fit", json!({"response": "100"}));
    let a = &fit["anova"];
    let r = row_of(a, "Lack of fit");
    assert_eq!(r[col(a, "F")], "inf");
    assert_eq!(r[col(a, "p")], "< 0.0001");
}

/// PRESS and predicted R² were blank with no explanation when a run has leverage 1.
#[test]
fn blank_press_comes_with_a_note() {
    let data = [(-1.0, 1.0), (-1.0, 1.2), (0.0, 0.2), (1.0, 2.0), (1.0, 2.3)].map(|(a, y)| (vec![a], y));
    let mut e = engine_with_project(&build(vec![cont(1, -1.0, 1.0)], &data));
    set_model(&mut e, "A + A^2", None);
    let fit = call(&mut e, "analysis.fit", json!({"response": "100"}));
    assert_eq!(stat(&fit, "PRESS"), "");
    let w: Vec<String> = fit["warnings"].as_array().unwrap().iter().map(|w| w.as_str().unwrap().to_string()).collect();
    assert!(w.iter().any(|w| w.contains("PRESS") && w.contains("leverage 1")), "{w:?}");
}

/// Lenth's PSE took the block effect into account.
#[test]
fn lenth_pse_excludes_block_columns() {
    let p: Project = serde_json::from_value(block_project()).unwrap();
    let mut e = engine_with_project(&block_project());
    set_model(&mut e, "A + B + C + A*B", None);
    let _ = p;
    let fit = sdoe::results::fit_for(&e.project, RID).unwrap();
    let sc = sdoe::model::effects::screen(&fit, 0.05);
    let get = |l: &str| sc.effects.iter().find(|e| e.label == l).unwrap().effect.abs();
    let abs = [get("A"), get("B"), get("A*B")];
    assert!((abs[0] - 1.0).abs() < 1e-9 && (abs[1] - 1.2).abs() < 1e-9 && (abs[2] - 1.4).abs() < 1e-9, "{abs:?}");
    let mut v = abs.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    let s0 = 1.5 * v[1];
    let trimmed: Vec<f64> = v.iter().cloned().filter(|a| *a < 2.5 * s0).collect();
    let mut t = trimmed.clone();
    t.sort_by(|a, b| a.total_cmp(b));
    let expected = 1.5 * t[t.len() / 2];
    assert!((sc.pse - expected).abs() < 1e-9, "pse {} expected {expected}", sc.pse);
}

/// Groups without a finite S/N ratio entered the table and the level means.
#[test]
fn robustness_leaves_out_groups_with_non_finite_sn() {
    let data = [(-1.0, 4.0), (-1.0, 5.0), (0.0, 0.0), (0.0, 2.0), (1.0, 6.0), (1.0, 7.0), (1.0, 8.0)].map(|(a, y)| (vec![a], y));
    let mut e = engine_with_project(&build(vec![cont(1, -1.0, 1.0)], &data));
    let out = call(&mut e, "analysis.robustness", json!({"response": "100", "sn": "larger"}));
    assert_eq!(out["excluded"], json!(1));
    assert_eq!(rows(&out["table"]).len(), 2);
    assert!(out["note"].as_str().unwrap().contains("1 setting group"));
    for r in rows(&out["table"]) {
        assert!(r.last().unwrap().parse::<f64>().unwrap().is_finite(), "{r:?}");
    }
}

/// Box-Cox used the rows that the current transform keeps, so a negative run vanished under sqrt.
#[test]
fn box_cox_uses_all_usable_runs_regardless_of_the_transform() {
    let data = linear_data(&[1.0, 2.0, 4.0, 3.0, 6.0, -1.0]);
    let mut e = engine_with_project(&build(vec![cont(1, -1.0, 1.0)], &data));
    set_model(&mut e, "A", Some("sqrt"));
    let fit = sdoe::results::fit_for(&e.project, RID).unwrap();
    assert_eq!(fit.input.skipped_transform, 1);
    let err = sdoe::model::effects::box_cox(&fit, 0.05).unwrap_err();
    assert!(err.contains("positive"), "{err}");
    // With positive responses the profile does not depend on the transform in use.
    let data = linear_data(&[1.0, 2.0, 4.0, 3.0, 6.0, 5.0]);
    let mut e = engine_with_project(&build(vec![cont(1, -1.0, 1.0)], &data));
    set_model(&mut e, "A", None);
    let a = sdoe::model::effects::box_cox(&sdoe::results::fit_for(&e.project, RID).unwrap(), 0.05).unwrap();
    set_model(&mut e, "A", Some("ln"));
    let b = sdoe::model::effects::box_cox(&sdoe::results::fit_for(&e.project, RID).unwrap(), 0.05).unwrap();
    assert_eq!(a.ln_sse, b.ln_sse);
}

/// Runs outside the factor range gave D-efficiency 1555 % with no warning.
#[test]
fn evaluate_warns_about_runs_outside_the_factor_range() {
    use sdoe::design::evaluate::evaluate;
    use sdoe::model::terms::parse_formula;
    let p = eval_project(vec![cont(1, 0.0, 10.0), cont(2, 0.0, 10.0)]);
    let terms = parse_formula(&p, "A + B").unwrap();
    let pts = coded(&p, &[&[0.0, 0.0], &[100.0, 0.0], &[0.0, 100.0], &[50.0, 50.0], &[1.0, 1.0]]);
    let ev = evaluate(&p, &pts, &terms, &Default::default()).unwrap();
    assert!(ev.warnings.iter().any(|w| w.contains("outside the factor ranges")), "{:?}", ev.warnings);
    let inside = coded(&p, &[&[0.0, 0.0], &[10.0, 0.0], &[0.0, 10.0], &[10.0, 10.0], &[5.0, 5.0]]);
    let ev = evaluate(&p, &inside, &terms, &Default::default()).unwrap();
    assert!(!ev.warnings.iter().any(|w| w.contains("outside")), "{:?}", ev.warnings);
}

/// Runs that break the mixture bounds or total are reported.
#[test]
fn evaluate_warns_about_mixture_bound_violations() {
    use sdoe::design::evaluate::evaluate;
    use sdoe::model::terms::parse_formula;
    let mut p = eval_project(vec![mix(1, 0.0, 1.0), mix(2, 0.0, 1.0), mix(3, 0.0, 1.0)]);
    p.mixture_total = 1.0;
    let terms = parse_formula(&p, "A + B + C").unwrap();
    let pts = coded(&p, &[&[1.0, 0.0, 0.0], &[0.0, 1.0, 0.0], &[0.0, 0.0, 1.0], &[0.5, 0.5, 0.5], &[0.3, 0.3, 0.4]]);
    let ev = evaluate(&p, &pts, &terms, &Default::default()).unwrap();
    assert!(ev.warnings.iter().any(|w| w.contains("mixture bounds or total")), "{:?}", ev.warnings);
}

/// For a rank-deficient design A and the standard errors describe only the kept sub-model.
#[test]
fn evaluate_leaves_a_blank_for_a_rank_deficient_design() {
    use sdoe::design::evaluate::evaluate;
    use sdoe::model::terms::parse_formula;
    let p = eval_project(vec![cont(1, -1.0, 1.0)]);
    let terms = parse_formula(&p, "A + A^2").unwrap();
    let pts = coded(&p, &[&[-1.0], &[1.0]]);
    let ev = evaluate(&p, &pts, &terms, &Default::default()).unwrap();
    assert!(ev.rank < ev.p);
    assert!(ev.a_value.is_nan(), "A = {}", ev.a_value);
    assert!(ev.warnings.iter().any(|w| w.contains("A is blank")), "{:?}", ev.warnings);
    let full = coded(&p, &[&[-1.0], &[0.0], &[1.0], &[1.0]]);
    assert!(evaluate(&p, &full, &terms, &Default::default()).unwrap().a_value.is_finite());
}

#[test]
fn condition_accepts_a_unicode_minus() {
    use sdoe::condition::parse;
    let p = condition_project();
    let c = parse(&p, 2, "A < \u{2212}5").unwrap();
    assert_eq!(c.values, vec![Value::Num(-5.0)]);
}

#[test]
fn condition_rejects_chained_comparisons_clearly() {
    use sdoe::condition::parse;
    let p = condition_project();
    let err = parse(&p, 2, "A<5<6").unwrap_err();
    assert!(err.contains("one comparison"), "{err}");
}

/// A bound that leaves the condition true at one point only, or at all points but one, is rejected.
#[test]
fn condition_extent_rule_is_symmetric() {
    use sdoe::condition::parse;
    let p = condition_project();
    for ok in ["A < 5", "A <= 5", "A > 5", "A >= 5", "A < 9.99", "A > -9.99"] {
        parse(&p, 2, ok).unwrap_or_else(|e| panic!("{ok}: {e}"));
    }
    for single in ["A <= -10", "A >= 10"] {
        let err = parse(&p, 2, single).unwrap_err();
        assert!(err.contains("single value"), "{single}: {err}");
    }
    for always in ["A <= 10", "A >= -10", "A < 10", "A > -10", "A <= 11", "A >= -11"] {
        let err = parse(&p, 2, always).unwrap_err();
        assert!(err.contains("always true"), "{always}: {err}");
    }
    for never in ["A > 10", "A > 11", "A < -10", "A < -11", "A >= 11", "A <= -11"] {
        let err = parse(&p, 2, never).unwrap_err();
        assert!(err.contains("never true"), "{never}: {err}");
    }
}

/// A quoted or bracketed factor name may contain operator characters.
#[test]
fn condition_names_with_operator_characters_can_be_quoted() {
    use sdoe::condition::parse;
    let p = condition_project();
    for text in ["\"P<Q\" < 3", "[P<Q] < 3", "`P<Q` < 3", "  [P<Q]<3"] {
        let c = parse(&p, 2, text).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(c.factor, p.factors[0].id);
        assert_eq!(c.values, vec![Value::Num(3.0)]);
    }
    assert!(parse(&p, 2, "P<Q < 3").is_err());
}

// ---------------------------------------------------------------------------
// Interactions with conditional factors on some levels of a categorical parent
// ---------------------------------------------------------------------------

/// Residuals of y after least squares on the columns of x.
fn residuals(x: &sdoe::linalg::Mat, y: &[f64]) -> Vec<f64> {
    let d = sdoe::linalg::LsqDecomp::new(x, 1e-8);
    let xk = x.select_cols(&d.kept);
    let b = d.solve(y);
    (0..x.rows).map(|i| y[i] - (0..b.len()).map(|j| xk[(i, j)] * b[j]).sum::<f64>()).collect()
}

/// Model matrix with full effect coding (k - 1 columns per categorical
/// factor in every term), as before restrictions existed.
fn full_matrix(p: &Project, terms: &[sdoe::model::terms::Term], pts: &[Vec<Option<Coded>>]) -> sdoe::linalg::Mat {
    let conds = sdoe::condition::coded_conditions(p);
    let rows: Vec<Vec<f64>> = pts
        .iter()
        .map(|pt| {
            let act = sdoe::condition::activity(&conds, pt);
            let mut row = vec![1.0];
            for t in terms {
                let mut cols: Vec<f64> = vec![1.0];
                for &(f, pw) in &t.0 {
                    let on = act[f] != Some(false);
                    let vals: Vec<f64> = match (&p.factors[f].kind, pt[f]) {
                        (FactorKind::Categorical { levels }, Some(Coded::Level(l))) => {
                            let k = levels.len();
                            (0..k - 1).map(|c| if !on { 0.0 } else if l == c { 1.0 } else if l == k - 1 { -1.0 } else { 0.0 }).collect()
                        }
                        (_, Some(c)) if on => vec![c.num().powi(pw as i32)],
                        _ => vec![0.0],
                    };
                    cols = cols.iter().flat_map(|a| vals.iter().map(move |b| a * b)).collect();
                }
                row.extend(cols);
            }
            row
        })
        .collect();
    sdoe::linalg::Mat::from_rows(&rows)
}

/// A factor that applies on some levels of a categorical parent: its
/// interaction with the parent keeps one column fewer than the allowed
/// levels, the model has no aliased columns, and it spans the same space as
/// the full coding (so fits do not change).
#[test]
fn restricted_interaction_columns_span_the_full_coding() {
    use sdoe::linalg::LsqDecomp;
    use sdoe::model::terms::{ModelLayout, parse_formula};
    // (levels of G, condition of F, expected allowed levels)
    let cases: [(&[&str], &str, &[usize]); 4] = [
        (&["Air", "N2", "Ar"], "A != Air", &[1, 2]),
        (&["a", "b", "c", "d"], "A = a, c", &[0, 2]),
        (&["a", "b", "c", "d"], "A = b, c, d", &[1, 2, 3]),
        (&["a", "b", "c", "d", "e"], "A != e", &[0, 1, 2, 3]),
    ];
    for (levels, cond, allowed) in cases {
        let mut p = eval_project(vec![cat(1, levels), cont(2, -1.0, 1.0), cont(3, -1.0, 1.0)]);
        p.factors[1].condition = Some(sdoe::condition::parse(&p, 1, cond).unwrap());
        let terms = parse_formula(&p, "A + B + C + A*B + A*C + B*C + B^2").unwrap();
        let layout = ModelLayout::new(&p, &terms);
        let ab = terms.iter().position(|t| sdoe::model::terms::term_label(&p, t) == "A*B").unwrap();
        let r = &layout.restricted[ab];
        assert_eq!(r.len(), 1, "{cond}");
        assert_eq!(r[0].allowed, allowed, "{cond}");
        assert_eq!(layout.term_columns(ab).len(), allowed.len() - 1, "{cond}");
        // A*C has no restriction.
        let ac = terms.iter().position(|t| sdoe::model::terms::term_label(&p, t) == "A*C").unwrap();
        assert!(layout.restricted[ac].is_empty());
        // Runs: every level crossed with B and C on 3 levels.
        let mut pts = Vec::new();
        for l in 0..levels.len() {
            for b in [-1.0, 0.0, 1.0] {
                for c in [-1.0, 0.0, 1.0] {
                    pts.push(vec![Some(Coded::Level(l)), Some(Coded::Num(b)), Some(Coded::Num(c))]);
                }
            }
        }
        let rows: Vec<Vec<f64>> = pts.iter().map(|pt| layout.row(pt).unwrap()).collect();
        let x = sdoe::linalg::Mat::from_rows(&rows);
        let d = LsqDecomp::new(&x, 1e-8);
        assert!(d.dropped.is_empty(), "{cond}: aliased columns {:?}", d.dropped);
        let full = full_matrix(&p, &terms, &pts);
        assert_eq!(LsqDecomp::new(&full, 1e-8).rank(), d.rank(), "{cond}");
        let y: Vec<f64> = (0..pts.len()).map(|i| ((i * 37 % 11) as f64).sin() + i as f64 * 0.1).collect();
        let (r1, r2) = (residuals(&x, &y), residuals(&full, &y));
        for (a, b) in r1.iter().zip(&r2) {
            assert!((a - b).abs() < 1e-9, "{cond}: residuals {a} vs {b}");
        }
    }
}

/// The restriction follows a chain of conditions, and the evaluation of an
/// optimal design for the default quadratic model has no aliased terms.
#[test]
fn restricted_interactions_through_a_chain_and_in_designs() {
    let mut e = engine_with_project(&project(vec![cat(1, &["Air", "N2", "Ar"]), cont(2, -1.0, 1.0), cont(3, -1.0, 1.0)]));
    call(&mut e, "sheet.set", json!({"sheet": "factors", "row": 1, "col": 8, "text": "A != Air"}));
    call(&mut e, "sheet.set", json!({"sheet": "factors", "row": 2, "col": 8, "text": "B > 0"}));
    let terms = sdoe::model::terms::parse_formula(&e.project, "A + B + C + A*C + B*C").unwrap();
    let layout = sdoe::model::terms::ModelLayout::new(&e.project, &terms);
    // C applies only where B applies, so only where A is N2 or Ar.
    let ac = terms.iter().position(|t| sdoe::model::terms::term_label(&e.project, t) == "A*C").unwrap();
    assert_eq!(layout.restricted[ac][0].allowed, vec![1, 2]);
    assert_eq!(layout.restricted[ac][0].by, vec![2]);
    call(&mut e, "design.preview", json!({"method": "optimal", "options": {"model": "quadratic", "runs": 20}}));
    let ev = call(&mut e, "evaluate.run", json!({"source": "preview"}));
    assert!(!ev["warnings"].to_string().contains("aliased"), "{}", ev["warnings"]);
    let power = ev["power"]["rows"].as_array().unwrap();
    let ab = power.iter().find(|r| r[0] == json!("A*B")).expect("A*B power row");
    assert_eq!(ab[1], json!("1"));
    // One column A[N2]*B: the slopes of B for N2 and Ar differ by twice its
    // coefficient, so at Effect / sigma = 2 the coefficient is 1 and the
    // noncentrality is 1 / se^2.
    let se_row = ev["table"]["rows"].as_array().unwrap().iter().find(|r| r[0] == json!("A[N2]*B")).expect("A[N2]*B column").clone();
    let se: f64 = se_row[1].as_str().unwrap().parse().unwrap();
    let df: f64 = ev["stats"].as_array().unwrap().iter().find(|s| s[0] == json!("Residual df")).unwrap()[1].as_str().unwrap().parse().unwrap();
    let want = sdoe::design::power::power_at(1.0 / (se * se), 1.0, df, 0.05);
    let got: f64 = ab[2].as_str().unwrap().trim_end_matches(" %").parse().unwrap();
    // The table rounds se to 4 decimals and power to 0.1 %.
    assert!((got - 100.0 * want).abs() < 0.2, "power {got} %, from se {se}: {} %", 100.0 * want);
}

/// A factor that applies on some values of a discrete parent: presets leave
/// out the powers of the parent that those values cannot estimate.
#[test]
fn presets_leave_out_powers_a_discrete_condition_cannot_estimate() {
    let mut e = engine_with_project(&project(vec![disc(1, &[1.0, 2.0, 3.0, 4.0]), cont(2, -1.0, 1.0)]));
    call(&mut e, "sheet.set", json!({"sheet": "factors", "row": 1, "col": 8, "text": "A <= 2"}));
    let terms: Vec<String> = sdoe::model::terms::preset_terms(&e.project, sdoe::model::terms::Preset::Cubic, false)
        .iter()
        .map(|t| sdoe::model::terms::term_label(&e.project, t))
        .collect();
    assert!(terms.contains(&"A*B".to_string()), "{terms:?}");
    assert!(!terms.iter().any(|t| t.starts_with("A^2*B") || t.starts_with("A^3*B")), "{terms:?}");
    call(&mut e, "design.preview", json!({"method": "full_factorial", "options": {"levels": 4}}));
    let ev = call(&mut e, "evaluate.run", json!({"source": "preview", "preset": "cubic"}));
    assert!(!ev["warnings"].to_string().contains("aliased"), "{}", ev["warnings"]);
    // One allowed value: the interaction repeats the main effect of B.
    call(&mut e, "sheet.set", json!({"sheet": "factors", "row": 1, "col": 8, "text": "A <= 1"}));
    let terms: Vec<String> = sdoe::model::terms::preset_terms(&e.project, sdoe::model::terms::Preset::Quadratic, false)
        .iter()
        .map(|t| sdoe::model::terms::term_label(&e.project, t))
        .collect();
    assert!(!terms.iter().any(|t| t.contains("A*B")), "{terms:?}");
}
