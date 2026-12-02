//! Least-squares model fitting, ANOVA, diagnostics and prediction.

use super::terms::{ModelLayout, Term};
use crate::linalg::{LsqDecomp, Mat, dot, inverse_spd};
use crate::project::{Coded, Distribution, Family, Project, RunStatus, Transform};
use crate::stats;
use std::collections::HashMap;

pub const ALIAS_TOL: f64 = 1e-8;

/// Data assembled for a fit.
#[derive(Clone, Debug)]
pub struct FitInput {
    pub response_id: u64,
    pub layout: ModelLayout,
    pub x: Mat,
    /// Response on the transformed scale.
    pub y: Vec<f64>,
    /// Response on the original scale.
    pub y_raw: Vec<f64>,
    /// Project run indices of the rows.
    pub rows: Vec<usize>,
    /// Design point of each row: the settings of every factor (inactive
    /// conditional factors and missing values as fixed markers). Rows with
    /// equal points are replicates for the lack-of-fit test, whether or not
    /// the model contains every factor.
    pub points: Vec<Vec<i64>>,
    pub transform: Transform,
    /// Rows that the transform removed (design rows and raw responses); the
    /// Box-Cox profile adds them back, so it does not depend on the current
    /// transform.
    pub transform_dropped_x: Mat,
    /// Per factor index: true for a designed (not block, not environmental)
    /// factor with two settings, or a continuous one. Lenth's PSE uses only
    /// the effects of such factors.
    pub lenth_factor: Vec<bool>,
    pub transform_dropped_y: Vec<f64>,
    /// Distribution of the response; for non-normal ones `y` and `y_raw`
    /// hold the response (the proportion of successes for the binomial).
    pub family: Family,
    /// Prior weights: the trials of binomial responses, otherwise 1.
    pub weights: Vec<f64>,
    /// Runs whose response the distribution cannot take (negative counts,
    /// proportions outside 0 to 1, missing trials).
    pub skipped_family: usize,
    /// Random intercepts: per random factor (whole-plot factors, and block
    /// factors when blocks are random), the group of each row; the factor
    /// indices; and the label of each group.
    pub groups: Vec<Vec<usize>>,
    pub group_factors: Vec<usize>,
    pub group_labels: Vec<Vec<String>>,
    /// Random factors left out because they do not group the runs (one
    /// group, or one run per group).
    pub dropped_random: Vec<String>,
    /// Factor names by index.
    pub factor_names: Vec<String>,
    pub skipped_missing_factor: usize,
    pub skipped_missing_response: usize,
    pub skipped_transform: usize,
    pub excluded: usize,
    /// Validation and test runs, left out of the fit.
    pub held_out: usize,
    /// Variance model: its layout (terms with the intercept) and model
    /// matrix. None for a constant variance.
    pub dispersion: Option<(ModelLayout, Mat)>,
}

pub fn gather(p: &Project, response_id: u64, terms: &[Term], transform: Transform) -> FitInput {
    // Random factors: whole-plot factors, and blocks when they are random
    // (then out of the fixed model). Only factors with a value in some run
    // count.
    let random_blocks = p.models.get(&response_id).is_some_and(|m| m.random_blocks);
    let random: Vec<usize> = (0..p.factors.len())
        .filter(|&f| {
            let r = p.factors[f].role;
            r == crate::project::Role::WholePlot || (random_blocks && r == crate::project::Role::Block)
        })
        .filter(|&f| p.runs.iter().any(|r| r.status != RunStatus::Excluded && r.settings.contains_key(&p.factors[f].id)))
        .collect();
    let terms: Vec<Term> = terms.iter().filter(|t| !t.factors().any(|f| random.contains(&f))).cloned().collect();
    let terms = &terms[..];
    let mut keys: Vec<Vec<i64>> = vec![Vec::new(); random.len()];
    let mut labels: Vec<Vec<(i64, String)>> = vec![Vec::new(); random.len()];
    let layout = ModelLayout::new(p, terms);
    let mut x = Mat::zeros(0, layout.ncols());
    // Variance model of a normal response.
    let dlayout = p.models.get(&response_id).filter(|m| !m.dispersion.is_empty() && m.family.is_normal()).map(|m| {
        ModelLayout::new(p, &super::terms::from_specs(p, &m.dispersion))
    });
    let mut zmat = Mat::zeros(0, dlayout.as_ref().map_or(0, |l| l.ncols()));
    let mut y = Vec::new();
    let mut y_raw = Vec::new();
    let mut rows = Vec::new();
    let mut points = Vec::new();
    let mut dropped_x = Mat::zeros(0, layout.ncols());
    let mut dropped_y = Vec::new();
    let conds = crate::condition::coded_conditions(p);
    let family = p.models.get(&response_id).map(|m| m.family.clone()).unwrap_or_default();
    // Transforms apply to the normal distribution only.
    let transform = if family.is_normal() { transform } else { Transform::None };
    let mut weights = Vec::new();
    let mut sfam = 0;
    let (mut smf, mut smr, mut st, mut ex, mut held) = (0, 0, 0, 0, 0);
    for (ri, run) in p.runs.iter().enumerate() {
        if run.status == RunStatus::Excluded {
            ex += 1;
            continue;
        }
        if run.status.is_held_out() {
            held += 1;
            continue;
        }
        let Some(&yv) = run.responses.get(&response_id) else {
            smr += 1;
            continue;
        };
        if !yv.is_finite() {
            smr += 1;
            continue;
        }
        let point = p.coded_run(run);
        let Some(row) = layout.row(&point) else {
            smf += 1;
            continue;
        };
        let zrow = match &dlayout {
            Some(dl) => match dl.row(&point) {
                Some(r) => Some(r),
                None => {
                    smf += 1;
                    continue;
                }
            },
            None => None,
        };
        // Group keys of the random factors; a run without one is left out.
        let rkeys: Option<Vec<i64>> = random
            .iter()
            .map(|&f| match point[f] {
                Some(Coded::Level(l)) => Some(l as i64),
                Some(Coded::Num(v)) => Some((v * 1e7).round() as i64),
                None => None,
            })
            .collect();
        let Some(rkeys) = rkeys else {
            smf += 1;
            continue;
        };
        // Response and prior weight for the distribution.
        let (yv, wv) = match family.distribution {
            Distribution::Normal => (yv, 1.0),
            Distribution::Binomial => {
                let trials = match family.trials {
                    Some(tid) => run.responses.get(&tid).copied().unwrap_or(f64::NAN),
                    None => 1.0,
                };
                if !(trials > 0.0 && trials.is_finite() && yv >= 0.0 && yv <= trials) {
                    sfam += 1;
                    continue;
                }
                (yv / trials, trials)
            }
            Distribution::Poisson | Distribution::NegativeBinomial if yv < 0.0 => {
                sfam += 1;
                continue;
            }
            Distribution::Gamma if yv <= 0.0 => {
                sfam += 1;
                continue;
            }
            _ => (yv, 1.0),
        };
        let yt = transform.apply(yv);
        if !yt.is_finite() {
            st += 1;
            dropped_x.push_row(&row);
            dropped_y.push(yv);
            continue;
        }
        x.push_row(&row);
        y.push(yt);
        y_raw.push(yv);
        weights.push(wv);
        for (k, &f) in random.iter().enumerate() {
            keys[k].push(rkeys[k]);
            if !labels[k].iter().any(|(key, _)| *key == rkeys[k]) {
                let text = match run.settings.get(&p.factors[f].id) {
                    Some(crate::project::Value::Text(t)) => t.clone(),
                    Some(crate::project::Value::Num(v)) => crate::format::num(*v, 8),
                    None => String::new(),
                };
                labels[k].push((rkeys[k], text));
            }
        }
        rows.push(ri);
        if let Some(zr) = zrow {
            zmat.push_row(&zr);
        }
        points.push(point_key(&point, &crate::condition::activity(&conds, &point)));
    }
    if x.rows == 0 {
        x.cols = layout.ncols();
    }
    let mut groups = Vec::new();
    let mut group_factors = Vec::new();
    let mut group_labels = Vec::new();
    let mut dropped_random = Vec::new();
    for (k, &f) in random.iter().enumerate() {
        let g = super::mixed::group_indices(&keys[k]);
        let ng = g.iter().copied().max().map(|m| m + 1).unwrap_or(0);
        if ng < 2 || ng >= g.len() {
            dropped_random.push(p.factors[f].name.clone());
            continue;
        }
        // Labels in group order (first appearance).
        let mut order: Vec<i64> = Vec::new();
        for key in &keys[k] {
            if !order.contains(key) {
                order.push(*key);
            }
        }
        group_labels.push(order.iter().map(|key| labels[k].iter().find(|(kk, _)| kk == key).map(|(_, t)| t.clone()).unwrap_or_default()).collect());
        groups.push(g);
        group_factors.push(f);
    }
    FitInput {
        factor_names: p.factors.iter().map(|f| f.name.clone()).collect(),
        groups,
        group_factors,
        group_labels,
        dropped_random,
        lenth_factor: p
            .factors
            .iter()
            .map(|f| {
                f.role.is_designed()
                    && match &f.kind {
                        crate::project::FactorKind::Continuous { .. } => true,
                        crate::project::FactorKind::Discrete { levels } => levels.len() == 2,
                        crate::project::FactorKind::Categorical { levels } => levels.len() == 2,
                        crate::project::FactorKind::Mixture { .. } => false,
                    }
            })
            .collect(),
        transform_dropped_x: dropped_x,
        transform_dropped_y: dropped_y,
        response_id,
        layout,
        x,
        y,
        y_raw,
        rows,
        points,
        transform,
        family,
        weights,
        skipped_family: sfam,
        skipped_missing_factor: smf,
        skipped_missing_response: smr,
        skipped_transform: st,
        excluded: ex,
        held_out: held,
        dispersion: dlayout.map(|l| (l, zmat)),
    }
}

