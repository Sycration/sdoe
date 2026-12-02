//! Python script export, the counterpart of the R script (`rscript`): the
//! runs in actual units, the coding of the model columns, a refit of each
//! response's model with statsmodels (least squares, generalised linear
//! models, mixed models; variance models by REML in numpy) and a
//! comparison of every value with sdoe's, then the design evaluation.
//! The analysis functions are in `pyscript_lib.py`.

use crate::analysis::center_point;
use crate::condition::{CondOp, coded_conditions, run_activity};
use crate::constraint::{CodedConstraints, Constraint, LinOp};
use crate::model::fit::{AnovaRow, Fit};
use crate::model::terms::{ColPart, ModelLayout, format_formula};
use crate::project::{Distribution, FactorKind, Link, Project, Transform, Value};
use crate::results::fit_for;
use crate::rscript::{Names, add_restricted, cell, comment, goal_at_centre, group_column, kind_text, names, num, power_is_odd, term_variable, validation_stats, with_units};
use crate::stats;
use std::fmt::Write;

const LIB: &str = include_str!("pyscript_lib.py");

/// Python number literal (exact; NaN and infinities through numpy).
fn pnum(x: f64) -> String {
    if x.is_nan() {
        "np.nan".into()
    } else if x.is_infinite() {
        if x > 0.0 { "np.inf".into() } else { "-np.inf".into() }
    } else {
        num(x)
    }
}

