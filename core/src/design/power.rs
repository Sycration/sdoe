//! Power of the term tests, detectable effect sizes and sample size.
//!
//! The power of a term is that of its partial F-test (the test of the
//! analysis of variance) at significance level alpha, with the term's
//! columns as numerator degrees of freedom and the residual degrees of
//! freedom of the design as denominator. The effect size is given as
//! Effect / sigma: for numeric terms the coefficient is (Effect / sigma) / 2,
//! an effect of Effect / sigma across the coded range from -1 to 1. For terms
//! with categorical factors the effect is the difference between two levels
//! (two cells for interactions of categorical factors), and the power is that
//! of the least favourable pair (docs/designs.md, "Power").

use super::evaluate::{EvalOptions, evaluate};
use super::{GenRun, designed, env_factors};
use crate::cancel::{CANCELLED, cancelled};
use crate::linalg::{LsqDecomp, Mat, inverse_spd};
use crate::model::fit::ALIAS_TOL;
use crate::model::terms::{ColPart, ModelLayout, Term, format_formula};
use crate::project::{Coded, Project, Role};
use crate::stats;
use serde_json::{Map, Value as Json, json};

/// Largest number of level pairs searched for the least favourable pattern
/// of a categorical term; beyond it, only pairs with the last level count.
const MAX_PATTERNS: usize = 20_000;
/// Largest number of replicates in the sample-size search.
pub const MAX_REPLICATES: usize = 50;
/// Largest run count of the optimal-design search (the limit of the
/// `optimal` method's `runs` option).
const MAX_OPTIMAL_RUNS: usize = 1000;

/// Power of one model term.
#[derive(Clone, Debug)]
pub struct TermPower {
    pub label: String,
    /// Numerator degrees of freedom: the estimable columns of the term.
    pub df: usize,
    /// Noncentrality of the term's F-test at Effect / sigma = 1.
    pub lambda_unit: f64,
    pub power: f64,
    /// Effect / sigma detected with the target power.
    pub detectable: f64,
    /// Error degrees of freedom of the test.
    pub den_df: f64,
}

/// Power of the F-test with noncentrality `lambda`.
pub fn power_at(lambda: f64, df1: f64, df2: f64, alpha: f64) -> f64 {
    if df1 <= 0.0 || df2 <= 0.0 || !lambda.is_finite() {
        return f64::NAN;
    }
    let fcrit = stats::f_quantile(1.0 - alpha, df1, df2);
    stats::noncentral_f_sf(fcrit, df1, df2, lambda)
}

/// Noncentrality at which the F-test reaches power `target`.
pub fn lambda_for_power(target: f64, df1: f64, df2: f64, alpha: f64) -> f64 {
    if df1 <= 0.0 || df2 <= 0.0 || !(alpha < target && target < 1.0) {
        return f64::NAN;
    }
    let fcrit = stats::f_quantile(1.0 - alpha, df1, df2);
    let pw = |l: f64| stats::noncentral_f_sf(fcrit, df1, df2, l);
    let (mut lo, mut hi) = (0.0, 1.0);
    while pw(hi) < target {
        lo = hi;
        hi *= 2.0;
        if hi > 1e9 {
            return f64::NAN;
        }
    }
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if pw(mid) < target {
            lo = mid;
        } else {
            hi = mid;
        }
        if hi - lo <= 1e-12 * hi {
            break;
        }
    }
    0.5 * (lo + hi)
}

