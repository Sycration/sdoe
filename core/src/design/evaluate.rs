//! Design evaluation: efficiencies, prediction variance, correlations,
//! variance inflation, power (see `power`) and replication.

use super::optimal::Region;
use super::power::{TermPower, term_powers};
use super::{designed, env_factors};
use crate::linalg::{LsqDecomp, Mat, inverse_spd};
use crate::model::fit::ALIAS_TOL;
use crate::model::terms::{ColPart, ModelLayout, Term};
use crate::project::{Coded, Project, Role};
use crate::rng::Rng;
use crate::stats;

/// Settings of the power and precision results of an evaluation.
#[derive(Clone, Copy, Debug)]
pub struct EvalOptions {
    /// Effect size to detect, in units of the error standard deviation.
    pub snr: f64,
    /// Significance level of the tests.
    pub alpha: f64,
    /// Target power for the detectable effect and the sample size.
    pub target: f64,
    /// Target half-width of the confidence interval of a predicted mean, in
    /// units of the error standard deviation.
    pub half_width: Option<f64>,
    /// Target fraction of the design space for the half-width.
    pub fds_target: f64,
    /// Distribution of the response for power: None for the normal
    /// distribution. With a GLM, `snr` and `half_width` are on the link
    /// scale.
    pub glm: Option<GlmPower>,
    /// Ratio of the whole-plot variance to the residual variance assumed for
    /// split-plot runs.
    pub ratio: f64,
}

/// Response distribution assumed for power: the model information is that
/// of the least-squares design times the working weight at the baseline
/// mean, the same for every run (effects small compared with the baseline).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlmPower {
    pub distribution: crate::project::Distribution,
    pub link: crate::project::Link,
    /// Baseline mean: a probability for the binomial, a mean count or value
    /// otherwise.
    pub baseline: f64,
    /// Binomial: trials per run.
    pub trials: f64,
    /// Negative binomial: shape theta.
    pub theta: f64,
    /// Gamma: coefficient of variation (the dispersion is its square).
    pub cv: f64,
}

impl GlmPower {
    /// Working weight of one run at the baseline mean.
    pub fn weight(&self) -> f64 {
        use crate::project::Distribution as D;
        let mu = self.baseline;
        let eta = crate::model::glm::linkfun(self.link, mu);
        let h = 1e-6 * eta.abs().max(1.0);
        let me = (crate::model::glm::linkinv(self.link, eta + h) - crate::model::glm::linkinv(self.link, eta - h)) / (2.0 * h);
        match self.distribution {
            D::Binomial => self.trials * me * me / (mu * (1.0 - mu)),
            D::Poisson => me * me / mu,
            D::NegativeBinomial => me * me / (mu + mu * mu / self.theta),
            D::Gamma => me * me / (self.cv * self.cv * mu * mu),
            D::Normal => 1.0,
        }
    }

    /// Tests use the chi-square distribution (fixed dispersion), not F.
    pub fn chi_square(&self) -> bool {
        self.distribution != crate::project::Distribution::Gamma
    }
}

impl Default for EvalOptions {
    fn default() -> Self {
        EvalOptions { snr: 2.0, alpha: 0.05, target: 0.8, half_width: None, fds_target: 0.8, glm: None, ratio: 1.0 }
    }
}