/// Python string literal.
fn pstr(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

fn pstrs(v: &[String]) -> String {
    format!("[{}]", v.iter().map(|s| pstr(s)).collect::<Vec<_>>().join(", "))
}

fn heading(out: &mut String, title: &str) {
    let t = format!("# {} ", comment(title));
    let pad = 80usize.saturating_sub(t.chars().count()).max(4);
    let _ = writeln!(out, "\n{t}{}\n", "-".repeat(pad));
}

/// Coded column of a categorical level.
fn cat_column(var: &str, level: &str) -> String {
    format!("{var}[{level}]")
}

/// Python names and parts of the model columns of a layout (only the
/// columns of the terms in `included`), and the term labels with their
/// columns.
#[allow(clippy::type_complexity)]
fn columns(p: &Project, n: &Names, layout: &ModelLayout, included: &[usize]) -> (Vec<(String, Vec<(String, u32)>)>, Vec<(String, Vec<String>)>, Vec<usize>) {
    let mut cols = Vec::new();
    let mut idx = Vec::new();
    for (ci, c) in layout.columns.iter().enumerate() {
        let parts: Vec<(String, u32)> = match c.term {
            None => Vec::new(),
            Some(ti) if !included.contains(&ti) => continue,
            Some(ti) => c
                .parts
                .iter()
                .map(|part| match *part {
                    ColPart::Num { factor, power } => (n.factors[factor].clone(), power),
                    ColPart::Cat { factor, level, .. } => (cat_column(&term_variable(n, layout, ti, factor, 1), &p.factors[factor].cat_levels()[level]), 1),
                })
                .collect(),
        };
        let name = if c.term.is_none() {
            "(Intercept)".to_string()
        } else {
            parts.iter().map(|(v, pw)| if *pw > 1 { format!("{v}^{pw}") } else { v.clone() }).collect::<Vec<_>>().join(":")
        };
        cols.push((name, parts));
        idx.push(ci);
    }
    let terms = included
        .iter()
        .map(|&ti| {
            let names: Vec<String> = layout.term_columns(ti).iter().filter_map(|c| idx.iter().position(|x| x == c).map(|k| cols[k].0.clone())).collect();
            (layout.term_labels[ti].clone(), names)
        })
        .collect();
    (cols, terms, idx)
}

fn columns_literal(cols: &[(String, Vec<(String, u32)>)]) -> String {
    let items: Vec<String> = cols
        .iter()
        .map(|(name, parts)| format!("({}, [{}])", pstr(name), parts.iter().map(|(v, pw)| format!("({}, {pw})", pstr(v))).collect::<Vec<_>>().join(", ")))
        .collect();
    format!("[\n        {},\n    ]", items.join(",\n        "))
}

fn terms_literal(terms: &[(String, Vec<String>)]) -> String {
    if terms.is_empty() {
        return "[]".into();
    }
    let items: Vec<String> = terms.iter().map(|(l, c)| format!("({}, {})", pstr(l), pstrs(c))).collect();
    format!("[\n        {},\n    ]", items.join(",\n        "))
}

/// Forward and inverse transform as Python functions of numpy arrays, and
/// whether the transform needs a finite check.
fn transform_code(t: Transform) -> (String, String, bool, String) {
    let ln = || ("np.log".to_string(), "np.exp".to_string(), true, "natural logarithm".to_string());
    match t {
        Transform::None => ("None".into(), "None".into(), false, String::new()),
        Transform::Ln => ln(),
        Transform::Power(l) if l == 0.0 => ln(),
        Transform::Log10 => ("np.log10".into(), "lambda z: 10.0 ** z".into(), true, "base-10 logarithm".into()),
        Transform::Sqrt => ("np.sqrt".into(), "lambda z: np.maximum(z, 0) ** 2".into(), true, "square root".into()),
        // As in sdoe: inverse and negative powers take positive responses,
        // and z <= 0 lies beyond every response (inf).
        Transform::Inverse => (
            "lambda v: np.where(np.asarray(v, dtype=float) > 0, 1 / np.asarray(v, dtype=float), np.nan)".into(),
            "lambda z: np.where(np.asarray(z) > 0, 1 / np.where(np.asarray(z) > 0, z, 1), np.inf)".into(),
            true,
            "inverse".into(),
        ),
        Transform::Power(l) => {
            let e = pnum(l);
            let neg = if l < 0.0 { "np.inf".to_string() } else if power_is_odd(l) { format!("-np.abs(z) ** (1 / {e})") } else { "0.0".to_string() };
            // Allowed values: y > 0 for negative powers, any y for odd
            // integer powers, y >= 0 otherwise.
            let fwd = if l < 0.0 {
                format!("lambda v: np.where(np.asarray(v, dtype=float) > 0, np.abs(np.asarray(v, dtype=float)) ** {e}, np.nan)")
            } else if power_is_odd(l) {
                format!("lambda v: np.sign(np.asarray(v, dtype=float)) * np.abs(np.asarray(v, dtype=float)) ** {e}")
            } else {
                format!("lambda v: np.where(np.asarray(v, dtype=float) >= 0, np.abs(np.asarray(v, dtype=float)) ** {e}, np.nan)")
            };
            (
                fwd,
                format!("lambda z: np.where(np.asarray(z) > 0, np.abs(z) ** (1 / {e}), {neg})"),
                true,
                format!("power {}", num(l)),
            )
        }
    }
}

fn dict(items: &[(String, f64)]) -> String {
    format!("{{{}}}", items.iter().map(|(k, v)| format!("{}: {}", pstr(k), pnum(*v))).collect::<Vec<_>>().join(", "))
}

fn runs_table(out: &mut String, p: &Project, n: &Names) {
    let conds = coded_conditions(p);
    let mut header = vec![n.run.clone(), n.std.clone(), n.kind.clone(), n.status.clone()];
    let mut dtypes = vec![(n.run.clone(), "int"), (n.std.clone(), "int"), (n.kind.clone(), "str"), (n.status.clone(), "str")];
    for (fi, f) in p.factors.iter().enumerate() {
        header.push(n.factors[fi].clone());
        dtypes.push((n.factors[fi].clone(), if f.is_categorical() { "str" } else { "float" }));
    }
    for r in &n.responses {
        header.push(r.clone());
        dtypes.push((r.clone(), "float"));
    }
    let q = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    let mut lines = vec![header.iter().map(|h| q(h)).collect::<Vec<_>>().join(",")];
    for (ri, run) in p.runs.iter().enumerate() {
        let act = run_activity(p, &conds, ri);
        let mut row = vec![run.run_order.to_string(), run.std_order.to_string(), q(&run.point_type), q(run.status.label())];
        for (fi, f) in p.factors.iter().enumerate() {
            let text = if act[fi] == Some(false) { None } else { cell(p, fi, run.settings.get(&f.id)) };
            row.push(match text {
                None => "NA".into(),
                Some(t) if f.is_categorical() => q(&t),
                Some(t) => t,
            });
        }
        for r in &p.responses {
            row.push(run.responses.get(&r.id).map(|v| num(*v)).unwrap_or_else(|| "NA".into()));
        }
        lines.push(row.join(","));
    }
    for r in p.responses.iter().filter(|r| !r.formula.is_empty()) {
        let _ = writeln!(out, "# {} is computed in sdoe as {}", r.name, r.formula.replace('\n', " "));
    }
    out.push_str("runs = pd.read_csv(io.StringIO(\"\\n\".join([\n");
    for l in &lines {
        let _ = writeln!(out, "    {},", pstr(l));
    }
    out.push_str("])), na_values=[\"NA\"], keep_default_na=False, dtype={\n");
    for (c, t) in &dtypes {
        let _ = writeln!(out, "    {}: {t},", pstr(c));
    }
    out.push_str("})\n");
}

fn value_list(p: &Project, fi: usize, values: &[Value]) -> String {
    match &p.factors[fi].kind {
        FactorKind::Categorical { .. } => pstrs(&values.iter().map(|v| match v {
            Value::Text(t) => t.clone(),
            Value::Num(x) => num(*x),
        }).collect::<Vec<_>>()),
        _ => format!("[{}]", values.iter().filter_map(|v| v.as_num()).map(pnum).collect::<Vec<_>>().join(", ")),
    }
}

fn op_test(p: &Project, x: &str, fi: usize, op: CondOp, values: &[Value]) -> String {
    let first = || values.first().and_then(|v| v.as_num()).map(pnum).unwrap_or_else(|| "np.nan".into());
    match op {
        CondOp::Lt => format!("test({x}, \"<\", {})", first()),
        CondOp::Le => format!("test({x}, \"<=\", {})", first()),
        CondOp::Gt => format!("test({x}, \">\", {})", first()),
        CondOp::Ge => format!("test({x}, \">=\", {})", first()),
        CondOp::Eq => format!("test({x}, \"in\", {})", value_list(p, fi, values)),
        CondOp::Ne => format!("test({x}, \"not in\", {})", value_list(p, fi, values)),
    }
}

fn coding(out: &mut String, p: &Project, n: &Names) {
    let conds = coded_conditions(p);
    let conditional: Vec<bool> = conds.iter().map(Option::is_some).collect();
    let mc = p.mixture_coding();
    out.push_str("# Model columns are in coded units, as in sdoe: continuous and discrete factors\n");
    out.push_str("# (value - centre) / half-range; mixture components pseudo-components; categorical\n");
    out.push_str("# factors effect (sum-to-zero) coding, one column per level except the last\n");
    out.push_str("# (named factor[level]); conditional factors 0 where they do not apply.\n\n");
    out.push_str("def code(d):\n    x = pd.DataFrame(index=d.index)\n    a = {}\n");
    // Parents first, so that chained conditions can use the parent's activity.
    let mut done = vec![false; p.factors.len()];
    fn emit(fi: usize, p: &Project, n: &Names, conditional: &[bool], done: &mut [bool], out: &mut String, depth: usize) {
        if done[fi] || !conditional[fi] || depth > p.factors.len() {
            return;
        }
        done[fi] = true;
        let Some(c) = p.factors[fi].condition.as_ref() else { return };
        let Some(pi) = p.factor_index(c.factor) else { return };
        emit(pi, p, n, conditional, done, out, depth + 1);
        let t = op_test(p, &format!("d[{}]", pstr(&n.factors[pi])), pi, c.op, &c.values);
        let e = if conditional[pi] { format!("within(a[{}], {t})", pstr(&n.factors[pi])) } else { t };
        let _ = writeln!(out, "    a[{}] = {e}", pstr(&n.factors[fi]));
    }
    for fi in 0..p.factors.len() {
        emit(fi, p, n, &conditional, &mut done, out, 0);
    }
    for (fi, f) in p.factors.iter().enumerate() {
        let name = &n.factors[fi];
        let col = format!("d[{}]", pstr(name));
        let wrap = |e: String| if conditional[fi] { format!("applies({e}, a[{}])", pstr(name)) } else { e };
        match &f.kind {
            FactorKind::Categorical { levels } if levels.len() < 2 => {
                let _ = writeln!(out, "    # {name} has a single level and no model columns.");
            }
            FactorKind::Categorical { levels } => {
                let _ = writeln!(out, "    x = x.join({})", wrap(format!("effect({col}, {}, {})", pstrs(levels), pstr(name))));
            }
            FactorKind::Mixture { low, .. } => {
                let _ = writeln!(out, "    x[{}] = {}", pstr(name), wrap(format!("(({col} - {}) / {}).to_numpy()", pnum(*low), pnum(mc.span()))));
            }
            _ => {
                let (c, h) = f.center_half();
                let _ = writeln!(out, "    x[{}] = {}", pstr(name), wrap(format!("(({col} - {}) / {}).to_numpy()", pnum(c), pnum(h))));
            }
        }
    }
    for (g, _, levels, name) in &n.restricted {
        for &l in levels {
            let lev = &p.factors[*g].cat_levels()[l];
            let _ = writeln!(out, "    x[{}] = x[{}]", pstr(&cat_column(name, lev)), pstr(&cat_column(&n.factors[*g], lev)));
        }
    }
    out.push_str("    return x\n\n\n");
    out.push_str("coded = code(runs)\n");
    out.push_str("# Design points (coded settings of every factor) for the lack-of-fit test.\npoints = coded.copy()\n");
    for r in &n.responses {
        let _ = writeln!(out, "coded[{0}] = runs[{0}]", pstr(r));
    }
    out.push_str("# Runs the models are fitted to; Validation and Test runs are predicted.\n");
    let _ = writeln!(out, "status = runs[{}].to_numpy()", pstr(&n.status));
    out.push_str("keep = np.isin(status, [\"Planned\", \"Done\"])\n");
}

fn centre(out: &mut String, p: &Project, n: &Names) {
    let pt = center_point(p);
    let items: Vec<String> = p
        .factors
        .iter()
        .enumerate()
        .map(|(fi, _)| {
            let text = match pt[fi].map(|c| p.decode(fi, c)) {
                Some(Value::Num(x)) => pnum(x),
                Some(Value::Text(t)) => pstr(&t),
                None => "None".into(),
            };
            format!("{}: [{text}]", pstr(&n.factors[fi]))
        })
        .collect();
    out.push_str("# Centre point (first level of categorical factors), used for the predictions.\n");
    let _ = writeln!(out, "centre = pd.DataFrame({{{}}})", items.join(", "));
    // Columns of numeric factors stay numeric when the value is missing.
    for (fi, f) in p.factors.iter().enumerate() {
        if !f.is_categorical() {
            let _ = writeln!(out, "centre[{0}] = centre[{0}].astype(float)", pstr(&n.factors[fi]));
        }
    }
    out.push_str("at = code(centre)\n");
}

/// The `folds` argument: the leave-one-out and k-fold folds of sdoe for
/// each run (NaN for runs the fit leaves out).
fn folds_arg(p: &Project, fit: &Fit) -> Option<String> {
    use crate::model::validate;
    let per_run = |folds: &[usize]| {
        let mut v = vec!["np.nan".to_string(); p.runs.len()];
        for (j, &ri) in fit.input.rows.iter().enumerate() {
            v[ri] = (folds[j] + 1).to_string();
        }
        format!("[{}]", v.chunks(20).map(|c| c.join(", ")).collect::<Vec<_>>().join(",\n        "))
    };
    let loo = validate::loo_folds(&fit.input)?;
    let mut s = format!("{{\"loo\": {}", per_run(&loo));
    if let Some(k) = validate::kfold(&fit.input, validate::FOLDS) {
        s.push_str(&format!(",\n        \"kfold\": {}", per_run(&k)));
    }
    s.push('}');
    Some(s)
}

fn goal_arg(p: &Project, fit: &Fit) -> Option<String> {
    goal_at_centre(p, fit).map(|((lo, hi), _)| format!("({}, {})", pnum(lo), pnum(hi)))
}

/// Terms with an estimable column (the others stay out, as in R).
fn included(fit: &Fit) -> (Vec<usize>, Vec<String>) {
    let layout = fit.layout();
    let mut inc = Vec::new();
    let mut out = Vec::new();
    for ti in 0..layout.terms.len() {
        if layout.term_columns(ti).iter().any(|&c| !fit.aliased[c]) {
            inc.push(ti);
        } else {
            out.push(layout.term_labels[ti].clone());
        }
    }
    (inc, out)
}

struct Written {
    i: usize,
    fit: Fit,
    names: Vec<String>,
    /// Layout column of each written column.
    idx: Vec<usize>,
    zcols: Vec<String>,
}

fn anova_dict(rows: &[(String, &AnovaRow)], fields: &[(&str, fn(&AnovaRow) -> f64)]) -> String {
    let mut s = String::from("{\n");
    for (name, f) in fields {
        let items: Vec<(String, f64)> = rows.iter().map(|(k, r)| (k.clone(), f(r))).collect();
        let _ = writeln!(s, "        {}: {},", pstr(name), dict(&items));
    }
    s.push_str("    }");
    s
}

fn prediction_items(p: &Project, fit: &Fit, intervals: bool) -> Option<Vec<(String, f64)>> {
    let pr = fit.predict_point(&center_point(p), 0.05)?;
    let mut items = vec![("y".to_string(), pr.y), ("ci1".into(), pr.ci.0), ("ci2".into(), pr.ci.1)];
    if intervals {
        items.push(("pi1".into(), pr.pi.0));
        items.push(("pi2".into(), pr.pi.1));
    }
    items.extend(goal_at_centre(p, fit).map(|(_, pg)| ("p_goal".to_string(), pg)));
    Some(items)
}

/// sdoe's values of one response, in the layout of the analyse function.
fn reference(out: &mut String, p: &Project, n: &Names, w: &Written) {
    let fit = &w.fit;
    let var = &n.responses[w.i];
    let layout = fit.layout();
    let label_of = |ti: usize| layout.term_labels[ti].clone();
    let (inc, _) = included(fit);
    let mut stats: Vec<(String, f64)>;
    let mut rows: Vec<(String, &AnovaRow)> = vec![("Model".into(), &fit.model_row)];
    for r in &fit.anova {
        match r.term {
            Some(ti) if inc.contains(&ti) => rows.push((label_of(ti), r)),
            Some(_) => {}
            None => rows.push((r.source.clone(), r)),
        }
    }
    let total = AnovaRow { den_df: f64::NAN, source: String::new(), ss: fit.sst, df: fit.n as f64 - 1.0, ms: f64::NAN, f: f64::NAN, p: f64::NAN, term: None };
    let coef_items = |f: &dyn Fn(usize) -> f64, only_estimable: bool| -> Vec<(String, f64)> {
        w.names.iter().zip(&w.idx).filter(|(_, ci)| !only_estimable || !fit.aliased[**ci]).map(|(name, &ci)| (name.clone(), f(ci))).collect()
    };
    let mut s = format!("sdoe[{}] = {{\n", pstr(var));
    let anova;
    let coefs: Vec<(&str, Vec<(String, f64)>)>;
    let mut intervals = true;
    if let Some(g) = &fit.glm {
        stats = vec![
            ("runs".to_string(), fit.n as f64),
            ("deviance".into(), fit.sse),
            ("null_deviance".into(), g.null_deviance),
            ("dispersion".into(), fit.mse),
            ("dev_r2".into(), fit.r2),
            ("adj_dev_r2".into(), fit.adj_r2),
            ("pearson".into(), g.pearson_chi2),
            ("aicc".into(), fit.aicc),
            ("bic".into(), fit.bic),
        ];
        if g.family.distribution == Distribution::NegativeBinomial {
            stats.push(("theta".into(), g.theta));
        }
        rows.retain(|(k, _)| k != "Residual");
        rows.push(("Residual".into(), &fit.resid_row));
        anova = anova_dict(&rows, &[("SS", |r| r.ss), ("df", |r| r.df), ("F", |r| r.f), ("p", |r| r.p)]);
        let q = if g.estimated {
            if fit.df_resid > 0.0 { stats::t_quantile(0.975, fit.df_resid) } else { f64::NAN }
        } else {
            stats::normal_quantile(0.975)
        };
        coefs = vec![
            ("estimate", coef_items(&|i| fit.coef[i], false)),
            ("se", coef_items(&|i| fit.se[i], false)),
            ("t", coef_items(&|i| fit.t[i], false)),
            ("p", coef_items(&|i| fit.p[i], false)),
            ("lwr", coef_items(&|i| fit.coef[i] - q * fit.se[i], false)),
            ("upr", coef_items(&|i| fit.coef[i] + q * fit.se[i], false)),
            ("vif", coef_items(&|i| if layout.columns[i].term.is_some() { fit.vif[i] } else { f64::NAN }, false)),
        ];
        intervals = false;
    } else if let Some(mx) = &fit.mixed {
        let s2 = mx.fit.sigma2;
        stats = vec![("runs".to_string(), fit.n as f64)];
        for (k, &f) in fit.input.group_factors.iter().enumerate() {
            stats.push((format!("var_{}", group_column(n, f)), mx.fit.gammas[k] * s2));
        }
        stats.extend([
            ("residual_var".to_string(), s2),
            ("sd".into(), s2.sqrt()),
            ("mean".into(), fit.mean_y),
            ("reml".into(), mx.fit.reml),
            ("aicc".into(), fit.aicc),
            ("bic".into(), fit.bic),
        ]);
        rows.retain(|(k, r)| k == "Model" || r.term.is_some());
        anova = anova_dict(&rows, &[("df", |r| r.df), ("den_df", |r| r.den_df), ("F", |r| r.f), ("p", |r| r.p)]);
        let tq = |i: usize| if mx.coef_df[i] > 0.0 { stats::t_quantile(0.975, mx.coef_df[i]) } else { f64::NAN };
        coefs = vec![
            ("estimate", coef_items(&|i| fit.coef[i], true)),
            ("se", coef_items(&|i| fit.se[i], true)),
            ("df", coef_items(&|i| mx.coef_df[i], true)),
            ("t", coef_items(&|i| fit.t[i], true)),
            ("p", coef_items(&|i| fit.p[i], true)),
            ("lwr", coef_items(&|i| fit.coef[i] - tq(i) * fit.se[i], true)),
            ("upr", coef_items(&|i| fit.coef[i] + tq(i) * fit.se[i], true)),
        ];
    } else if let Some(dm) = &fit.dispersion {
        stats = vec![("runs".to_string(), fit.n as f64), ("mean".into(), fit.mean_y), ("reml".into(), dm.reml), ("aicc".into(), fit.aicc), ("bic".into(), fit.bic)];
        rows.retain(|(k, r)| k == "Model" || r.term.is_some());
        let mut z_rows: Vec<(String, &AnovaRow)> = vec![("var:Model".into(), &dm.model_row)];
        for r in &dm.anova {
            if let Some(ti) = r.term {
                z_rows.push((format!("var:{}", dm.layout.term_labels[ti]), r));
            }
        }
        rows.extend(z_rows);
        anova = anova_dict(&rows, &[("df", |r| r.df), ("chisq", |r| r.f), ("p", |r| r.p)]);
        let z = stats::normal_quantile(0.975);
        let mut c: Vec<(String, f64, f64, f64, f64)> =
            w.names.iter().zip(&w.idx).filter(|(_, ci)| !fit.aliased[**ci]).map(|(k, &i)| (k.clone(), fit.coef[i], fit.se[i], fit.t[i], fit.p[i])).collect();
        c.extend(w.zcols.iter().enumerate().filter(|(i, _)| dm.coef[*i].is_finite()).map(|(i, k)| (format!("var:{k}"), dm.coef[i], dm.se[i], dm.z[i], dm.p[i])));
        let pick = |f: &dyn Fn(&(String, f64, f64, f64, f64)) -> f64| c.iter().map(|x| (x.0.clone(), f(x))).collect::<Vec<_>>();
        coefs = vec![
            ("estimate", pick(&|x| x.1)),
            ("se", pick(&|x| x.2)),
            ("z", pick(&|x| x.3)),
            ("p", pick(&|x| x.4)),
            ("lwr", pick(&|x| x.1 - z * x.2)),
            ("upr", pick(&|x| x.1 + z * x.2)),
        ];
    } else {
        stats = [
            ("runs", fit.n as f64),
            ("sd", fit.rmse()),
            ("mean", fit.mean_y),
            ("cv", fit.cv),
            ("r2", fit.r2),
            ("adj_r2", fit.adj_r2),
            ("pred_r2", fit.pred_r2),
            ("adeq_precision", fit.adeq_precision),
            ("press", fit.press),
            ("aicc", fit.aicc),
            ("bic", fit.bic),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), *v))
        .collect();
        rows.push(("Residual".into(), &fit.resid_row));
        if let Some((lof, pe)) = &fit.lack_of_fit {
            rows.push(("Lack of fit".into(), lof));
            rows.push(("Pure error".into(), pe));
        }
        rows.push(("Total (corrected)".into(), &total));
        anova = anova_dict(&rows, &[("SS", |r| r.ss), ("df", |r| r.df), ("F", |r| r.f), ("p", |r| r.p)]);
        let tq = if fit.df_resid > 0.0 { stats::t_quantile(0.975, fit.df_resid) } else { f64::NAN };
        coefs = vec![
            ("estimate", coef_items(&|i| fit.coef[i], false)),
            ("se", coef_items(&|i| fit.se[i], false)),
            ("t", coef_items(&|i| fit.t[i], false)),
            ("p", coef_items(&|i| fit.p[i], false)),
            ("lwr", coef_items(&|i| fit.coef[i] - tq * fit.se[i], false)),
            ("upr", coef_items(&|i| fit.coef[i] + tq * fit.se[i], false)),
            ("vif", coef_items(&|i| if layout.columns[i].term.is_some() { fit.vif[i] } else { f64::NAN }, false)),
        ];
    }
    stats.extend(validation_stats(p, fit));
    let _ = writeln!(s, "    \"stats\": {},", dict(&stats));
    let _ = writeln!(s, "    \"anova\": {anova},");
    s.push_str("    \"coefficients\": {\n");
    for (k, items) in &coefs {
        let _ = writeln!(s, "        {}: {},", pstr(k), dict(items));
    }
    s.push_str("    },\n");
    if let Some(items) = prediction_items(p, fit, intervals) {
        let _ = writeln!(s, "    \"prediction\": {},", dict(&items));
    }
    s.push_str("}\n");
    out.push_str(&s);
}

