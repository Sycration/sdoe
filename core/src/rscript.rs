//! R script export. The script holds the runs in actual units, codes the
//! factors as the engine does, fits each response's model with `lm()` and
//! computes the statistics of `analysis.fit`. Its last section holds the
//! engine's own results and compares them with the R results.

use crate::analysis::center_point;
use crate::condition::{CondOp, coded_conditions, run_activity};
use crate::constraint::{CodedConstraints, Constraint, LinOp};
use crate::model::fit::{AnovaRow, Fit};
use crate::model::terms::{ColPart, ModelLayout, format_formula};
use crate::project::{Coded, FactorKind, Project, Transform, Value};
use crate::results::fit_for;
use crate::stats;
use std::fmt::Write;

const RESERVED: &[&str] = &[
    "if", "else", "repeat", "while", "function", "for", "next", "break", "in", "TRUE", "FALSE", "NULL", "Inf", "NaN", "NA",
    "NA_integer_", "NA_real_", "NA_complex_", "NA_character_",
];

/// R identifier for `raw`: valid ASCII identifiers stay as they are, other
/// text becomes letters, digits and `_`. Reserved words gain a trailing `_`,
/// and names already in `taken` (case-insensitive) gain a number.
fn ident(raw: &str, taken: &mut Vec<String>) -> String {
    let valid = raw.starts_with(|c: char| c.is_ascii_alphabetic()) && raw.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let mut s = if valid {
        raw.to_string()
    } else {
        let mut s = String::new();
        for c in raw.chars() {
            if c.is_ascii_alphanumeric() {
                s.push(c);
            } else if !s.ends_with('_') {
                s.push('_');
            }
        }
        let mut s = s.trim_matches('_').to_string();
        if !s.starts_with(|c: char| c.is_ascii_alphabetic()) {
            s.insert(0, 'X');
        }
        s
    };
    if RESERVED.contains(&s.as_str()) {
        s.push('_');
    }
    let base = s.clone();
    let mut k = 2;
    while taken.iter().any(|t| t.eq_ignore_ascii_case(&s)) {
        s = format!("{base}_{k}");
        k += 1;
    }
    taken.push(s.clone());
    s
}

/// Number as R source text, exact to the last bit.
pub(crate) fn num(x: f64) -> String {
    if x.is_nan() {
        "NA".into()
    } else if x.is_infinite() {
        if x > 0.0 { "Inf".into() } else { "-Inf".into() }
    } else if x == 0.0 {
        "0".into()
    } else if (1e-4..1e15).contains(&x.abs()) {
        format!("{x}")
    } else {
        format!("{x:e}")
    }
}

/// R string literal.
fn string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn strings(v: &[String]) -> String {
    format!("c({})", v.iter().map(|s| string(s)).collect::<Vec<_>>().join(", "))
}

/// Single-line comment text.
pub(crate) fn comment(s: &str) -> String {
    s.replace(['\n', '\r'], " ")
}

/// Section heading comment, padded to 80 columns.
fn heading(out: &mut String, title: &str) {
    let t = format!("# {} ", comment(title));
    let pad = 80usize.saturating_sub(t.chars().count()).max(4);
    let _ = writeln!(out, "\n{t}{}\n", "-".repeat(pad));
}

/// Joins items with `sep`, breaking lines before 80 columns.
fn wrap(first: &str, items: &[String], sep: &str, indent: usize, last: &str) -> String {
    let mut out = first.to_string();
    let mut col = out.chars().count();
    for (i, it) in items.iter().enumerate() {
        let piece = if i + 1 < items.len() { format!("{it}{sep}") } else { format!("{it}{last}") };
        let w = piece.chars().count();
        if i > 0 && col + w > 80 {
            out = out.trim_end().to_string();
            out.push('\n');
            out.push_str(&" ".repeat(indent));
            col = indent;
        }
        out.push_str(&piece);
        col += w;
    }
    out
}

/// Formula pieces of a transform: the left-hand side, the expression that
/// must be finite (on the runs table) and the inverse as an R function.
fn transform_parts(t: Transform, y: &str) -> (String, Option<String>, String, String) {
    let ln = || (format!("log({y})"), Some(format!("log(runs${y})")), "exp".to_string(), "natural logarithm".to_string());
    match t {
        Transform::None => (y.to_string(), None, "identity".into(), String::new()),
        Transform::Ln => ln(),
        Transform::Power(l) if l == 0.0 => ln(),
        Transform::Log10 => (format!("log10({y})"), Some(format!("log10(runs${y})")), "function(z) 10^z".into(), "base-10 logarithm".into()),
        Transform::Sqrt => (format!("sqrt({y})"), Some(format!("sqrt(runs${y})")), "function(z) pmax(z, 0)^2".into(), "square root".into()),
        // As in sdoe: inverse and negative powers take positive responses,
        // and z <= 0 lies beyond every response (Inf).
        Transform::Inverse => (format!("I(1 / {y})"), Some(format!("ifelse(runs${y} > 0, 1 / runs${y}, NaN)")), "function(z) ifelse(z > 0, 1 / z, Inf)".into(), "inverse".into()),
        Transform::Power(l) => {
            let e = if l < 0.0 { format!("({})", num(l)) } else { num(l) };
            // As in sdoe: z <= 0 gives Inf for negative powers, the odd root
            // for odd integer powers, 0 otherwise; the values allowed are
            // y > 0 for negative powers, any y for odd ones, y >= 0 otherwise.
            let neg = if l < 0.0 { "Inf".to_string() } else if power_is_odd(l) { format!("-(-z)^(1 / {e})") } else { "0".to_string() };
            let ok = if l < 0.0 { Some(format!("runs${y} > 0")) } else if power_is_odd(l) { None } else { Some(format!("runs${y} >= 0")) };
            let fwd = match ok {
                Some(c) => format!("ifelse({c}, runs${y}^{e}, NaN)"),
                None => format!("sign(runs${y}) * abs(runs${y})^{e}"),
            };
            (
                format!("I({y}^{e})"),
                Some(fwd),
                format!("function(z) ifelse(z > 0, z^(1 / {e}), {neg})"),
                format!("power {}", num(l)),
            )
        }
    }
}

/// Goal limits of the response of `fit` and the probability that a new run
/// at the centre point lies within them; None without a goal or without a
/// distribution of single runs.
pub(crate) fn goal_at_centre(p: &Project, fit: &Fit) -> Option<((f64, f64), f64)> {
    let i = p.response_index(fit.input.response_id)?;
    let lim = crate::optimize::spec_for(p, i, fit).limits()?;
    let at = center_point(p);
    let row = fit.layout().row(&at)?;
    let pr = fit.predictive(&row, &at).prob_between(lim.0, lim.1);
    pr.is_finite().then_some((lim, pr))
}

/// The `goal` argument of the analyse functions.
fn goal_arg(p: &Project, fit: &Fit) -> Option<String> {
    goal_at_centre(p, fit).map(|((lo, hi), _)| format!("goal = c({}, {})", num(lo), num(hi)))
}

/// The `folds` argument of the analyse functions: the leave-one-out and
/// k-fold folds of sdoe (1-based) for each run, NA for runs the fit leaves
/// out. None when the fit has too few runs for cross-validation.
fn folds_arg(p: &Project, fit: &Fit) -> Option<String> {
    use crate::model::validate;
    let per_run = |folds: &[usize]| {
        let mut v = vec!["NA".to_string(); p.runs.len()];
        for (j, &ri) in fit.input.rows.iter().enumerate() {
            v[ri] = (folds[j] + 1).to_string();
        }
        let lines: Vec<String> = v.chunks(25).map(|c| c.join(", ")).collect();
        format!("c({})", lines.join(",\n    "))
    };
    let loo = validate::loo_folds(&fit.input)?;
    let mut s = format!("folds = list(loo = {}", per_run(&loo));
    if let Some(k) = validate::kfold(&fit.input, validate::FOLDS) {
        s.push_str(&format!(", kfold = {}", per_run(&k)));
    }
    s.push(')');
    Some(s)
}

/// sdoe's validation statistics in the layout of `validate()`.
pub(crate) fn validation_stats(p: &Project, fit: &Fit) -> Vec<(String, f64)> {
    let (terms, tr) = crate::analysis::model_for(p, fit.input.response_id);
    let r = crate::model::validate::report(p, fit.input.response_id, &terms, tr, fit);
    let mut v = Vec::new();
    if let Some(s) = r.loo {
        v.push(("cv_loo".to_string(), s.rmse));
    }
    if let Some(s) = r.kfold {
        v.push(("cv_kfold".to_string(), s.rmse));
    }
    for (key, s) in [("validation", r.validation), ("test", r.test)] {
        if let Some(s) = s {
            v.push((format!("{key}_n"), s.n as f64));
            v.push((format!("{key}_rmse"), s.rmse));
            v.push((format!("{key}_r2"), s.r2));
        }
    }
    v
}

pub(crate) fn power_is_odd(l: f64) -> bool {
    l.fract() == 0.0 && (l as i64) % 2 != 0
}

/// `analyse()` arguments for transforms whose inverse has a pole at 0
/// (inverse and negative powers): intervals that contain 0 back-transform to
/// unbounded ones.
fn pole_args(t: Transform) -> Vec<String> {
    match t {
        Transform::Inverse => vec!["pole = TRUE".into(), "odd = TRUE".into()],
        Transform::Power(l) if l < 0.0 => {
            vec!["pole = TRUE".into(), format!("odd = {}", if power_is_odd(l) { "TRUE" } else { "FALSE" })]
        }
        _ => vec![],
    }
}

pub(crate) struct Names {
    pub factors: Vec<String>,
    /// R matrix variables of restricted categorical columns: factor index,
    /// restricting factors, kept levels and the variable name.
    pub restricted: Vec<(usize, Vec<usize>, Vec<usize>, String)>,
    pub responses: Vec<String>,
    pub run: String,
    pub std: String,
    pub kind: String,
    pub status: String,
}

pub(crate) fn names(p: &Project) -> Names {
    let mut taken = Vec::new();
    let factors = p.factors.iter().map(|f| ident(&f.symbol, &mut taken)).collect();
    let run = ident("Run", &mut taken);
    let std = ident("Std", &mut taken);
    let kind = ident("Type", &mut taken);
    let status = ident("Status", &mut taken);
    let responses = p.responses.iter().map(|r| ident(&r.name, &mut taken)).collect();
    Names { factors, restricted: Vec::new(), responses, run, std, kind, status }
}

/// Registers an R variable for each restricted categorical factor of the
/// layouts (see `terms::Restriction`), named after the factor and the
/// factors that restrict it, e.g. `B_C`.
pub(crate) fn add_restricted(n: &mut Names, p: &Project, layouts: &[&ModelLayout]) {
    let mut taken: Vec<String> = n.factors.iter().chain(&n.responses).chain([&n.run, &n.std, &n.kind, &n.status]).cloned().collect();
    taken.extend(n.restricted.iter().map(|r| r.3.clone()));
    for layout in layouts {
        for r in layout.restricted.iter().flatten() {
            if n.restricted.iter().any(|x| x.0 == r.factor && x.1 == r.by) {
                continue;
            }
            let raw = std::iter::once(p.factors[r.factor].symbol.as_str()).chain(r.by.iter().map(|&f| p.factors[f].symbol.as_str())).collect::<Vec<_>>().join("_");
            let name = ident(&raw, &mut taken);
            n.restricted.push((r.factor, r.by.clone(), r.levels.clone(), name));
        }
    }
}

/// R variable of factor `f` in term `ti` of a layout: the restricted
/// variable when its columns are restricted there.
pub(crate) fn term_variable(n: &Names, layout: &ModelLayout, ti: usize, f: usize, pw: u32) -> String {
    match layout.restricted.get(ti).and_then(|rs| rs.iter().find(|r| r.factor == f)) {
        Some(r) => n.restricted.iter().find(|x| x.0 == f && x.1 == r.by).map(|x| x.3.clone()).unwrap_or_else(|| variable(n, f, pw)),
        None => variable(n, f, pw),
    }
}

/// R variable of a factor power in a formula: `A` or `I(A^2)`.
fn variable(n: &Names, f: usize, pw: u32) -> String {
    if pw > 1 { format!("I({}^{pw})", n.factors[f]) } else { n.factors[f].clone() }
}

/// Text of a factor value in actual units as the engine reads it, or None
/// for a missing or unreadable value.
pub(crate) fn cell(p: &Project, fi: usize, v: Option<&Value>) -> Option<String> {
    let v = v?;
    let c = p.code(fi, v)?;
    Some(match (&p.factors[fi].kind, v) {
        (FactorKind::Categorical { levels }, _) => match c {
            Coded::Level(i) => levels.get(i)?.clone(),
            Coded::Num(_) => return None,
        },
        (_, Value::Num(x)) => num(*x),
        (_, Value::Text(t)) => num(t.trim().parse::<f64>().ok()?),
    })
}