#[derive(Clone, Debug)]
pub struct Evaluation {
    pub n: usize,
    pub p: usize,
    pub rank: usize,
    pub labels: Vec<String>,
    pub aliased: Vec<String>,
    pub d_eff: f64,
    pub a_value: f64,
    pub i_value: f64,
    pub g_eff: f64,
    /// Standard error of each kept coefficient in units of sigma.
    pub se_unit: Vec<f64>,
    pub vif: Vec<f64>,
    /// Labels of the kept columns (aligned with se_unit and vif).
    pub kept_labels: Vec<String>,
    /// Power and detectable effect of each tested term.
    pub term_power: Vec<TermPower>,
    /// Degrees of freedom from replicated runs, and the rest of the residual
    /// degrees of freedom (lack of fit).
    pub pure_error_df: f64,
    pub lack_of_fit_df: f64,
    /// Fraction of the design space where the confidence interval of the
    /// predicted mean is at most the target half-width, and the scaled
    /// prediction variance at that half-width; NaN without a target.
    pub fds_fraction: f64,
    pub spv_limit: f64,
    /// Correlation matrix of the non-intercept model columns.
    pub corr_labels: Vec<String>,
    pub corr: Mat,
    /// Sorted scaled prediction variance samples (N x'(X'X)^-1 x).
    pub fds: Vec<f64>,
    pub warnings: Vec<String>,
    pub df_resid: f64,
    /// Split-plot runs: the number of whole plots and the whole-plot and
    /// subplot error df.
    pub split: Option<(usize, f64, f64)>,
}

/// Evaluates a set of runs (coded points) for a model.
pub fn evaluate(p: &Project, points: &[Vec<Option<Coded>>], terms: &[Term], o: &EvalOptions) -> Result<Evaluation, String> {
    evaluate_grouped(p, points, None, terms, o)
}

/// Whole-plot and subplot error df of split-plot runs by containment:
/// columns constant within every whole plot are whole-plot columns. Returns
/// the number of whole plots, the df, and which kept columns are at the
/// whole-plot level.
pub fn split_df(x: &Mat, kept: &[usize], groups: &[usize]) -> (usize, f64, f64, Vec<bool>) {
    let nw = groups.iter().copied().max().map(|m| m + 1).unwrap_or(0);
    let wp: Vec<bool> = kept
        .iter()
        .map(|&c| {
            let mut first: Vec<Option<f64>> = vec![None; nw];
            (0..x.rows).all(|i| match first[groups[i]] {
                None => {
                    first[groups[i]] = Some(x[(i, c)]);
                    true
                }
                Some(v) => (v - x[(i, c)]).abs() < 1e-9,
            })
        })
        .collect();
    let nwc = wp.iter().filter(|&&b| b).count();
    let df_w = nw as f64 - nwc as f64;
    let df_s = x.rows as f64 - nw as f64 - (kept.len() - nwc) as f64;
    (nw, df_w, df_s, wp)
}