fn constraint_expr(p: &Project, n: &Names, c: &Constraint) -> String {
    match c {
        Constraint::Linear { terms, op, rhs } => {
            let mut lhs = Vec::new();
            let mut scale = rhs.abs();
            for &(id, a) in terms {
                let Some(fi) = p.factor_index(id) else { continue };
                let (lo, hi) = p.factors[fi].range();
                scale += a.abs() * lo.abs().max(hi.abs());
                lhs.push(format!("{} * d[{}]", pnum(a), pstr(&n.factors[fi])));
            }
            let tol = 1e-9 * scale.max(1.0);
            let l = if lhs.is_empty() { "0".to_string() } else { lhs.join(" + ") };
            match op {
                LinOp::Le => format!("cmp({l}, \"<=\", {} + {})", pnum(*rhs), pnum(tol)),
                LinOp::Ge => format!("cmp({l}, \">=\", {} - {})", pnum(*rhs), pnum(tol)),
            }
        }
        Constraint::Exclude { clauses } => {
            let parts: Vec<String> = clauses
                .iter()
                .filter_map(|cl| {
                    let fi = p.factor_index(cl.factor)?;
                    Some(op_test(p, &format!("d[{}]", pstr(&n.factors[fi])), fi, cl.op, &cl.values))
                })
                .collect();
            format!("1 - ({})", parts.join(" * "))
        }
    }
}

