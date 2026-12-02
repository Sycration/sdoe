//! Fits of the stored nonlinear and Gaussian-process models of a response,
//! as `Fit`s whose model row holds the coded value of each factor (main
//! effects), so that predictions, the profiler, the plots and the optimiser
//! reach them through `Fit::predict_row`.

use super::fit::{AnovaRow, Fit, FitInput, gather};
use super::gp::GpInfo;
use super::nonlin::{self, NlInfo, NonlinearSpec};
use super::terms::{ColPart, Term};
use crate::linalg::{LsqDecomp, Mat, inverse_spd};
use crate::project::{FactorKind, Project, Transform};
use crate::stats;

/// The fit of the special model of `rid`, or None when its model is linear.
pub fn fit_special(p: &Project, rid: u64) -> Option<Result<Fit, String>> {
    let spec = p.models.get(&rid)?;
    if let Some(nl) = &spec.nonlinear {
        return Some(fit_nonlinear(p, rid, nl));
    }
    if let Some(g) = &spec.gp {
        let (terms, _) = crate::analysis::model_for(p, rid);
        let mut factors: Vec<usize> = Vec::new();
        for t in &terms {
            for &(f, _) in &t.0 {
                if !factors.contains(&f) {
                    factors.push(f);
                }
            }
        }
        return Some(fit_gp(p, rid, g, &factors));
    }
    None
}