/// Evaluates runs that may be grouped in whole plots (`groups`: the whole
/// plot of each point, or None): the information matrix is then
/// X' (I + ratio Z Z')^-1 X, in units of the residual variance, and the
/// power of whole-plot terms uses the whole-plot error df.
pub fn evaluate_grouped(p: &Project, points: &[Vec<Option<Coded>>], groups: Option<&[usize]>, terms: &[Term], o: &EvalOptions) -> Result<Evaluation, String> {
    let layout = ModelLayout::new(p, terms);
    let mut kept_groups: Vec<usize> = Vec::new();
    let counted: Vec<(&Vec<Option<Coded>>, Vec<f64>)> = points
        .iter()
        .enumerate()
        .filter_map(|(i, pt)| {
            let r = layout.row(pt)?;
            if let Some(g) = groups {
                kept_groups.push(g[i]);
            }
            Some((pt, r))
        })
        .collect();
    let groups: Option<Vec<usize>> = groups.map(|_| crate::model::mixed::group_indices(&kept_groups.iter().map(|&g| g as i64).collect::<Vec<_>>()));
    let groups = groups.filter(|g| {
        let ng = g.iter().copied().max().map(|m| m + 1).unwrap_or(0);
        ng >= 2 && ng < g.len()
    });
    let rows: Vec<Vec<f64>> = counted.iter().map(|(_, r)| r.clone()).collect();
    let n = rows.len();
    let pc = layout.ncols();
    let mut warnings = Vec::new();
    if n < points.len() {
        warnings.push(format!("{} runs lack values for model factors and are not counted.", points.len() - n));
    }
    if n == 0 {
        return Err("no runs with values for all model factors".into());
    }
    warnings.extend(range_warnings(p, points));
    let x = Mat::from_rows(&rows);
    // Whitened columns for split-plot runs: least squares on them gives the
    // GLS information.
    let xw = match &groups {
        Some(g) => {
            let y = vec![0.0; n];
            crate::model::mixed::whiten(&x, &y, std::slice::from_ref(g), &[o.ratio]).ok_or("the whole-plot covariance is singular")?.0
        }
        None => x.clone(),
    };
    let d = LsqDecomp::new(&xw, ALIAS_TOL);
    let aliased: Vec<String> = d.dropped.iter().map(|&c| layout.columns[c].label.clone()).collect();
    if !aliased.is_empty() {
        warnings.push(format!("Not estimable (aliased): {}.", aliased.join(", ")));
    }
    let xk = x.select_cols(&d.kept);
    let g = xw.select_cols(&d.kept).gram();
    let r = d.rank();
    let ginv = inverse_spd(&g).unwrap_or_else(|| d.xtx_inverse());
    let logdet: f64 = (0..r).map(|i| d.r[(i, i)].abs().ln()).sum::<f64>() * 2.0;
    let d_eff = if r == pc { 100.0 * (logdet / pc as f64).exp() / n as f64 } else { 0.0 };
    warnings.extend(super::mixture_d_eff_note(p, terms));
    // The trace and the standard errors of a rank-deficient design cover only
    // the estimable sub-model, which is not comparable to the full model, so A
    // is left blank; the standard errors are labelled by the kept columns.
    let a_value = if r == pc { ginv.trace() } else { f64::NAN };
    if r < pc {
        warnings.push("A is blank and the standard errors are those of the estimable terms only (the aliased terms are left out).".into());
    }
    let kept_labels: Vec<String> = d.kept.iter().map(|&c| layout.columns[c].label.clone()).collect();
    let se_unit: Vec<f64> = (0..r).map(|i| ginv[(i, i)].sqrt()).collect();
    let mut df_resid = n as f64 - r as f64;
    let split = groups.as_ref().map(|g| split_df(&x, &d.kept, g));
    let term_power = match &split {
        Some((_, df_w, df_s, wp)) => {
            let kept = d.kept.clone();
            let wp = wp.clone();
            let (df_w, df_s) = (*df_w, *df_s);
            let df_of = move |cols: &[usize]| if cols.iter().all(|c| kept.iter().position(|k| k == c).is_some_and(|i| wp[i])) { df_w } else { df_s };
            super::power::term_powers_by(&layout, &d.kept, &ginv, &df_of, o)
        }
        None => term_powers(&layout, &d.kept, &ginv, df_resid, o),
    };
    if let Some((_, df_w, df_s, _)) = &split {
        df_resid = *df_s;
        if *df_w <= 0.0 {
            warnings.push("No whole-plot error df: the whole-plot terms cannot be tested; add whole plots.".into());
        }
    }

    // Replicated runs: equal settings of every factor, as for the lack-of-fit
    // test of the analysis.
    let conds = crate::condition::coded_conditions(p);
    let mut groups: std::collections::HashSet<Vec<i64>> = std::collections::HashSet::new();
    for (pt, _) in &counted {
        groups.insert(crate::model::fit::point_key(pt, &crate::condition::activity(&conds, pt)));
    }
    let pure_error_df = (n - groups.len()) as f64;
    let lack_of_fit_df = df_resid - pure_error_df;
    if df_resid > 0.0 && split.is_none() {
        if pure_error_df == 0.0 {
            warnings.push("No replicated runs: the error estimate comes from the residual alone, which contains any lack of fit, and lack of fit cannot be tested.".into());
        } else if lack_of_fit_df > 0.0 && pure_error_df < 4.0 {
            warnings.push(format!(
                "Only {} pure-error df from replicated runs: a lack-of-fit test has little power.",
                pure_error_df
            ));
        }
    }

    // Variance inflation from centred columns.
    let pred: Vec<usize> = (0..r).filter(|&i| layout.columns[d.kept[i]].term.is_some()).collect();
    let mut vif = vec![f64::NAN; r];
    let mut corr_labels = Vec::new();
    let mut corr = Mat::zeros(0, 0);
    if !pred.is_empty() {
        let mut xc = xk.select_cols(&pred);
        if layout.intercept {
            for j in 0..xc.cols {
                let m = stats::mean(&xc.col(j));
                for i in 0..xc.rows {
                    xc[(i, j)] -= m;
                }
            }
        }
        let gc = xc.gram();
        if let Some(gi) = inverse_spd(&gc) {
            for (j, &i) in pred.iter().enumerate() {
                vif[i] = gi[(j, j)] * gc[(j, j)];
            }
        }
        // Correlations among all non-intercept columns (including aliased).
        let cols: Vec<usize> = (0..pc).filter(|&c| layout.columns[c].term.is_some()).collect();
        corr_labels = cols.iter().map(|&c| layout.columns[c].label.clone()).collect();
        corr = Mat::zeros(cols.len(), cols.len());
        let colv: Vec<Vec<f64>> = cols.iter().map(|&c| x.col(c)).collect();
        for i in 0..cols.len() {
            for j in 0..cols.len() {
                corr[(i, j)] = if i == j { 1.0 } else { stats::correlation(&colv[i], &colv[j]) };
            }
        }
        // Confounding warnings, with emphasis on environmental covariates.
        let env_col = |c: usize| {
            layout.columns[c].parts.iter().any(|part| {
                let f = match part {
                    ColPart::Num { factor, .. } | ColPart::Cat { factor, .. } => *factor,
                };
                p.factors[f].role == Role::Environmental
            })
        };
        for i in 0..cols.len() {
            for j in i + 1..cols.len() {
                let rij = corr[(i, j)];
                let envi = env_col(cols[i]) || env_col(cols[j]);
                if (envi && rij.abs() > 0.5) || rij.abs() > 0.9 {
                    warnings.push(format!(
                        "{} and {} are correlated (r = {}){}.",
                        corr_labels[i],
                        corr_labels[j],
                        crate::format::num(rij, 2),
                        if envi { "; the environmental effect is partly confounded with the factor effect" } else { "" }
                    ));
                }
            }
        }
    }

    // Prediction variance over the region.
    let mut fds = Vec::new();
    let mut i_value = f64::NAN;
    let mut g_eff = f64::NAN;
    if r == pc {
        let region = Region::new(p, &designed(p), 11);
        let env = env_factors(p);
        let mut rng = Rng::new(42);
        let mut base = vec![None; p.factors.len()];
        let used = layout.factors_used();
        let mut sampled: Vec<(f64, Vec<Option<Coded>>)> = Vec::new();
        // With constraints, points outside the feasible region are drawn
        // again, so the samples cover the feasible region uniformly.
        let mut attempts = 0;
        while sampled.len() < 2000 && attempts < 200_000 {
            attempts += 1;
            if region.cons.is_empty() && attempts > 2000 {
                break;
            }
            let mut pt = region.random_point(&mut rng, &base);
            for (f, fac) in p.factors.iter().enumerate() {
                if !used.contains(&f) {
                    continue;
                }
                if env.contains(&f) || fac.role == Role::Block {
                    pt[f] = Some(if fac.is_categorical() {
                        Coded::Level(rng.below(fac.level_count().max(1)))
                    } else {
                        Coded::Num(rng.uniform() * 2.0 - 1.0)
                    });
                }
                if matches!(fac.kind, crate::project::FactorKind::Continuous { .. }) && region.grid[f].len() > 0 {
                    pt[f] = Some(Coded::Num(rng.uniform() * 2.0 - 1.0));
                }
            }
            if !region.feasible(&pt) {
                base = vec![None; p.factors.len()];
                continue;
            }
            if let Some(row) = layout.row(&pt) {
                let v = n as f64 * ginv.quad_form(&row);
                fds.push(v);
                sampled.push((v, pt));
            }
            base = vec![None; p.factors.len()];
        }
        // Coordinate values searched for the maximum prediction variance:
        // the region grid (with the range ends) for designed factors, -1/0/1
        // or the levels for environmental and block factors.
        let mut coords: Vec<Vec<Coded>> = vec![Vec::new(); p.factors.len()];
        for (f, fac) in p.factors.iter().enumerate() {
            if !used.contains(&f) || fac.is_mixture() {
                continue;
            }
            coords[f] = if !region.grid[f].is_empty() {
                region.grid[f].clone()
            } else if env.contains(&f) || fac.role == Role::Block {
                if fac.is_categorical() {
                    (0..fac.level_count().max(1)).map(Coded::Level).collect()
                } else {
                    vec![Coded::Num(-1.0), Coded::Num(0.0), Coded::Num(1.0)]
                }
            } else {
                Vec::new()
            };
        }
        fds.sort_by(|a, b| a.total_cmp(b));
        if !fds.is_empty() {
            i_value = stats::mean(&fds) / n as f64;
            let maxv = max_prediction_variance(&layout, &ginv, n, &coords, &region, sampled);
            g_eff = 100.0 * pc as f64 / maxv;
        }
    }
    if df_resid <= 0.0 {
        warnings.push("No residual degrees of freedom: the design cannot estimate error for this model.".into());
    }
    // Precision: the half-width t(1 - alpha/2, df) sigma sqrt(x'M^-1 x) is at
    // most d where the scaled prediction variance n x'M^-1 x is at most
    // n (d / t)^2.
    // A GLM: half-width on the link scale, variance x'M^-1 x / w, and the
    // normal quantile with a fixed dispersion.
    let (w, chi2) = o.glm.map(|g| (g.weight(), g.chi_square())).unwrap_or((1.0, false));
    let (fds_fraction, spv_limit) = match o.half_width {
        Some(hw) if (df_resid > 0.0 || chi2) && !fds.is_empty() => {
            let t = if chi2 { stats::normal_quantile(1.0 - o.alpha / 2.0) } else { stats::t_quantile(1.0 - o.alpha / 2.0, df_resid) };
            let limit = n as f64 * w * (hw / t).powi(2);
            (fds.iter().filter(|&&v| v <= limit).count() as f64 / fds.len() as f64, limit)
        }
        _ => (f64::NAN, f64::NAN),
    };
    Ok(Evaluation {
        n,
        p: pc,
        rank: r,
        labels: layout.columns.iter().map(|c| c.label.clone()).collect(),
        aliased,
        d_eff,
        a_value,
        i_value,
        g_eff,
        se_unit,
        vif,
        kept_labels,
        term_power,
        pure_error_df,
        lack_of_fit_df,
        fds_fraction,
        spv_limit,
        corr_labels,
        corr,
        fds,
        warnings,
        df_resid,
        split: split.map(|(nw, a, b, _)| (nw, a, b)),
    })
}