fn design_section(out: &mut String, p: &Project, n: &Names) {
    heading(out, "Design evaluation");
    let cc = CodedConstraints::new(p);
    if !p.constraints.is_empty() {
        out.push_str("def cmp(v, op, bound):\n    v = np.asarray(v, dtype=float)\n    r = (v <= bound if op == \"<=\" else v >= bound).astype(float)\n    r[np.isnan(v)] = np.nan\n    return r\n\n\n");
        out.push_str("# Constraints in actual units: 1 where a run satisfies the constraint (NaN where\n# a value is missing, which counts as satisfied).\n");
        out.push_str("def satisfies(d):\n    return pd.DataFrame({\n");
        for c in &p.constraints {
            let _ = writeln!(out, "        {}: {},", pstr(&crate::constraint::format(p, c)), constraint_expr(p, n, c));
        }
        out.push_str("    }, index=d.index)\n\n\n");
        out.push_str("breaking = (satisfies(runs[keep]) == 0).sum().astype(float).to_dict()\nshow(\"Runs (not excluded) that break each constraint\", breaking)\n");
        let items: Vec<(String, f64)> =
            p.constraints.iter().enumerate().map(|(ci, c)| (crate::constraint::format(p, c), crate::constraint::breaking_runs(p, &cc, ci).len() as f64)).collect();
        let _ = writeln!(out, "check(\"Constraints\", {{\"stats\": breaking, \"anova\": pd.DataFrame(), \"coefficients\": pd.DataFrame()}}, {{\"stats\": {}, \"anova\": {{}}, \"coefficients\": {{}}}})\n", dict(&items));
    }
    let terms = crate::analysis::default_terms(p);
    let points: Vec<Vec<Option<crate::project::Coded>>> = p.runs.iter().filter(|r| r.status.is_fitted()).map(|r| p.coded_run(r)).collect();
    let _ = writeln!(out, "# Default model of the Evaluate page (Current runs): {}", comment(&format_formula(p, &terms)));
    let ev = match crate::design::evaluate::evaluate(p, &points, &terms, &crate::design::evaluate::EvalOptions::default()) {
        Ok(ev) => ev,
        Err(e) => {
            let _ = writeln!(out, "# No design evaluation in sdoe: {}.", comment(&e));
            return;
        }
    };
    if ev.rank < ev.p {
        let _ = writeln!(out, "# The runs cannot estimate every term of the model (aliased: {}); no design evaluation.", comment(&ev.aliased.join(", ")));
        return;
    }
    let layout = ModelLayout::new(p, &terms);
    let all: Vec<usize> = (0..layout.terms.len()).collect();
    let (cols, _, _) = columns(p, n, &layout, &all);
    let _ = writeln!(out, "design_columns = {}", columns_literal(&cols));
    out.push_str("Xd = matrix(design_columns, coded)\nXd = Xd[keep & complete(Xd)]\n");
    out.push_str("Gd = Xd.T @ Xd\nnd, pd_ = Xd.shape\nCd = np.linalg.inv(Gd)\n");
    out.push_str("res_design = {\n    \"stats\": {\"runs\": nd, \"d_eff\": 100 * np.linalg.det(Gd) ** (1 / pd_) / nd, \"a\": np.trace(Cd)},\n");
    out.push_str("    \"anova\": pd.DataFrame(),\n    \"coefficients\": pd.DataFrame({\"se\": np.sqrt(np.diag(Cd))}, index=[c[0] for c in design_columns]),\n}\n");
    out.push_str("show(\"Design evaluation: runs, D-efficiency %, A = trace((X'X)^-1)\", res_design[\"stats\"])\n");
    out.push_str("show(\"Standard error / sigma of the coefficients\", res_design[\"coefficients\"][\"se\"].to_dict())\n");
    let stats = vec![("runs".to_string(), ev.n as f64), ("d_eff".to_string(), ev.d_eff), ("a".to_string(), ev.a_value)];
    let se: Vec<(String, f64)> = cols.iter().map(|c| c.0.clone()).zip(ev.se_unit.iter().copied()).collect();
    let _ = writeln!(out, "print()\ncheck(\"Design evaluation\", res_design, {{\"stats\": {}, \"anova\": {{}}, \"coefficients\": {{\"se\": {}}}}})", dict(&stats), dict(&se));
}