/// Key of a design point for replicate grouping: numeric settings rounded to
/// 1e-7 in coded units, categorical levels by index.
pub(crate) fn point_key(point: &[Option<Coded>], active: &[Option<bool>]) -> Vec<i64> {
    const MISSING: i64 = i64::MIN;
    const INACTIVE: i64 = i64::MIN + 1;
    point
        .iter()
        .zip(active)
        .map(|(c, a)| match (c, a) {
            (_, Some(false)) => INACTIVE,
            (None, _) => MISSING,
            (Some(Coded::Num(v)), _) => (v * 1e7).round() as i64,
            (Some(Coded::Level(l)), _) => *l as i64,
        })
        .collect()
}

#[derive(Clone, Debug)]
pub struct AnovaRow {
    pub source: String,
    pub ss: f64,
    pub df: f64,
    pub ms: f64,
    pub f: f64,
    pub p: f64,
    /// Term index for term rows.
    pub term: Option<usize>,
    /// Denominator df of the F test of a mixed model (Satterthwaite); NaN
    /// otherwise.
    pub den_df: f64,
}

#[derive(Clone, Debug)]
pub struct Fit {
    pub input: FitInput,
    pub decomp: LsqDecomp,
    pub n: usize,
    pub rank: usize,
    /// Coefficient per layout column (NaN for aliased columns).
    pub coef: Vec<f64>,
    pub aliased: Vec<bool>,
    pub se: Vec<f64>,
    pub t: Vec<f64>,
    pub p: Vec<f64>,
    pub vif: Vec<f64>,
    /// `(X'X)^-1` over the kept columns.
    pub xtx_inv: Mat,
    pub fitted: Vec<f64>,
    pub resid: Vec<f64>,
    pub leverage: Vec<f64>,
    pub sse: f64,
    pub sst: f64,
    pub df_resid: f64,
    pub mse: f64,
    pub r2: f64,
    pub adj_r2: f64,
    pub pred_r2: f64,
    pub press: f64,
    pub mean_y: f64,
    pub cv: f64,
    pub adeq_precision: f64,
    pub aicc: f64,
    pub bic: f64,
    pub anova: Vec<AnovaRow>,
    pub model_row: AnovaRow,
    pub resid_row: AnovaRow,
    pub lack_of_fit: Option<(AnovaRow, AnovaRow)>,
    /// Generalised linear model results; None for the normal distribution.
    /// With a GLM, `fitted` is the linear predictor, `resid` the deviance
    /// residuals, `sse` the deviance, `sst` the null deviance, `mse` the
    /// dispersion and `xtx_inv` (X'WX)^-1.
    pub glm: Option<GlmInfo>,
    /// Mixed model results; None without random effects. With random
    /// effects, `fitted` and `resid` are conditional on the predicted random
    /// effects, `mse` is the residual variance and `xtx_inv` (X'Vt^-1 X)^-1.
    pub mixed: Option<MixedInfo>,
    /// Variance model results; None for a constant variance. With a
    /// variance model, `xtx_inv` is the covariance of the coefficients
    /// (X'WX)^-1 with W = diag(1 / phi), `mse` is 1, `leverage` that of the
    /// weighted fit and `resid` the raw residuals.
    pub dispersion: Option<DispersionInfo>,
    /// Nonlinear model results; None for a linear model. `fitted` and
    /// `resid` are those of the nonlinear fit, `mse` = SSE / (n - p), and
    /// `coef` and the other per-column vectors are NaN.
    pub nonlinear: Option<Box<super::nonlin::NlInfo>>,
    /// Gaussian-process results; None for a linear model. `fitted` holds
    /// the leave-one-out predictions, `resid` their errors, `mse` the nugget
    /// variance and `df_resid` is infinite (normal quantiles).
    pub gp: Option<Box<super::gp::GpInfo>>,
}

/// The variance model log σ² = z'γ of a fit.
#[derive(Clone, Debug)]
pub struct DispersionInfo {
    pub layout: ModelLayout,
    /// Coefficient, standard error, z and p per column (NaN when aliased).
    pub coef: Vec<f64>,
    pub se: Vec<f64>,
    pub z: Vec<f64>,
    pub p: Vec<f64>,
    /// Estimable columns and the covariance of their coefficients.
    pub kept: Vec<usize>,
    pub cov: Mat,
    /// Variance of each fitted run.
    pub phi: Vec<f64>,
    /// -2 REML log-likelihood.
    pub reml: f64,
    /// Wald tests of the variance model and of its terms.
    pub model_row: AnovaRow,
    pub anova: Vec<AnovaRow>,
}

impl DispersionInfo {
    /// log σ² at `point` with its standard error; None when the point lacks
    /// a factor of the variance model.
    pub fn log_var(&self, point: &[Option<Coded>]) -> Option<(f64, f64)> {
        let row = self.layout.row(point)?;
        let zk: Vec<f64> = self.kept.iter().map(|&c| row[c]).collect();
        let g: Vec<f64> = self.kept.iter().map(|&c| self.coef[c]).collect();
        Some((dot(&zk, &g), self.cov.quad_form(&zk).max(0.0).sqrt()))
    }
}