/// Warnings for runs outside the factor ranges or the mixture bounds. The
/// efficiencies assume the coded ranges of the factors, so values outside
/// them (for example D-efficiency above 100 %) are not meaningful.
fn range_warnings(p: &Project, points: &[Vec<Option<Coded>>]) -> Vec<String> {
    const EPS: f64 = 1e-9;
    let mc = p.mixture_coding();
    let mut outside: Vec<usize> = Vec::new();
    let mut mix_bad: Vec<usize> = Vec::new();
    for (i, pt) in points.iter().enumerate() {
        let mut mix_sum = 0.0;
        let mut mix_n = 0;
        let mut mix_out = false;
        let mut out = false;
        for (f, fac) in p.factors.iter().enumerate() {
            let Some(Some(Coded::Num(x))) = pt.get(f) else { continue };
            match fac.kind {
                crate::project::FactorKind::Mixture { low, high } => {
                    let top = (high - low) / mc.span();
                    mix_sum += x;
                    mix_n += 1;
                    if *x < -EPS || *x > top + EPS {
                        mix_out = true;
                    }
                }
                _ => {
                    if x.abs() > 1.0 + EPS {
                        out = true;
                    }
                }
            }
        }
        if out {
            outside.push(i + 1);
        }
        let mix_count = p.factors.iter().filter(|f| f.is_mixture()).count();
        if mix_out || (mix_n == mix_count && mix_n > 0 && (mix_sum - 1.0).abs() > 1e-6) {
            mix_bad.push(i + 1);
        }
    }
    let list = |v: &[usize]| {
        let mut s: Vec<String> = v.iter().take(8).map(|i| i.to_string()).collect();
        if v.len() > 8 {
            s.push("...".into());
        }
        s.join(", ")
    };
    let mut w = Vec::new();
    if !outside.is_empty() {
        w.push(format!(
            "Runs outside the factor ranges (row {}): the efficiencies assume the coded range -1 to 1 and are not reliable.",
            list(&outside)
        ));
    }
    if !mix_bad.is_empty() {
        w.push(format!(
            "Runs that violate the mixture bounds or total (row {}): the efficiencies are not reliable.",
            list(&mix_bad)
        ));
    }
    let cc = crate::constraint::CodedConstraints::new(p);
    if !cc.is_empty() {
        let broken: Vec<usize> = points.iter().enumerate().filter(|(_, pt)| !cc.feasible(pt)).map(|(i, _)| i + 1).collect();
        if !broken.is_empty() {
            w.push(format!(
                "Runs that break the constraints (row {}): the prediction variance covers the constrained region only.",
                list(&broken)
            ));
        }
    }
    w
}