/// Numerator df and noncentrality at Effect / sigma = 1 of the F-test of term
/// `ti`, from the inverse information matrix `ginv` of the kept columns.
/// None when no column of the term is estimable, and for the linear
/// blending terms of a mixture model, whose coefficients are blend responses
/// and are not tested against 0.
pub fn term_noncentrality(layout: &ModelLayout, kept: &[usize], ginv: &Mat, ti: usize) -> Option<(usize, f64)> {
    if layout.mixture_linear.contains(&ti) {
        return None;
    }
    let pos: Vec<usize> = (0..kept.len()).filter(|&i| layout.columns[kept[i]].term == Some(ti)).collect();
    if pos.is_empty() {
        return None;
    }
    let m = pos.len();
    let mut v = Mat::zeros(m, m);
    for a in 0..m {
        for b in 0..m {
            v[(a, b)] = ginv[(pos[a], pos[b])];
        }
    }
    let w = inverse_spd(&v)?;
    // Categorical factors of the term (the same in every column of the term)
    // and the level of each column for each of them.
    let cats: Vec<usize> = layout.columns[kept[pos[0]]]
        .parts
        .iter()
        .filter_map(|part| match part {
            ColPart::Cat { k, .. } => Some(*k),
            ColPart::Num { .. } => None,
        })
        .collect();
    let col_levels: Vec<Vec<usize>> = pos
        .iter()
        .map(|&i| {
            layout.columns[kept[i]]
                .parts
                .iter()
                .filter_map(|part| match part {
                    ColPart::Cat { level, .. } => Some(*level),
                    ColPart::Num { .. } => None,
                })
                .collect()
        })
        .collect();
    if cats.is_empty() {
        // One column: coefficient 1/2 at Effect / sigma = 1.
        return Some((m, 0.25 * w[(0, 0)]));
    }
    if !layout.restricted[ti].is_empty() {
        let cols: Vec<usize> = pos.iter().map(|&i| kept[i]).collect();
        return restricted_noncentrality(layout, ti, &cols, &w).map(|l| (m, l));
    }
    // Level pairs per categorical factor. With effect coding the coefficient
    // of a column equals the effect of its level (cell), so the pattern with
    // +1/2 at level i, -1/2 at level j and 0 elsewhere (products of such
    // patterns for interactions) gives the coefficients directly.
    let all_pairs = |k: usize| -> Vec<(usize, usize)> { (0..k).flat_map(|i| (i + 1..k).map(move |j| (i, j))).collect() };
    let count: usize = cats.iter().map(|&k| k * (k - 1) / 2).product();
    let pairs: Vec<Vec<(usize, usize)>> =
        cats.iter().map(|&k| if count <= MAX_PATTERNS { all_pairs(k) } else { (0..k - 1).map(|i| (i, k - 1)).collect() }).collect();
    let mut idx = vec![0usize; cats.len()];
    let mut best = f64::INFINITY;
    let mut beta = vec![0.0; m];
    loop {
        let mut any = false;
        for (a, levels) in col_levels.iter().enumerate() {
            let mut b = 0.5;
            for (s, &l) in levels.iter().enumerate() {
                let (i, j) = pairs[s][idx[s]];
                b *= if l == i {
                    1.0
                } else if l == j {
                    -1.0
                } else {
                    0.0
                };
            }
            beta[a] = b;
            any |= b != 0.0;
        }
        if any {
            best = best.min(w.quad_form(&beta));
        }
        // Next combination of pairs.
        let mut s = 0;
        loop {
            if s == idx.len() {
                return best.is_finite().then_some((m, best));
            }
            idx[s] += 1;
            if idx[s] < pairs[s].len() {
                break;
            }
            idx[s] = 0;
            s += 1;
        }
    }
}

