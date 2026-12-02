//! Analysis of several responses together: a summary of the models of all
//! responses, principal components of the responses, partial least squares
//! (PLS2) of the responses on the model terms, and multivariate tests of the
//! terms (MANOVA).
//!
//! The joint analyses use the runs that have a value for every chosen
//! response (and the factors of the model), on the original scale of the
//! responses; excluded, validation and test runs are left out as in a fit.

use crate::analysis::model_for;
use crate::format::{self, num, pval};
use crate::linalg::{Mat, cholesky, lower_inverse, sym_eigen};
use crate::model::fit::gather;
use crate::model::terms::{ModelLayout, Preset, Term, format_formula, parse_formula, preset_terms};
use crate::plot::{Axis, Heatmap, Plot, Series, category_axis, nice_axis};
use crate::project::{Project, Transform};
use crate::stats;
use crate::table::Table;
use serde_json::{Value as Json, json};

/// Responses chosen for a joint analysis: the given ids, or every response
/// with at least 3 values.
pub fn chosen(p: &Project, ids: Option<&[u64]>) -> Result<Vec<u64>, String> {
    let out: Vec<u64> = match ids {
        Some(ids) if !ids.is_empty() => {
            for id in ids {
                p.response_index(*id).ok_or_else(|| format!("unknown response {id}"))?;
            }
            ids.to_vec()
        }
        _ => p.responses.iter().filter(|r| gather(p, r.id, &[Term(Vec::new())], Transform::None).rows.len() >= 3).map(|r| r.id).collect(),
    };
    if out.len() < 2 {
        return Err("choose at least two responses with data".into());
    }
    Ok(out)
}

/// Model terms of a joint analysis: the formula, else the preset, else the
/// union of the stored models of the responses.
pub fn terms(p: &Project, rids: &[u64], formula: &str, preset: &str) -> Result<Vec<Term>, String> {
    if !formula.trim().is_empty() {
        return parse_formula(p, formula);
    }
    if let Some(pr) = Preset::parse(preset) {
        return Ok(preset_terms(p, pr, false));
    }
    let mut out: Vec<Term> = Vec::new();
    for &r in rids {
        for t in model_for(p, r).0 {
            if !out.contains(&t) {
                out.push(t);
            }
        }
    }
    Ok(out)
}

/// The data of a joint analysis.
pub struct Data {
    pub layout: ModelLayout,
    /// Model matrix (with the intercept column when the model has one).
    pub x: Mat,
    /// Responses, one column per response.
    pub y: Mat,
    pub names: Vec<String>,
    pub ids: Vec<u64>,
    /// Project run indices of the rows.
    pub runs: Vec<usize>,
}

pub fn data(p: &Project, rids: &[u64], terms: &[Term]) -> Result<Data, String> {
    let inputs: Vec<_> = rids.iter().map(|&r| gather(p, r, terms, Transform::None)).collect();
    let first = &inputs[0];
    let mut rows = Vec::new();
    let mut runs = Vec::new();
    for (k, &run) in first.rows.iter().enumerate() {
        let mut row = vec![first.y_raw[k]];
        let mut all = true;
        for inp in &inputs[1..] {
            match inp.rows.iter().position(|&r| r == run) {
                Some(m) => row.push(inp.y_raw[m]),
                None => {
                    all = false;
                    break;
                }
            }
        }
        if all {
            rows.push((k, row));
            runs.push(run);
        }
    }
    if rows.len() < 3 {
        return Err(format!("{} runs have a value for every chosen response; at least 3 are needed", rows.len()));
    }
    let mut x = Mat::zeros(rows.len(), first.x.cols);
    let mut y = Mat::zeros(rows.len(), rids.len());
    for (i, (k, row)) in rows.iter().enumerate() {
        x.row_mut(i).copy_from_slice(first.x.row(*k));
        y.row_mut(i).copy_from_slice(row);
    }
    let names = rids.iter().map(|&r| p.responses[p.response_index(r).unwrap()].name.clone()).collect();
    Ok(Data { layout: first.layout.clone(), x, y, names, ids: rids.to_vec(), runs })
}

fn col_mean_sd(m: &Mat) -> (Vec<f64>, Vec<f64>) {
    (0..m.cols)
        .map(|j| {
            let c = m.col(j);
            (stats::mean(&c), stats::std_dev(&c))
        })
        .unzip()
}

/// Least-squares residuals of the columns of `y` on the columns of `x`
/// (aliased columns of `x` dropped), and the rank of `x`.
fn residuals(x: &Mat, y: &Mat) -> (Mat, usize) {
    let n = y.rows;
    if x.cols == 0 {
        return (y.clone(), 0);
    }
    let d = crate::linalg::LsqDecomp::new(x, 1e-9);
    let xk = x.select_cols(&d.kept);
    let mut r = Mat::zeros(n, y.cols);
    for j in 0..y.cols {
        let yj = y.col(j);
        let b = d.solve(&yj);
        let fit = xk.mul_vec(&b);
        for i in 0..n {
            r[(i, j)] = yj[i] - fit[i];
        }
    }
    (r, d.rank())
}

