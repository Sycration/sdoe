//! Validation of fitted models: k-fold and leave-one-out cross-validation,
//! and the prediction of validation and test runs, on the response scale.
//!
//! A fold is refitted on a copy of the project in which the runs of the
//! fold are excluded, so that the refit selects runs, codes factors and
//! fits distributions and random effects exactly as the fit itself.

use super::fit::{Fit, FitInput, fit, gather};
use super::terms::Term;
use crate::project::{Project, RunStatus, Transform};
use crate::rng::Rng;

/// Number of folds of k-fold cross-validation.
pub const FOLDS: usize = 5;

/// Seed of the random assignment of runs (or groups) to folds.
const FOLD_SEED: u64 = 20_261_201;

/// Errors of predictions of runs that the model did not see.
#[derive(Clone, Copy, Debug)]
pub struct Score {
    /// Root mean squared error on the response scale.
    pub rmse: f64,
    /// 1 - SSE / SST, with SST about the mean of the predicted runs.
    pub r2: f64,
    /// Runs predicted.
    pub n: usize,
}

fn score(obs: &[f64], pred: &[f64]) -> Option<Score> {
    let pairs: Vec<(f64, f64)> = obs.iter().zip(pred).filter(|(a, b)| a.is_finite() && b.is_finite()).map(|(a, b)| (*a, *b)).collect();
    if pairs.is_empty() || pairs.len() < obs.len() {
        return None;
    }
    let n = pairs.len() as f64;
    let sse: f64 = pairs.iter().map(|(a, b)| (a - b).powi(2)).sum();
    let mean = pairs.iter().map(|p| p.0).sum::<f64>() / n;
    let sst: f64 = pairs.iter().map(|p| (p.0 - mean).powi(2)).sum();
    Some(Score { rmse: (sse / n).sqrt(), r2: if sst > 0.0 { 1.0 - sse / sst } else { f64::NAN }, n: pairs.len() })
}

/// Units that cross-validation leaves out together, per fitted row: the
/// rows themselves, or with random factors the groups of the factor with
/// the most groups (whole plots): a left-out run whose group stays in the
/// fit would be predicted with the help of its group.
pub fn units(input: &FitInput) -> (Vec<usize>, usize) {
    match input.groups.iter().max_by_key(|g| g.iter().copied().max().map_or(0, |m| m + 1)) {
        Some(g) => (g.clone(), g.iter().copied().max().map_or(0, |m| m + 1)),
        None => ((0..input.y.len()).collect(), input.y.len()),
    }
}

/// Fold of each fitted row for k-fold cross-validation (0-based): the units
/// in a random order of a fixed seed, dealt to the folds in turn. With
/// fewer units than folds, each unit is a fold. None with fewer than 3
/// units.
pub fn kfold(input: &FitInput, k: usize) -> Option<Vec<usize>> {
    let (unit, nu) = units(input);
    if nu < 3 {
        return None;
    }
    let k = k.min(nu);
    let mut order: Vec<usize> = (0..nu).collect();
    Rng::new(FOLD_SEED).shuffle(&mut order);
    let mut fold_of = vec![0; nu];
    for (pos, &u) in order.iter().enumerate() {
        fold_of[u] = pos % k;
    }
    Some(unit.iter().map(|&u| fold_of[u]).collect())
}

/// Folds of leave-one-out cross-validation: one per unit.
pub fn loo_folds(input: &FitInput) -> Option<Vec<usize>> {
    let (unit, nu) = units(input);
    (nu >= 3).then_some(unit)
}

/// Prediction of run `ri` of `p` on the response scale.
pub fn predict_run(p: &Project, f: &Fit, ri: usize) -> f64 {
    f.layout().row(&p.coded_run(&p.runs[ri])).map_or(f64::NAN, |row| f.response(f.predict_row(&row).0))
}