/// The Python script for the project.
pub fn script(p: &Project) -> String {
    let mut n = names(p);
    let fits: Vec<Result<Fit, String>> = p.responses.iter().map(|r| fit_for(p, r.id)).collect();
    let design_layout = ModelLayout::new(p, &crate::analysis::default_terms(p));
    let mut layouts: Vec<&ModelLayout> = fits.iter().filter_map(|f| f.as_ref().ok()).map(|f| f.layout()).collect();
    layouts.push(&design_layout);
    add_restricted(&mut n, p, &layouts);
    let mut out = String::new();
    if !p.title.is_empty() {
        let _ = writeln!(out, "# {}", comment(&p.title));
    }
    let _ = writeln!(out, "# Python analysis exported from sdoe {}.", env!("CARGO_PKG_VERSION"));
    for line in p.notes.lines() {
        let _ = writeln!(out, "# {}", comment(line).trim_end());
    }
    out.push_str("#\n# Running the script (python3, with numpy, scipy, pandas and statsmodels) fits\n");
    out.push_str("# each response's model and prints the statistics sdoe reports. The next section\n# compares them with the values sdoe computed. The last section evaluates the\n# design and checks the constraints.\n");
    heading(&mut out, "Analysis functions");
    out.push_str(LIB);

    heading(&mut out, "Runs (actual units)");
    out.push_str("# Factors\n");
    for (fi, f) in p.factors.iter().enumerate() {
        let mut d = format!("#   {}: {}, {}, {}", n.factors[fi], with_units(&f.name, &f.units), kind_text(&f.kind), f.role.label().to_lowercase());
        let cond = crate::condition::describe(p, fi);
        if !cond.is_empty() {
            let _ = write!(d, ", applies when {cond}");
        }
        let _ = writeln!(out, "{}", comment(&d));
    }
    if !p.responses.is_empty() {
        out.push_str("# Responses\n");
        for (i, r) in p.responses.iter().enumerate() {
            let _ = writeln!(out, "#   {}: {}", n.responses[i], comment(&with_units(&r.name, &r.units)));
        }
    }
    out.push('\n');
    runs_table(&mut out, p, &n);
    heading(&mut out, "Coding");
    coding(&mut out, p, &n);
    out.push('\n');
    centre(&mut out, p, &n);
    out.push_str("res = {}\n");

    let mut written: Vec<Written> = Vec::new();
    for (i, r) in p.responses.iter().enumerate() {
        let var = &n.responses[i];
        heading(&mut out, &with_units(&r.name, &r.units));
        let fit = match fits[i].clone() {
            Ok(f) => f,
            Err(e) => {
                let _ = writeln!(out, "# No fit in sdoe: {}.", comment(&e));
                continue;
            }
        };
        if fit.nonlinear.is_some() || fit.gp.is_some() {
            let _ = writeln!(out, "# Model in sdoe: {} ({} model; not part of this script).", comment(&crate::results::special_formula(p, &fit)), if fit.gp.is_some() { "Gaussian-process" } else { "nonlinear" });
            continue;
        }
        let layout = fit.layout();
        let _ = writeln!(out, "# Model in sdoe: {}", comment(&format_formula(p, &layout.terms)));
        let (inc, left_out) = included(&fit);
        if !left_out.is_empty() {
            let _ = writeln!(out, "# Left out (aliased with these runs): {}", left_out.join(", "));
        }
        let (cols, terms, idx) = columns(p, &n, layout, &inc);
        let names: Vec<String> = cols.iter().map(|c| c.0.clone()).collect();
        let mut args = vec![format!("y={}", pstr(var)), format!("columns={}", columns_literal(&cols)), format!("terms={}", terms_literal(&terms))];
        let mut zcols = Vec::new();
        let label = pstr(&with_units(&r.name, &r.units));
        let goal = goal_arg(p, &fit).map(|g| format!(", goal={g}")).unwrap_or_default();
        let folds = folds_arg(p, &fit).map(|f| format!(",\n    folds={f}")).unwrap_or_default();
        if let Some(g) = &fit.glm {
            let fam = &g.family;
            if fam.firth {
                let _ = writeln!(out, "# Firth's correction has no statsmodels counterpart; this response is not compared\n# (the R script compares it with brglm2).");
                continue;
            }
            let _ = writeln!(out, "# Distribution: {}, {} link", fam.distribution.label().to_lowercase(), fam.link().label().to_lowercase());
            let family = match fam.distribution {
                Distribution::Binomial => "binomial",
                Distribution::Poisson => "poisson",
                Distribution::Gamma => "gamma",
                Distribution::NegativeBinomial => "negative_binomial",
                Distribution::Normal => "gaussian",
            };
            let link = match fam.link() {
                Link::Logit => "logit",
                Link::Probit => "probit",
                Link::Cloglog => "cloglog",
                Link::Log => "log",
                Link::Identity => "identity",
            };
            args.push(format!("family={}, link={}", pstr(family), pstr(link)));
            if fam.quasi {
                args.push("quasi=True".into());
            }
            let trials = fam.trials.and_then(|t| p.response_index(t)).map(|ti| n.responses[ti].clone());
            let col = format!("coded[{}]", pstr(var));
            let valid = match (fam.distribution, &trials) {
                (Distribution::Binomial, Some(t)) => {
                    args.push(format!("trials={}", pstr(t)));
                    let tc = format!("coded[{}]", pstr(t));
                    format!("({tc}.notna() & ({tc} > 0) & ({col} >= 0) & ({col} <= {tc})).to_numpy()")
                }
                (Distribution::Binomial, None) => format!("(({col} >= 0) & ({col} <= 1)).to_numpy()"),
                (Distribution::Gamma, _) => format!("({col} > 0).to_numpy()"),
                _ => format!("({col} >= 0).to_numpy()"),
            };
            let _ = writeln!(out, "use = keep & {col}.notna().to_numpy() & {valid}");
            let _ = writeln!(out, "m = Model(\n    {},\n)", args.join(",\n    "));
            let _ = writeln!(out, "print(\"\\n==\", {label}, \"==\")");
            let _ = writeln!(out, "res[{}] = analyse_glm(m, coded[use], at, coded, status{goal}{folds})", pstr(var));
        } else {
            let tr = fit.input.transform;
            let (fwd, inv, finite, tr_name) = transform_code(tr);
            if !tr_name.is_empty() {
                let _ = writeln!(out, "# Transform: {tr_name}");
                args.push(format!("forward={fwd}, inverse={inv}"));
            }
            let finite_mask = if finite {
                format!(" & np.isfinite(m.forward(coded[{}].to_numpy(dtype=float)))", pstr(var))
            } else {
                String::new()
            };
            if let Some(dm) = &fit.dispersion {
                let all: Vec<usize> = (0..dm.layout.terms.len()).collect();
                let (zc, zt, _) = columns(p, &n, &dm.layout, &all);
                zcols = zc.iter().map(|c| c.0.clone()).collect();
                let _ = writeln!(out, "# Variance model in sdoe: log(variance) ~ {}", comment(&format_formula(p, &dm.layout.terms)));
                args.push(format!("zcolumns={}", columns_literal(&zc)));
                args.push(format!("zterms={}", terms_literal(&zt)));
                let _ = writeln!(out, "m = Model(\n    {},\n)", args.join(",\n    "));
                let _ = writeln!(out, "with np.errstate(all=\"ignore\"):\n    use = keep{finite_mask}");
                let _ = writeln!(out, "print(\"\\n==\", {label}, \"==\")");
                let _ = writeln!(out, "res[{}] = analyse_dglm(m, coded[use], at, coded, status{goal}{folds})", pstr(var));
            } else if fit.mixed.is_some() {
                let mut gf = fit.input.group_factors.clone();
                gf.sort_by_key(|&f| (p.factors[f].role != crate::project::Role::Block, f));
                let gcols: Vec<String> = gf.iter().map(|&f| group_column(&n, f)).collect();
                let names_g: Vec<String> = gf.iter().map(|&f| p.factors[f].name.clone()).collect();
                let _ = writeln!(out, "# Random intercepts: {} (REML)", comment(&names_g.join(", ")));
                for (&f, c) in gf.iter().zip(&gcols) {
                    let _ = writeln!(out, "coded[{}] = runs[{}].astype(str).where(runs[{}].notna())", pstr(c), pstr(&n.factors[f]), pstr(&n.factors[f]));
                }
                args.push(format!("random={}", pstrs(&gcols)));
                let _ = writeln!(out, "m = Model(\n    {},\n)", args.join(",\n    "));
                let _ = writeln!(out, "with np.errstate(all=\"ignore\"):\n    use = keep & coded[{}].notna().to_numpy(){finite_mask}", pstr(var));
                let _ = writeln!(out, "print(\"\\n==\", {label}, \"==\")");
                let _ = writeln!(out, "res[{}] = analyse_mixed(m, coded[use], at, coded, status{goal}{folds})", pstr(var));
            } else {
                if !layout.intercept {
                    let mixture: Vec<String> = inc
                        .iter()
                        .filter(|&&ti| {
                            let t = &layout.terms[ti];
                            t.0.len() == 1 && t.max_power() == 1 && p.factors[t.0[0].0].is_mixture()
                        })
                        .map(|&ti| layout.term_labels[ti].clone())
                        .collect();
                    if !mixture.is_empty() {
                        args.push(format!("mixture={}", pstrs(&mixture)));
                    }
                }
                let pole = match tr {
                    Transform::Inverse => ", pole=True, odd=True".to_string(),
                    Transform::Power(l) if l < 0.0 => format!(", pole=True, odd={}", if power_is_odd(l) { "True" } else { "False" }),
                    _ => String::new(),
                };
                let _ = writeln!(out, "m = Model(\n    {},\n)", args.join(",\n    "));
                let _ = writeln!(out, "with np.errstate(all=\"ignore\"):\n    use = keep{finite_mask}");
                let _ = writeln!(out, "print(\"\\n==\", {label}, \"==\")");
                let _ = writeln!(out, "res[{}] = analyse(m, coded[use], at, coded, status, points=points{pole}{goal}{folds})", pstr(var));
            }
        }
        written.push(Written { i, fit, names, idx, zcols });
    }

    if !written.is_empty() {
        heading(&mut out, "Comparison with sdoe");
        out.push_str("sdoe = {}\n\n");
        for w in &written {
            reference(&mut out, p, &n, w);
            out.push('\n');
        }
        out.push_str("print()\n");
        for w in &written {
            let var = &n.responses[w.i];
            let name = pstr(&p.responses[w.i].name);
            if w.fit.mixed.is_some() {
                let _ = writeln!(out, "check({name}, res[{0}], sdoe[{0}], ptol=1e-5)", pstr(var));
            } else {
                let _ = writeln!(out, "check({name}, res[{0}], sdoe[{0}])", pstr(var));
            }
        }
    }
    design_section(&mut out, p, &n);
    out
}