/// Noncentrality at Effect / sigma = 1 of a term with restricted categorical
/// columns (see `terms::Restriction`). Its coefficients are not the effects
/// of the levels, so each pattern of cell effects (as in
/// [`term_noncentrality`], with pairs among the allowed levels) is turned
/// into coefficients by least squares over the allowed cells, with the
/// functions of fewer categorical factors (the lower-order terms) as further
/// columns; the pattern lies in their span, so the fit is exact.
fn restricted_noncentrality(layout: &ModelLayout, ti: usize, cols: &[usize], w: &Mat) -> Option<f64> {
    let cats: Vec<(usize, usize, Vec<usize>)> = layout.columns[cols[0]]
        .parts
        .iter()
        .filter_map(|part| match *part {
            ColPart::Cat { factor, k, .. } => {
                let allowed = layout.restricted[ti].iter().find(|r| r.factor == factor).map(|r| r.allowed.clone()).unwrap_or_else(|| (0..k).collect());
                Some((factor, k, allowed))
            }
            ColPart::Num { .. } => None,
        })
        .collect();
    let nc = cats.len();
    let mut cells: Vec<Vec<usize>> = vec![vec![]];
    for (_, _, allowed) in &cats {
        cells = cells
            .into_iter()
            .flat_map(|c| {
                allowed.iter().map(move |&l| {
                    let mut v = c.clone();
                    v.push(l);
                    v
                })
            })
            .collect();
    }
    let code = |level: usize, l: usize, k: usize| if level == l { 1.0 } else if level == k - 1 { -1.0 } else { 0.0 };
    let col_value = |ci: usize, cell: &[usize]| -> f64 {
        layout.columns[ci]
            .parts
            .iter()
            .map(|part| match *part {
                ColPart::Cat { factor, level, k } => {
                    let s = cats.iter().position(|c| c.0 == factor).unwrap_or(0);
                    code(cell[s], level, k)
                }
                ColPart::Num { .. } => 1.0,
            })
            .product()
    };
    // Lower-order functions: for each proper subset of the categorical
    // factors, indicators of their allowed levels (all but the last).
    let mut columns: Vec<Vec<f64>> = Vec::new();
    for mask in 0usize..(1usize << nc) - 1 {
        let subset: Vec<usize> = (0..nc).filter(|s| (mask >> s) & 1 == 1).collect();
        let mut combos: Vec<Vec<usize>> = vec![vec![]];
        for &s in &subset {
            let al = &cats[s].2;
            combos = combos
                .into_iter()
                .flat_map(|c| {
                    al[..al.len() - 1].iter().map(move |&l| {
                        let mut v = c.clone();
                        v.push(l);
                        v
                    })
                })
                .collect();
        }
        for combo in combos {
            columns.push(cells.iter().map(|cell| if subset.iter().zip(&combo).all(|(&s, &l)| cell[s] == l) { 1.0 } else { 0.0 }).collect());
        }
    }
    let nn = columns.len();
    for &ci in cols {
        columns.push(cells.iter().map(|cell| col_value(ci, cell)).collect());
    }
    let mut a = Mat::zeros(cells.len(), columns.len());
    for (j, c) in columns.iter().enumerate() {
        for (i, v) in c.iter().enumerate() {
            a[(i, j)] = *v;
        }
    }
    let d = LsqDecomp::new(&a, ALIAS_TOL);
    let pairs: Vec<Vec<(usize, usize)>> =
        cats.iter().map(|c| (0..c.2.len()).flat_map(|i| (i + 1..c.2.len()).map(move |j| (c.2[i], c.2[j]))).collect()).collect();
    if pairs.iter().any(Vec::is_empty) || pairs.iter().map(Vec::len).product::<usize>() > MAX_PATTERNS {
        return None;
    }
    let mut idx = vec![0usize; nc];
    let mut best = f64::INFINITY;
    loop {
        let gamma: Vec<f64> = cells
            .iter()
            .map(|cell| {
                0.5 * (0..nc)
                    .map(|s| {
                        let (i, j) = pairs[s][idx[s]];
                        if cell[s] == i {
                            1.0
                        } else if cell[s] == j {
                            -1.0
                        } else {
                            0.0
                        }
                    })
                    .product::<f64>()
            })
            .collect();
        let sol = d.solve(&gamma);
        let mut beta = vec![0.0; cols.len()];
        for (k, &c) in d.kept.iter().enumerate() {
            if c >= nn {
                beta[c - nn] = sol[k];
            }
        }
        if beta.iter().any(|&b| b.abs() > 1e-12) {
            best = best.min(w.quad_form(&beta));
        }
        let mut s = 0;
        loop {
            if s == nc {
                return best.is_finite().then_some(best);
            }
            idx[s] += 1;
            if idx[s] < pairs[s].len() {
                break;
            }
            idx[s] = 0;
            s += 1;
        }
    }
}

/// Term powers for the kept columns of a design, with the model layout, the
/// kept column indices, the inverse information matrix of the kept columns
/// and the residual degrees of freedom.
/// Power of a term test with noncentrality `lambda` (already scaled by the
/// working weight of a GLM): F with `df2` denominator df, or for a GLM with
/// a fixed dispersion the Wald chi-square test, which needs no residual df.
pub fn test_power(o: &EvalOptions, lambda: f64, df1: f64, df2: f64) -> f64 {
    match o.glm {
        Some(g) if g.chi_square() => {
            if df1 <= 0.0 || !lambda.is_finite() {
                return f64::NAN;
            }
            stats::noncentral_chisq_sf(stats::chisq_quantile(1.0 - o.alpha, df1), df1, lambda)
        }
        _ => power_at(lambda, df1, df2, o.alpha),
    }
}