/// Cross-validated score of the model: each fold is predicted by a fit to
/// the other folds. None when a fold's fit fails or cannot estimate every
/// coefficient that the full fit estimates.
pub fn cross_validate(p: &Project, rid: u64, terms: &[Term], tr: Transform, full: &Fit, folds: &[usize]) -> Option<Score> {
    let rows = &full.input.rows;
    let obs = &full.input.y_raw;
    let nf = folds.iter().copied().max()? + 1;
    let mut pred = vec![f64::NAN; rows.len()];
    // Leave-one-out of a linear model without random factors: the closed
    // form from the leverages.
    if nf == rows.len() && full.glm.is_none() && full.mixed.is_none() && full.dispersion.is_none() {
        pred = full.loo_predictions();
    } else {
        let mut q = p.clone();
        for fold in 0..nf {
            let out: Vec<usize> = (0..rows.len()).filter(|&j| folds[j] == fold).collect();
            for &j in &out {
                q.runs[rows[j]].status = RunStatus::Excluded;
            }
            // A fold whose fit cannot estimate every coefficient of the
            // full fit has no defined prediction: no score.
            let f = fit(gather(&q, rid, terms, tr)).ok().filter(|f| f.decomp.kept.len() >= full.decomp.kept.len())?;
            for &j in &out {
                pred[j] = predict_run(&q, &f, rows[j]);
            }
            for &j in &out {
                q.runs[rows[j]].status = p.runs[rows[j]].status;
            }
        }
    }
    // R² of cross-validation is about the mean of all fitted runs (as
    // predicted R²).
    let mut s = score(obs, &pred)?;
    let mean = obs.iter().sum::<f64>() / obs.len() as f64;
    let sst: f64 = obs.iter().map(|v| (v - mean).powi(2)).sum();
    s.r2 = if sst > 0.0 { 1.0 - s.rmse * s.rmse * obs.len() as f64 / sst } else { f64::NAN };
    Some(s)
}

/// Runs with status `status` (validation or test) as the fit would use
/// them: their indices and modelled responses (proportions for a binomial
/// response).
pub fn held_out_runs(p: &Project, rid: u64, terms: &[Term], tr: Transform, status: RunStatus) -> (Vec<usize>, Vec<f64>) {
    if !p.runs.iter().any(|r| r.status == status) {
        return (vec![], vec![]);
    }
    let mut q = p.clone();
    for r in q.runs.iter_mut() {
        r.status = if r.status == status { RunStatus::Done } else { RunStatus::Excluded };
    }
    let inp = gather(&q, rid, terms, tr);
    (inp.rows, inp.y_raw)
}

/// Score of the fit on the validation or test runs.
pub fn held_out(p: &Project, rid: u64, terms: &[Term], tr: Transform, full: &Fit, status: RunStatus) -> Option<Score> {
    let (rows, obs) = held_out_runs(p, rid, terms, tr, status);
    if rows.is_empty() {
        return None;
    }
    let pred: Vec<f64> = rows.iter().map(|&ri| predict_run(p, full, ri)).collect();
    score(&obs, &pred)
}

/// The validation statistics of a fit, as label and value: leave-one-out
/// and k-fold RMSE, and RMSE and R² of the validation and test runs.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub loo: Option<Score>,
    pub kfold: Option<Score>,
    pub validation: Option<Score>,
    pub test: Option<Score>,
    /// Leave-one-out leaves out groups of a random factor (its name).
    pub group: Option<String>,
}

pub fn report(p: &Project, rid: u64, terms: &[Term], tr: Transform, full: &Fit) -> Report {
    let loo = loo_folds(&full.input).and_then(|f| cross_validate(p, rid, terms, tr, full, &f));
    let kfold = kfold(&full.input, FOLDS).and_then(|f| cross_validate(p, rid, terms, tr, full, &f));
    let group = (!full.input.groups.is_empty()).then(|| {
        let k = full.input.groups.iter().enumerate().max_by_key(|(_, g)| g.iter().copied().max().map_or(0, |m| m + 1)).map_or(0, |(k, _)| k);
        full.input.factor_names.get(full.input.group_factors[k]).cloned().unwrap_or_default()
    });
    Report {
        loo,
        kfold,
        validation: held_out(p, rid, terms, tr, full, RunStatus::Validation),
        test: held_out(p, rid, terms, tr, full, RunStatus::Test),
        group,
    }
}

impl Report {
    pub fn pairs(&self) -> Vec<(String, String)> {
        let f = |v: f64| crate::format::num(v, 5);
        let mut v = Vec::new();
        if let Some(s) = self.loo {
            let label = match &self.group {
                Some(g) => format!("RMSE (leave one {g} out)"),
                None => "RMSE (leave-one-out)".to_string(),
            };
            v.push((label, f(s.rmse)));
        }
        if let Some(s) = self.kfold {
            v.push((format!("RMSE ({FOLDS}-fold)"), f(s.rmse)));
        }
        for (name, s) in [("Validation", self.validation), ("Test", self.test)] {
            if let Some(s) = s {
                v.push((format!("{name} runs"), s.n.to_string()));
                v.push((format!("{name} RMSE"), f(s.rmse)));
                v.push((format!("{name} R²"), crate::format::fixed(s.r2, 4)));
            }
        }
        v
    }
}