fn xy_plot(title: &str, xl: &str, yl: &str, series: Vec<Series>, square: bool) -> Plot {
    let xs: Vec<f64> = series.iter().flat_map(|s| s.x.iter().cloned()).filter(|v| v.is_finite()).collect();
    let ys: Vec<f64> = series.iter().flat_map(|s| s.y.iter().cloned()).filter(|v| v.is_finite()).collect();
    let lim = |v: &[f64]| (v.iter().cloned().fold(f64::INFINITY, f64::min), v.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
    let (mut x0, mut x1) = lim(&xs);
    let (mut y0, mut y1) = lim(&ys);
    if square {
        let lo = x0.min(y0);
        let hi = x1.max(y1);
        (x0, x1, y0, y1) = (lo, hi, lo, hi);
    }
    let pad = |a: f64, b: f64| {
        let d = (b - a).abs().max(1e-12) * 0.06;
        (a - d, b + d)
    };
    let (x0, x1) = pad(x0, x1);
    let (y0, y1) = pad(y0, y1);
    Plot { title: title.into(), x_label: xl.into(), y_label: yl.into(), x: nice_axis(x0, x1, 6, false), y: nice_axis(y0, y1, 6, false), series, kind: "xy", ..Default::default() }
}

fn pct(v: f64) -> String {
    format::fixed(100.0 * v, 2)
}

// ---------------------------------------------------------------------------
// Summary of all responses

/// One row per response with its model and fit statistics, a table of the
/// p values of the model terms for every response, and the correlation of
/// the responses.
pub fn summary(p: &Project) -> Result<Json, String> {
    let mut t = Table::new(
        &["Response", "Model", "Transform", "Runs", "R²", "Adj. R²", "Pred. R²", "Std. deviation", "p (model)"],
        &[false, false, false, true, true, true, true, true, true],
    );
    // Term label -> p value per response.
    let mut term_order: Vec<String> = Vec::new();
    let mut pvals: Vec<Vec<(String, f64)>> = Vec::new();
    let mut fitted: Vec<String> = Vec::new();
    for r in &p.responses {
        let (_, mut tr) = model_for(p, r.id);
        let f = match crate::analysis::fit_response(p, r.id) {
            Ok(f) => f,
            Err(e) => {
                t.push(vec![r.name.clone(), e, String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new()], &r.id.to_string(), "muted");
                continue;
            }
        };
        let plain = f.glm.is_none() && f.mixed.is_none() && f.dispersion.is_none();
        let special = f.nonlinear.is_some() || f.gp.is_some();
        if special {
            tr = Transform::None;
        }
        let model_text = if special { crate::results::special_formula(p, &f) } else { format_formula(p, &f.layout().terms) };
        let opt = |v: f64, ok: bool| if ok && v.is_finite() { format::fixed(v, 4) } else { "—".to_string() };
        let sd = if let Some(mx) = &f.mixed { mx.fit.sigma2.sqrt() } else { f.mse.sqrt() };
        let pm = f.model_row.p;
        t.push(
            vec![
                r.name.clone(),
                model_text,
                if tr == Transform::None { String::new() } else { tr.label().to_string() },
                f.n.to_string(),
                opt(f.r2, plain),
                opt(f.adj_r2, plain),
                opt(f.pred_r2, plain),
                if f.glm.is_none() && f.dispersion.is_none() { num(sd, 4) } else { "—".to_string() },
                pval(pm),
            ],
            &r.id.to_string(),
            if pm < 0.05 { "" } else { "muted" },
        );
        let mut row = Vec::new();
        for a in &f.anova {
            if a.term.is_some() {
                if !term_order.contains(&a.source) {
                    term_order.push(a.source.clone());
                }
                row.push((a.source.clone(), a.p));
            }
        }
        pvals.push(row);
        fitted.push(r.name.clone());
    }
    let mut cols: Vec<&str> = vec!["Term"];
    cols.extend(fitted.iter().map(|s| s.as_str()));
    let numeric: Vec<bool> = std::iter::once(false).chain(fitted.iter().map(|_| true)).collect();
    let mut terms_t = Table::new(&cols, &numeric);
    // p values as a heat map: -log10(p), cells without the term empty.
    let (nt, nr) = (term_order.len(), fitted.len());
    let mut heat = vec![f64::NAN; nt * nr];
    let mut labels = Series::new("", "labels", vec![], vec![], -2);
    for (i, term) in term_order.iter().enumerate() {
        let mut row = vec![term.clone()];
        let mut any = false;
        for (j, pv) in pvals.iter().enumerate() {
            match pv.iter().find(|(s, _)| s == term) {
                Some((_, v)) => {
                    row.push(pval(*v));
                    if *v < 0.05 {
                        any = true;
                    }
                    if v.is_finite() {
                        heat[i * nr + j] = -v.max(1e-10).log10();
                        labels.x.push(j as f64);
                        labels.y.push(i as f64);
                        labels.labels.push(pval(*v));
                    }
                }
                None => row.push(String::new()),
            }
        }
        terms_t.push(row, term, if any { "" } else { "muted" });
    }
    let pmap = (nt > 0 && nr > 0).then(|| Plot {
        title: "p values of the model terms".into(),
        x: category_axis(&fitted),
        y: Axis { min: nt as f64 - 0.5, max: -0.5, ticks: category_axis(&term_order).ticks, hidden: false },
        heatmap: Some(Heatmap {
            nx: nr,
            ny: nt,
            x0: 0.0,
            x1: nr as f64 - 1.0,
            y0: 0.0,
            y1: nt as f64 - 1.0,
            values: heat,
            vmin: 0.0,
            vmax: 4.0,
            diverging: false,
            row_labels: term_order.clone(),
            col_labels: fitted.clone(),
        }),
        series: vec![labels],
        kind: "matrix",
        value_range: Some((0.0, 4.0)),
        note: "Colour: -log10(p), from p = 1 to p = 0.0001 and below".into(),
        ..Default::default()
    });
    // Correlation of the responses over the runs (pairwise complete).
    let cols: Vec<crate::expr::Col> = p.responses.iter().map(|r| crate::expr::Col::Response(r.id)).collect();
    let scope = crate::explore::Scope::new(p, false, None)?;
    let (corr, corr_t) = match crate::explore::correlation(p, &scope, &cols) {
        Ok((pl, tb)) => (Some(pl), Some(tb)),
        Err(_) => (None, None),
    };
    Ok(json!({ "table": t, "terms": terms_t, "pvalues": pmap, "correlation": corr, "correlation_table": corr_t }))
}

// ---------------------------------------------------------------------------
// Principal components

pub struct Pca {
    /// Eigenvalues (variances of the components), largest first.
    pub values: Vec<f64>,
    /// Loadings: one column per component.
    pub loadings: Mat,
    /// Scores: one row per run.
    pub scores: Mat,
    pub mean: Vec<f64>,
    /// Divisor of each response (its standard deviation, or 1).
    pub scale: Vec<f64>,
}

/// Principal components of the columns of `y`, centred and, with `scale`,
/// divided by their standard deviations (correlation matrix). Each loading
/// vector has its largest element positive.
pub fn pca(y: &Mat, scale: bool) -> Result<Pca, String> {
    let (n, q) = (y.rows, y.cols);
    let (mean, sd) = col_mean_sd(y);
    let div: Vec<f64> = if scale { sd.clone() } else { vec![1.0; q] };
    if div.iter().any(|d| !(*d > 0.0)) {
        return Err("a response is constant over the runs".into());
    }
    let mut z = Mat::zeros(n, q);
    for i in 0..n {
        for j in 0..q {
            z[(i, j)] = (y[(i, j)] - mean[j]) / div[j];
        }
    }
    let mut c = z.gram();
    for v in c.data.iter_mut() {
        *v /= (n - 1) as f64;
    }
    let (vals, mut vecs) = sym_eigen(&c);
    for k in 0..q {
        let big = (0..q).max_by(|&a, &b| vecs[(a, k)].abs().total_cmp(&vecs[(b, k)].abs())).unwrap();
        if vecs[(big, k)] < 0.0 {
            for j in 0..q {
                vecs[(j, k)] = -vecs[(j, k)];
            }
        }
    }
    let scores = z.matmul(&vecs);
    Ok(Pca { values: vals.iter().map(|v| v.max(0.0)).collect(), loadings: vecs, scores, mean, scale: div })
}

/// Formula of component `k` as a derived response: the sum of the loadings
/// times the centred (and scaled) responses.
pub fn component_formula(names: &[String], pc: &Pca, k: usize) -> String {
    let mut parts = Vec::new();
    for (j, name) in names.iter().enumerate() {
        let w = pc.loadings[(j, k)] / pc.scale[j];
        let quoted = format!("\"{}\"", name.replace('"', ""));
        let m = num(pc.mean[j], 8);
        parts.push(format!("{} * ({quoted} - {m})", num(w, 8)));
    }
    parts.join(" + ").replace("+ -", "- ")
}

pub fn pca_report(p: &Project, rids: &[u64], scale: bool) -> Result<Json, String> {
    let d = data(p, rids, &[Term(Vec::new())])?;
    let pc = pca(&d.y, scale)?;
    let q = d.names.len();
    let total: f64 = pc.values.iter().sum();
    let mut comp = Table::new(&["Component", "Eigenvalue", "Std. deviation", "% of variance", "Cumulative %"], &[false, true, true, true, true]);
    let mut cum = 0.0;
    for (k, &v) in pc.values.iter().enumerate() {
        cum += v;
        comp.push(vec![format!("PC{}", k + 1), num(v, 5), num(v.sqrt(), 5), pct(v / total), pct(cum / total)], &(k + 1).to_string(), if scale && v >= 1.0 { "strong" } else { "" });
    }
    let mut cols = vec!["Response".to_string()];
    cols.extend((1..=q).map(|k| format!("PC{k}")));
    let cref: Vec<&str> = cols.iter().map(|s| s.as_str()).collect();
    let numeric: Vec<bool> = (0..=q).map(|i| i > 0).collect();
    let mut load = Table::new(&cref, &numeric);
    for j in 0..q {
        let mut row = vec![d.names[j].clone()];
        row.extend((0..q).map(|k| num(pc.loadings[(j, k)], 4)));
        load.push(row, &d.ids[j].to_string(), "");
    }
    // Scree plot: % of variance and cumulative %.
    let ks: Vec<f64> = (1..=q).map(|k| k as f64).collect();
    let share: Vec<f64> = pc.values.iter().map(|v| 100.0 * v / total).collect();
    let mut c = 0.0;
    let cumv: Vec<f64> = share.iter().map(|s| {
        c += s;
        c
    }).collect();
    let mut scree = Plot {
        title: "Scree plot".into(),
        x_label: "Component".into(),
        y_label: "% of variance".into(),
        x: Axis { min: 0.4, max: q as f64 + 0.6, ticks: (1..=q).map(|k| crate::plot::Tick { v: k as f64, label: format!("PC{k}") }).collect(), hidden: false },
        y: nice_axis(0.0, 100.0, 6, false),
        series: vec![Series::new("% of variance", "bars", ks.clone(), share, 0), Series::new("Cumulative %", "line", ks.clone(), cumv.clone(), 1)],
        kind: "xy",
        legend: true,
        ..Default::default()
    };
    scree.series.push(Series::new("", "points", ks, cumv, 1));
    // Biplot of the first two components: run scores and response loadings
    // (arrows scaled to the scores).
    let mut plots = vec![scree];
    if q >= 2 {
        let sx = pc.scores.col(0);
        let sy = pc.scores.col(1);
        let reach = sx.iter().chain(&sy).fold(0.0f64, |m, v| m.max(v.abs()));
        let lmax = (0..q).fold(0.0f64, |m, j| m.max((pc.loadings[(j, 0)].powi(2) + pc.loadings[(j, 1)].powi(2)).sqrt()));
        let f = if lmax > 0.0 { 0.8 * reach / lmax } else { 1.0 };
        let mut runs = Series::new("Runs", "points", sx.clone(), sy.clone(), 0);
        runs.ids = d.runs.iter().map(|&r| r as i64).collect();
        let mut run_labels = Series::new("", "labels", sx, sy, -1);
        run_labels.labels = d.runs.iter().map(|&r| p.runs[r].run_order.to_string()).collect();
        let mut arrows = Series::new("Responses", "segments", vec![], vec![], 3);
        let mut names = Series::new("", "labels", vec![], vec![], 3);
        for j in 0..q {
            let (ax, ay) = (f * pc.loadings[(j, 0)], f * pc.loadings[(j, 1)]);
            arrows.x.extend([0.0, ax]);
            arrows.y.extend([0.0, ay]);
            names.x.push(ax);
            names.y.push(ay);
            names.labels.push(d.names[j].clone());
        }
        let xl = format!("PC1 ({} %)", format::fixed(100.0 * pc.values[0] / total, 1));
        let yl = format!("PC2 ({} %)", format::fixed(100.0 * pc.values[1] / total, 1));
        let mut bp = xy_plot("Biplot", &xl, &yl, vec![runs, run_labels, arrows, names], false);
        bp.note = "Points: runs (run numbers); lines: loadings of the responses, scaled to the scores".into();
        plots.push(bp);
    }
    let scores: Vec<Json> = (0..d.runs.len()).map(|i| json!({"run": d.runs[i], "scores": pc.scores.row(i)})).collect();
    let formulas: Vec<String> = (0..q).map(|k| component_formula(&d.names, &pc, k)).collect();
    Ok(json!({
        "responses": d.ids,
        "runs": d.runs.len(),
        "scale": scale,
        "components": comp,
        "loadings": load,
        "plots": plots,
        "scores": scores,
        "formulas": formulas,
    }))
}

// ---------------------------------------------------------------------------
// Partial least squares

pub struct Pls {
    /// Coefficients on the original response scale: one row per column of
    /// the model matrix (intercept first when present), one column per
    /// response.
    pub coef: Mat,
    /// X weights (columns of the centred model matrix x components).
    pub w: Mat,
    /// Explained share of the X and Y (scaled) sums of squares per
    /// component.
    pub x_var: Vec<f64>,
    pub y_var: Vec<f64>,
    /// Per component, the share of the sum of squares of each response.
    pub y_var_each: Vec<Vec<f64>>,
    pub vip: Vec<f64>,
}

/// Divisors of the responses: their standard deviations with `scale_y`,
/// otherwise 1.
pub fn y_divisors(y: &Mat, scale_y: bool) -> Vec<f64> {
    if scale_y { col_mean_sd(y).1 } else { vec![1.0; y.cols] }
}

/// NIPALS PLS2 with `ncomp` components of the responses `y` (centred and
/// divided by `ydiv`) on the columns `cols` of `x` (centred). The
/// orthogonal-scores algorithm, as `pls::plsr(method = "oscorespls")`.
pub fn pls(x: &Mat, cols: &[usize], y: &Mat, ncomp: usize, ydiv: &[f64]) -> Result<Pls, String> {
    let n = x.rows;
    let p = cols.len();
    let q = y.cols;
    let xs = x.select_cols(cols);
    let (xm, _) = col_mean_sd(&xs);
    let (ym, _) = col_mean_sd(y);
    if ydiv.iter().any(|d| !(*d > 0.0)) {
        return Err("a response is constant over the runs".into());
    }
    let mut e = Mat::zeros(n, p);
    let mut f = Mat::zeros(n, q);
    for i in 0..n {
        for j in 0..p {
            e[(i, j)] = xs[(i, j)] - xm[j];
        }
        for j in 0..q {
            f[(i, j)] = (y[(i, j)] - ym[j]) / ydiv[j];
        }
    }
    let ssx: f64 = e.data.iter().map(|v| v * v).sum();
    let ssy_each: Vec<f64> = (0..q).map(|j| f.col(j).iter().map(|v| v * v).sum()).collect();
    let ssy: f64 = ssy_each.iter().sum();
    let mut w = Mat::zeros(p, ncomp);
    let mut pl = Mat::zeros(p, ncomp);
    let mut ql = Mat::zeros(q, ncomp);
    let (mut x_var, mut y_var, mut y_each) = (Vec::new(), Vec::new(), Vec::new());
    let mut ssy_a = Vec::new();
    for a in 0..ncomp {
        // Start: the response column with the largest sum of squares.
        let start = (0..q).max_by(|&i, &j| f.col(i).iter().map(|v| v * v).sum::<f64>().total_cmp(&f.col(j).iter().map(|v| v * v).sum::<f64>())).unwrap();
        let mut u = f.col(start);
        let mut t = vec![0.0; n];
        let mut wa = vec![0.0; p];
        for _ in 0..500 {
            wa = e.t_mul_vec(&u);
            let nw = wa.iter().map(|v| v * v).sum::<f64>().sqrt();
            if nw == 0.0 {
                break;
            }
            wa.iter_mut().for_each(|v| *v /= nw);
            let t_new = e.mul_vec(&wa);
            let tt: f64 = t_new.iter().map(|v| v * v).sum();
            let qa: Vec<f64> = f.t_mul_vec(&t_new).iter().map(|v| v / tt).collect();
            let qq: f64 = qa.iter().map(|v| v * v).sum();
            let u_new = f.mul_vec(&qa).iter().map(|v| v / qq).collect::<Vec<f64>>();
            let change: f64 = t_new.iter().zip(&t).map(|(a, b)| (a - b).powi(2)).sum::<f64>().sqrt();
            let size: f64 = tt.sqrt();
            t = t_new;
            u = u_new;
            if q == 1 || change <= 1e-13 * size.max(1e-300) {
                break;
            }
        }
        let tt: f64 = t.iter().map(|v| v * v).sum();
        if !(tt > 0.0) {
            return Err(format!("component {} has no variation; use fewer components", a + 1));
        }
        let pa: Vec<f64> = e.t_mul_vec(&t).iter().map(|v| v / tt).collect();
        let qa: Vec<f64> = f.t_mul_vec(&t).iter().map(|v| v / tt).collect();
        for i in 0..n {
            for j in 0..p {
                e[(i, j)] -= t[i] * pa[j];
            }
            for j in 0..q {
                f[(i, j)] -= t[i] * qa[j];
            }
        }
        for j in 0..p {
            w[(j, a)] = wa[j];
            pl[(j, a)] = pa[j];
        }
        for j in 0..q {
            ql[(j, a)] = qa[j];
        }
        let pp: f64 = pa.iter().map(|v| v * v).sum();
        x_var.push(tt * pp / ssx);
        let each: Vec<f64> = (0..q).map(|j| tt * qa[j] * qa[j] / ssy_each[j]).collect();
        let sa: f64 = (0..q).map(|j| tt * qa[j] * qa[j]).sum();
        ssy_a.push(sa);
        y_var.push(sa / ssy);
        y_each.push(each);
    }
    // Regression coefficients: B = W (P'W)^-1 Q' on the scaled responses.
    let ptw = pl.transpose().matmul(&w);
    let inv = crate::linalg::inverse(&ptw).ok_or("the PLS weights are singular; use fewer components")?;
    let r = w.matmul(&inv);
    let b = r.matmul(&ql.transpose());
    // Back to the original response scale, with the intercept.
    let has_int = x.cols > cols.len();
    let rows = p + usize::from(has_int);
    let mut coef = Mat::zeros(rows, q);
    for j in 0..q {
        let mut b0 = ym[j];
        for k in 0..p {
            let bk = b[(k, j)] * ydiv[j];
            coef[(k + usize::from(has_int), j)] = bk;
            b0 -= bk * xm[k];
        }
        if has_int {
            coef[(0, j)] = b0;
        }
    }
    // Variable importance in projection (Wold).
    let total: f64 = ssy_a.iter().sum();
    let vip = (0..p)
        .map(|k| {
            let s: f64 = (0..ncomp)
                .map(|a| {
                    let nw: f64 = (0..p).map(|j| w[(j, a)].powi(2)).sum();
                    ssy_a[a] * w[(k, a)].powi(2) / nw
                })
                .sum();
            (p as f64 * s / total).sqrt()
        })
        .collect();
    Ok(Pls { coef, w, x_var, y_var, y_var_each: y_each, vip })
}

/// Prediction of the responses at the rows of `x` from PLS coefficients.
fn pls_predict(coef: &Mat, x: &Mat, cols_with_int: &[usize]) -> Mat {
    x.select_cols(cols_with_int).matmul(coef)
}

/// Leave-one-out PRESS of each response (original scale) for 1..=max
/// components; every fit divides the responses by `ydiv` (from all runs,
/// as pls::plsr with a scaled response matrix).
pub fn pls_loo(x: &Mat, cols: &[usize], y: &Mat, max: usize, ydiv: &[f64]) -> Vec<Vec<f64>> {
    pls_loo_residuals(x, cols, y, max, ydiv).iter().map(|r| (0..y.cols).map(|j| r.col(j).iter().map(|v| v * v).sum()).collect()).collect()
}

/// Leave-one-out prediction errors (original scale): per number of
/// components 1..=max, one row per run and one column per response.
pub fn pls_loo_residuals(x: &Mat, cols: &[usize], y: &Mat, max: usize, ydiv: &[f64]) -> Vec<Mat> {
    let n = x.rows;
    let has_int = x.cols > cols.len();
    let all: Vec<usize> = if has_int { std::iter::once(0).chain(cols.iter().cloned()).collect() } else { cols.to_vec() };
    let mut res = vec![Mat::zeros(n, y.cols); max];
    for i in 0..n {
        let keep: Vec<usize> = (0..n).filter(|&k| k != i).collect();
        let sub = |m: &Mat| Mat::from_rows(&keep.iter().map(|&k| m.row(k).to_vec()).collect::<Vec<_>>());
        let (xk, yk) = (sub(x), sub(y));
        let xi = Mat::from_rows(&[x.row(i).to_vec()]);
        for a in 1..=max {
            let Ok(fit) = pls(&xk, cols, &yk, a, ydiv) else {
                for j in 0..y.cols {
                    res[a - 1][(i, j)] = f64::NAN;
                }
                continue;
            };
            let pr = pls_predict(&fit.coef, &xi, &all);
            for j in 0..y.cols {
                res[a - 1][(i, j)] = y[(i, j)] - pr[(0, j)];
            }
        }
    }
    res
}

/// Number of components by the one-standard-error rule: the fewest whose
/// total PRESS (responses divided by `ydiv`) is at most the smallest PRESS
/// plus its standard error, sqrt(n) times the standard deviation of the
/// runs' contributions to it.
pub fn one_se_components(res: &[Mat], ydiv: &[f64]) -> usize {
    let contrib = |r: &Mat| -> Vec<f64> { (0..r.rows).map(|i| (0..r.cols).map(|j| (r[(i, j)] / ydiv[j]).powi(2)).sum()).collect() };
    let press: Vec<f64> = res.iter().map(|r| contrib(r).iter().sum()).collect();
    let Some(best) = (0..press.len()).filter(|&a| press[a].is_finite()).min_by(|&a, &b| press[a].total_cmp(&press[b])) else { return 1 };
    let c = contrib(&res[best]);
    let limit = press[best] + (c.len() as f64).sqrt() * stats::std_dev(&c);
    (0..press.len()).find(|&a| press[a] <= limit).unwrap_or(best) + 1
}

pub fn pls_report(p: &Project, rids: &[u64], terms: &[Term], ncomp: usize, scale_y: bool) -> Result<Json, String> {
    let d = data(p, rids, terms)?;
    let n = d.x.rows;
    let has_int = d.layout.intercept;
    // Columns without the intercept, without columns that are constant over
    // the runs.
    let cols: Vec<usize> = (usize::from(has_int)..d.x.cols)
        .filter(|&j| {
            let c = d.x.col(j);
            stats::std_dev(&c) > 1e-12
        })
        .collect();
    if cols.is_empty() {
        return Err("the model has no terms that vary over the runs".into());
    }
    let labels: Vec<String> = cols.iter().map(|&j| d.layout.columns[j].label.clone()).collect();
    let max = cols.len().min(n.saturating_sub(2)).min(10);
    if max == 0 {
        return Err("too few runs for PLS".into());
    }
    let ydiv = y_divisors(&d.y, scale_y);
    let res = pls_loo_residuals(&d.x, &cols, &d.y, max, &ydiv);
    let press: Vec<Vec<f64>> = res.iter().map(|r| (0..r.cols).map(|j| r.col(j).iter().map(|v| v * v).sum()).collect()).collect();
    let (_, ysd) = col_mean_sd(&d.y);
    let q = d.names.len();
    // Total PRESS on the scale of the analysis (standardised responses when
    // scaled).
    let total: Vec<f64> = press.iter().map(|row| (0..q).map(|j| row[j] / if scale_y { ysd[j] * ysd[j] } else { 1.0 }).sum()).collect();
    let a = if ncomp == 0 { one_se_components(&res, &ydiv) } else { ncomp.min(max) };
    let fit = pls(&d.x, &cols, &d.y, a, &ydiv)?;
    let all: Vec<usize> = if has_int { std::iter::once(0).chain(cols.iter().cloned()).collect() } else { cols.clone() };
    let pred = pls_predict(&fit.coef, &d.x, &all);

    // Variance explained per component.
    let mut cols_t = vec!["Components".to_string(), "% X variance".into(), "Cumulative % X".into(), "% Y variance".into(), "Cumulative % Y".into()];
    cols_t.extend(d.names.iter().map(|nm| format!("RMSE (LOO) {nm}")));
    let cr: Vec<&str> = cols_t.iter().map(|s| s.as_str()).collect();
    let numeric: Vec<bool> = cr.iter().map(|_| true).collect();
    let mut var_t = Table::new(&cr, &numeric);
    let full = pls(&d.x, &cols, &d.y, max, &ydiv).ok();
    let (mut cx, mut cy) = (0.0, 0.0);
    for k in 0..max {
        let (xv, yv) = full.as_ref().map_or((f64::NAN, f64::NAN), |f| (f.x_var[k], f.y_var[k]));
        cx += xv;
        cy += yv;
        let mut row = vec![(k + 1).to_string(), pct(xv), pct(cx), pct(yv), pct(cy)];
        row.extend((0..q).map(|j| num((press[k][j] / n as f64).sqrt(), 4)));
        var_t.push(row, &(k + 1).to_string(), if k + 1 == a { "strong" } else { "" });
    }

    // Coefficients in coded units and VIP.
    let mut cc = vec!["Term".to_string()];
    cc.extend(d.names.iter().cloned());
    cc.push("VIP".into());
    let ccr: Vec<&str> = cc.iter().map(|s| s.as_str()).collect();
    let numeric: Vec<bool> = (0..ccr.len()).map(|i| i > 0).collect();
    let mut coef_t = Table::new(&ccr, &numeric);
    if has_int {
        let mut row = vec!["Intercept".to_string()];
        row.extend((0..q).map(|j| num(fit.coef[(0, j)], 6)));
        row.push(String::new());
        coef_t.push(row, "", "");
    }
    for (k, lab) in labels.iter().enumerate() {
        let mut row = vec![lab.clone()];
        row.extend((0..q).map(|j| num(fit.coef[(k + usize::from(has_int), j)], 6)));
        row.push(format::fixed(fit.vip[k], 3));
        coef_t.push(row, lab, if fit.vip[k] >= 1.0 { "strong" } else if fit.vip[k] < 0.8 { "muted" } else { "" });
    }

    // Fit statistics per response.
    let mut st = Table::new(&["Response", "R²", "Q² (LOO)", "RMSE", "RMSE (LOO)"], &[false, true, true, true, true]);
    for j in 0..q {
        let yj = d.y.col(j);
        let m = stats::mean(&yj);
        let sst: f64 = yj.iter().map(|v| (v - m).powi(2)).sum();
        let sse: f64 = (0..n).map(|i| (yj[i] - pred[(i, j)]).powi(2)).sum();
        let pr = press[a - 1][j];
        st.push(vec![d.names[j].clone(), format::fixed(1.0 - sse / sst, 4), format::fixed(1.0 - pr / sst, 4), num((sse / n as f64).sqrt(), 4), num((pr / n as f64).sqrt(), 4)], &d.ids[j].to_string(), "");
    }

    // Plots: predicted against actual (standardised when scaled), PRESS
    // against components, VIP.
    let mut pa = Vec::new();
    let (ym, _) = col_mean_sd(&d.y);
    for j in 0..q {
        let (m, s) = if scale_y { (ym[j], ysd[j]) } else { (0.0, 1.0) };
        let xs: Vec<f64> = (0..n).map(|i| (d.y[(i, j)] - m) / s).collect();
        let ys: Vec<f64> = (0..n).map(|i| (pred[(i, j)] - m) / s).collect();
        let mut sr = Series::new(&d.names[j], "points", xs, ys, j as i32);
        sr.ids = d.runs.iter().map(|&r| r as i64).collect();
        pa.push(sr);
    }
    let mut pva = xy_plot(if scale_y { "Predicted vs actual (standardised)" } else { "Predicted vs actual" }, "Actual", "Predicted", pa, true);
    let (lo, hi) = (pva.x.min, pva.x.max);
    pva.series.insert(0, Series::new("", "line", vec![lo, hi], vec![lo, hi], -2));
    pva.legend = true;
    let ks: Vec<f64> = (1..=max).map(|k| k as f64).collect();
    let mut press_plot = xy_plot(if scale_y { "Cross-validation (standardised)" } else { "Cross-validation" }, "Components", "PRESS", vec![Series::new("", "line", ks.clone(), total.clone(), 0), Series::new("", "points", ks, total.clone(), 0)], false);
    press_plot.x = Axis { min: 0.5, max: max as f64 + 0.5, ticks: (1..=max).map(|k| crate::plot::Tick { v: k as f64, label: k.to_string() }).collect(), hidden: false };
    let mut vline = Series::new("", "vline", vec![a as f64], vec![], -2);
    vline.dashed = true;
    press_plot.series.push(vline);
    let pos: Vec<f64> = (0..labels.len()).map(|k| k as f64).collect();
    let mut vip_plot = Plot {
        title: "Variable importance (VIP)".into(),
        y_label: "VIP".into(),
        x: category_axis(&labels),
        y: nice_axis(0.0, fit.vip.iter().cloned().fold(1.0, f64::max) * 1.05, 6, true),
        series: vec![Series::new("", "bars", pos, fit.vip.clone(), 0)],
        kind: "xy",
        ..Default::default()
    };
    let mut one = Series::new("", "hline", vec![], vec![1.0], -2);
    one.dashed = true;
    vip_plot.series.push(one);

    let mut notes = vec![format!(
        "{} component{} of {} (leave-one-out cross-validation {}); {} runs, {} model columns.",
        a,
        if a == 1 { "" } else { "s" },
        max,
        if ncomp == 0 { "chose the fewest within one standard error of the smallest PRESS" } else { "for comparison" },
        n,
        cols.len()
    )];
    if scale_y {
        notes.push("The responses are standardised (centred, divided by their standard deviation); the coefficients are on the original scale, in coded factor units.".into());
    }
    Ok(json!({
        "responses": d.ids,
        "formula": format_formula(p, &d.layout.terms),
        "components": a,
        "max_components": max,
        "notes": notes,
        "variance": var_t,
        "coefficients": coef_t,
        "stats": st,
        "plots": [pva, press_plot, vip_plot],
    }))
}

// ---------------------------------------------------------------------------
// Multivariate tests

/// The four test statistics from the eigenvalues `eig` of E^-1 H with `q`
/// hypothesis df and `df_res` residual df: (value, approximate F, num df,
/// den df), as R's summary.manova.
pub fn manova_stat(test: &str, eig: &[f64], q: f64, df_res: f64) -> (f64, f64, f64, f64) {
    let p = eig.len() as f64;
    match test {
        "wilks" => {
            let v: f64 = eig.iter().map(|e| 1.0 / (1.0 + e)).product();
            let t1 = df_res - 0.5 * (p - q + 1.0);
            let t2 = (p * q - 2.0) / 4.0;
            let t3 = p * p + q * q - 5.0;
            let t3 = if t3 > 0.0 { (((p * q).powi(2) - 4.0) / t3).sqrt() } else { 1.0 };
            let d2 = t1 * t3 - 2.0 * t2;
            (v, (v.powf(-1.0 / t3) - 1.0) * d2 / p / q, p * q, d2)
        }
        "hotelling" => {
            let v: f64 = eig.iter().sum();
            let m = 0.5 * ((p - q).abs() - 1.0);
            let n = 0.5 * (df_res - p - 1.0);
            let s = p.min(q);
            let t1 = 2.0 * m + s + 1.0;
            let t2 = 2.0 * (s * n + 1.0);
            (v, t2 * v / s / s / t1, s * t1, t2)
        }
        "roy" => {
            let v = eig.iter().cloned().fold(0.0, f64::max);
            let t1 = p.max(q);
            let t2 = df_res - t1 + q;
            (v, t2 * v / t1, t1, t2)
        }
        _ => {
            let v: f64 = eig.iter().map(|e| e / (1.0 + e)).sum();
            let s = p.min(q);
            let n = 0.5 * (df_res - p - 1.0);
            let m = 0.5 * ((p - q).abs() - 1.0);
            let t1 = 2.0 * m + s + 1.0;
            let t2 = 2.0 * n + s + 1.0;
            (v, t2 / t1 * v / (s - v), s * t1, s * t2)
        }
    }
}

/// Eigenvalues of E^-1 H (symmetric form L^-1 H L^-T with E = L L').
fn eigen_eh(e: &Mat, h: &Mat) -> Option<Vec<f64>> {
    let l = cholesky(e)?;
    let li = lower_inverse(&l);
    let m = li.matmul(h).matmul(&li.transpose());
    let mut s = m.clone();
    for i in 0..s.rows {
        for j in 0..s.cols {
            s[(i, j)] = 0.5 * (m[(i, j)] + m[(j, i)]);
        }
    }
    Some(sym_eigen(&s).0.into_iter().map(|v| v.max(0.0)).collect())
}

pub const TESTS: [(&str, &str); 4] = [("pillai", "Pillai's trace"), ("wilks", "Wilks' lambda"), ("hotelling", "Hotelling-Lawley trace"), ("roy", "Roy's largest root")];

pub fn manova_report(p: &Project, rids: &[u64], terms: &[Term], test: &str) -> Result<Json, String> {
    let label = TESTS.iter().find(|t| t.0 == test).ok_or_else(|| format!("unknown test '{test}'; tests are pillai, wilks, hotelling, roy"))?.1;
    let d = data(p, rids, terms)?;
    let n = d.x.rows;
    let q = d.y.cols;
    let (resid, rank) = residuals(&d.x, &d.y);
    let df_res = n as f64 - rank as f64;
    if df_res < q as f64 {
        return Err(format!("the residual df ({df_res}) must be at least the number of responses ({q}); use fewer terms or responses"));
    }
    let e = resid.gram();
    let mut t = Table::new(&["Source", "df", label, "Approx. F", "Num df", "Den df", "p"], &[false, true, true, true, true, true, true]);
    let mut all_t = Table::new(&["Source", "Test", "Value", "Approx. F", "Num df", "Den df", "p"], &[false, false, true, true, true, true, true]);
    let layout = &d.layout;
    let mut sources: Vec<(String, Vec<usize>, String)> = Vec::new();
    if layout.intercept {
        sources.push(("Model".into(), (1..d.x.cols).collect(), String::new()));
    }
    for (ti, lab) in layout.term_labels.iter().enumerate() {
        let cols: Vec<usize> = (0..layout.columns.len()).filter(|&c| layout.columns[c].term == Some(ti)).collect();
        if !cols.is_empty() {
            sources.push((lab.clone(), cols, lab.clone()));
        }
    }
    for (src, drop, tag) in &sources {
        let keep: Vec<usize> = (0..d.x.cols).filter(|c| !drop.contains(c)).collect();
        let (r0, rank0) = residuals(&d.x.select_cols(&keep), &d.y);
        let qh = (rank - rank0) as f64;
        if qh <= 0.0 {
            t.push(vec![src.clone(), "0".into(), "aliased".into(), String::new(), String::new(), String::new(), String::new()], tag, "muted");
            continue;
        }
        let e0 = r0.gram();
        let mut h = e0.clone();
        for (hv, ev) in h.data.iter_mut().zip(&e.data) {
            *hv -= ev;
        }
        let eig = eigen_eh(&e, &h).ok_or("the residual sums of squares and products are singular; the responses are linearly dependent")?;
        for (key, name) in TESTS {
            let (v, f, d1, d2) = manova_stat(key, &eig, qh, df_res);
            let pv = stats::f_sf(f, d1, d2);
            if key == test {
                t.push(vec![src.clone(), num(qh, 3), num(v, 5), num(f, 5), num(d1, 4), num(d2, 4), pval(pv)], tag, if pv < 0.05 { "good" } else { "muted" });
            }
            all_t.push(vec![src.clone(), name.into(), num(v, 5), num(f, 5), num(d1, 4), num(d2, 4), pval(pv)], tag, if pv < 0.05 { "" } else { "muted" });
        }
    }
    let notes = vec![
        format!("{} runs, {} responses, residual df {}.", n, q, num(df_res, 4)),
        "Each term is tested adjusted for all other terms of the model.".into(),
    ];
    Ok(json!({
        "responses": d.ids,
        "formula": format_formula(p, &layout.terms),
        "test": test,
        "notes": notes,
        "table": t,
        "all": all_t,
    }))
}