/// Wald chi-square test that the coefficients at positions `idx` of `b`
/// (covariance `cov`) are 0.
fn wald(source: String, idx: &[usize], b: &[f64], cov: &Mat, term: Option<usize>) -> AnovaRow {
    let k = idx.len();
    let (stat, df) = if k == 0 {
        (f64::NAN, 0.0)
    } else {
        let mut c = Mat::zeros(k, k);
        for a in 0..k {
            for bb in 0..k {
                c[(a, bb)] = cov[(idx[a], idx[bb])];
            }
        }
        let bt: Vec<f64> = idx.iter().map(|&i| b[i]).collect();
        (inverse_spd(&c).map_or(f64::NAN, |ci| ci.quad_form(&bt)), k as f64)
    };
    let p = if df > 0.0 { stats::chisq_sf(stat, df) } else { f64::NAN };
    AnovaRow { source, ss: f64::NAN, df, ms: f64::NAN, f: stat, p, term, den_df: f64::NAN }
}

/// Normal model with a variance model (`super::dglm`).
fn fit_dglm(input: FitInput) -> Result<Fit, String> {
    let (dlayout, z) = input.dispersion.clone().expect("a variance model");
    let n = input.y.len();
    let pcols = input.layout.ncols();
    let x = &input.x;
    let y = &input.y;
    let decomp = LsqDecomp::new(x, ALIAS_TOL);
    let rank = decomp.rank();
    let xs = x.select_cols(&decomp.kept);
    let zdec = LsqDecomp::new(&z, ALIAS_TOL);
    let zs = z.select_cols(&zdec.kept);
    let d = super::dglm::fit(&xs, y, &zs)?;
    let mut coef = vec![f64::NAN; pcols];
    let mut aliased = vec![true; pcols];
    let mut se = vec![f64::NAN; pcols];
    let mut t = vec![f64::NAN; pcols];
    let mut p = vec![f64::NAN; pcols];
    for (k, &c) in decomp.kept.iter().enumerate() {
        coef[c] = d.beta[k];
        aliased[c] = false;
        se[c] = d.cov_beta[(k, k)].sqrt();
        t[c] = coef[c] / se[c];
        p[c] = stats::normal_two_sided_p(t[c]);
    }
    let layout = &input.layout;
    let term_idx = |lay: &ModelLayout, kept: &[usize], ti: Option<usize>| -> Vec<usize> {
        kept.iter().enumerate().filter(|(_, c)| match ti {
            Some(ti) => lay.columns[**c].term == Some(ti),
            None => lay.columns[**c].term.is_some(),
        }).map(|(k, _)| k).collect()
    };
    let model_row = wald("Model".into(), &term_idx(layout, &decomp.kept, None), &d.beta, &d.cov_beta, None);
    let anova: Vec<AnovaRow> = (0..layout.terms.len())
        .map(|ti| wald(crate::model::terms::term_label_from_layout(layout, ti), &term_idx(layout, &decomp.kept, Some(ti)), &d.beta, &d.cov_beta, Some(ti)))
        .collect();
    let zcols = dlayout.ncols();
    let mut dc = vec![f64::NAN; zcols];
    let mut dse = vec![f64::NAN; zcols];
    let mut dz = vec![f64::NAN; zcols];
    let mut dp = vec![f64::NAN; zcols];
    for (k, &c) in zdec.kept.iter().enumerate() {
        dc[c] = d.gamma[k];
        dse[c] = d.cov_gamma[(k, k)].sqrt();
        dz[c] = dc[c] / dse[c];
        dp[c] = stats::normal_two_sided_p(dz[c]);
    }
    let dmodel = wald("Model".into(), &term_idx(&dlayout, &zdec.kept, None), &d.gamma, &d.cov_gamma, None);
    let danova: Vec<AnovaRow> = (0..dlayout.terms.len())
        .map(|ti| wald(crate::model::terms::term_label_from_layout(&dlayout, ti), &term_idx(&dlayout, &zdec.kept, Some(ti)), &d.gamma, &d.cov_gamma, Some(ti)))
        .collect();
    let df_resid = n as f64 - rank as f64;
    let resid_row = AnovaRow { den_df: f64::NAN, source: "Residual".into(), ss: f64::NAN, df: df_resid, ms: f64::NAN, f: f64::NAN, p: f64::NAN, term: None };
    let k = (rank + zdec.rank()) as f64;
    let nf = n as f64;
    let aicc = if nf - k - 1.0 > 0.0 { d.ml + 2.0 * k + 2.0 * k * (k + 1.0) / (nf - k - 1.0) } else { f64::NAN };
    let bic = d.ml + k * nf.ln();
    let resid: Vec<f64> = y.iter().zip(&d.fitted).map(|(a, b)| a - b).collect();
    let mean_y = stats::mean(&input.y_raw);
    let vif = vec![f64::NAN; pcols];
    Ok(Fit {
        n,
        rank,
        coef,
        aliased,
        se,
        t,
        p,
        vif,
        xtx_inv: d.cov_beta.clone(),
        fitted: d.fitted.clone(),
        resid,
        leverage: d.h.clone(),
        sse: f64::NAN,
        sst: f64::NAN,
        df_resid,
        mse: 1.0,
        r2: f64::NAN,
        adj_r2: f64::NAN,
        pred_r2: f64::NAN,
        press: f64::NAN,
        mean_y,
        cv: f64::NAN,
        adeq_precision: f64::NAN,
        aicc,
        bic,
        anova,
        model_row,
        resid_row,
        lack_of_fit: None,
        glm: None,
        mixed: None,
        nonlinear: None,
        gp: None,
        dispersion: Some(DispersionInfo {
            layout: dlayout,
            coef: dc,
            se: dse,
            z: dz,
            p: dp,
            kept: zdec.kept.clone(),
            cov: d.cov_gamma,
            phi: d.phi,
            reml: d.reml,
            model_row: dmodel,
            anova: danova,
        }),
        decomp,
        input,
    })
}

#[derive(Clone, Debug)]
pub struct MixedInfo {
    pub fit: super::mixed::MixedFit,
    /// Name and number of groups of each random factor.
    pub factors: Vec<(String, usize)>,
    /// Labels of the groups of each random factor.
    pub labels: Vec<Vec<String>>,
    /// Satterthwaite df of each coefficient (per layout column).
    pub coef_df: Vec<f64>,
}

#[derive(Clone, Debug)]
pub struct GlmInfo {
    pub family: Family,
    /// Fitted means (proportions for the binomial).
    pub mu: Vec<f64>,
    pub pearson: Vec<f64>,
    pub null_deviance: f64,
    pub pearson_chi2: f64,
    pub loglik: f64,
    pub theta: f64,
    pub converged: bool,
    pub iterations: usize,
    pub separated: bool,
    /// The dispersion is estimated (t and F tests) rather than 1 (z and
    /// chi-square tests).
    pub estimated: bool,
}

pub struct Prediction {
    pub y: f64,
    pub y_t: f64,
    pub se_fit: f64,
    pub ci: (f64, f64),
    pub pi: (f64, f64),
}