/// Noncentrality at which the test of [`test_power`] reaches power `target`.
pub fn test_lambda(o: &EvalOptions, target: f64, df1: f64, df2: f64) -> f64 {
    match o.glm {
        Some(g) if g.chi_square() => {
            if df1 <= 0.0 || !(o.alpha < target && target < 1.0) {
                return f64::NAN;
            }
            let crit = stats::chisq_quantile(1.0 - o.alpha, df1);
            let pw = |l: f64| stats::noncentral_chisq_sf(crit, df1, l);
            let (mut lo, mut hi) = (0.0, 1.0);
            while pw(hi) < target {
                lo = hi;
                hi *= 2.0;
                if hi > 1e9 {
                    return f64::NAN;
                }
            }
            for _ in 0..200 {
                let mid = 0.5 * (lo + hi);
                if pw(mid) < target {
                    lo = mid;
                } else {
                    hi = mid;
                }
                if hi - lo <= 1e-12 * hi {
                    break;
                }
            }
            0.5 * (lo + hi)
        }
        _ => lambda_for_power(target, df1, df2, o.alpha),
    }
}

/// Working weight of a run under the response distribution (1 for the
/// normal distribution).
fn weight(o: &EvalOptions) -> f64 {
    o.glm.map(|g| g.weight()).unwrap_or(1.0)
}

pub fn term_powers(layout: &ModelLayout, kept: &[usize], ginv: &Mat, df_resid: f64, o: &EvalOptions) -> Vec<TermPower> {
    term_powers_by(layout, kept, ginv, &|_| df_resid, o)
}

/// Term powers with the error df of each term from `df_of` (given the
/// term's layout columns).
pub fn term_powers_by(layout: &ModelLayout, kept: &[usize], ginv: &Mat, df_of: &dyn Fn(&[usize]) -> f64, o: &EvalOptions) -> Vec<TermPower> {
    let mut out = Vec::new();
    let w = weight(o);
    for ti in 0..layout.terms.len() {
        let df_resid = df_of(&layout.term_columns(ti));
        let Some((df, lu)) = term_noncentrality(layout, kept, ginv, ti) else { continue };
        let lu = lu * w;
        let df1 = df as f64;
        let power = test_power(o, o.snr * o.snr * lu, df1, df_resid);
        let detectable = (test_lambda(o, o.target, df1, df_resid) / lu).sqrt();
        out.push(TermPower { label: layout.term_labels[ti].clone(), df, lambda_unit: lu, power, detectable, den_df: df_resid });
    }
    out
}

/// Smallest number of replicates of a design (n runs, model rank `rank`)
/// with which every term reaches the target power; None above
/// [`MAX_REPLICATES`] or without terms.
pub fn replicates_needed(terms: &[TermPower], n: usize, rank: usize, o: &EvalOptions) -> Option<usize> {
    if terms.is_empty() {
        return None;
    }
    let chi2 = o.glm.is_some_and(|g| g.chi_square());
    (1..=MAX_REPLICATES).find(|&r| {
        let df2 = (r * n) as f64 - rank as f64;
        (df2 > 0.0 || chi2) && terms.iter().all(|t| test_power(o, r as f64 * o.snr * o.snr * t.lambda_unit, t.df as f64, df2) >= o.target)
    })
}

/// Power summary of a set of runs for a model, without the prediction
/// variance of [`evaluate`]: runs counted, rank, residual df, term powers and
/// the labels of the aliased columns.
pub struct PowerSummary {
    pub n: usize,
    pub rank: usize,
    pub df_resid: f64,
    pub terms: Vec<TermPower>,
    pub aliased: Vec<String>,
}

pub fn power_summary(p: &Project, points: &[Vec<Option<Coded>>], terms: &[Term], o: &EvalOptions) -> Result<PowerSummary, String> {
    let layout = ModelLayout::new(p, terms);
    let rows: Vec<Vec<f64>> = points.iter().filter_map(|pt| layout.row(pt)).collect();
    let n = rows.len();
    if n == 0 {
        return Err("no runs with values for all model factors".into());
    }
    let x = Mat::from_rows(&rows);
    let d = LsqDecomp::new(&x, ALIAS_TOL);
    let g = x.select_cols(&d.kept).gram();
    let ginv = inverse_spd(&g).unwrap_or_else(|| d.xtx_inverse());
    let rank = d.rank();
    let df_resid = n as f64 - rank as f64;
    let aliased = d.dropped.iter().map(|&c| layout.columns[c].label.clone()).collect();
    Ok(PowerSummary { n, rank, df_resid, terms: term_powers(&layout, &d.kept, &ginv, df_resid, o), aliased })
}