/// A candidate model of the comparison table.
pub struct Candidate {
    pub transform: Transform,
    pub terms: Vec<Term>,
    /// The current model of the response.
    pub current: bool,
    pub fit: Fit,
    pub kfold: Option<Score>,
    pub validation: Option<Score>,
}

/// The current model and every candidate of the automatic search, fitted,
/// with their k-fold and validation scores.
pub fn compare(p: &Project, rid: u64, env_interactions: bool) -> Result<Vec<Candidate>, String> {
    let (cur_terms, cur_tr) = crate::analysis::model_for(p, rid);
    let mut models = vec![(cur_tr, cur_terms.clone())];
    for m in super::select::search_models(p, rid, env_interactions)? {
        if !models.iter().any(|x| x.0 == m.0 && same_terms(&x.1, &m.1)) {
            models.push(m);
        }
    }
    let mut out = Vec::new();
    for (i, (tr, terms)) in models.into_iter().enumerate() {
        let Ok(f) = fit(gather(p, rid, &terms, tr)) else { continue };
        let kf = kfold(&f.input, FOLDS).and_then(|folds| cross_validate(p, rid, &terms, tr, &f, &folds));
        let val = held_out(p, rid, &terms, tr, &f, RunStatus::Validation);
        out.push(Candidate { transform: tr, terms, current: i == 0, fit: f, kfold: kf, validation: val });
    }
    if out.is_empty() {
        return Err("no model could be fitted".into());
    }
    Ok(out)
}

fn same_terms(a: &[Term], b: &[Term]) -> bool {
    a.len() == b.len() && a.iter().all(|t| b.contains(t))
}

/// Models of the model average: the current model and the candidates of
/// the automatic search with its transform, fitted, with Akaike weights
/// exp(-ΔAICc / 2) normalised to sum 1 (models without an AICc left out).
pub fn averaging_set(p: &Project, rid: u64) -> Result<Vec<(Fit, f64, Vec<Term>)>, String> {
    let (cur_terms, cur_tr) = crate::analysis::model_for(p, rid);
    let mut models = vec![cur_terms];
    for (tr, terms) in super::select::search_models(p, rid, true)? {
        if tr == cur_tr && !models.iter().any(|m| same_terms(m, &terms)) {
            models.push(terms);
        }
    }
    let fits: Vec<(Fit, Vec<Term>)> = models.into_iter().filter_map(|t| fit(gather(p, rid, &t, cur_tr)).ok().filter(|f| f.aicc.is_finite()).map(|f| (f, t))).collect();
    let best = fits.iter().map(|(f, _)| f.aicc).fold(f64::INFINITY, f64::min);
    if !best.is_finite() {
        return Err("no model has an AICc for averaging".into());
    }
    let raw: Vec<f64> = fits.iter().map(|(f, _)| (-(f.aicc - best) / 2.0).exp()).collect();
    let sum: f64 = raw.iter().sum();
    Ok(fits.into_iter().zip(raw).map(|((f, t), w)| (f, w / sum, t)).collect())
}

/// Model-averaged prediction at `point`: the weighted mean of the
/// predictions on the scale of the models (they share the transform or
/// link), with Burnham and Anderson's unconditional intervals: half-width
/// sum w_i sqrt(h_i^2 + z^2 (y_i - ybar)^2), with h_i the half-width of
/// model i and z the normal quantile.
pub fn average_point(set: &[(Fit, f64, Vec<Term>)], point: &[Option<crate::project::Coded>], alpha: f64) -> Option<super::fit::Prediction> {
    let mut parts = Vec::with_capacity(set.len());
    for (f, w, _) in set {
        let row = f.layout().row(point)?;
        parts.push((*w, f.scale_interval(&row, point, alpha)));
    }
    let ybar: f64 = parts.iter().map(|(w, (y, _, _))| w * y).sum();
    let z = crate::stats::normal_quantile(1.0 - alpha / 2.0);
    let half = |pick: fn(&(f64, f64, f64)) -> f64| parts.iter().map(|(w, s)| w * (pick(s).powi(2) + (z * (s.0 - ybar)).powi(2)).sqrt()).sum::<f64>();
    let hc = half(|s| s.1);
    let hp = half(|s| s.2);
    let f0 = &set.first()?.0;
    Some(super::fit::Prediction {
        y: f0.response(ybar),
        y_t: ybar,
        se_fit: f64::NAN,
        ci: f0.back_interval(ybar, hc),
        pi: if hp.is_nan() { (f64::NAN, f64::NAN) } else { f0.back_interval(ybar, hp) },
    })
}