/// SSE for the log-likelihood of AICc and BIC: an SSE below 1e-24 of the
/// response's sum of squares is rounding noise of a perfect fit, so it is
/// raised to that floor (perfect fits then tie, and the penalty decides).
pub fn sse_floor(sse: f64, y: &[f64]) -> f64 {
    let floor = 1e-24 * y.iter().map(|v| v * v).sum::<f64>();
    sse.max(floor).max(f64::MIN_POSITIVE)
}

fn sse_of(x: &Mat, y: &[f64]) -> (f64, usize) {
    if x.cols == 0 {
        return (y.iter().map(|v| v * v).sum(), 0);
    }
    let d = LsqDecomp::new(x, ALIAS_TOL);
    let b = d.solve(y);
    let xs = x.select_cols(&d.kept);
    let f = xs.mul_vec(&b);
    (y.iter().zip(&f).map(|(a, b)| (a - b).powi(2)).sum(), d.rank())
}

pub fn fit(input: FitInput) -> Result<Fit, String> {
    let n = input.y.len();
    let pcols = input.layout.ncols();
    if n == 0 {
        return Err("no runs with complete data for this response".into());
    }
    if pcols == 0 {
        return Err("the model has no terms".into());
    }
    if !input.groups.is_empty() {
        if input.dispersion.is_some() {
            return Err("a variance model cannot be combined with random effects (whole plots, random blocks)".into());
        }
        if !input.family.is_normal() {
            return Err("random effects (whole plots, random blocks) need the normal distribution".into());
        }
        return fit_mixed(input);
    }
    if !input.family.is_normal() {
        return fit_glm(input);
    }
    if input.dispersion.is_some() {
        return fit_dglm(input);
    }
    let x = &input.x;
    let y = &input.y;
    let decomp = LsqDecomp::new(x, ALIAS_TOL);
    let rank = decomp.rank();
    let b_kept = decomp.solve(y);
    let mut coef = vec![f64::NAN; pcols];
    let mut aliased = vec![true; pcols];
    for (k, &c) in decomp.kept.iter().enumerate() {
        coef[c] = b_kept[k];
        aliased[c] = false;
    }
    let xs = x.select_cols(&decomp.kept);
    let fitted = xs.mul_vec(&b_kept);
    let resid: Vec<f64> = y.iter().zip(&fitted).map(|(a, b)| a - b).collect();
    let sse: f64 = resid.iter().map(|e| e * e).sum();
    let mean_y = stats::mean(y);
    let intercept = input.layout.intercept;
    let mixture_like = !intercept;
    let sst: f64 = y.iter().map(|v| (v - mean_y).powi(2)).sum();
    let df_resid = n as f64 - rank as f64;
    let mse = if df_resid > 0.0 { sse / df_resid } else { f64::NAN };
    let xtx_inv = decomp.xtx_inverse();
    let leverage = decomp.leverage();
    let mut se = vec![f64::NAN; pcols];
    let mut t = vec![f64::NAN; pcols];
    let mut p = vec![f64::NAN; pcols];
    // A residual SS at the rounding-noise level of the response (as in
    // `sse_floor`) is a perfect fit: the standard errors are 0 and t and p
    // have no meaning.
    let perfect = df_resid > 0.0 && sse <= 1e-24 * y.iter().map(|v| v * v).sum::<f64>();
    for (k, &c) in decomp.kept.iter().enumerate() {
        se[c] = (mse * xtx_inv[(k, k)]).sqrt();
        if perfect || !mse.is_finite() || mse <= 0.0 {
            continue;
        }
        t[c] = coef[c] / se[c];
        p[c] = stats::t_two_sided_p(t[c], df_resid);
    }

    // Variance inflation factors from the centred predictor columns.
    let mut vif = vec![f64::NAN; pcols];
    {
        let pred_cols: Vec<usize> =
            decomp.kept.iter().cloned().filter(|&c| input.layout.columns[c].term.is_some()).collect();
        if !pred_cols.is_empty() && n > 1 {
            let mut xc = x.select_cols(&pred_cols);
            if intercept {
                for j in 0..xc.cols {
                    let m = stats::mean(&xc.col(j));
                    for i in 0..xc.rows {
                        xc[(i, j)] -= m;
                    }
                }
            }
            let g = xc.gram();
            if let Some(gi) = inverse_spd(&g) {
                for (j, &c) in pred_cols.iter().enumerate() {
                    vif[c] = gi[(j, j)] * g[(j, j)];
                }
            }
        }
    }

    // Model and per-term ANOVA (partial sums of squares).
    let model_df = rank as f64 - 1.0;
    let ss_model = (sst - sse).max(0.0);
    let ms_model = if model_df > 0.0 { ss_model / model_df } else { f64::NAN };
    let f_model = ms_model / mse;
    let model_row = AnovaRow { den_df: f64::NAN,
        source: "Model".into(),
        ss: ss_model,
        df: model_df,
        ms: ms_model,
        f: f_model,
        p: stats::f_sf(f_model, model_df, df_resid),
        term: None,
    };
    let mut anova = Vec::new();
    let layout = &input.layout;
    let mix_linear: Vec<usize> = if mixture_like { layout.mixture_linear.clone() } else { vec![] };
    if !mix_linear.is_empty() {
        // Linear blending group: compared against an intercept-only replacement.
        let mut cols: Vec<usize> = decomp
            .kept
            .iter()
            .cloned()
            .filter(|&c| !mix_linear.contains(&layout.columns[c].term.unwrap_or(usize::MAX)))
            .collect();
        let mut xr = x.select_cols(&cols);
        let ones = vec![1.0; n];
        let mut m2 = Mat::zeros(n, xr.cols + 1);
        for i in 0..n {
            m2[(i, 0)] = ones[i];
            for j in 0..xr.cols {
                m2[(i, j + 1)] = xr[(i, j)];
            }
        }
        xr = m2;
        cols.clear();
        let (sse_r, rank_r) = sse_of(&xr, y);
        let df = rank as f64 - rank_r as f64;
        if df > 0.0 {
            let ss = (sse_r - sse).max(0.0);
            let ms = ss / df;
            let f = ms / mse;
            anova.push(AnovaRow { den_df: f64::NAN,
                source: "Linear mixture".into(),
                ss,
                df,
                ms,
                f,
                p: stats::f_sf(f, df, df_resid),
                term: None,
            });
        }
    }
    for ti in 0..layout.terms.len() {
        if mix_linear.contains(&ti) {
            continue;
        }
        let tcols = layout.term_columns(ti);
        let reduced: Vec<usize> = decomp.kept.iter().cloned().filter(|c| !tcols.contains(c)).collect();
        let xr = x.select_cols(&reduced);
        let (sse_r, rank_r) = sse_of(&xr, y);
        let df = rank as f64 - rank_r as f64;
        let ss = if df > 0.0 { (sse_r - sse).max(0.0) } else { 0.0 };
        let ms = if df > 0.0 { ss / df } else { f64::NAN };
        let f = ms / mse;
        anova.push(AnovaRow { den_df: f64::NAN,
            source: crate::model::terms::term_label_from_layout(layout, ti),
            ss,
            df,
            ms,
            f,
            p: if df > 0.0 { stats::f_sf(f, df, df_resid) } else { f64::NAN },
            term: Some(ti),
        });
    }
    let resid_row = AnovaRow { den_df: f64::NAN,
        source: "Residual".into(),
        ss: sse,
        df: df_resid,
        ms: mse,
        f: f64::NAN,
        p: f64::NAN,
        term: None,
    };

    // Lack of fit from replicated design points (equal settings of every
    // factor, not only of the factors in the model).
    let mut groups: HashMap<&[i64], Vec<usize>> = HashMap::new();
    for i in 0..n {
        groups.entry(&input.points[i]).or_default().push(i);
    }
    let mut ss_pe = 0.0;
    for g in groups.values() {
        if g.len() > 1 {
            let m = g.iter().map(|&i| y[i]).sum::<f64>() / g.len() as f64;
            ss_pe += g.iter().map(|&i| (y[i] - m).powi(2)).sum::<f64>();
        }
    }
    let df_pe = n as f64 - groups.len() as f64;
    let df_lof = df_resid - df_pe;
    let lack_of_fit = if df_pe > 0.0 && df_lof > 0.0 {
        let ss_lof = (sse - ss_pe).max(0.0);
        let ms_lof = ss_lof / df_lof;
        let ms_pe = ss_pe / df_pe;
        let f = ms_lof / ms_pe;
        Some((
            AnovaRow { den_df: f64::NAN,
                source: "Lack of fit".into(),
                ss: ss_lof,
                df: df_lof,
                ms: ms_lof,
                f,
                p: stats::f_sf(f, df_lof, df_pe),
                term: None,
            },
            AnovaRow { den_df: f64::NAN, source: "Pure error".into(), ss: ss_pe, df: df_pe, ms: ms_pe, f: f64::NAN, p: f64::NAN, term: None },
        ))
    } else {
        None
    };

    let r2 = if sst > 0.0 { 1.0 - sse / sst } else { f64::NAN };
    let adj_r2 = if sst > 0.0 && df_resid > 0.0 {
        1.0 - (sse / df_resid) / (sst / (n as f64 - 1.0))
    } else {
        f64::NAN
    };
    let mut press = if perfect { f64::NAN } else { 0.0 };
    for i in 0..n {
        let d = 1.0 - leverage[i];
        if d < 1e-10 {
            press = f64::NAN;
            break;
        }
        press += (resid[i] / d).powi(2);
    }
    let pred_r2 = if sst > 0.0 { 1.0 - press / sst } else { f64::NAN };
    let rmse = mse.sqrt();
    let cv = 100.0 * rmse / mean_y.abs();
    let fmin = fitted.iter().cloned().fold(f64::INFINITY, f64::min);
    let fmax = fitted.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let adeq_precision = (fmax - fmin) / (rank as f64 * mse / n as f64).sqrt();
    let k = rank as f64 + 1.0;
    let nf = n as f64;
    let ll = nf * (sse_floor(sse, y) / nf).ln();
    let aicc = if nf - k - 1.0 > 0.0 { ll + 2.0 * k + 2.0 * k * (k + 1.0) / (nf - k - 1.0) } else { f64::NAN };
    let bic = if df_resid > 0.0 { ll + k * nf.ln() } else { f64::NAN };

    Ok(Fit {
        n,
        rank,
        coef,
        aliased,
        se,
        t,
        p,
        vif,
        xtx_inv,
        fitted,
        resid,
        leverage,
        sse,
        sst,
        df_resid,
        mse,
        r2,
        adj_r2,
        pred_r2,
        press,
        mean_y,
        cv,
        adeq_precision,
        aicc,
        bic,
        anova,
        model_row,
        resid_row,
        lack_of_fit,
        decomp,
        input,
        glm: None,
        mixed: None,
        dispersion: None,
        nonlinear: None,
        gp: None,
    })
}