/// Lowest power over the terms; NaN without terms or residual df.
pub fn lowest_power(terms: &[TermPower]) -> f64 {
    if terms.is_empty() {
        return f64::NAN;
    }
    terms.iter().map(|t| t.power).fold(f64::INFINITY, |a, b| if b.is_nan() { f64::NAN } else { a.min(b) })
}

/// One candidate design of the sample-size table.
#[derive(Clone, Debug)]
pub struct SizeRow {
    pub design: String,
    pub runs: usize,
    pub df_resid: f64,
    /// Lowest term power; NaN when the model is not estimable or has no
    /// residual df.
    pub lowest_power: f64,
    /// Replicates needed for the target power (None: more than
    /// [`MAX_REPLICATES`], or not estimable).
    pub replicates: Option<usize>,
    /// Fraction of the design space with a confidence-interval half-width
    /// at most the target; NaN without a half-width target.
    pub fds_fraction: f64,
    pub note: String,
}

/// Sample-size study for a model: the evaluated runs, the designs of the
/// available methods with their default options, and optimal designs with
/// the smallest run count that reaches the target power (D criterion) and,
/// with a half-width target, the target fraction of the design space (I
/// criterion).
pub struct SampleSize {
    pub rows: Vec<SizeRow>,
    pub notes: Vec<String>,
    /// Model of the generated designs (the model without environmental and
    /// block terms).
    pub design_terms: Vec<Term>,
}

fn size_row(p: &Project, design: String, points: &[Vec<Option<Coded>>], terms: &[Term], o: &EvalOptions) -> Result<SizeRow, String> {
    let s = power_summary(p, points, terms, o)?;
    let layout = ModelLayout::new(p, terms);
    let tested = (0..layout.terms.len()).filter(|ti| !layout.mixture_linear.contains(ti)).count();
    let missing = tested - s.terms.len();
    let mut note = String::new();
    if !s.aliased.is_empty() {
        note = format!("Not estimable (aliased): {}", s.aliased.join(", "));
    }
    let estimable = missing == 0 && s.aliased.is_empty();
    let lowest = if estimable { lowest_power(&s.terms) } else { f64::NAN };
    let replicates = if estimable { replicates_needed(&s.terms, s.n, s.rank, o) } else { None };
    let fds_fraction = if estimable && o.half_width.is_some() {
        evaluate(p, points, terms, o).map(|e| e.fds_fraction).unwrap_or(f64::NAN)
    } else {
        f64::NAN
    };
    if estimable && s.df_resid <= 0.0 && note.is_empty() {
        note = "No residual df".into();
    }
    Ok(SizeRow { design, runs: s.n, df_resid: s.df_resid, lowest_power: lowest, replicates, fds_fraction, note })
}

fn gen_points(g: &[GenRun]) -> Vec<Vec<Option<Coded>>> {
    g.iter().map(|r| r.coded.clone()).collect()
}

/// Runs of an optimal design with `n` runs for the model `formula`.
fn optimal_points(p: &Project, formula: &str, criterion: &str, n: usize) -> Result<Vec<Vec<Option<Coded>>>, String> {
    let mut opts = Map::new();
    opts.insert("criterion".into(), json!(criterion));
    opts.insert("model".into(), json!("custom"));
    opts.insert("formula".into(), json!(formula));
    opts.insert("runs".into(), json!(n));
    opts.insert("starts".into(), json!(5));
    opts.insert("seed".into(), json!(1));
    Ok(gen_points(&super::generate(p, "optimal", &opts)?.runs))
}