/// Gathers the runs of `rid` with main-effect columns of `factors`, and the
/// model-row column of each factor.
fn input_for(p: &Project, rid: u64, factors: &[usize]) -> Result<(FitInput, Vec<usize>), String> {
    let terms: Vec<Term> = factors.iter().map(|&f| Term::single(f, 1)).collect();
    let input = gather(p, rid, &terms, Transform::None);
    if input.y.is_empty() {
        return Err("no runs with complete data for this response".into());
    }
    let cols = factors
        .iter()
        .map(|&f| {
            input.layout.columns.iter().position(|c| matches!(c.parts.as_slice(), [ColPart::Num { factor, power: 1 }] if *factor == f)).ok_or_else(|| format!("{} has no numeric column", p.factors[f].name))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok((input, cols))
}

/// Statistics of a special fit that fill the common fields.
struct Stats {
    fitted: Vec<f64>,
    leverage: Vec<f64>,
    sse: f64,
    df_resid: f64,
    mse: f64,
    r2: f64,
    adj_r2: f64,
    pred_r2: f64,
    press: f64,
    aicc: f64,
    bic: f64,
    rank: usize,
}

fn special_fit(input: FitInput, st: Stats, nonlinear: Option<NlInfo>, gp: Option<GpInfo>) -> Fit {
    let n = input.y.len();
    let pcols = input.layout.ncols();
    let y = &input.y;
    let mean_y = stats::mean(&input.y_raw);
    let sst: f64 = y.iter().map(|v| (v - mean_y).powi(2)).sum();
    let resid: Vec<f64> = y.iter().zip(&st.fitted).map(|(a, b)| a - b).collect();
    let nan_row = |source: &str| AnovaRow { source: source.into(), ss: f64::NAN, df: f64::NAN, ms: f64::NAN, f: f64::NAN, p: f64::NAN, term: None, den_df: f64::NAN };
    let mut resid_row = nan_row("Residual");
    resid_row.ss = st.sse;
    resid_row.df = st.df_resid;
    resid_row.ms = st.mse;
    Fit {
        decomp: LsqDecomp::new(&Mat::zeros(n, 0), 1e-9),
        n,
        rank: st.rank,
        coef: vec![f64::NAN; pcols],
        aliased: vec![false; pcols],
        se: vec![f64::NAN; pcols],
        t: vec![f64::NAN; pcols],
        p: vec![f64::NAN; pcols],
        vif: vec![f64::NAN; pcols],
        xtx_inv: Mat::zeros(0, 0),
        fitted: st.fitted,
        resid,
        leverage: st.leverage,
        sse: st.sse,
        sst,
        df_resid: st.df_resid,
        mse: st.mse,
        r2: st.r2,
        adj_r2: st.adj_r2,
        pred_r2: st.pred_r2,
        press: st.press,
        mean_y,
        cv: if mean_y != 0.0 { 100.0 * st.mse.sqrt() / mean_y.abs() } else { f64::NAN },
        adeq_precision: f64::NAN,
        aicc: st.aicc,
        bic: st.bic,
        anova: Vec::new(),
        model_row: nan_row("Model"),
        resid_row,
        lack_of_fit: None,
        glm: None,
        mixed: None,
        dispersion: None,
        nonlinear: nonlinear.map(Box::new),
        gp: gp.map(Box::new),
        input,
    }
}

/// Gaussian AICc and BIC from the residual sum of squares with `k`
/// estimated quantities (the variance included).
fn info_criteria(n: usize, sse: f64, k: f64) -> (f64, f64) {
    let nf = n as f64;
    let m2ll = nf * (2.0 * std::f64::consts::PI * sse / nf).ln() + nf;
    let aicc = if nf - k - 1.0 > 0.0 { m2ll + 2.0 * k + 2.0 * k * (k + 1.0) / (nf - k - 1.0) } else { f64::NAN };
    (aicc, m2ll + k * nf.ln())
}

pub fn fit_nonlinear(p: &Project, rid: u64, spec: &NonlinearSpec) -> Result<Fit, String> {
    let model = nonlin::Model::parse(p, &spec.formula)?;
    let (input, cols) = input_for(p, rid, &model.factors)?;
    let nf = p.factors.len();
    let coding: Vec<(usize, usize, f64, f64)> = model.factors.iter().zip(&cols).map(|(&f, &c)| {
        let (a, b) = nonlin::coding_of(p, f);
        (c, f, a, b)
    }).collect();
    let xs: Vec<Vec<f64>> = (0..input.y.len())
        .map(|i| {
            let mut x = vec![f64::NAN; nf];
            for &(c, f, a, b) in &coding {
                x[f] = a + b * input.x[(i, c)];
            }
            x
        })
        .collect();
    let y = input.y_raw.clone();
    let (info, fitted, sse) = nonlin::fit_info(p, spec, &xs, &y, coding)?;
    let n = y.len();
    let k = info.theta.len();
    let df = (n - k) as f64;
    // Leverage of the linearised model: diag(J (J'J)^-1 J').
    let prob = nonlin::Problem { model: &info.model, x: &xs, y: &y, lower: vec![f64::NEG_INFINITY; k], upper: vec![f64::INFINITY; k] };
    let j = prob.jacobian(&info.theta);
    let leverage = match inverse_spd(&j.gram()) {
        Some(inv) => (0..n).map(|i| inv.quad_form(j.row(i))).collect(),
        None => vec![f64::NAN; n],
    };
    // Leave-one-out PRESS by refitting from the estimates.
    let mut press = 0.0;
    let lower: Vec<f64> = info.model.params.iter().map(|nm| spec.parameters.iter().find(|q| q.name == *nm).and_then(|q| q.lower).unwrap_or(f64::NEG_INFINITY)).collect();
    let upper: Vec<f64> = info.model.params.iter().map(|nm| spec.parameters.iter().find(|q| q.name == *nm).and_then(|q| q.upper).unwrap_or(f64::INFINITY)).collect();
    if n <= 300 && n > k + 1 {
        for i in 0..n {
            let xk: Vec<Vec<f64>> = (0..n).filter(|&m| m != i).map(|m| xs[m].clone()).collect();
            let yk: Vec<f64> = (0..n).filter(|&m| m != i).map(|m| y[m]).collect();
            let pk = nonlin::Problem { model: &info.model, x: &xk, y: &yk, lower: lower.clone(), upper: upper.clone() };
            match pk.fit(&info.theta, &vec![false; k]) {
                Ok(e) => press += (y[i] - info.model.value(&xs[i], &e.theta)).powi(2),
                Err(_) => {
                    press = f64::NAN;
                    break;
                }
            }
        }
    } else {
        press = f64::NAN;
    }
    let mean = stats::mean(&y);
    let sst: f64 = y.iter().map(|v| (v - mean).powi(2)).sum();
    let mse = sse / df;
    let (aicc, bic) = info_criteria(n, sse, k as f64 + 1.0);
    let st = Stats {
        fitted,
        leverage,
        sse,
        df_resid: df,
        mse,
        r2: 1.0 - sse / sst,
        adj_r2: 1.0 - mse / (sst / (n as f64 - 1.0)),
        pred_r2: 1.0 - press / sst,
        press,
        aicc,
        bic,
        rank: k,
    };
    Ok(special_fit(input, st, Some(info), None))
}

pub fn fit_gp(p: &Project, rid: u64, spec: &super::gp::GpSpec, factors: &[usize]) -> Result<Fit, String> {
    if factors.is_empty() {
        return Err("the model has no factors for the Gaussian process".into());
    }
    if let Some(&f) = factors.iter().find(|&&f| matches!(p.factors[f].kind, FactorKind::Categorical { .. })) {
        return Err(format!("the categorical factor {} cannot enter a Gaussian process", p.factors[f].name));
    }
    let (input, cols) = input_for(p, rid, factors)?;
    let x = input.x.select_cols(&cols);
    let y = input.y_raw.clone();
    let colmap: Vec<(usize, usize)> = cols.iter().zip(factors).map(|(&c, &f)| (c, f)).collect();
    let g = GpInfo::fit(spec.kernel, spec.nugget, &x, &y, colmap)?;
    let n = y.len();
    let press: f64 = y.iter().zip(&g.loo).map(|(a, b)| (a - b).powi(2)).sum();
    let mean = stats::mean(&y);
    let sst: f64 = y.iter().map(|v| (v - mean).powi(2)).sum();
    let k = factors.len() as f64 + 2.0 + if spec.nugget { 1.0 } else { 0.0 };
    let nf = n as f64;
    let m2ll = -2.0 * g.loglik;
    let aicc = if nf - k - 1.0 > 0.0 { m2ll + 2.0 * k + 2.0 * k * (k + 1.0) / (nf - k - 1.0) } else { f64::NAN };
    let st = Stats {
        fitted: g.loo.clone(),
        leverage: vec![f64::NAN; n],
        sse: press,
        df_resid: f64::INFINITY,
        mse: g.tau2,
        r2: f64::NAN,
        adj_r2: f64::NAN,
        pred_r2: 1.0 - press / sst,
        press,
        aicc,
        bic: m2ll + k * nf.ln(),
        rank: k as usize,
    };
    Ok(special_fit(input, st, None, Some(g)))
}

/// Default parameters of a nonlinear formula, keeping the settings of the
/// parameters of the stored model.
pub fn parameters(p: &Project, rid: u64, formula: &str) -> Result<Vec<nonlin::ParamSpec>, String> {
    let old = p.models.get(&rid).and_then(|m| m.nonlinear.as_ref()).map(|s| s.parameters.clone()).unwrap_or_default();
    nonlin::parameters_for(p, formula, &old)
}