/// Maximum scaled prediction variance n x'(X'X)^-1 x over the region: the
/// largest of the sampled points and of the vertices of the numeric
/// coordinates, refined by coordinate ascent over the coordinate values (and
/// the mixture candidate blends) from the best points.
fn max_prediction_variance(
    layout: &ModelLayout,
    ginv: &Mat,
    n: usize,
    coords: &[Vec<Coded>],
    region: &Region,
    mut starts: Vec<(f64, Vec<Option<Coded>>)>,
) -> f64 {
    let score = |pt: &[Option<Coded>]| if region.feasible(pt) { layout.row(pt).map(|row| n as f64 * ginv.quad_form(&row)) } else { None };
    starts.sort_by(|a, b| b.0.total_cmp(&a.0));
    let Some(template) = starts.first().map(|s| s.1.clone()) else { return f64::NAN };
    let numeric: Vec<usize> = (0..coords.len()).filter(|&f| coords[f].len() > 1 && matches!(coords[f][0], Coded::Num(_))).collect();
    if numeric.len() <= 12 {
        for mask in 0u32..(1u32 << numeric.len()) {
            let mut pt = template.clone();
            for (bit, &f) in numeric.iter().enumerate() {
                let c = &coords[f];
                pt[f] = Some(if (mask >> bit) & 1 == 1 { c[c.len() - 1] } else { c[0] });
            }
            if let Some(v) = score(&pt) {
                starts.push((v, pt));
            }
        }
        starts.sort_by(|a, b| b.0.total_cmp(&a.0));
    }
    let mix_cands = region.joint_candidates();
    let mut best = starts.first().map(|s| s.0).unwrap_or(f64::NAN);
    for (mut cur, mut pt) in starts.into_iter().take(10) {
        for _ in 0..20 {
            let mut improved = false;
            for (f, cs) in coords.iter().enumerate() {
                for &c in cs {
                    let old = pt[f];
                    pt[f] = Some(c);
                    match score(&pt) {
                        Some(v) if v > cur + 1e-12 => {
                            cur = v;
                            improved = true;
                        }
                        _ => pt[f] = old,
                    }
                }
            }
            for z in &mix_cands {
                let old: Vec<Option<Coded>> = region.joint.iter().map(|&f| pt[f]).collect();
                region.set_joint(&mut pt, z);
                match score(&pt) {
                    Some(v) if v > cur + 1e-12 => {
                        cur = v;
                        improved = true;
                    }
                    _ => {
                        for (k, &f) in region.joint.iter().enumerate() {
                            pt[f] = old[k];
                        }
                    }
                }
            }
            if !improved {
                break;
            }
        }
        best = best.max(cur);
    }
    best
}