/// Generalised linear model fit: IRLS on the estimable columns, deviance
/// tests of each term by refitting without it (likelihood ratio, or F with
/// an estimated dispersion), and the null model with the intercept only.
fn fit_glm(input: FitInput) -> Result<Fit, String> {
    use super::glm;
    let fam = input.family.clone();
    fam.check()?;
    let n = input.y.len();
    let pcols = input.layout.ncols();
    let x = &input.x;
    let y = &input.y;
    let m = &input.weights;
    let decomp = LsqDecomp::new(x, ALIAS_TOL);
    let rank = decomp.rank();
    let xs = x.select_cols(&decomp.kept);
    let g = glm::fit(&xs, y, m, &fam, None)?;
    let theta = (fam.distribution == Distribution::NegativeBinomial).then_some(g.theta);
    let df_resid = n as f64 - rank as f64;
    let phi = glm::dispersion(&fam, &g, df_resid);
    let estimated = glm::estimated_dispersion(&fam);
    let mut coef = vec![f64::NAN; pcols];
    let mut aliased = vec![true; pcols];
    let mut se = vec![f64::NAN; pcols];
    let mut t = vec![f64::NAN; pcols];
    let mut p = vec![f64::NAN; pcols];
    for (k, &c) in decomp.kept.iter().enumerate() {
        coef[c] = g.beta[k];
        aliased[c] = false;
        se[c] = (phi * g.cov_unscaled[(k, k)]).sqrt();
        t[c] = coef[c] / se[c];
        p[c] = if estimated { stats::t_two_sided_p(t[c], df_resid) } else { stats::normal_two_sided_p(t[c]) };
    }
    // Variance inflation from the design, as for the normal distribution.
    let mut vif = vec![f64::NAN; pcols];
    let intercept = input.layout.intercept;
    let pred_cols: Vec<usize> = decomp.kept.iter().cloned().filter(|&c| input.layout.columns[c].term.is_some()).collect();
    if !pred_cols.is_empty() && n > 1 {
        let mut xc = x.select_cols(&pred_cols);
        if intercept {
            for j in 0..xc.cols {
                let mn = stats::mean(&xc.col(j));
                for i in 0..xc.rows {
                    xc[(i, j)] -= mn;
                }
            }
        }
        let gm = xc.gram();
        if let Some(gi) = inverse_spd(&gm) {
            for (j, &c) in pred_cols.iter().enumerate() {
                vif[c] = gi[(j, j)] * gm[(j, j)];
            }
        }
    }
    // Deviance of a refit on some columns (theta held for the negative
    // binomial).
    let refit = |cols: &[usize]| -> Option<(f64, usize)> {
        if cols.is_empty() {
            return None;
        }
        let xr = x.select_cols(cols);
        let d = LsqDecomp::new(&xr, ALIAS_TOL);
        let xk = xr.select_cols(&d.kept);
        glm::fit(&xk, y, m, &fam, theta).ok().map(|r| (r.deviance, d.rank()))
    };
    let test = |source: String, dev_r: f64, df: f64, term: Option<usize>| -> AnovaRow {
        let dd = (dev_r - g.deviance).max(0.0);
        let (stat, pv) = if df <= 0.0 {
            (f64::NAN, f64::NAN)
        } else if estimated {
            let f = (dd / df) / (g.deviance / df_resid);
            (f, stats::f_sf(f, df, df_resid))
        } else {
            (dd, stats::chisq_sf(dd, df))
        };
        AnovaRow { den_df: f64::NAN, source, ss: dd, df, ms: if df > 0.0 { dd / df } else { f64::NAN }, f: stat, p: pv, term }
    };
    // Null model: the intercept only.
    let ones = Mat::from_rows(&vec![vec![1.0]; n]);
    let null_dev = glm::fit(&ones, y, m, &fam, theta).map(|r| r.deviance).unwrap_or(f64::NAN);
    let model_row = test("Model".into(), null_dev, rank as f64 - 1.0, None);
    let layout = &input.layout;
    let mut anova = Vec::new();
    for ti in 0..layout.terms.len() {
        let tcols = layout.term_columns(ti);
        let reduced: Vec<usize> = decomp.kept.iter().cloned().filter(|c| !tcols.contains(c)).collect();
        let (dev_r, rank_r) = match refit(&reduced) {
            Some(v) => v,
            None => (null_dev, 1),
        };
        let df = rank as f64 - rank_r as f64;
        anova.push(test(crate::model::terms::term_label_from_layout(layout, ti), dev_r, df, Some(ti)));
    }
    let resid_row = AnovaRow { den_df: f64::NAN, source: "Residual".into(), ss: g.deviance, df: df_resid, ms: phi, f: f64::NAN, p: f64::NAN, term: None };
    let pearson_chi2: f64 = g.pearson.iter().map(|r| r * r).sum();
    let r2 = if null_dev > 0.0 { 1.0 - g.deviance / null_dev } else { f64::NAN };
    let adj_r2 = if null_dev > 0.0 && df_resid > 0.0 { 1.0 - (g.deviance / df_resid) / (null_dev / (n as f64 - 1.0)) } else { f64::NAN };
    let k = glm::parameter_count(&fam, rank);
    let nf = n as f64;
    let aic = -2.0 * g.loglik + 2.0 * k;
    let aicc = if nf - k - 1.0 > 0.0 { aic + 2.0 * k * (k + 1.0) / (nf - k - 1.0) } else { f64::NAN };
    let bic = -2.0 * g.loglik + k * nf.ln();
    // A quasi-likelihood has no likelihood, so no AIC or BIC (as in R).
    let (aicc, bic) = if fam.quasi { (f64::NAN, f64::NAN) } else { (aicc, bic) };
    let mean_y = stats::mean(&input.y_raw);
    Ok(Fit {
        n,
        rank,
        coef,
        aliased,
        se,
        t,
        p,
        vif,
        xtx_inv: g.cov_unscaled.clone(),
        fitted: g.eta.clone(),
        resid: g.dev_resid.clone(),
        leverage: g.leverage.clone(),
        sse: g.deviance,
        sst: null_dev,
        df_resid,
        mse: phi,
        r2,
        adj_r2,
        pred_r2: f64::NAN,
        press: f64::NAN,
        mean_y,
        cv: f64::NAN,
        adeq_precision: f64::NAN,
        aicc,
        bic,
        anova,
        model_row,
        resid_row,
        lack_of_fit: None,
        dispersion: None,
        nonlinear: None,
        gp: None,
        mixed: None,
        glm: Some(GlmInfo {
            family: fam,
            mu: g.mu.clone(),
            pearson: g.pearson.clone(),
            null_deviance: null_dev,
            pearson_chi2,
            loglik: g.loglik,
            theta: g.theta,
            converged: g.converged,
            iterations: g.iterations,
            separated: g.separated,
            estimated,
        }),
        decomp,
        input,
    })
}