fn csv_field(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

fn runs_table(out: &mut String, p: &Project, n: &Names) {
    let conds = coded_conditions(p);
    let mut header = vec![n.run.clone(), n.std.clone(), n.kind.clone(), n.status.clone()];
    let mut classes = vec!["integer", "integer", "character", "character"];
    for (fi, f) in p.factors.iter().enumerate() {
        header.push(n.factors[fi].clone());
        classes.push(if f.is_categorical() { "character" } else { "numeric" });
    }
    for r in &n.responses {
        header.push(r.clone());
        classes.push("numeric");
    }
    let mut rows: Vec<Vec<String>> = vec![header];
    for (ri, run) in p.runs.iter().enumerate() {
        let act = run_activity(p, &conds, ri);
        let mut row = vec![run.run_order.to_string(), run.std_order.to_string(), csv_field(&run.point_type), csv_field(run.status.label())];
        for (fi, f) in p.factors.iter().enumerate() {
            let text = if act[fi] == Some(false) { None } else { cell(p, fi, run.settings.get(&f.id)) };
            row.push(match text {
                None => "NA".into(),
                Some(t) if f.is_categorical() => csv_field(&t),
                Some(t) => t,
            });
        }
        for r in &p.responses {
            row.push(run.responses.get(&r.id).map(|v| num(*v)).unwrap_or_else(|| "NA".into()));
        }
        rows.push(row);
    }
    let cols = rows[0].len();
    let width: Vec<usize> = (0..cols).map(|c| rows.iter().map(|r| r[c].chars().count()).max().unwrap_or(0)).collect();
    let mut body = String::new();
    for r in &rows {
        let mut line = String::new();
        for (c, v) in r.iter().enumerate() {
            if c + 1 < cols {
                let _ = write!(line, "{v},{}", " ".repeat(width[c] - v.chars().count() + 1));
            } else {
                line.push_str(v);
            }
        }
        body.push_str(line.trim_end());
        body.push('\n');
    }
    // A raw string delimiter that does not occur in the table.
    let mut dashes = String::new();
    while body.contains(&format!("){dashes}\"")) {
        dashes.push('-');
    }
    let classes: Vec<String> = classes.iter().map(|c| string(c)).collect();
    for r in p.responses.iter().filter(|r| !r.formula.is_empty()) {
        let _ = writeln!(out, "# {} is computed in sdoe as {}", r.name, r.formula.replace('\n', " "));
    }
    out.push_str("runs <- read.csv(\n  strip.white = TRUE,\n");
    out.push_str(&wrap("  colClasses = c(", &classes, ", ", 4, "),\n"));
    let _ = write!(out, "  text = r\"{dashes}(\n{body}){dashes}\"\n)\n");
}

/// R expression for the condition of factor `fi` on data frame `d`, in
/// actual units, including the activity of its parent.
fn condition_expr(p: &Project, n: &Names, fi: usize, conditional: &[bool]) -> Option<String> {
    let c = p.factors[fi].condition.as_ref()?;
    let pi = p.factor_index(c.factor)?;
    let parent = &p.factors[pi];
    let x = format!("d${}", n.factors[pi]);
    let list = || match &parent.kind {
        FactorKind::Categorical { .. } => strings(&c.values.iter().map(|v| match v {
            Value::Text(t) => t.clone(),
            Value::Num(x) => num(*x),
        }).collect::<Vec<_>>()),
        _ => format!("c({})", c.values.iter().filter_map(|v| v.as_num()).map(num).collect::<Vec<_>>().join(", ")),
    };
    let first = || c.values.first().and_then(|v| v.as_num()).map(num).unwrap_or_else(|| "NA".into());
    let test = match c.op {
        CondOp::Lt => format!("{x} < {}", first()),
        CondOp::Le => format!("{x} <= {}", first()),
        CondOp::Gt => format!("{x} > {}", first()),
        CondOp::Ge => format!("{x} >= {}", first()),
        CondOp::Eq => format!("is_in({x}, {})", list()),
        CondOp::Ne => format!("!is_in({x}, {})", list()),
    };
    Some(if conditional[pi] { format!("ifelse(a_{}, {test}, FALSE)", n.factors[pi]) } else { test })
}

fn coding(out: &mut String, p: &Project, n: &Names) {
    let conds = coded_conditions(p);
    let conditional: Vec<bool> = conds.iter().map(Option::is_some).collect();
    let any_cat = p.factors.iter().any(|f| f.is_categorical() && f.level_count() >= 2);
    let any_cond = conditional.iter().any(|&c| c);
    let any_mix = p.factors.iter().any(|f| f.is_mixture());
    let mc = p.mixture_coding();

    out.push_str("# Model columns are in coded units:\n");
    out.push_str("# - continuous and discrete factors: (value - centre) / half-range, so the\n#   range maps to -1 ... +1;\n");
    if any_mix {
        let _ = writeln!(
            out,
            "# - mixture components: pseudo-components (value - low) / {}, where {}\n#   is the mixture total minus the sum of the lower bounds;",
            num(mc.span()),
            num(mc.span())
        );
    }
    if any_cat {
        out.push_str("# - categorical factors: effect (sum-to-zero) coding, one column per level\n#   except the last, which is -1 in every column;\n");
    }
    if any_cond {
        out.push_str("# - conditional factors: 0 in every column where the factor does not apply.\n");
    }
    out.push_str("# code() also codes new points, e.g. for predict().\n\n");
    if any_cat {
        out.push_str(
            "effect <- function(x, levels) {\n  k <- length(levels)\n  m <- contr.sum(k)[match(x, levels), , drop = FALSE]\n  dimnames(m) <- list(NULL, levels[-k])\n  m\n}\n\n",
        );
    }
    if any_cond {
        out.push_str("# 0 where the factor does not apply, NA where that is unknown (missing parent value).\n");
        out.push_str("applies <- function(x, active) {\n  off <- active %in% FALSE\n  unknown <- is.na(active)\n  if (is.matrix(x)) {\n    x[off, ] <- 0\n    x[unknown, ] <- NA\n  } else {\n    x[off] <- 0\n    x[unknown] <- NA\n  }\n  x\n}\n\n");
        out.push_str("is_in <- function(x, values) ifelse(is.na(x), NA, x %in% values)\n\n");
    }
    out.push_str("code <- function(d) {\n");
    if any_cond {
        // Parents first, so that chained conditions can use the parent's activity.
        let mut done = vec![false; p.factors.len()];
        fn emit(fi: usize, p: &Project, n: &Names, conditional: &[bool], done: &mut [bool], out: &mut String, depth: usize) {
            if done[fi] || !conditional[fi] || depth > p.factors.len() {
                return;
            }
            done[fi] = true;
            if let Some(pi) = p.factors[fi].condition.as_ref().and_then(|c| p.factor_index(c.factor)) {
                emit(pi, p, n, conditional, done, out, depth + 1);
            }
            if let Some(e) = condition_expr(p, n, fi, conditional) {
                let _ = writeln!(out, "  a_{} <- {e}", n.factors[fi]);
            }
        }
        for fi in 0..p.factors.len() {
            emit(fi, p, n, &conditional, &mut done, out, 0);
        }
    }
    out.push_str("  x <- data.frame(row.names = seq_len(nrow(d)))\n");
    for (fi, f) in p.factors.iter().enumerate() {
        let name = &n.factors[fi];
        let expr = match &f.kind {
            FactorKind::Categorical { levels } if levels.len() < 2 => {
                let _ = writeln!(out, "  # {name} has a single level and no model columns.");
                continue;
            }
            FactorKind::Categorical { levels } => format!("effect(d${name}, {})", strings(levels)),
            FactorKind::Mixture { low, .. } => format!("(d${name} - {}) / {}", num(*low), num(mc.span())),
            _ => {
                let (c, h) = f.center_half();
                format!("(d${name} - {}) / {}", num(c), num(h))
            }
        };
        let expr = if conditional[fi] { format!("applies({expr}, a_{name})") } else { expr };
        let _ = writeln!(out, "  x${name} <- {expr}");
    }
    if !n.restricted.is_empty() {
        out.push_str("  # Columns of a categorical factor in interactions with a factor that applies\n  # only on some of its levels: the levels where it applies, except the last.\n");
    }
    for (g, _, levels, name) in &n.restricted {
        let names: Vec<String> = levels.iter().map(|&l| p.factors[*g].cat_levels()[l].clone()).collect();
        let _ = writeln!(out, "  x${name} <- x${}[, {}, drop = FALSE]", n.factors[*g], strings(&names));
    }
    out.push_str("  x\n}\n\n");
    out.push_str("coded <- code(runs)\n");
    out.push_str("# Design points (coded settings of every factor) for the lack-of-fit test.\n");
    out.push_str("points <- as.matrix(coded)\n");
    for r in &n.responses {
        let _ = writeln!(out, "coded${r} <- runs${r}");
    }
    let _ = writeln!(out, "# Runs the models are fitted to; Validation and Test runs are predicted.");
    let _ = writeln!(out, "keep <- runs${} %in% c(\"Planned\", \"Done\")", n.status);
    let _ = writeln!(out, "status <- runs${}", n.status);
}

fn centre(out: &mut String, p: &Project, n: &Names) {
    let pt = center_point(p);
    let items: Vec<String> = p
        .factors
        .iter()
        .enumerate()
        .map(|(fi, f)| {
            let v = pt[fi].map(|c| p.decode(fi, c));
            let text = match v {
                Some(Value::Num(x)) => num(x),
                Some(Value::Text(t)) => string(&t),
                None if f.is_categorical() => "NA_character_".into(),
                None => "NA".into(),
            };
            format!("{} = {text}", n.factors[fi])
        })
        .collect();
    out.push_str("# Centre point (first level of categorical factors), used for the\n# predictions below.\n");
    out.push_str(&wrap("centre <- data.frame(", &items, ", ", 2, ")\n"));
}

const ANALYSE: &str = r#"# validate() gives the errors of predicting runs that a fit did not see, on
# the response scale (proportions for a binomial response): cross-validation
# with the folds `folds$loo` and `folds$kfold` (one per run of `runs`, NA for
# runs the fit leaves out), each fold refitted without its runs on the data
# of the fit (a negative binomial with its own theta), and the runs with
# status Validation and Test predicted by the fit.
validate <- function(fit, folds, inverse = identity, fitter = NULL) {
  d <- eval(fit$call$data, globalenv())
  rows <- as.integer(rownames(d))
  ok <- !is.na(folds$loo[rows])
  d <- d[ok, , drop = FALSE]
  rows <- rows[ok]
  nb <- inherits(fit, "glm") && startsWith(family(fit)$family, "Negative Binomial")
  refit <- function(sub) {
    if (nb) return(suppressWarnings(MASS::glm.nb(formula(fit), data = sub, control = glm.control(epsilon = 1e-14, maxit = 200))))
    cl <- fit$call
    # nlme is not attached: its call names lme.formula.
    if (inherits(fit, "lme")) cl[[1]] <- quote(nlme::lme)
    cl$data <- sub
    suppressWarnings(eval(cl, globalenv()))
  }
  pred <- function(m, nd) {
    if (inherits(m, "lme")) inverse(predict(m, nd, level = 0))
    else if (inherits(m, "glm")) predict(m, nd, type = "response")
    else inverse(predict(m, nd))
  }
  obs <- function(nd) {
    y <- model.response(model.frame(formula(fit), nd, na.action = na.pass))
    if (is.matrix(y)) y[, 1] / rowSums(y) else if (inherits(fit, "glm")) y else inverse(y)
  }
  y <- obs(d)
  # `fitter` fits the model to a data frame and gives the number of
  # estimated coefficients and a predictor; a fold whose fit cannot
  # estimate every coefficient of the fit gives NA.
  estimated <- function(m) sum(!is.na(if (inherits(m, "lme")) nlme::fixef(m) else coef(m)))
  if (is.null(fitter)) fitter <- function(sub) {
    m <- refit(sub)
    list(n = estimated(m), predict = function(nd) pred(m, nd))
  }
  full <- fitter(d)
  cv <- function(f) {
    p <- rep(NA_real_, nrow(d))
    for (k in unique(f)) {
      m <- tryCatch(fitter(d[f != k, , drop = FALSE]), error = function(e) NULL)
      if (is.null(m) || m$n < full$n) return(NA)
      p[f == k] <- m$predict(d[f == k, , drop = FALSE])
    }
    sqrt(mean((y - p)^2))
  }
  out <- c(cv_loo = cv(folds$loo[rows]))
  if (!is.null(folds$kfold)) out["cv_kfold"] <- cv(folds$kfold[rows])
  for (s in c("Validation", "Test")) {
    nd <- coded[status == s, , drop = FALSE]
    if (nrow(nd) == 0) next
    o <- obs(nd)
    p <- suppressWarnings(full$predict(nd))
    ok <- is.finite(o) & is.finite(p)
    if (!any(ok)) next
    o <- o[ok]
    p <- p[ok]
    key <- tolower(s)
    out[paste0(key, "_n")] <- length(o)
    out[paste0(key, "_rmse")] <- sqrt(mean((o - p)^2))
    out[paste0(key, "_r2")] <- 1 - sum((o - p)^2) / sum((o - mean(o))^2)
  }
  out
}

# goal_prob() is the probability that a new run lies within the limits
# `goal` (lower, upper; -Inf or Inf when open) when its transformed response
# is loc + s * T with df degrees of freedom and `inverse` gives the response.
# The z axis is searched on a grid of quantiles of that distribution (and 0,
# the pole of the inverse transforms); each change between within and outside
# the limits is located by uniroot() on inverse(z) minus the limit crossed.
goal_prob <- function(inverse, loc, s, df, goal) {
  z <- sort(unique(c(loc + s * qt(seq(1e-9, 1 - 1e-9, length.out = 20001), df), 0)))
  inside <- function(z) {
    y <- suppressWarnings(inverse(z))
    !is.na(y) & y >= goal[1] & y <= goal[2]
  }
  ins <- inside(z)
  cuts <- numeric(0)
  for (i in which(ins[-1] != ins[-length(ins)])) {
    a <- z[i]
    b <- z[i + 1]
    cut <- if (a == 0 || b == 0) 0 else (a + b) / 2
    # At the pole the inverse is infinite: a limit crossed next to it is
    # searched from just inside the interval.
    a1 <- if (a == 0) b * 1e-12 else a
    b1 <- if (b == 0) a * 1e-12 else b
    for (lim in goal[is.finite(goal)]) {
      g <- function(x) suppressWarnings(inverse(x)) - lim
      if (is.finite(g(a1)) && is.finite(g(b1)) && sign(g(a1)) != sign(g(b1)))
        cut <- uniroot(g, c(a1, b1), tol = 1e-14 * max(1, abs(a1), abs(b1)))$root
    }
    cuts <- c(cuts, cut)
  }
  ends <- c(-Inf, cuts, Inf)
  F <- function(x) pt((x - loc) / s, df)
  pieces <- seq_len(length(ends) - 1)
  # The pieces alternate between within and outside, from the status of the
  # first grid point.
  within <- if (ins[1]) pieces %% 2 == 1 else pieces %% 2 == 0
  sum(F(ends[-1][within]) - F(ends[-length(ends)][within]))
}

# analyse() prints the statistics, the analysis of variance and the
# coefficients of a fit as sdoe reports them, and returns them as a list.
# - Term rows of the analysis of variance are partial (drop1) tests.
# - `mixture` holds the linear blending terms of a model without an intercept
#   (mixture models); they are tested together against an intercept-only
#   model. R² uses the corrected total sum of squares in every model
#   (summary.lm uses the uncorrected one in models without an intercept).
# - Lack of fit uses replicates: runs with identical settings of every factor
#   (rows of `points`), including factors the model leaves out.
# - AICc and BIC leave out the constant n * (log(2 * pi) + 1) of -2 log L;
#   BIC is NaN without residual degrees of freedom.
# - The prediction at `at` is back-transformed with `inverse`.
# - With `goal` (lower and upper limit, -Inf or Inf when open), p_goal is the
#   probability that a new run at `at` lies within the limits (goal_prob()).
analyse <- function(fit, at, inverse = identity, mixture = character(), points = NULL,
                    pole = FALSE, odd = FALSE, goal = NULL, folds = NULL) {
  X <- model.matrix(fit)
  y <- model.response(model.frame(fit))
  b <- coef(fit)
  n <- nrow(X)
  p <- fit$rank
  df <- fit$df.residual
  e <- residuals(fit)
  h <- hatvalues(fit)
  sse <- sum(e^2)
  sst <- sum((y - mean(y))^2)
  mse <- if (df > 0) sse / df else NaN
  press <- if (all(1 - h >= 1e-10)) sum((e / (1 - h))^2) else NaN
  k <- p + 1
  const <- n * (log(2 * pi) + 1)
  # -2 log L without the constant; an SSE below 1e-24 of sum(y^2) is the
  # rounding noise of a perfect fit and is raised to that floor.
  floor <- 1e-24 * sum(y^2)
  ll <- if (sse > floor) AIC(fit) - const - 2 * k else n * log(floor / n)
  stats <- c(
    runs = n,
    sd = sqrt(mse),
    mean = mean(y),
    cv = 100 * sqrt(mse) / abs(mean(y)),
    r2 = 1 - sse / sst,
    adj_r2 = 1 - mse / (sst / (n - 1)),
    pred_r2 = 1 - press / sst,
    adeq_precision = diff(range(fitted(fit))) / sqrt(p * mse / n),
    press = press,
    aicc = if (n - k - 1 > 0) ll + 2 * k + 2 * k * (k + 1) / (n - k - 1) else NaN,
    bic = if (df > 0) ll + k * log(n) else NaN
  )
  if (!is.null(folds)) stats <- c(stats, validate(fit, folds, inverse))

  test <- function(ss, d) {
    f <- ss / d / mse
    c(SS = ss, df = d, MS = ss / d, F = f, p = pf(f, d, df, lower.tail = FALSE))
  }
  rows <- list(Model = test(sst - sse, p - 1))
  labels <- attr(terms(fit), "term.labels")
  if (length(mixture)) {
    linear <- attr(X, "assign") %in% match(mixture, labels)
    r <- lm.fit(cbind(1, X[, !linear & !is.na(b), drop = FALSE]), y)
    if (p - r$rank > 0) rows[["Linear mixture"]] <- test(sum(r$residuals^2) - sse, p - r$rank)
  }
  d1 <- drop1(fit, scope = setdiff(labels, mixture), test = "F")
  for (t in rownames(d1)[-1]) {
    rows[[t]] <- c(SS = d1[t, "Sum of Sq"], df = d1[t, "Df"], MS = d1[t, "Sum of Sq"] / d1[t, "Df"],
                   F = d1[t, "F value"], p = d1[t, "Pr(>F)"])
  }
  rows$Residual <- c(SS = sse, df = df, MS = mse, F = NA, p = NA)
  P <- if (is.null(points)) X else points[as.integer(rownames(model.frame(fit))), , drop = FALSE]
  g <- apply(round(P, 7), 1, paste, collapse = " ")
  ss_pe <- sum(tapply(y, g, function(v) sum((v - mean(v))^2)))
  df_pe <- n - length(unique(g))
  df_lof <- df - df_pe
  if (df_pe > 0 && df_lof > 0) {
    f <- ((sse - ss_pe) / df_lof) / (ss_pe / df_pe)
    rows[["Lack of fit"]] <- c(SS = sse - ss_pe, df = df_lof, MS = (sse - ss_pe) / df_lof, F = f,
                               p = pf(f, df_lof, df_pe, lower.tail = FALSE))
    rows[["Pure error"]] <- c(SS = ss_pe, df = df_pe, MS = ss_pe / df_pe, F = NA, p = NA)
  }
  rows[["Total (corrected)"]] <- c(SS = sst, df = n - 1, MS = NA, F = NA, p = NA)
  anova <- as.data.frame(do.call(rbind, rows))

  cf <- summary(fit)$coefficients
  ci <- confint(fit)
  coefficients <- cbind(estimate = b, se = NA, t = NA, p = NA, lwr = ci[, 1], upr = ci[, 2], vif = NA)
  coefficients[rownames(cf), c("se", "t", "p")] <- cf[, 2:4]
  Xk <- X[, !is.na(b) & colnames(X) != "(Intercept)", drop = FALSE]
  if (ncol(Xk) > 0 && n > 1) {
    if ("(Intercept)" %in% colnames(X)) Xk <- scale(Xk, scale = FALSE)
    G <- crossprod(Xk)
    coefficients[colnames(Xk), "vif"] <- tryCatch(diag(solve(G)) * diag(G), error = function(err) NA)
  }

  conf <- predict(fit, at, interval = "confidence")
  pred <- predict(fit, at, interval = "prediction")
  # Back-transformed interval: the inverse is monotone (with a pole at 0,
  # z <= 0 maps to Inf, so an interval that contains 0 has no upper end).
  back <- function(lo, hi) range(inverse(c(lo, hi)))
  prediction <- c(y = unname(inverse(conf[1, "fit"])), ci = back(conf[1, 2], conf[1, 3]),
                  pi = back(pred[1, 2], pred[1, 3]))
  if (!is.null(goal)) {
    se <- predict(fit, at, se.fit = TRUE)
    prediction["p_goal"] <- goal_prob(inverse, se$fit[1], sqrt(se$se.fit[1]^2 + se$residual.scale^2), se$df, goal)
  }

  cat("\nStatistics\n")
  print(signif(stats, 6))
  cat("\nAnalysis of variance\n")
  print(signif(as.matrix(anova), 6), na.print = "")
  cat("\nCoefficients (coded units) with 95% confidence intervals\n")
  print(signif(coefficients, 6), na.print = "")
  cat("\nPrediction at the centre point with 95% confidence and prediction intervals\n")
  print(signif(prediction, 6))
  invisible(list(stats = stats, anova = anova, coefficients = coefficients, prediction = prediction))
}
"#;

const ANALYSE_GLM: &str = r#"# analyse_glm() prints the statistics, the analysis of deviance and the
# coefficients of a generalised linear model as sdoe reports them.
# - `null` is the fit with the intercept only (theta held for the negative
#   binomial); term rows are partial (drop1) tests: likelihood ratio
#   chi-square, or F from the deviance with an estimated dispersion (gamma,
#   quasi-likelihood).
# - Confidence intervals are Wald intervals (normal quantile, or t with an
#   estimated dispersion); the prediction interval is on the link scale.
# - AICc and BIC count theta (negative binomial) and the dispersion (gamma).
# - With `goal` (lower and upper limit), p_goal is the probability that a new
#   run at `at` (binomial: with the median trials, rounded) lies within the
#   limits: the distribution of the family for the mean inv(eta), integrated
#   over the normal distribution of eta, the prediction on the link scale.
analyse_glm <- function(fit, at, null, theta = NULL, goal = NULL, folds = NULL) {
  X <- model.matrix(fit)
  b <- coef(fit)
  n <- nrow(X)
  p <- fit$rank
  df <- fit$df.residual
  fam <- family(fit)$family
  estimated <- fam %in% c("Gamma", "quasibinomial", "quasipoisson")
  dev <- deviance(fit)
  dev0 <- deviance(null)
  ll <- tryCatch(as.numeric(logLik(fit)), error = function(e) NA)
  # The negative binomial has dispersion 1, as in summary() of MASS::glm.nb.
  disp <- if (!is.null(theta)) 1 else summary(fit)$dispersion
  k <- p + (if (!is.null(theta) || fam == "Gamma") 1 else 0)
  stats <- c(
    runs = n,
    deviance = dev,
    null_deviance = dev0,
    dispersion = disp,
    dev_r2 = 1 - dev / dev0,
    adj_dev_r2 = 1 - (dev / df) / (dev0 / (n - 1)),
    pearson = sum(residuals(fit, type = "pearson")^2),
    aicc = if (n - k - 1 > 0) -2 * ll + 2 * k + 2 * k * (k + 1) / (n - k - 1) else NaN,
    bic = -2 * ll + k * log(n)
  )
  if (!is.null(theta)) stats <- c(stats, theta = theta)
  if (!is.null(folds)) stats <- c(stats, validate(fit, folds))
  test <- function(dd, d) {
    if (estimated) {
      f <- (dd / d) / (dev / df)
      c(SS = dd, df = d, F = f, p = pf(f, d, df, lower.tail = FALSE))
    } else {
      c(SS = dd, df = d, F = dd, p = pchisq(dd, d, lower.tail = FALSE))
    }
  }
  rows <- list(Model = test(dev0 - dev, p - 1))
  d1 <- drop1(fit, scope = attr(terms(fit), "term.labels"), test = if (estimated) "F" else "Chisq")
  for (t in rownames(d1)[-1]) rows[[t]] <- test(max(0, d1[t, "Deviance"] - dev), d1[t, "Df"])
  rows$Residual <- c(SS = dev, df = df, F = NA, p = NA)
  anova <- as.data.frame(do.call(rbind, rows))

  q <- if (estimated) qt(0.975, df) else qnorm(0.975)
  cf <- summary(fit, dispersion = if (is.null(theta)) NULL else 1)$coefficients
  coefficients <- cbind(estimate = b, se = NA, t = NA, p = NA, lwr = NA, upr = NA, vif = NA)
  coefficients[rownames(cf), c("se", "t", "p")] <- cf[, 2:4]
  coefficients[, "lwr"] <- coefficients[, "estimate"] - q * coefficients[, "se"]
  coefficients[, "upr"] <- coefficients[, "estimate"] + q * coefficients[, "se"]
  Xk <- X[, !is.na(b) & colnames(X) != "(Intercept)", drop = FALSE]
  if (ncol(Xk) > 0 && n > 1) {
    if ("(Intercept)" %in% colnames(X)) Xk <- scale(Xk, scale = FALSE)
    G <- crossprod(Xk)
    coefficients[colnames(Xk), "vif"] <- tryCatch(diag(solve(G)) * diag(G), error = function(err) NA)
  }

  pr <- predict(fit, at, type = "link", se.fit = TRUE, dispersion = disp)
  inv <- family(fit)$linkinv
  ends <- inv(pr$fit + c(-1, 1) * q * pr$se.fit)
  prediction <- c(y = unname(inv(pr$fit)), ci1 = min(ends), ci2 = max(ends))
  if (!is.null(goal)) {
    fam <- family(fit)$family
    trials <- max(1, floor(median(weights(fit, "prior")) + 0.5))
    phi <- sum(residuals(fit, "pearson")^2) / fit$df.residual
    counts <- function(per) c(ceiling(goal[1] * per - 1e-9), floor(goal[2] * per + 1e-9))
    within <- function(mu) {
      if (fam == "binomial") {
        k <- counts(trials)
        pbinom(k[2], trials, mu) - pbinom(k[1] - 1, trials, mu)
      } else if (fam == "poisson") {
        k <- counts(1)
        ppois(k[2], mu) - ppois(k[1] - 1, mu)
      } else if (startsWith(fam, "Negative Binomial")) {
        k <- counts(1)
        pnbinom(k[2], size = theta, mu = mu) - pnbinom(k[1] - 1, size = theta, mu = mu)
      } else {
        pgamma(goal[2], shape = 1 / phi, scale = mu * phi) - pgamma(goal[1], shape = 1 / phi, scale = mu * phi)
      }
    }
    f <- function(e) sapply(e, function(x) within(inv(x))) * dnorm(e, pr$fit, pr$se.fit)
    prediction["p_goal"] <- integrate(f, pr$fit - 12 * pr$se.fit, pr$fit + 12 * pr$se.fit, rel.tol = 1e-11)$value
  }

  cat("\nStatistics\n")
  print(signif(stats, 6))
  cat("\nAnalysis of deviance\n")
  print(signif(as.matrix(anova), 6), na.print = "")
  cat("\nCoefficients (coded units) with 95% confidence intervals\n")
  print(signif(coefficients, 6), na.print = "")
  cat("\nPrediction (mean) at the centre point with a 95% confidence interval\n")
  print(signif(prediction, 6))
  invisible(list(stats = stats, anova = anova, coefficients = coefficients, prediction = prediction))
}
"#;

const ANALYSE_MIXED: &str = r#"# analyse_mixed() prints the statistics, the F tests and the coefficients of
# a linear mixed model fitted by nlme::lme() with REML, as sdoe reports them.
# - `random` names the grouping columns of the random intercepts, outermost
#   first (nlme nests them in that order).
# - The variances of nlme are polished by BFGS on the REML criterion.
# - Degrees of freedom are Satterthwaite's, from the exact derivatives of the
#   REML criterion with respect to the variances (residual and one per random
#   factor), with lmerTest's method for terms with several df. A variance below 1e-6
#   times the residual variance counts as 0.
# - The REML criterion leaves out log det(X'X), as lme4 does (nlme's logLik
#   includes it); AICc and BIC use the likelihood at the REML variance ratios.
# - The prediction interval is for a new run in a new group of every random
#   factor, as is p_goal with `goal` (goal_prob()).
analyse_mixed <- function(fit, random, at, inverse = identity, goal = NULL, folds = NULL) {
  d <- nlme::getData(fit)
  X <- model.matrix(formula(fit), d)
  y <- model.response(model.frame(formula(fit), d))
  n <- nrow(X)
  p <- ncol(X)
  Z <- lapply(random, function(v) outer(as.character(d[[v]]), as.character(d[[v]]), "==") * 1)
  # Variances from the fitted structure (VarCorr() rounds them to text).
  s2 <- fit$sigma^2
  re <- fit$modelStruct$reStruct
  theta <- c(s2, sapply(random, function(g) s2 * as.numeric(nlme::pdMatrix(re[[g]]))))
  theta[-1][theta[-1] < 1e-6 * s2] <- 0
  parts <- function(th) {
    V <- diag(th[1], n)
    for (k in seq_along(Z)) V <- V + th[k + 1] * Z[[k]]
    L <- t(chol(V))
    Xs <- forwardsolve(L, X)
    ys <- forwardsolve(L, y)
    G <- crossprod(Xs)
    b <- solve(G, crossprod(Xs, ys))
    r <- ys - Xs %*% b
    list(dev = (n - p) * log(2 * pi) + 2 * sum(log(diag(L))) + as.numeric(determinant(G)$modulus) + sum(r^2),
         C = solve(G), logdet = 2 * sum(log(diag(L))), rss = sum(r^2))
  }
  active <- c(1, which(theta[-1] > 0) + 1)
  # nlme stops at a small relative change of its criterion; where the
  # criterion is flat in a variance, BFGS on the log variances polishes the
  # estimates before the second differences.
  o <- optim(log(theta[active]), function(l) { t <- theta; t[active] <- exp(l); parts(t)$dev },
             method = "BFGS", control = list(reltol = 1e-16, maxit = 1000))
  if (o$value < parts(theta)$dev) theta[active] <- exp(o$par)
  s2 <- theta[1]
  theta[-1][theta[-1] < 1e-6 * s2] <- 0
  active <- c(1, which(theta[-1] > 0) + 1)
  # V = sum_i theta_i V_i with V_1 = I and the others Z_k, so with
  # P = V^-1 - V^-1 X C X' V^-1, C = Cov(b) = (X' V^-1 X)^-1 and u = P y the
  # Hessian of the -2 REML log-likelihood is
  # -tr(P V_i P V_j) + 2 (V_i u)' P (V_j u), and dC/dtheta_i = B' V_i B with
  # B = V^-1 X C.
  m <- length(active)
  V <- diag(theta[1], n)
  for (k in seq_along(Z)) V <- V + theta[k + 1] * Z[[k]]
  Vi <- solve(V)
  ViX <- Vi %*% X
  C <- solve(crossprod(X, ViX))
  B <- ViX %*% C
  P <- Vi - B %*% t(ViX)
  u <- P %*% y
  Vk <- c(list(diag(n)), Z)[active]
  PV <- lapply(Vk, function(M) P %*% M)
  w <- lapply(Vk, function(M) M %*% u)
  H <- matrix(0, m, m)
  for (a in seq_len(m)) for (b in seq_len(m)) H[a, b] <- -sum(PV[[a]] * t(PV[[b]])) + 2 * sum(w[[a]] * (P %*% w[[b]]))
  A <- 2 * solve(H)
  dC <- lapply(Vk, function(M) crossprod(B, M %*% B))
  satt <- function(l, new = FALSE) {
    v <- sum(l * (C %*% l)) + if (new) sum(theta) else 0
    g <- sapply(dC, function(D) sum(l * (D %*% l))) + if (new) 1 else 0
    2 * v^2 / sum(g * (A %*% g))
  }
  b <- nlme::fixef(fit)
  ftest <- function(cols) {
    # No columns (an intercept-only model, e.g. a variance-component study).
    if (length(cols) == 0) return(c(df = 0, den_df = NA, F = NA, p = NA))
    M <- C[cols, cols, drop = FALSE]
    ev <- eigen(M, symmetric = TRUE)
    keep <- ev$values > 1e-12 * max(abs(ev$values))
    q <- sum(keep)
    nu <- numeric(0)
    fs <- 0
    for (k in which(keep)) {
      l <- numeric(p)
      l[cols] <- ev$vectors[, k]
      fs <- fs + sum(ev$vectors[, k] * b[cols])^2 / ev$values[k]
      nu <- c(nu, satt(l))
    }
    fs <- fs / q
    ddf <- if (q == 1) nu else { E <- sum(nu[nu > 2] / (nu[nu > 2] - 2)); if (E > q) 2 * E / (E - q) else NaN }
    c(df = q, den_df = ddf, F = fs, p = pf(fs, q, ddf, lower.tail = FALSE))
  }
  assign <- attr(X, "assign")
  labels <- attr(terms(formula(fit)), "term.labels")
  rows <- list(Model = ftest(which(assign > 0)))
  for (t in seq_along(labels)) rows[[labels[t]]] <- ftest(which(assign == t))
  anova <- as.data.frame(do.call(rbind, rows))

  pt <- parts(theta)
  k <- p + 1 + sum(theta[-1] > 0)
  ml <- n * log(2 * pi * pt$rss * s2 / n) + n + pt$logdet - n * log(s2)
  stats <- c(runs = n)
  for (j in seq_along(random)) stats[paste0("var_", random[j])] <- theta[j + 1]
  stats <- c(stats, residual_var = s2, sd = sqrt(s2), mean = mean(y), reml = pt$dev,
             aicc = if (n - k - 1 > 0) ml + 2 * k + 2 * k * (k + 1) / (n - k - 1) else NaN,
             bic = ml + k * log(n))
  if (!is.null(folds)) stats <- c(stats, validate(fit, folds, inverse))

  se <- sqrt(diag(C))
  df <- sapply(seq_len(p), function(j) { l <- numeric(p); l[j] <- 1; satt(l) })
  tq <- qt(0.975, df)
  coefficients <- cbind(estimate = b, se = se, df = df, t = b / se, p = 2 * pt(-abs(b / se), df),
                        lwr = b - tq * se, upr = b + tq * se)

  x0 <- drop(model.matrix(delete.response(terms(formula(fit))), at))
  yh <- sum(x0 * b)
  sf <- sqrt(sum(x0 * (C %*% x0)))
  sp <- sqrt(sf^2 + sum(theta))
  q1 <- qt(0.975, satt(x0))
  q2 <- qt(0.975, satt(x0, new = TRUE))
  prediction <- c(y = inverse(yh), ci = range(inverse(yh + c(-1, 1) * q1 * sf)),
                  pi = range(inverse(yh + c(-1, 1) * q2 * sp)))
  if (!is.null(goal)) prediction["p_goal"] <- goal_prob(inverse, yh, sp, satt(x0, new = TRUE), goal)

  cat("\nStatistics\n")
  print(signif(stats, 6))
  cat("\nF tests (Satterthwaite denominator df)\n")
  print(signif(as.matrix(anova), 6), na.print = "")
  cat("\nCoefficients (coded units) with 95% confidence intervals\n")
  print(signif(coefficients, 6), na.print = "")
  cat("\nPrediction at the centre point with 95% confidence and prediction intervals\n")
  print(signif(prediction, 6))
  invisible(list(stats = stats, anova = anova, coefficients = coefficients, prediction = prediction))
}
"#;

const ANALYSE_DGLM: &str = r#"# analyse_dglm() fits a normal model with a variance model (the log of the
# variance as a linear model `zformula`) by REML with statmod::remlscore(),
# on the model matrix and response of the lm fit `fit`, and prints the
# statistics, the Wald chi-square tests and the coefficients of both parts
# as sdoe reports them (rows of the variance model start with "var:").
# Intervals and p_goal use the normal distribution: the variances count as
# known.
# - remlfit() runs statmod::remlscore() and then undamped Fisher scoring
#   steps (score and information of the REML criterion from the QR
#   decomposition of the weighted fit) to the zero of the score: remlscore
#   stops on the decrease of the criterion, which fixes the estimates only to
#   the square root of its rounding.
remlfit <- function(y, X, Z) {
  r <- statmod::remlscore(y, X, Z, tol = 1e-14, maxit = 500)
  gam <- r$gamma
  n <- length(y)
  state <- function(gam) {
    phi <- drop(exp(Z %*% gam))
    fm <- lm.wfit(X, y, 1 / phi)
    Q <- qr.Q(fm$qr)
    H <- Q %*% t(Q)
    list(phi = phi, fm = fm, H = H, d = fm$residuals^2,
         info = crossprod(Z, (diag(n) - H)^2 %*% Z) / 2)
  }
  s <- state(gam)
  for (it in 1:20) {
    step <- drop(solve(s$info, crossprod(Z, s$d / s$phi - (1 - diag(s$H))) / 2))
    gam <- gam + step
    s <- state(gam)
    if (max(abs(step)) < 1e-13 * (1 + max(abs(gam)))) break
  }
  list(beta = s$fm$coefficients, cov.beta = chol2inv(qr.R(s$fm$qr)), gamma = gam,
       cov.gam = solve(s$info), phi = s$phi, mu = drop(X %*% s$fm$coefficients),
       deviance = sum(s$d / s$phi) + sum(log(s$phi)) + n * log(2 * pi) + 2 * log(prod(abs(diag(s$fm$qr$qr)))))
}

analyse_dglm <- function(fit, zformula, at, inverse = identity, goal = NULL, folds = NULL) {
  mf <- model.frame(fit)
  d <- eval(fit$call$data, globalenv())[rownames(mf), , drop = FALSE]
  X <- model.matrix(fit)
  y <- model.response(mf)
  Z <- model.matrix(zformula, d)
  r <- remlfit(y, X, Z)
  names(r$gamma) <- colnames(Z)
  names(r$beta) <- colnames(X)
  n <- length(y)
  k <- ncol(X) + ncol(Z)
  ml <- sum((y - r$mu)^2 / r$phi) + sum(log(r$phi)) + n * log(2 * pi)
  stats <- c(runs = n, mean = mean(inverse(y)), reml = r$deviance,
             aicc = if (n - k - 1 > 0) ml + 2 * k + 2 * k * (k + 1) / (n - k - 1) else NaN,
             bic = ml + k * log(n))
  if (!is.null(folds)) {
    tt <- delete.response(terms(fit))
    xnew <- function(nd) model.matrix(tt, model.frame(tt, nd, na.action = na.pass))
    fitter <- function(sub) {
      Xs <- model.matrix(terms(fit), sub)
      if (qr(Xs)$rank < ncol(Xs)) stop("rank")
      rs <- remlfit(model.response(model.frame(formula(fit), sub)), Xs, model.matrix(zformula, sub))
      list(n = ncol(Xs), predict = function(nd) inverse(drop(xnew(nd) %*% rs$beta)))
    }
    stats <- c(stats, validate(fit, folds, inverse, fitter))
  }
  test <- function(b, C, cols) {
    chi <- drop(t(b[cols]) %*% solve(C[cols, cols, drop = FALSE], b[cols]))
    c(df = length(cols), chisq = chi, p = pchisq(chi, length(cols), lower.tail = FALSE))
  }
  tests <- function(b, C, M, tl, prefix) {
    a <- attr(M, "assign")
    rows <- list()
    rows[[paste0(prefix, "Model")]] <- test(b, C, which(a > 0))
    for (t in seq_along(tl)) rows[[paste0(prefix, tl[t])]] <- test(b, C, which(a == t))
    do.call(rbind, rows)
  }
  anova <- as.data.frame(rbind(tests(r$beta, r$cov.beta, X, attr(terms(fit), "term.labels"), ""),
                               tests(r$gamma, r$cov.gam, Z, attr(terms(zformula), "term.labels"), "var:")))
  q <- qnorm(0.975)
  coefs <- function(b, se) cbind(estimate = b, se = se, z = b / se, p = 2 * pnorm(-abs(b / se)), lwr = b - q * se, upr = b + q * se)
  vc <- coefs(r$gamma, sqrt(diag(r$cov.gam)))
  rownames(vc) <- paste0("var:", colnames(Z))
  coefficients <- rbind(coefs(r$beta, sqrt(diag(r$cov.beta))), vc)
  x0 <- drop(model.matrix(delete.response(terms(fit)), at))
  z0 <- drop(model.matrix(zformula, at))
  yh <- sum(x0 * r$beta)
  se <- sqrt(drop(t(x0) %*% r$cov.beta %*% x0))
  sp <- sqrt(se^2 + exp(sum(z0 * r$gamma)))
  prediction <- c(y = inverse(yh), ci = range(inverse(yh + c(-1, 1) * q * se)),
                  pi = range(inverse(yh + c(-1, 1) * q * sp)))
  if (!is.null(goal)) prediction["p_goal"] <- goal_prob(inverse, yh, sp, Inf, goal)

  cat("\nStatistics\n")
  print(signif(stats, 6))
  cat("\nWald chi-square tests (mean, then variance model)\n")
  print(signif(as.matrix(anova), 6), na.print = "")
  cat("\nCoefficients (coded units; var: log of the variance) with 95% confidence intervals\n")
  print(signif(coefficients, 6), na.print = "")
  cat("\nPrediction at the centre point with 95% confidence and prediction intervals\n")
  print(signif(prediction, 6))
  invisible(list(stats = stats, anova = anova, coefficients = coefficients, prediction = prediction))
}
"#;

const CHECK: &str = r#"# check() compares the R results with sdoe's and lists the values that differ
# by more than `tol` (`ptol` for p-values and interval ends) relative to the value, or to 1e-6
# times the largest value of the same kind for values near 0.
check <- function(name, res, ref, tol = 1e-6, ptol = tol) {
  pairs <- list()
  for (key in c("stats", "prediction")) pairs[[key]] <- list(ref[[key]], res[[key]][names(ref[[key]])])
  for (tab in c("anova", "coefficients")) {
    for (col in names(ref[[tab]])) {
      want <- ref[[tab]][[col]]
      pairs[[paste(tab, col)]] <- list(want, res[[tab]][match(names(want), rownames(res[[tab]])), col])
    }
  }
  bad <- NULL
  total <- 0
  for (key in names(pairs)) {
    want <- pairs[[key]][[1]]
    have <- unname(pairs[[key]][[2]])
    tiny <- 1e-6 * max(0, abs(want[is.finite(want)]))
    rel <- if (grepl(" (p|lwr|upr)$", key)) ptol else tol
    same <- ifelse(is.na(want) | is.na(have), is.na(want) & is.na(have),
                   want == have | abs(have - want) <= rel * pmax(abs(want), tiny))
    total <- total + length(want)
    if (!all(same)) {
      bad <- rbind(bad, data.frame(value = key, term = names(want)[!same], sdoe = want[!same],
                                   R = have[!same], row.names = NULL))
    }
  }
  if (is.null(bad)) {
    cat(sprintf("%s: all %d values agree with sdoe\n", name, total))
  } else {
    cat(sprintf("%s: %d of %d values differ from sdoe\n", name, nrow(bad), total))
    print(bad)
  }
  invisible(bad)
}
"#;

fn named(items: &[(String, f64)]) -> Vec<String> {
    items.iter().map(|(k, v)| format!("{} = {}", string(k), num(*v))).collect()
}

fn vector(out: &mut String, lead: &str, items: &[(String, f64)], last: &str) {
    out.push_str(&wrap(&format!("{lead}c("), &named(items), ", ", 4, &format!("){last}")));
}

/// Fitted model of one response: R formula and the engine's reference values.
struct Model {
    formula: String,
    mixture: Vec<String>,
    left_out: Vec<String>,
}

/// R formula terms (right side), R names of the model columns and R labels
/// of the terms (None for terms not in `included`) of a model layout.
fn r_terms(p: &Project, n: &Names, layout: &ModelLayout, included: &[usize]) -> (Vec<String>, Vec<String>, Vec<Option<String>>) {
    // R orders the variables of an interaction label by their first
    // appearance in the formula.
    let written: Vec<Vec<String>> =
        included.iter().map(|&ti| layout.terms[ti].0.iter().map(|&(f, pw)| term_variable(n, layout, ti, f, pw)).collect()).collect();
    let mut order: Vec<String> = Vec::new();
    for t in &written {
        for v in t {
            if !order.contains(v) {
                order.push(v.clone());
            }
        }
    }
    let pos = |v: &str| order.iter().position(|o| o == v).unwrap_or(usize::MAX);
    let label = |parts: &[(String, String)]| {
        let mut parts = parts.to_vec();
        parts.sort_by_key(|(var, _)| pos(var));
        parts.into_iter().map(|(_, text)| text).collect::<Vec<_>>().join(":")
    };
    let mut term_labels: Vec<Option<String>> = vec![None; layout.terms.len()];
    for &ti in included {
        let parts: Vec<(String, String)> = layout.terms[ti]
            .0
            .iter()
            .map(|&(f, pw)| {
                let v = term_variable(n, layout, ti, f, pw);
                (v.clone(), v)
            })
            .collect();
        term_labels[ti] = Some(label(&parts));
    }
    let col_names: Vec<String> = layout
        .columns
        .iter()
        .map(|c| {
            let Some(ti) = c.term else {
                return "(Intercept)".to_string();
            };
            let restricted = |f: usize| layout.restricted[ti].iter().find(|r| r.factor == f);
            let parts: Vec<(String, String)> = c
                .parts
                .iter()
                .map(|part| match *part {
                    ColPart::Num { factor, power } => {
                        let v = variable(n, factor, power);
                        (v.clone(), v)
                    }
                    // R names a one-column matrix by the variable alone.
                    ColPart::Cat { factor, k, level } => {
                        let v = term_variable(n, layout, ti, factor, 1);
                        let one = match restricted(factor) {
                            Some(r) => r.levels.len() == 1,
                            None => k == 2,
                        };
                        if one {
                            (v.clone(), v)
                        } else {
                            let text = format!("{v}{}", p.factors[factor].cat_levels()[level]);
                            (v, text)
                        }
                    }
                })
                .collect();
            label(&parts)
        })
        .collect();
    let rhs: Vec<String> = written.iter().map(|t| t.join(":")).collect();
    let mut rhs = if layout.intercept { rhs } else { [vec!["0".to_string()], rhs].concat() };
    if rhs.is_empty() {
        rhs.push("1".into());
    }
    (rhs, col_names, term_labels)
}

fn model(p: &Project, n: &Names, fit: &Fit, lhs: &str) -> (Model, Vec<String>, Vec<Option<String>>) {
    let layout = fit.layout();
    // Terms without estimable columns stay out of the R formula.
    let mut included = Vec::new();
    let mut left_out = Vec::new();
    for ti in 0..layout.terms.len() {
        let cols = layout.term_columns(ti);
        if cols.iter().any(|&c| !fit.aliased[c]) {
            included.push(ti);
        } else {
            left_out.push(layout.term_labels[ti].clone());
        }
    }
    let (rhs, col_names, term_labels) = r_terms(p, n, layout, &included);
    let formula = wrap(&format!("{lhs} ~ "), &rhs, " + ", 4, "");
    let mixture = if layout.intercept {
        Vec::new()
    } else {
        included
            .iter()
            .filter(|&&ti| {
                let t = &layout.terms[ti];
                t.0.len() == 1 && t.max_power() == 1 && p.factors[t.0[0].0].is_mixture()
            })
            .filter_map(|&ti| term_labels[ti].clone())
            .collect()
    };
    (Model { formula, mixture, left_out }, col_names, term_labels)
}

fn reference(out: &mut String, p: &Project, fit: &Fit, var: &str, col_names: &[String], term_labels: &[Option<String>]) {
    let stats = [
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
    ];
    let mut stats: Vec<(String, f64)> = stats.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    stats.extend(validation_stats(p, fit));
    let _ = writeln!(out, "sdoe${var} <- list(");
    vector(out, "  stats = ", &stats, ",\n");

    let mut rows: Vec<(String, &AnovaRow)> = vec![("Model".into(), &fit.model_row)];
    for r in &fit.anova {
        match r.term {
            Some(ti) => {
                if let Some(l) = &term_labels[ti] {
                    rows.push((l.clone(), r));
                }
            }
            None => rows.push((r.source.clone(), r)),
        }
    }
    rows.push(("Residual".into(), &fit.resid_row));
    if let Some((lof, pe)) = &fit.lack_of_fit {
        rows.push(("Lack of fit".into(), lof));
        rows.push(("Pure error".into(), pe));
    }
    let total = AnovaRow { den_df: f64::NAN, source: String::new(), ss: fit.sst, df: fit.n as f64 - 1.0, ms: f64::NAN, f: f64::NAN, p: f64::NAN, term: None };
    rows.push(("Total (corrected)".into(), &total));
    out.push_str("  anova = list(\n");
    let col = |f: &dyn Fn(&AnovaRow) -> f64| rows.iter().map(|(k, r)| (k.clone(), f(r))).collect::<Vec<_>>();
    vector(out, "    SS = ", &col(&|r| r.ss), ",\n");
    vector(out, "    df = ", &col(&|r| r.df), ",\n");
    vector(out, "    F = ", &col(&|r| r.f), ",\n");
    vector(out, "    p = ", &col(&|r| r.p), "\n");
    out.push_str("  ),\n");

    let tq = if fit.df_resid > 0.0 { stats::t_quantile(0.975, fit.df_resid) } else { f64::NAN };
    let coef = |f: &dyn Fn(usize) -> f64| col_names.iter().enumerate().map(|(i, k)| (k.clone(), f(i))).collect::<Vec<_>>();
    let layout = fit.layout();
    out.push_str("  coefficients = list(\n");
    vector(out, "    estimate = ", &coef(&|i| fit.coef[i]), ",\n");
    vector(out, "    se = ", &coef(&|i| fit.se[i]), ",\n");
    vector(out, "    t = ", &coef(&|i| fit.t[i]), ",\n");
    vector(out, "    p = ", &coef(&|i| fit.p[i]), ",\n");
    vector(out, "    lwr = ", &coef(&|i| fit.coef[i] - tq * fit.se[i]), ",\n");
    vector(out, "    upr = ", &coef(&|i| fit.coef[i] + tq * fit.se[i]), ",\n");
    vector(out, "    vif = ", &coef(&|i| if layout.columns[i].term.is_some() { fit.vif[i] } else { f64::NAN }), "\n");
    out.push_str("  )");
    match fit.predict_point(&center_point(p), 0.05) {
        Some(pr) => {
            out.push_str(",\n");
            let items = [("y", pr.y), ("ci1", pr.ci.0), ("ci2", pr.ci.1), ("pi1", pr.pi.0), ("pi2", pr.pi.1)];
            let mut items: Vec<(String, f64)> = items.iter().map(|(k, v)| (k.to_string(), *v)).collect();
            items.extend(goal_at_centre(p, fit).map(|(_, pg)| ("p_goal".to_string(), pg)));
            vector(out, "  prediction = ", &items, "\n");
        }
        None => out.push('\n'),
    }
    out.push_str(")\n");
}

/// R test of one constraint on data frame `d` (actual units): TRUE where it
/// holds, NA where a value is missing.
fn constraint_expr(p: &Project, n: &Names, c: &Constraint) -> String {
    match c {
        Constraint::Linear { terms, op, rhs } => {
            let mut lhs = String::new();
            let mut scale = rhs.abs();
            for (i, &(id, a)) in terms.iter().enumerate() {
                let Some(fi) = p.factor_index(id) else { continue };
                let (lo, hi) = p.factors[fi].range();
                scale += a.abs() * lo.abs().max(hi.abs());
                let v = format!("d${}", n.factors[fi]);
                let mag = a.abs();
                let body = if (mag - 1.0).abs() < 1e-15 { v } else { format!("{} * {v}", num(mag)) };
                lhs.push_str(match (i, a < 0.0) {
                    (0, true) => "-",
                    (0, false) => "",
                    (_, true) => " - ",
                    (_, false) => " + ",
                });
                lhs.push_str(&body);
            }
            let tol = 1e-9 * scale.max(1.0);
            match op {
                LinOp::Le => format!("{lhs} <= {} + {}", num(*rhs), num(tol)),
                LinOp::Ge => format!("{lhs} >= {} - {}", num(*rhs), num(tol)),
            }
        }
        Constraint::Exclude { clauses } => {
            let parts: Vec<String> = clauses
                .iter()
                .filter_map(|cl| {
                    let fi = p.factor_index(cl.factor)?;
                    let x = format!("d${}", n.factors[fi]);
                    let first = || cl.values.first().and_then(|v| v.as_num()).map(num).unwrap_or_else(|| "NA".into());
                    let list = || match &p.factors[fi].kind {
                        FactorKind::Categorical { .. } => strings(&cl.values.iter().map(|v| match v {
                            Value::Text(t) => t.clone(),
                            Value::Num(x) => num(*x),
                        }).collect::<Vec<_>>()),
                        _ => format!("c({})", cl.values.iter().filter_map(|v| v.as_num()).map(num).collect::<Vec<_>>().join(", ")),
                    };
                    Some(match cl.op {
                        CondOp::Lt => format!("{x} < {}", first()),
                        CondOp::Le => format!("{x} <= {}", first()),
                        CondOp::Gt => format!("{x} > {}", first()),
                        CondOp::Ge => format!("{x} >= {}", first()),
                        CondOp::Eq => format!("{x} %in% {}", list()),
                        CondOp::Ne => format!("!({x} %in% {})", list()),
                    })
                })
                .collect();
            format!("!({})", parts.join(" & "))
        }
    }
}

const CHECK_DESIGN: &str = r#"# check_design() compares named values of the design evaluation with sdoe's,
# with the tolerance of check().
check_design <- function(name, res, ref) {
  bad <- NULL
  total <- 0
  for (key in names(ref)) {
    want <- ref[[key]]
    have <- unname(res[[key]][names(want)])
    tiny <- 1e-6 * max(0, abs(want[is.finite(want)]))
    same <- ifelse(is.na(want) | is.na(have), is.na(want) & is.na(have),
                   want == have | abs(have - want) <= 1e-6 * pmax(abs(want), tiny))
    total <- total + length(want)
    if (!all(same)) {
      bad <- rbind(bad, data.frame(value = key, term = names(want)[!same], sdoe = want[!same],
                                   R = have[!same], row.names = NULL))
    }
  }
  if (is.null(bad)) {
    cat(sprintf("%s: all %d values agree with sdoe\n", name, total))
  } else {
    cat(sprintf("%s: %d of %d values differ from sdoe\n", name, nrow(bad), total))
    print(bad)
  }
  invisible(bad)
}
"#;

const DESIGN_EVAL: &str = r#"design <- coded[design_rows, , drop = FALSE]
# AlgDesign::eval.design fails for a model with fewer than two terms; those
# take its definitions directly.
small_model <- ncol(model.matrix(design_model, design)) < 3
if (small_model || requireNamespace("AlgDesign", quietly = TRUE)) {
  X <- model.matrix(design_model, design)
  ev <- if (small_model) {
    list(determinant = det(crossprod(X))^(1 / ncol(X)) / nrow(X), A = sum(diag(solve(crossprod(X)))) * nrow(X) / ncol(X))
  } else {
    AlgDesign::eval.design(design_model, design)
  }
  # eval.design: determinant = det(X'X)^(1/p) / n, A = trace((X'X)^-1) n / p.
  res_design <- list(
    stats = c(runs = nrow(X), d_eff = 100 * ev$determinant, a = ev$A * ncol(X) / nrow(X)),
    se = sqrt(diag(solve(crossprod(X))))
  )
  cat(if (small_model) "\nDesign evaluation" else "\nDesign evaluation (AlgDesign::eval.design)", ": runs, D-efficiency %, A = trace((X'X)^-1)\n", sep = "")
  print(signif(res_design$stats, 6))
  cat("\nStandard error / sigma of the coefficients\n")
  print(signif(res_design$se, 6))
  cat("\n")
  check_design("Design evaluation", res_design, sdoe_design)
} else {
  cat("\nInstall the AlgDesign package (install.packages(\"AlgDesign\")) for the design evaluation.\n")
}
"#;

/// The design evaluation section: the constraints checked on the runs, the
/// design evaluated with AlgDesign for the default model of the Evaluate
/// page, and a D-optimal design of the same size from a grid of the region.
fn design_section(out: &mut String, p: &Project, n: &Names) {
    heading(out, "Design evaluation");
    out.push_str(CHECK_DESIGN);
    out.push('\n');
    let cc = CodedConstraints::new(p);
    let mut breaking: Vec<(String, f64)> = Vec::new();
    if !p.constraints.is_empty() {
        out.push_str("# Constraints in actual units: TRUE where a run satisfies the constraint\n# (NA where a value is missing, which counts as satisfied).\n");
        let items: Vec<String> = p
            .constraints
            .iter()
            .map(|c| {
                format!("{} = {}", string(&crate::constraint::format(p, c)), constraint_expr(p, n, c))
            })
            .collect();
        out.push_str(&wrap("satisfies <- function(d) data.frame(\n  check.names = FALSE,\n  ", &items, ",\n  ", 2, "\n)\n"));
        out.push_str("breaking <- colSums(!satisfies(runs[keep, , drop = FALSE]), na.rm = TRUE)\n");
        out.push_str("cat(\"\\nRuns (not excluded) that break each constraint\\n\")\nprint(breaking)\n");
        for (ci, c) in p.constraints.iter().enumerate() {
            breaking.push((crate::constraint::format(p, c), crate::constraint::breaking_runs(p, &cc, ci).len() as f64));
        }
        out.push_str("check_design(\"Constraints\", list(breaking = breaking), list(breaking = ");
        out.push_str(&wrap("c(", &named(&breaking), ", ", 4, ")))\n\n"));
    }
    let terms = crate::analysis::default_terms(p);
    let points: Vec<Vec<Option<Coded>>> =
        p.runs.iter().filter(|r| r.status.is_fitted()).map(|r| p.coded_run(r)).collect();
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
    let (rhs, col_names, _) = r_terms(p, n, &layout, &all);
    out.push_str(&wrap("design_model <- ~ ", &rhs, " + ", 4, "\n"));
    out.push_str("design_rows <- keep & complete.cases(model.frame(design_model, coded, na.action = na.pass))\n");
    let stats = vec![("runs".to_string(), ev.n as f64), ("d_eff".to_string(), ev.d_eff), ("a".to_string(), ev.a_value)];
    let se: Vec<(String, f64)> = col_names.iter().cloned().zip(ev.se_unit.iter().copied()).collect();
    out.push_str("sdoe_design <- list(\n");
    vector(out, "  stats = ", &stats, ",\n");
    vector(out, "  se = ", &se, "\n");
    out.push_str(")\n");
    out.push_str(DESIGN_EVAL);
    optfederov(out, p, n, &terms, ev.n);
}

/// A D-optimal design of `runs` runs from a grid of the feasible region
/// (AlgDesign::optFederov), for comparison with the D-efficiency of the runs.
fn optfederov(out: &mut String, p: &Project, n: &Names, terms: &[crate::model::terms::Term], runs: usize) {
    let mut used: Vec<usize> = terms.iter().flat_map(|t| t.factors()).collect();
    used.sort_unstable();
    used.dedup();
    if used.iter().any(|&f| !p.factors[f].role.is_designed()) {
        out.push_str("# The model has environmental or block factors, which a design does not set;\n# no D-optimal comparison.\n");
        return;
    }
    let mix: Vec<usize> = used.iter().copied().filter(|&f| p.factors[f].is_mixture()).collect();
    let other: Vec<usize> = used.iter().copied().filter(|&f| !p.factors[f].is_mixture()).collect();
    // Grid size: continuous factors with 5 (or 3) levels, the levels of the
    // others, and a lattice of the mixture with step 1/m (pseudo-components;
    // the finest m of 10, 8, 6, 4 that keeps the grid small, since bounds and
    // constraints leave only part of it).
    let fixed: f64 = other.iter().filter(|&&f| !matches!(p.factors[f].kind, FactorKind::Continuous { .. })).map(|&f| p.factors[f].level_count() as f64).product();
    let ncont = other.iter().filter(|&&f| matches!(p.factors[f].kind, FactorKind::Continuous { .. })).count() as i32;
    let q = mix.len() as f64;
    let lattice = |m: usize| if mix.is_empty() { 1.0 } else { (1..=m).map(|i| (q - 1.0 + i as f64) / i as f64).product::<f64>() };
    let choice = [(5.0f64, 10usize), (5.0, 8), (5.0, 6), (5.0, 4), (3.0, 4)]
        .into_iter()
        .filter(|&(_, m)| !mix.is_empty() || m == 4)
        .find(|&(l, m)| l.powi(ncont) * fixed * lattice(m) <= 20_000.0);
    let Some((levels, step)) = choice else {
        out.push_str("# The grid of the region would be too large; no D-optimal comparison.\n");
        return;
    };
    let mut cols: Vec<String> = Vec::new();
    for &f in &other {
        let v = &n.factors[f];
        cols.push(match &p.factors[f].kind {
            FactorKind::Continuous { low, high } => format!("{v} = seq({}, {}, length.out = {})", num(*low), num(*high), levels),
            FactorKind::Discrete { levels } => format!("{v} = c({})", levels.iter().map(|x| num(*x)).collect::<Vec<_>>().join(", ")),
            FactorKind::Categorical { levels } => format!("{v} = {}", strings(levels)),
            FactorKind::Mixture { .. } => unreachable!(),
        });
    }
    out.push_str("# For comparison: a D-optimal design of the same number of runs chosen from\n# a grid of the feasible region with AlgDesign::optFederov.\n");
    out.push_str("if (requireNamespace(\"AlgDesign\", quietly = TRUE)) {\n");
    if cols.is_empty() {
        out.push_str("  grid <- data.frame()\n");
    } else {
        out.push_str(&wrap("  grid <- expand.grid(list(", &cols, ", ", 4, "), stringsAsFactors = FALSE)\n"));
    }
    if !mix.is_empty() {
        let mc = p.mixture_coding();
        let names: Vec<String> = mix.iter().map(|&f| n.factors[f].clone()).collect();
        let _ = writeln!(out, "  blends <- AlgDesign::gen.mixture({}, {})", step + 1, strings(&names));
        for &f in &mix {
            if let FactorKind::Mixture { low, high } = p.factors[f].kind {
                let v = &n.factors[f];
                let _ = writeln!(out, "  blends${v} <- {} + blends${v} * {}", num(low), num(mc.span()));
                let _ = writeln!(out, "  blends <- blends[blends${v} <= {} + 1e-9, , drop = FALSE]", num(high));
            }
        }
        out.push_str("  grid <- if (ncol(grid)) merge(grid, blends, by = NULL) else blends\n");
    }
    out.push_str("  cand <- centre[rep(1, nrow(grid)), , drop = FALSE]\n  cand[names(grid)] <- grid\n");
    if !p.constraints.is_empty() {
        out.push_str("  ok <- satisfies(cand)\n  cand <- cand[rowSums(!ok, na.rm = TRUE) == 0, , drop = FALSE]\n");
    }
    let _ = writeln!(out, "  set.seed(1)");
    let _ = writeln!(out, "  fed <- tryCatch(AlgDesign::optFederov(design_model, code(cand), nTrials = {runs}, nRepeats = 20), error = function(e) NULL)");
    out.push_str("  if (is.null(fed)) {\n");
    out.push_str("    cat(sprintf(\"\\nAlgDesign::optFederov found no non-singular design of %d runs on the %d grid points of the region.\\n\", ");
    let _ = writeln!(out, "{runs}, nrow(cand)))");
    out.push_str("  } else {\n");
    out.push_str("    fed_d <- 100 * AlgDesign::eval.design(design_model, fed$design)$determinant\n");
    out.push_str("    cat(sprintf(\"\\nD-efficiency: these runs %.4g %%, a D-optimal design of %d runs from %d grid points of the region %.4g %%\\n\",\n");
    out.push_str("                res_design$stats[[\"d_eff\"]], nrow(fed$design), nrow(cand), fed_d))\n  }\n}\n");
}

/// Writes the R fit of a GLM response (`fit_<var>`, `null_<var>`,
/// `res_<var>`). A Firth fit uses the brglm2 package, and runs only when
/// it is installed.
fn glm_response(out: &mut String, p: &Project, n: &Names, fit: &Fit, i: usize, fam: &crate::project::Family) -> bool {
    use crate::project::{Distribution, Link};
    let var = &n.responses[i];
    let _ = writeln!(out, "# Model in sdoe: {}", comment(&format_formula(p, &fit.layout().terms)));
    let _ = writeln!(out, "# Distribution: {}, {} link", fam.distribution.label().to_lowercase(), fam.link().label().to_lowercase());
    let trials = fam.trials.and_then(|t| p.response_index(t)).map(|ti| n.responses[ti].clone());
    let lhs = match &trials {
        Some(t) => format!("cbind({var}, {t} - {var})"),
        None => var.clone(),
    };
    let (m, _, _) = model(p, n, fit, &lhs);
    if !m.left_out.is_empty() {
        let _ = writeln!(out, "# Left out (aliased with these runs): {}", m.left_out.join(", "));
    }
    let valid = match (fam.distribution, &trials) {
        (Distribution::Binomial, Some(t)) => format!("!is.na(coded${t}) & coded${t} > 0 & coded${var} >= 0 & coded${var} <= coded${t}"),
        (Distribution::Binomial, None) => format!("coded${var} >= 0 & coded${var} <= 1"),
        (Distribution::Gamma, _) => format!("coded${var} > 0"),
        _ => format!("coded${var} >= 0"),
    };
    let _ = writeln!(out, "use <- keep & !is.na(coded${var}) & {valid}");
    let link = match fam.link() {
        Link::Logit => "logit",
        Link::Probit => "probit",
        Link::Cloglog => "cloglog",
        Link::Log => "log",
        Link::Identity => "identity",
    };
    let family = match fam.distribution {
        Distribution::Binomial => format!("{}binomial(link = \"{link}\")", if fam.quasi { "quasi" } else { "" }),
        Distribution::Poisson => format!("{}poisson(link = \"{link}\")", if fam.quasi { "quasi" } else { "" }),
        Distribution::Gamma => format!("Gamma(link = \"{link}\")"),
        Distribution::NegativeBinomial => format!("MASS::negative.binomial(nb_{var}$theta)"),
        Distribution::Normal => "gaussian()".into(),
    };
    let formula = m.formula.replace('\n', "\n  ");
    let ctl = if fam.firth {
        "method = brglm2::brglmFit, type = \"AS_mean\", control = list(epsilon = 1e-14, maxit = 500)"
    } else {
        "control = glm.control(epsilon = 1e-14, maxit = 200)"
    };
    if fam.firth {
        out.push_str("# Firth correction: brglm2::brglmFit with type = \"AS_mean\" (needs the brglm2\n# package; without it this response is not compared).\n");
        out.push_str("if (requireNamespace(\"brglm2\", quietly = TRUE)) {\n");
    }
    if fam.distribution == Distribution::NegativeBinomial {
        out.push_str("# The negative binomial shape theta comes from MASS::glm.nb(); the tests\n# hold it at that value, as sdoe does.\n");
        let _ = writeln!(out, "nb_{var} <- suppressWarnings(MASS::glm.nb(\n  {formula},\n  data = coded[use, ], {ctl}\n))");
    }
    let _ = writeln!(out, "fit_{var} <- suppressWarnings(glm(\n  {formula},\n  family = {family}, data = coded[use, ], {ctl}\n))");
    let _ = writeln!(out, "null_{var} <- suppressWarnings(glm(update(formula(fit_{var}), . ~ 1), family = family(fit_{var}),\n  data = coded[use, ], {ctl}))");
    let _ = writeln!(out, "cat(\"\\n==\", {}, \"==\\n\")", string(&with_units(&p.responses[i].name, &p.responses[i].units)));
    let theta = if fam.distribution == Distribution::NegativeBinomial { format!(", theta = nb_{var}$theta") } else { String::new() };
    let goal = goal_arg(p, fit).into_iter().chain(folds_arg(p, fit)).map(|g| format!(",\n  {g}")).collect::<String>();
    let _ = writeln!(out, "res_{var} <- analyse_glm(fit_{var}, at = code(centre), null = null_{var}{theta}{goal})");
    if fam.firth {
        out.push_str("} else {\n  cat(\"\\nInstall the brglm2 package (install.packages(\\\"brglm2\\\")) to compare the Firth fit.\\n\")\n}\n");
    }
    true
}

/// Engine reference values of a GLM response, in the layout of
/// `analyse_glm()`.
fn reference_glm(out: &mut String, p: &Project, n: &Names, fit: &Fit, var: &str) {
    let g = fit.glm.as_ref().expect("GLM fit");
    let (_, col_names, term_labels) = model(p, n, fit, var);
    let mut stats = vec![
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
    if g.family.distribution == crate::project::Distribution::NegativeBinomial {
        stats.push(("theta".into(), g.theta));
    }
    stats.extend(validation_stats(p, fit));
    let _ = writeln!(out, "sdoe${var} <- list(");
    vector(out, "  stats = ", &stats, ",\n");
    let mut rows: Vec<(String, &AnovaRow)> = vec![("Model".into(), &fit.model_row)];
    for r in &fit.anova {
        if let Some(l) = r.term.and_then(|ti| term_labels[ti].clone()) {
            rows.push((l, r));
        }
    }
    rows.push(("Residual".into(), &fit.resid_row));
    out.push_str("  anova = list(\n");
    let col = |f: &dyn Fn(&AnovaRow) -> f64| rows.iter().map(|(k, r)| (k.clone(), f(r))).collect::<Vec<_>>();
    vector(out, "    SS = ", &col(&|r| r.ss), ",\n");
    vector(out, "    df = ", &col(&|r| r.df), ",\n");
    vector(out, "    F = ", &col(&|r| r.f), ",\n");
    vector(out, "    p = ", &col(&|r| r.p), "\n");
    out.push_str("  ),\n");
    let q = if g.estimated {
        if fit.df_resid > 0.0 { stats::t_quantile(0.975, fit.df_resid) } else { f64::NAN }
    } else {
        stats::normal_quantile(0.975)
    };
    let coef = |f: &dyn Fn(usize) -> f64| col_names.iter().enumerate().map(|(i, k)| (k.clone(), f(i))).collect::<Vec<_>>();
    let layout = fit.layout();
    out.push_str("  coefficients = list(\n");
    vector(out, "    estimate = ", &coef(&|i| fit.coef[i]), ",\n");
    vector(out, "    se = ", &coef(&|i| fit.se[i]), ",\n");
    vector(out, "    t = ", &coef(&|i| fit.t[i]), ",\n");
    vector(out, "    p = ", &coef(&|i| fit.p[i]), ",\n");
    vector(out, "    lwr = ", &coef(&|i| fit.coef[i] - q * fit.se[i]), ",\n");
    vector(out, "    upr = ", &coef(&|i| fit.coef[i] + q * fit.se[i]), ",\n");
    vector(out, "    vif = ", &coef(&|i| if layout.columns[i].term.is_some() { fit.vif[i] } else { f64::NAN }), "\n");
    out.push_str("  )");
    match fit.predict_point(&center_point(p), 0.05) {
        Some(pr) => {
            out.push_str(",\n");
            let mut items: Vec<(String, f64)> = [("y", pr.y), ("ci1", pr.ci.0), ("ci2", pr.ci.1)].iter().map(|(k, v)| (k.to_string(), *v)).collect();
            items.extend(goal_at_centre(p, fit).map(|(_, pg)| ("p_goal".to_string(), pg)));
            vector(out, "  prediction = ", &items, "\n");
        }
        None => out.push('\n'),
    }
    out.push_str(")\n");
}

/// Engine reference values of a model with a variance model, in the layout
/// of `analyse_dglm()`.
fn reference_dglm(out: &mut String, p: &Project, n: &Names, fit: &Fit, var: &str, col_names: &[String], term_labels: &[Option<String>]) {
    let dm = fit.dispersion.as_ref().expect("a variance model");
    let mut stats = vec![
        ("runs".to_string(), fit.n as f64),
        ("mean".into(), fit.mean_y),
        ("reml".into(), dm.reml),
        ("aicc".into(), fit.aicc),
        ("bic".into(), fit.bic),
    ];
    stats.extend(validation_stats(p, fit));
    let all: Vec<usize> = (0..dm.layout.terms.len()).collect();
    let (_, zcols, zlabels) = r_terms(p, n, &dm.layout, &all);
    let _ = writeln!(out, "sdoe${var} <- list(");
    vector(out, "  stats = ", &stats, ",\n");
    let mut rows: Vec<(String, &AnovaRow)> = vec![("Model".into(), &fit.model_row)];
    for r in &fit.anova {
        if let Some(l) = r.term.and_then(|ti| term_labels[ti].clone()) {
            rows.push((l, r));
        }
    }
    rows.push(("var:Model".into(), &dm.model_row));
    for r in &dm.anova {
        if let Some(l) = r.term.and_then(|ti| zlabels[ti].clone()) {
            rows.push((format!("var:{l}"), r));
        }
    }
    out.push_str("  anova = list(\n");
    let col = |f: &dyn Fn(&AnovaRow) -> f64| rows.iter().map(|(k, r)| (k.clone(), f(r))).collect::<Vec<_>>();
    vector(out, "    df = ", &col(&|r| r.df), ",\n");
    vector(out, "    chisq = ", &col(&|r| r.f), ",\n");
    vector(out, "    p = ", &col(&|r| r.p), "\n");
    out.push_str("  ),\n");
    let z = stats::normal_quantile(0.975);
    let mut coef: Vec<(String, f64, f64, f64, f64)> = col_names.iter().enumerate().filter(|(i, _)| !fit.aliased[*i]).map(|(i, k)| (k.clone(), fit.coef[i], fit.se[i], fit.t[i], fit.p[i])).collect();
    coef.extend(zcols.iter().enumerate().filter(|(i, _)| dm.coef[*i].is_finite()).map(|(i, k)| (format!("var:{k}"), dm.coef[i], dm.se[i], dm.z[i], dm.p[i])));
    let pick = |f: &dyn Fn(&(String, f64, f64, f64, f64)) -> f64| coef.iter().map(|c| (c.0.clone(), f(c))).collect::<Vec<_>>();
    out.push_str("  coefficients = list(\n");
    vector(out, "    estimate = ", &pick(&|c| c.1), ",\n");
    vector(out, "    se = ", &pick(&|c| c.2), ",\n");
    vector(out, "    z = ", &pick(&|c| c.3), ",\n");
    vector(out, "    p = ", &pick(&|c| c.4), ",\n");
    vector(out, "    lwr = ", &pick(&|c| c.1 - z * c.2), ",\n");
    vector(out, "    upr = ", &pick(&|c| c.1 + z * c.2), "\n");
    out.push_str("  )");
    match fit.predict_point(&center_point(p), 0.05) {
        Some(pr) => {
            out.push_str(",\n");
            let items = [("y", pr.y), ("ci1", pr.ci.0), ("ci2", pr.ci.1), ("pi1", pr.pi.0), ("pi2", pr.pi.1)];
            let mut items: Vec<(String, f64)> = items.iter().map(|(k, v)| (k.to_string(), *v)).collect();
            items.extend(goal_at_centre(p, fit).map(|(_, pg)| ("p_goal".to_string(), pg)));
            vector(out, "  prediction = ", &items, "\n");
        }
        None => out.push('\n'),
    }
    out.push_str(")\n");
}

/// Grouping column in `coded` of a random factor.
pub(crate) fn group_column(n: &Names, f: usize) -> String {
    format!("grp_{}", n.factors[f])
}

#[allow(clippy::too_many_arguments)]
fn mixed_response(out: &mut String, p: &Project, n: &Names, fit: &Fit, i: usize, m: &Model, finite: Option<&str>, inverse: &str, tr_name: &str) {
    let var = &n.responses[i];
    let r = &p.responses[i];
    let _ = writeln!(out, "# Model in sdoe: {}", comment(&format_formula(p, &fit.layout().terms)));
    if !tr_name.is_empty() {
        let _ = writeln!(out, "# Transform: {tr_name}");
    }
    let gf = &fit.input.group_factors;
    let names: Vec<String> = gf.iter().map(|&f| p.factors[f].name.clone()).collect();
    let _ = writeln!(out, "# Random intercepts: {} (REML)", comment(&names.join(", ")));
    if !m.left_out.is_empty() {
        let _ = writeln!(out, "# Left out (aliased with these runs): {}", m.left_out.join(", "));
    }
    // Blocks first: nlme nests each grouping in the ones before it, and whole
    // plots lie within blocks. (sdoe's random effects are crossed; with
    // whole plots that each lie in one block the two models are the same.)
    let mut gf = gf.clone();
    gf.sort_by_key(|&f| (p.factors[f].role != crate::project::Role::Block, f));
    let cols: Vec<String> = gf.iter().map(|&f| group_column(n, f)).collect();
    for (&f, c) in gf.iter().zip(&cols) {
        let _ = writeln!(out, "coded${c} <- factor(runs${})", n.factors[f]);
    }
    let mut cond = vec!["keep".to_string(), format!("!is.na(coded${var})")];
    cond.extend(cols.iter().map(|c| format!("!is.na(coded${c})")));
    if let Some(e) = finite {
        cond.push(format!("is.finite(suppressWarnings({e}))"));
    }
    let _ = writeln!(out, "use <- {}", cond.join(" & "));
    let random = if cols.len() == 1 {
        format!("~ 1 | {}", cols[0])
    } else {
        format!("list({})", cols.iter().map(|c| format!("{c} = ~ 1")).collect::<Vec<_>>().join(", "))
    };
    let _ = writeln!(
        out,
        "fit_{var} <- nlme::lme(
  {},
  random = {random}, data = coded[use, ], method = \"REML\",
  control = nlme::lmeControl(msTol = 1e-14, tolerance = 1e-14, niterEM = 500, msMaxIter = 1000)
)",
        m.formula.replace('\n', "\n  ")
    );
    let _ = writeln!(out, "cat(\"\\n==\", {}, \"==\\n\")", string(&with_units(&r.name, &r.units)));
    let mut args = vec![format!("fit_{var}"), format!("random = {}", strings(&cols)), "at = code(centre)".to_string()];
    if inverse != "identity" {
        args.push(format!("inverse = {inverse}"));
    }
    args.extend(goal_arg(p, fit));
    args.extend(folds_arg(p, fit));
    out.push_str(&wrap(&format!("res_{var} <- analyse_mixed("), &args, ", ", 2, ")\n"));
}

/// Engine reference values of a mixed model, in the layout of
/// `analyse_mixed()`.
fn reference_mixed(out: &mut String, p: &Project, n: &Names, fit: &Fit, var: &str, col_names: &[String], term_labels: &[Option<String>]) {
    let mx = fit.mixed.as_ref().expect("mixed fit");
    let s2 = mx.fit.sigma2;
    let mut stats = vec![("runs".to_string(), fit.n as f64)];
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
    let _ = writeln!(out, "sdoe${var} <- list(");
    stats.extend(validation_stats(p, fit));
    vector(out, "  stats = ", &stats, ",\n");
    let mut rows: Vec<(String, &AnovaRow)> = vec![("Model".into(), &fit.model_row)];
    for r in &fit.anova {
        if let Some(l) = r.term.and_then(|ti| term_labels[ti].clone()) {
            rows.push((l, r));
        }
    }
    out.push_str("  anova = list(\n");
    let col = |f: &dyn Fn(&AnovaRow) -> f64| rows.iter().map(|(k, r)| (k.clone(), f(r))).collect::<Vec<_>>();
    vector(out, "    df = ", &col(&|r| r.df), ",\n");
    vector(out, "    den_df = ", &col(&|r| r.den_df), ",\n");
    vector(out, "    F = ", &col(&|r| r.f), ",\n");
    vector(out, "    p = ", &col(&|r| r.p), "\n");
    out.push_str("  ),\n");
    let coef = |f: &dyn Fn(usize) -> f64| col_names.iter().enumerate().filter(|(i, _)| !fit.aliased[*i]).map(|(i, k)| (k.clone(), f(i))).collect::<Vec<_>>();
    let tq = |i: usize| if mx.coef_df[i] > 0.0 { stats::t_quantile(0.975, mx.coef_df[i]) } else { f64::NAN };
    out.push_str("  coefficients = list(\n");
    vector(out, "    estimate = ", &coef(&|i| fit.coef[i]), ",\n");
    vector(out, "    se = ", &coef(&|i| fit.se[i]), ",\n");
    vector(out, "    df = ", &coef(&|i| mx.coef_df[i]), ",\n");
    vector(out, "    t = ", &coef(&|i| fit.t[i]), ",\n");
    vector(out, "    p = ", &coef(&|i| fit.p[i]), ",\n");
    vector(out, "    lwr = ", &coef(&|i| fit.coef[i] - tq(i) * fit.se[i]), ",\n");
    vector(out, "    upr = ", &coef(&|i| fit.coef[i] + tq(i) * fit.se[i]), "\n");
    out.push_str("  )");
    match fit.predict_point(&center_point(p), 0.05) {
        Some(pr) => {
            out.push_str(",\n");
            let items = [("y", pr.y), ("ci1", pr.ci.0), ("ci2", pr.ci.1), ("pi1", pr.pi.0), ("pi2", pr.pi.1)];
            let mut items: Vec<(String, f64)> = items.iter().map(|(k, v)| (k.to_string(), *v)).collect();
            items.extend(goal_at_centre(p, fit).map(|(_, pg)| ("p_goal".to_string(), pg)));
            vector(out, "  prediction = ", &items, "\n");
        }
        None => out.push('\n'),
    }
    out.push_str(")\n");
}

pub(crate) fn kind_text(k: &FactorKind) -> String {
    match k {
        FactorKind::Continuous { low, high } => format!("continuous, {} to {}", num(*low), num(*high)),
        FactorKind::Mixture { low, high } => format!("mixture component, {} to {}", num(*low), num(*high)),
        FactorKind::Discrete { levels } => format!("discrete: {}", levels.iter().map(|v| num(*v)).collect::<Vec<_>>().join(", ")),
        FactorKind::Categorical { levels } => format!("categorical: {}", levels.join(", ")),
    }
}

pub(crate) fn with_units(name: &str, units: &str) -> String {
    if units.is_empty() { name.to_string() } else { format!("{name} [{units}]") }
}

/// The R script for the project.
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
    let _ = writeln!(out, "# R analysis exported from sdoe {}.", env!("CARGO_PKG_VERSION"));
    for line in p.notes.lines() {
        let _ = writeln!(out, "# {}", comment(line).trim_end());
    }
    out.push_str("#\n# Running the script fits each response's model with lm() and prints the\n");
    out.push_str("# statistics sdoe reports. The next section compares them with the values\n# sdoe computed. The last section evaluates the design (with the AlgDesign\n# package, when installed) and checks the constraints. Otherwise base R.\n");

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
    if let Some(d) = &p.design {
        let _ = writeln!(out, "# Design: {}", comment(&d.method));
    }
    if p.factors.iter().any(|f| f.condition.is_some()) {
        out.push_str("# Values of conditional factors are NA where the factor does not apply.\n");
    }
    out.push('\n');
    runs_table(&mut out, p, &n);

    heading(&mut out, "Coding");
    coding(&mut out, p, &n);
    out.push('\n');
    centre(&mut out, p, &n);

    heading(&mut out, "Analysis");
    out.push_str(ANALYSE);
    if fits.iter().any(|f| f.as_ref().is_ok_and(|f| f.glm.is_some())) {
        out.push('\n');
        out.push_str(ANALYSE_GLM);
    }
    if fits.iter().any(|f| f.as_ref().is_ok_and(|f| f.mixed.is_some())) {
        out.push('\n');
        out.push_str(ANALYSE_MIXED);
    }
    if fits.iter().any(|f| f.as_ref().is_ok_and(|f| f.dispersion.is_some())) {
        out.push('\n');
        out.push_str(ANALYSE_DGLM);
    }

    let mut fitted: Vec<(usize, Fit, Vec<String>, Vec<Option<String>>)> = Vec::new();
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
        if let Some(g) = &fit.glm {
            if glm_response(&mut out, p, &n, &fit, i, &g.family) {
                fitted.push((i, fit.clone(), Vec::new(), Vec::new()));
            }
            continue;
        }
        let tr = fit.input.transform;
        let (lhs, finite, inverse, tr_name) = transform_parts(tr, var);
        let (m, col_names, term_labels) = model(p, &n, &fit, &lhs);
        if fit.mixed.is_some() {
            mixed_response(&mut out, p, &n, &fit, i, &m, finite.as_deref(), &inverse, &tr_name);
            fitted.push((i, fit, col_names, term_labels));
            continue;
        }
        let _ = writeln!(out, "# Model in sdoe: {}", comment(&format_formula(p, &fit.layout().terms)));
        if !tr_name.is_empty() {
            let _ = writeln!(out, "# Transform: {tr_name}");
        }
        if !m.left_out.is_empty() {
            let _ = writeln!(out, "# Left out (aliased with these runs): {}", m.left_out.join(", "));
        }
        let data = match finite {
            Some(e) => {
                let _ = writeln!(out, "use <- keep & is.finite(suppressWarnings({e}))");
                "coded[use, ]"
            }
            None => "coded[keep, ]",
        };
        let _ = writeln!(out, "fit_{var} <- lm(\n  {},\n  data = {data}\n)", m.formula.replace('\n', "\n  "));
        let _ = writeln!(out, "cat(\"\\n==\", {}, \"==\\n\")", string(&with_units(&r.name, &r.units)));
        if let Some(dm) = &fit.dispersion {
            // Variance model: the lm fit carries the mean model's data and
            // model matrix for statmod::remlscore().
            let all: Vec<usize> = (0..dm.layout.terms.len()).collect();
            let (zrhs, _, _) = r_terms(p, &n, &dm.layout, &all);
            let _ = writeln!(out, "# Variance model in sdoe: log(variance) ~ {}", comment(&format_formula(p, &dm.layout.terms)));
            let zf = if zrhs.is_empty() { "~ 1".to_string() } else { wrap("~ ", &zrhs, " + ", 4, "") };
            let mut args = vec![format!("fit_{var}"), zf, "at = code(centre)".to_string()];
            if inverse != "identity" {
                args.push(format!("inverse = {inverse}"));
            }
            args.extend(goal_arg(p, &fit));
            args.extend(folds_arg(p, &fit));
            out.push_str(&wrap(&format!("res_{var} <- analyse_dglm("), &args, ", ", 2, ")\n"));
            fitted.push((i, fit, col_names, term_labels));
            continue;
        }
        let mut args = vec![format!("fit_{var}"), "at = code(centre)".to_string(), "points = points".to_string()];
        if inverse != "identity" {
            args.push(format!("inverse = {inverse}"));
        }
        if !m.mixture.is_empty() {
            args.push(format!("mixture = {}", strings(&m.mixture)));
        }
        args.extend(pole_args(tr));
        args.extend(goal_arg(p, &fit));
        args.extend(folds_arg(p, &fit));
        out.push_str(&wrap(&format!("res_{var} <- analyse("), &args, ", ", 2, ")\n"));
        fitted.push((i, fit, col_names, term_labels));
    }

    if !fitted.is_empty() {
        heading(&mut out, "Comparison with sdoe");
        out.push_str(CHECK);
        out.push_str("\nsdoe <- list()\n\n");
        for (i, fit, col_names, term_labels) in &fitted {
            if fit.glm.is_some() {
                reference_glm(&mut out, p, &n, fit, &n.responses[*i]);
            } else if fit.mixed.is_some() {
                reference_mixed(&mut out, p, &n, fit, &n.responses[*i], col_names, term_labels);
            } else if fit.dispersion.is_some() {
                reference_dglm(&mut out, p, &n, fit, &n.responses[*i], col_names, term_labels);
            } else {
                reference(&mut out, p, fit, &n.responses[*i], col_names, term_labels);
            }
            out.push('\n');
        }
        out.push_str("cat(\"\\n\")\n");
        for (i, fit, _, _) in &fitted {
            let var = &n.responses[*i];
            if fit.glm.as_ref().is_some_and(|g| g.family.firth) {
                let _ = writeln!(out, "if (exists(\"res_{var}\")) check({}, res_{var}, sdoe${var})", string(&p.responses[*i].name));
            } else if fit.mixed.is_some() {
                // The two programs find the REML variances with different
                // optimisers; p-values far in the tail magnify the small
                // differences of the Satterthwaite df.
                let _ = writeln!(out, "check({}, res_{var}, sdoe${var}, ptol = 1e-5)", string(&p.responses[*i].name));
            } else {
                let _ = writeln!(out, "check({}, res_{var}, sdoe${var})", string(&p.responses[*i].name));
            }
        }
    }
    design_section(&mut out, p, &n);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers() {
        let mut taken = Vec::new();
        assert_eq!(ident("A", &mut taken), "A");
        assert_eq!(ident("a", &mut taken), "a_2");
        assert_eq!(ident("in", &mut taken), "in_");
        assert_eq!(ident("Tensile strength (MPa)", &mut taken), "Tensile_strength_MPa");
        assert_eq!(ident("2nd pass", &mut taken), "X2nd_pass");
        assert_eq!(ident("Ä", &mut taken), "X");
        assert_eq!(ident("", &mut taken), "X_2");
    }

    #[test]
    fn numbers_round_trip() {
        for x in [0.1, -3.0, 1e-7, 123456789012345680000.0, 2.0f64.sqrt()] {
            assert_eq!(num(x).parse::<f64>().unwrap(), x);
        }
        assert_eq!(num(f64::NAN), "NA");
    }
}