/// Smallest run count from `start` to [`MAX_OPTIMAL_RUNS`] for which `ok`
/// holds, by doubling the excess over `start - 1` and then bisecting. The
/// outcome of `ok` is not strictly monotone in the run count for optimal
/// designs, so the result is the smallest count found, with its value.
fn smallest_runs<T>(start: usize, mut check: impl FnMut(usize) -> Result<(bool, T), String>) -> Result<Option<(usize, T)>, String> {
    let mut fail = start - 1;
    let mut step = 1;
    let (mut pass, mut val) = loop {
        let n = (fail + step).min(MAX_OPTIMAL_RUNS);
        if cancelled() {
            return Err(CANCELLED.into());
        }
        let (ok, v) = check(n)?;
        if ok {
            break (n, v);
        }
        if n >= MAX_OPTIMAL_RUNS {
            return Ok(None);
        }
        fail = n;
        step *= 2;
    };
    while pass - fail > 1 {
        if cancelled() {
            return Err(CANCELLED.into());
        }
        let mid = (fail + pass) / 2;
        let (ok, v) = check(mid)?;
        if ok {
            pass = mid;
            val = v;
        } else {
            fail = mid;
        }
    }
    Ok(Some((pass, val)))
}

/// Runs the sample-size study. `source` names the evaluated runs (`points`).
pub fn sample_size(p: &Project, source: &str, points: &[Vec<Option<Coded>>], terms: &[Term], o: &EvalOptions) -> Result<SampleSize, String> {
    let mut rows = Vec::new();
    let mut notes = Vec::new();
    // Without runs to evaluate (no runs yet, or values missing), the study
    // still compares the designs.
    match size_row(p, source.to_string(), points, terms, o) {
        Ok(r) => rows.push(r),
        Err(e) => notes.push(format!("{source}: {e}.")),
    }
    // Generated designs set only the designed factors, so their model leaves
    // out the terms with environmental and block factors.
    let env = env_factors(p);
    let skip = |f: usize| env.contains(&f) || p.factors[f].role == Role::Block;
    let design_terms: Vec<Term> = terms.iter().filter(|t| !t.factors().any(skip)).cloned().collect();
    if design_terms.len() < terms.len() {
        notes.push(format!(
            "The generated designs are evaluated without the terms with environmental or block factors: {}.",
            format_formula(p, &terms.iter().filter(|t| t.factors().any(skip)).cloned().collect::<Vec<_>>())
        ));
    }
    if design_terms.is_empty() || designed(p).is_empty() {
        notes.push("No model terms with controlled or noise factors: no designs to compare.".into());
        return Ok(SampleSize { rows, notes, design_terms });
    }
    for m in super::methods(p) {
        // Augmenting methods add to existing runs; they are not designs of
        // their own.
        if !m.available || m.id == "optimal" || m.group == "Augment" {
            continue;
        }
        if cancelled() {
            return Err(CANCELLED.into());
        }
        let g = match super::generate(p, m.id, &Map::new()) {
            Ok(g) => g,
            Err(e) if e == CANCELLED => return Err(e),
            Err(_) => continue,
        };
        if let Ok(r) = size_row(p, g.method.clone(), &gen_points(&g.runs), &design_terms, o) {
            rows.push(r);
        }
    }
    let layout = ModelLayout::new(p, &design_terms);
    let pc = layout.ncols();
    let formula = format_formula(p, &design_terms);
    let found = smallest_runs(pc + 1, |n| {
        let pts = optimal_points(p, &formula, "D", n)?;
        let r = size_row(p, String::new(), &pts, &design_terms, o)?;
        Ok((r.lowest_power >= o.target, r))
    })?;
    match found {
        Some((n, mut r)) => {
            r.design = format!("Optimal (D), {n} runs");
            r.note = format!("Smallest run count with {} % power for every term", crate::format::num(100.0 * o.target, 3));
            rows.push(r);
        }
        None => notes.push(format!("No D-optimal design up to {MAX_OPTIMAL_RUNS} runs reaches the target power.")),
    }
    if let Some(d) = o.half_width {
        let found = smallest_runs(pc + 1, |n| {
            let pts = optimal_points(p, &formula, "I", n)?;
            let r = size_row(p, String::new(), &pts, &design_terms, o)?;
            Ok((r.fds_fraction >= o.fds_target, r))
        })?;
        match found {
            Some((n, mut r)) => {
                r.design = format!("Optimal (I), {n} runs");
                r.note = format!(
                    "Smallest run count with a half-width of at most {} σ over {} % of the design space",
                    crate::format::num(d, 4),
                    crate::format::num(100.0 * o.fds_target, 3)
                );
                rows.push(r);
            }
            None => notes.push(format!("No I-optimal design up to {MAX_OPTIMAL_RUNS} runs reaches the half-width target.")),
        }
    }
    Ok(SampleSize { rows, notes, design_terms })
}