/// Variance inflation factors of the estimable predictor columns of `x`,
/// centred when the model has an intercept.
fn vif_of(x: &Mat, kept: &[usize], layout: &ModelLayout) -> Vec<f64> {
    let pcols = layout.ncols();
    let mut vif = vec![f64::NAN; pcols];
    let pred_cols: Vec<usize> = kept.iter().cloned().filter(|&c| layout.columns[c].term.is_some()).collect();
    if pred_cols.is_empty() || x.rows < 2 {
        return vif;
    }
    let mut xc = x.select_cols(&pred_cols);
    if layout.intercept {
        for j in 0..xc.cols {
            let mn = stats::mean(&xc.col(j));
            for i in 0..xc.rows {
                xc[(i, j)] -= mn;
            }
        }
    }
    let gm = xc.gram();
    if let Some(gi) = inverse_spd(&gm) {
        for (j, &c) in pred_cols.iter().enumerate() {
            vif[c] = gi[(j, j)] * gm[(j, j)];
        }
    }
    vif
}

/// Linear mixed model fit: REML variance components of the random
/// intercepts, GLS coefficients with Satterthwaite df, and F tests of the
/// model and of each term (partial, with Satterthwaite denominator df).
fn fit_mixed(input: FitInput) -> Result<Fit, String> {
    let n = input.y.len();
    let pcols = input.layout.ncols();
    let x = &input.x;
    let y = &input.y;
    let decomp = LsqDecomp::new(x, ALIAS_TOL);
    let rank = decomp.rank();
    let xs = x.select_cols(&decomp.kept);
    let m = super::mixed::fit(&xs, y, &input.groups)?;
    let mut coef = vec![f64::NAN; pcols];
    let mut aliased = vec![true; pcols];
    let mut se = vec![f64::NAN; pcols];
    let mut t = vec![f64::NAN; pcols];
    let mut p = vec![f64::NAN; pcols];
    let mut coef_df = vec![f64::NAN; pcols];
    let r = decomp.kept.len();
    let unit = |k: usize| -> Vec<f64> { (0..r).map(|j| if j == k { 1.0 } else { 0.0 }).collect() };
    for (k, &c) in decomp.kept.iter().enumerate() {
        coef[c] = m.beta[k];
        aliased[c] = false;
        se[c] = (m.sigma2 * m.cov_unscaled[(k, k)]).sqrt();
        t[c] = coef[c] / se[c];
        coef_df[c] = m.df(&unit(k), false);
        p[c] = stats::t_two_sided_p(t[c], coef_df[c]);
    }
    let vif = vif_of(x, &decomp.kept, &input.layout);
    let layout = &input.layout;
    let test = |source: String, positions: Vec<usize>, term: Option<usize>| -> AnovaRow {
        let lmat: Vec<Vec<f64>> = positions.iter().map(|&k| unit(k)).collect();
        let (f, q, ddf) = m.f_test(&lmat);
        AnovaRow { source, ss: f64::NAN, df: q, ms: f64::NAN, f, p: if q > 0.0 { stats::f_sf(f, q, ddf) } else { f64::NAN }, term, den_df: ddf }
    };
    let model_cols: Vec<usize> = (0..r).filter(|&k| layout.columns[decomp.kept[k]].term.is_some()).collect();
    let model_row = test("Model".into(), model_cols, None);
    let anova: Vec<AnovaRow> = (0..layout.terms.len())
        .map(|ti| {
            let tcols = layout.term_columns(ti);
            let pos: Vec<usize> = (0..r).filter(|&k| tcols.contains(&decomp.kept[k])).collect();
            test(crate::model::terms::term_label_from_layout(layout, ti), pos, Some(ti))
        })
        .collect();
    let df_resid = n as f64 - rank as f64;
    let sse: f64 = m.resid.iter().map(|e| e * e).sum();
    let resid_row = AnovaRow { source: "Residual".into(), ss: sse, df: df_resid, ms: m.sigma2, f: f64::NAN, p: f64::NAN, term: None, den_df: f64::NAN };
    let mean_y = stats::mean(y);
    let sst: f64 = y.iter().map(|v| (v - mean_y).powi(2)).sum();
    let factors: Vec<(String, usize)> =
        input.group_factors.iter().zip(&input.groups).map(|(&f, g)| (input.layout_factor_name(f), g.iter().copied().max().map(|v| v + 1).unwrap_or(0))).collect();
    let labels = input.group_labels.clone();
    // AICc and BIC from the likelihood at the REML variance ratios: the
    // coefficients, sigma^2 and each variance component off the boundary.
    let k = rank as f64 + 1.0 + m.gammas.iter().filter(|&&g| g > 0.0).count() as f64;
    let nf = n as f64;
    let aicc = if nf - k - 1.0 > 0.0 { m.ml + 2.0 * k + 2.0 * k * (k + 1.0) / (nf - k - 1.0) } else { f64::NAN };
    let bic = m.ml + k * nf.ln();
    Ok(Fit {
        n,
        rank,
        coef,
        aliased,
        se,
        t,
        p,
        vif,
        xtx_inv: m.cov_unscaled.clone(),
        fitted: m.fitted.clone(),
        resid: m.resid.clone(),
        leverage: vec![0.0; n],
        sse,
        sst,
        df_resid,
        mse: m.sigma2,
        r2: f64::NAN,
        adj_r2: f64::NAN,
        pred_r2: f64::NAN,
        press: f64::NAN,
        mean_y,
        cv: 100.0 * m.sigma2.sqrt() / mean_y.abs(),
        adeq_precision: f64::NAN,
        aicc,
        bic,
        anova,
        model_row,
        resid_row,
        lack_of_fit: None,
        glm: None,
        dispersion: None,
        nonlinear: None,
        gp: None,
        mixed: Some(MixedInfo { fit: m, factors, labels, coef_df }),
        decomp,
        input,
    })
}

impl FitInput {
    fn layout_factor_name(&self, f: usize) -> String {
        self.factor_names.get(f).cloned().unwrap_or_default()
    }
}

impl Fit {
    /// Response value of a linear predictor: the inverse link of a GLM, or
    /// the inverse transform.
    pub fn response(&self, eta: f64) -> f64 {
        match &self.glm {
            Some(g) => super::glm::linkinv(g.family.link(), eta),
            None => self.input.transform.inverse(eta),
        }
    }

    pub fn layout(&self) -> &ModelLayout {
        &self.input.layout
    }

    pub fn rmse(&self) -> f64 {
        self.mse.sqrt()
    }

    pub fn kept_coefs(&self) -> Vec<f64> {
        self.decomp.kept.iter().map(|&c| self.coef[c]).collect()
    }

    /// Prediction on the transformed scale with its standard error.
    pub fn predict_row(&self, row: &[f64]) -> (f64, f64) {
        if let Some(nl) = &self.nonlinear {
            return nl.predict(&nl.x_of_row(self.input.factor_names.len(), row));
        }
        if let Some(g) = &self.gp {
            return g.predict(&g.x_of_row(row));
        }
        let xk: Vec<f64> = self.decomp.kept.iter().map(|&c| row[c]).collect();
        let yhat = dot(&xk, &self.kept_coefs());
        let v = self.xtx_inv.quad_form(&xk);
        (yhat, (v.max(0.0) * self.mse).sqrt())
    }

    pub fn predict_point(&self, point: &[Option<Coded>], alpha: f64) -> Option<Prediction> {
        Some(self.predict_row_interval(&self.layout().row(point)?, point, alpha))
    }

    /// Variance of a single run at `point` around its mean on the
    /// transformed scale: the residual variance, for a mixed model a new run
    /// in new groups of every random factor, and with a variance model its
    /// prediction at the point.
    pub fn run_variance_at(&self, point: &[Option<Coded>]) -> f64 {
        if let Some(dm) = &self.dispersion {
            return dm.log_var(point).map_or(f64::NAN, |(lv, _)| lv.exp());
        }
        match &self.mixed {
            Some(mx) => mx.fit.sigma2 * (1.0 + mx.fit.gammas.iter().sum::<f64>()),
            None => self.mse,
        }
    }

    /// Distribution of single runs of a GLM response, None for normal
    /// responses and quasi-likelihood. A binomial run has the median trials
    /// of the data.
    fn glm_model(&self) -> Option<crate::uncertainty::GlmModel> {
        let g = self.glm.as_ref()?;
        if g.family.quasi {
            return None;
        }
        let trials = if g.family.distribution == Distribution::Binomial { stats::median(&self.input.weights).round().max(1.0) } else { 1.0 };
        Some(crate::uncertainty::GlmModel { distribution: g.family.distribution, link: g.family.link(), trials, theta: g.theta, dispersion: self.mse })
    }

    /// Distribution of single runs at `point` around a linear predictor,
    /// for simulation.
    pub fn run_model_at(&self, point: &[Option<Coded>]) -> crate::uncertainty::RunModel {
        use crate::uncertainty::RunModel;
        if self.glm.is_some() {
            return self.glm_model().map_or(RunModel::None, RunModel::Glm);
        }
        RunModel::Normal { sd: self.run_variance_at(point).sqrt(), transform: self.input.transform }
    }

    /// Distribution of the response of a new run with the model row `row`
    /// at `point`.
    pub fn predictive(&self, row: &[f64], point: &[Option<Coded>]) -> crate::uncertainty::Predictive {
        use crate::uncertainty::Predictive;
        let (yt, se) = self.predict_row(row);
        if self.glm.is_some() {
            return self.glm_model().map_or(Predictive::None, |model| Predictive::Glm { eta: yt, se, model });
        }
        let df = match &self.mixed {
            Some(mx) => {
                let xk: Vec<f64> = self.decomp.kept.iter().map(|&c| row[c]).collect();
                mx.fit.df(&xk, true)
            }
            // The variances of a variance model count as known: normal.
            None if self.dispersion.is_some() => f64::INFINITY,
            None => self.df_resid,
        };
        Predictive::T { loc: yt, scale: (se * se + self.run_variance_at(point)).sqrt(), df, transform: self.input.transform }
    }

    /// Prediction at the model row `row` on the scale of the model
    /// (transformed, or the link scale of a GLM) with the half-widths of its
    /// confidence and prediction intervals there (NaN: a GLM has no
    /// prediction interval for a single new run).
    pub fn scale_interval(&self, row: &[f64], point: &[Option<Coded>], alpha: f64) -> (f64, f64, f64) {
        let (yt, se) = self.predict_row(row);
        let q = |df: f64| if df > 0.0 { stats::t_quantile(1.0 - alpha / 2.0, df) } else { f64::NAN };
        if self.dispersion.is_some() {
            // Normal quantiles: the variances count as known.
            let z = stats::normal_quantile(1.0 - alpha / 2.0);
            return (yt, z * se, z * (se * se + self.run_variance_at(point)).sqrt());
        }
        if let Some(mx) = &self.mixed {
            // Satterthwaite df for the mean and for a new run in a new group
            // (its variance adds every variance component).
            let xk: Vec<f64> = self.decomp.kept.iter().map(|&c| row[c]).collect();
            let spi = (se * se + self.run_variance_at(point)).sqrt();
            return (yt, q(mx.fit.df(&xk, false)) * se, q(mx.fit.df(&xk, true)) * spi);
        }
        if let Some(g) = &self.glm {
            let z = if g.estimated { q(self.df_resid) } else { stats::normal_quantile(1.0 - alpha / 2.0) };
            return (yt, z * se, f64::NAN);
        }
        let tq = if self.gp.is_some() { stats::normal_quantile(1.0 - alpha / 2.0) } else { q(self.df_resid) };
        (yt, tq * se, tq * (se * se + self.mse).sqrt())
    }

    /// Interval on the response scale of the interval yt -+ h on the scale
    /// of the model.
    pub fn back_interval(&self, yt: f64, h: f64) -> (f64, f64) {
        if self.glm.is_some() {
            let (a, b) = (self.response(yt - h), self.response(yt + h));
            (a.min(b), a.max(b))
        } else {
            self.input.transform.inverse_interval(yt - h, yt + h)
        }
    }