/// Reads and checks the power options of `evaluate.run` and
/// `evaluate.sample_size`.
pub fn options_from_json(a: &Map<String, Json>) -> Result<EvalOptions, String> {
    let num = |k: &str, d: f64| -> Result<f64, String> {
        match a.get(k) {
            None | Some(Json::Null) => Ok(d),
            Some(Json::Number(n)) => n.as_f64().ok_or_else(|| format!("'{k}' must be a number")),
            Some(Json::String(s)) if s.trim().is_empty() => Ok(d),
            Some(Json::String(s)) => crate::format::parse_num(s).ok_or_else(|| format!("'{k}' must be a number, not '{s}'")),
            Some(v) => Err(format!("'{k}' must be a number, not {v}")),
        }
    };
    let snr = num("snr", 2.0)?;
    let alpha = num("alpha", 0.05)?;
    let target = num("power", 0.8)?;
    let hw = num("half_width", f64::NAN)?;
    let fds = num("fds", 0.8)?;
    let glm = glm_from_json(a, &num)?;
    if !(snr.is_finite() && snr > 0.0) {
        return Err(format!("'snr' must be a positive number, not {snr}"));
    }
    if !(alpha > 0.0 && alpha < 0.5) {
        return Err(format!("'alpha' must be above 0 and below 0.5, not {alpha}"));
    }
    if !(target > alpha && target < 1.0) {
        return Err(format!("'power' must be above alpha ({alpha}) and below 1, not {target}"));
    }
    if !hw.is_nan() && !(hw.is_finite() && hw > 0.0) {
        return Err(format!("'half_width' must be a positive number, not {hw}"));
    }
    if !(fds > 0.0 && fds <= 1.0) {
        return Err(format!("'fds' must be above 0 and at most 1, not {fds}"));
    }
    let ratio = num("ratio", 1.0)?;
    if !(ratio.is_finite() && ratio >= 0.0) {
        return Err(format!("'ratio' must be 0 or more, not {ratio}"));
    }
    Ok(EvalOptions { snr, alpha, target, half_width: (!hw.is_nan()).then_some(hw), fds_target: fds, glm, ratio })
}

/// The response distribution for power: `distribution`, `link` (default of
/// the distribution), `baseline`, `trials` (binomial, default 1), `theta`
/// (negative binomial, default 1) and `cv` (gamma, default 0.3).
fn glm_from_json(a: &Map<String, Json>, num: &dyn Fn(&str, f64) -> Result<f64, String>) -> Result<Option<super::evaluate::GlmPower>, String> {
    use crate::project::{Distribution, Link};
    let d = match a.get("distribution").and_then(|v| v.as_str()) {
        None | Some("") => return Ok(None),
        Some(t) => Distribution::parse(t).ok_or_else(|| format!("unknown distribution '{t}'"))?,
    };
    if d == Distribution::Normal {
        return Ok(None);
    }
    let link = match a.get("link").and_then(|v| v.as_str()) {
        None | Some("") => d.links()[0],
        Some(t) => Link::parse(t).ok_or_else(|| format!("unknown link '{t}'"))?,
    };
    if !d.links().contains(&link) {
        return Err(format!("the {} distribution does not use the {} link", d.label().to_lowercase(), link.label().to_lowercase()));
    }
    let baseline = num("baseline", f64::NAN)?;
    let trials = num("trials", 1.0)?;
    let theta = num("theta", 1.0)?;
    let cv = num("cv", 0.3)?;
    match d {
        Distribution::Binomial if !(baseline > 0.0 && baseline < 1.0) => return Err("'baseline' must be a probability above 0 and below 1".into()),
        Distribution::Binomial if !(trials >= 1.0 && trials.is_finite()) => return Err("'trials' must be at least 1".into()),
        Distribution::Poisson | Distribution::NegativeBinomial | Distribution::Gamma if !(baseline > 0.0 && baseline.is_finite()) => {
            return Err("'baseline' must be a positive mean".into());
        }
        Distribution::NegativeBinomial if !(theta > 0.0 && theta.is_finite()) => return Err("'theta' must be a positive number".into()),
        Distribution::Gamma if !(cv > 0.0 && cv.is_finite()) => return Err("'cv' must be a positive number".into()),
        _ => {}
    }
    Ok(Some(super::evaluate::GlmPower { distribution: d, link, baseline, trials, theta, cv }))
}