    /// Prediction with confidence and prediction intervals at the model row
    /// `row`.
    pub fn predict_row_interval(&self, row: &[f64], point: &[Option<Coded>], alpha: f64) -> Prediction {
        let se = self.predict_row(row).1;
        let (yt, hc, hp) = self.scale_interval(row, point, alpha);
        let pi = if hp.is_nan() { (f64::NAN, f64::NAN) } else { self.back_interval(yt, hp) };
        Prediction { y: self.response(yt), y_t: yt, se_fit: se, ci: self.back_interval(yt, hc), pi }
    }

    /// Internally studentised residuals.
    pub fn studentized(&self) -> Vec<f64> {
        if let Some(dm) = &self.dispersion {
            // Standardised by the variance of each run.
            return self
                .resid
                .iter()
                .zip(&self.leverage)
                .zip(&dm.phi)
                .map(|((e, h), phi)| if *h < 1.0 - 1e-10 { e / (phi * (1.0 - h)).sqrt() } else { f64::NAN })
                .collect();
        }
        let s = self.rmse();
        self.resid
            .iter()
            .zip(&self.leverage)
            .map(|(e, h)| if *h < 1.0 - 1e-10 { e / (s * (1.0 - h).sqrt()) } else { f64::NAN })
            .collect()
    }

    /// Externally studentised residuals. For a GLM, R's likelihood
    /// residuals (`rstudent.glm`), divided by the root of the dispersion
    /// when it is estimated.
    pub fn ext_studentized(&self) -> Vec<f64> {
        if let Some(g) = &self.gp {
            // Leave-one-out errors over their standard deviations.
            return self.resid.iter().zip(&g.loo_sd).map(|(e, s)| e / s).collect();
        }
        if self.dispersion.is_some() {
            return self.studentized();
        }
        if self.mixed.is_some() {
            // Conditional (subplot) residuals over the residual standard
            // deviation.
            let s = self.mse.sqrt();
            return self.resid.iter().map(|e| e / s).collect();
        }
        if let Some(g) = &self.glm {
            let s = if g.estimated { self.mse.sqrt() } else { 1.0 };
            return self
                .resid
                .iter()
                .zip(&g.pearson)
                .zip(&self.leverage)
                .map(|((d, r), h)| if *h < 1.0 - 1e-10 { d.signum() * (d * d + h * r * r / (1.0 - h)).sqrt() / s } else { f64::NAN })
                .collect();
        }
        let df = self.df_resid;
        self.studentized()
            .into_iter()
            .map(|r| {
                let d = df - r * r;
                if df > 1.0 && d > 0.0 { r * ((df - 1.0) / d).sqrt() } else { f64::NAN }
            })
            .collect()
    }

    pub fn cooks_distance(&self) -> Vec<f64> {
        let p = self.rank as f64;
        if self.mixed.is_some() || self.gp.is_some() {
            return vec![f64::NAN; self.n];
        }
        if let Some(g) = &self.glm {
            // R's cooks.distance.glm, from the Pearson residuals.
            return g.pearson.iter().zip(&self.leverage).map(|(r, h)| (r / (1.0 - h)).powi(2) * h / (self.mse * p)).collect();
        }
        self.studentized()
            .into_iter()
            .zip(&self.leverage)
            .map(|(r, h)| r * r * h / (p * (1.0 - h)))
            .collect()
    }

    /// Leave-one-out predictions on the original scale.
    pub fn loo_predictions(&self) -> Vec<f64> {
        if self.glm.is_some() || self.mixed.is_some() || self.dispersion.is_some() {
            return vec![f64::NAN; self.n];
        }
        let tr = self.input.transform;
        self.input
            .y
            .iter()
            .zip(&self.resid)
            .zip(&self.leverage)
            .map(|((y, e), h)| if *h < 1.0 - 1e-10 { tr.inverse(y - e / (1.0 - h)) } else { f64::NAN })
            .collect()
    }

    /// PRESS-based predicted R^2 on the original (untransformed) scale.
    pub fn pred_r2_original(&self) -> f64 {
        let loo = self.loo_predictions();
        let yr = &self.input.y_raw;
        let m = stats::mean(yr);
        let sst: f64 = yr.iter().map(|v| (v - m).powi(2)).sum();
        let press: f64 = yr.iter().zip(&loo).map(|(a, b)| (a - b).powi(2)).sum();
        if sst > 0.0 && press.is_finite() { 1.0 - press / sst } else { f64::NAN }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::terms::{Preset, preset_terms};
    use crate::project::*;

    pub fn two_factor_project() -> Project {
        let mut p = Project::default();
        for (s, n) in [("A", "Temp"), ("B", "Time")] {
            let id = p.new_id();
            p.factors.push(Factor {
                id,
                symbol: s.into(),
                name: n.into(),
                units: String::new(),
                kind: FactorKind::Continuous { low: -1.0, high: 1.0 },
                role: Role::Controlled,
                condition: None,
                hard_to_change: false,
            });
        }
        let rid = p.new_id();
        p.responses.push(Response {
            id: rid,
            name: "Y".into(),
            units: String::new(),
            goal: Goal::None,
            lower: None,
            target: None,
            upper: None,
            weight: 1.0,
            importance: 3.0,
            formula: String::new(),
        });
        let pts = [
            (-1.0, -1.0, 28.0),
            (1.0, -1.0, 36.0),
            (-1.0, 1.0, 18.0),
            (1.0, 1.0, 31.0),
            (-1.0, -1.0, 25.0),
            (1.0, -1.0, 32.0),
            (-1.0, 1.0, 19.0),
            (1.0, 1.0, 30.0),
            (-1.0, -1.0, 27.0),
            (1.0, -1.0, 32.0),
            (-1.0, 1.0, 23.0),
            (1.0, 1.0, 29.0),
        ];
        for (i, (a, b, y)) in pts.iter().enumerate() {
            let id = p.new_id();
            let mut run = Run {
                id,
                std_order: i as u32 + 1,
                run_order: i as u32 + 1,
                point_type: String::new(),
                status: RunStatus::Done,
                settings: Default::default(),
                responses: Default::default(),
                note: String::new(),
            };
            run.settings.insert(p.factors[0].id, Value::Num(*a));
            run.settings.insert(p.factors[1].id, Value::Num(*b));
            run.responses.insert(rid, *y);
            p.runs.push(run);
        }
        p
    }

    #[test]
    fn montgomery_two_squared() {
        // Montgomery, Design and Analysis of Experiments, Example 6.1.
        let p = two_factor_project();
        let terms = preset_terms(&p, Preset::Interactions, false);
        let inp = gather(&p, p.responses[0].id, &terms, Transform::None);
        let f = fit(inp).unwrap();
        assert!((f.coef[0] - 27.5).abs() < 1e-9);
        assert!((f.coef[1] - 25.0 / 6.0).abs() < 1e-9);
        assert!((f.coef[2] - (-15.0 / 6.0)).abs() < 1e-9);
        assert!((f.coef[3] - 5.0 / 6.0).abs() < 1e-9);
        assert!((f.anova[0].ss - 208.333333333).abs() < 1e-6);
        assert!((f.anova[1].ss - 75.0).abs() < 1e-6);
        assert!((f.anova[2].ss - 8.333333333).abs() < 1e-6);
        assert!((f.sse - 31.333333333).abs() < 1e-6);
        assert!((f.anova[0].f - 53.1914893617).abs() < 1e-6);
    }
}
