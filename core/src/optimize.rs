//! Multi-response optimisation with desirability functions, conditional on
//! fixed environmental values or robust over random environmental and noise
//! factors, plus environment-to-setting adjustment laws.

use crate::analysis::{fit_response, response_range};
use crate::linalg::{Mat, sym_eigen};
use crate::model::fit::Fit;
use crate::project::{Coded, FactorKind, Goal, OptimizeSettings, Project, Role, Value};
use crate::rng::Rng;
use crate::stats;

#[derive(Clone, Debug)]
pub struct DesirSpec {
    pub goal: Goal,
    pub lower: f64,
    pub target: f64,
    pub upper: f64,
    pub weight: f64,
    pub importance: f64,
}

impl DesirSpec {
    pub fn d(&self, y: f64) -> f64 {
        let (l, t, u, w) = (self.lower, self.target, self.upper, self.weight.max(0.01));
        if !y.is_finite() {
            return 0.0;
        }
        match self.goal {
            Goal::None => 1.0,
            Goal::Maximize => {
                if y <= l {
                    0.0
                } else if y >= u {
                    1.0
                } else {
                    ((y - l) / (u - l)).powf(w)
                }
            }
            Goal::Minimize => {
                if y >= u {
                    0.0
                } else if y <= l {
                    1.0
                } else {
                    ((u - y) / (u - l)).powf(w)
                }
            }
            Goal::Target => {
                if y < l || y > u {
                    0.0
                } else if y <= t {
                    if t > l { ((y - l) / (t - l)).powf(w) } else { 1.0 }
                } else if u > t {
                    ((u - y) / (u - t)).powf(w)
                } else {
                    1.0
                }
            }
            Goal::InRange => {
                if y >= l && y <= u {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }

    /// Limits of the goal (limits included): above the lower limit to
    /// maximise, below the upper one to minimise, between them for a target
    /// or range. None without a goal.
    pub fn limits(&self) -> Option<(f64, f64)> {
        match self.goal {
            Goal::None => None,
            Goal::Maximize => Some((self.lower, f64::INFINITY)),
            Goal::Minimize => Some((f64::NEG_INFINITY, self.upper)),
            Goal::Target | Goal::InRange => Some((self.lower, self.upper)),
        }
    }

    /// Unclamped closeness score in roughly [0, 1] with a nonzero slope where
    /// the desirability is flat at zero.
    pub fn soft(&self, y: f64) -> f64 {
        let span = (self.upper - self.lower).abs().max(1e-12);
        match self.goal {
            Goal::None => 1.0,
            Goal::Maximize => (y - self.lower) / span,
            Goal::Minimize => (self.upper - y) / span,
            Goal::Target | Goal::InRange => 1.0 - (y - self.target).abs() / span,
        }
    }
}

/// Checks the effective limits of a goal (after observed-range defaults).
pub fn check_spec(s: &DesirSpec) -> Result<(), String> {
    if s.goal == Goal::None {
        return Ok(());
    }
    let tol = 1e-9 * s.lower.abs().max(s.upper.abs()).max(1.0);
    let n = |v: f64| crate::format::num(v, 6);
    if !(s.lower <= s.upper) {
        return Err(format!(
            "the lower limit {} is above the upper limit {} (unset limits default to the observed range); change the limits on the Responses page",
            n(s.lower),
            n(s.upper)
        ));
    }
    if s.goal == Goal::Target && !(s.target >= s.lower - tol && s.target <= s.upper + tol) {
        return Err(format!(
            "the target {} lies outside the limits {} to {} (unset limits default to the observed range); change them on the Responses page",
            n(s.target),
            n(s.lower),
            n(s.upper)
        ));
    }
    Ok(())
}

/// Search score of a point. Any d > 0 ranks above every d = 0 point: the
/// d = 0 branch stays below 0.5 and the d > 0 branch is at least 1.
pub fn rank(d: f64, soft: f64) -> f64 {
    if d > 0.0 { 1.0 + d } else { (1e-4 * (soft - 1.0).min(0.0).max(-1e3) + 1e-6 * soft).min(0.5) }
}

pub struct RespModel {
    pub index: usize,
    pub fit: Fit,
    pub spec: DesirSpec,
}

/// Collects fitted models for all responses (and the goals of those with goals).
pub fn response_models(p: &Project) -> (Vec<RespModel>, Vec<String>) {
    let mut out = Vec::new();
    let mut problems = Vec::new();
    for (i, r) in p.responses.iter().enumerate() {
        let Ok(fit) = fit_response(p, r.id) else {
            problems.push(format!("{} has no fitted model", r.name));
            continue;
        };
        let spec = spec_for(p, i, &fit);
        out.push(RespModel { index: i, fit, spec });
    }
    (out, problems)
}

/// Desirability of response `i` with the limits that are left empty set to
/// the observed range of the modelled response (for a binomial GLM, the
/// proportions of successes).
pub fn spec_for(p: &Project, i: usize, fit: &Fit) -> DesirSpec {
    let r = &p.responses[i];
    let (dlo, dhi) = if fit.glm.is_some() && !fit.input.y_raw.is_empty() {
        let v = &fit.input.y_raw;
        (v.iter().cloned().fold(f64::INFINITY, f64::min), v.iter().cloned().fold(f64::NEG_INFINITY, f64::max))
    } else {
        response_range(p, r.id).unwrap_or((0.0, 1.0))
    };
    let lower = r.lower.unwrap_or(dlo);
    let upper = r.upper.unwrap_or(dhi);
    let target = r.target.unwrap_or((lower + upper) / 2.0);
    DesirSpec { goal: r.goal, lower, target, upper, weight: r.weight, importance: r.importance.clamp(0.1, 10.0) }
}

/// One environment/noise scenario: weight and coded values.
type Scenario = (f64, Vec<(usize, Coded)>);

/// Distribution of a random environmental or noise factor, for simulation.
#[derive(Clone, Copy, Debug)]
pub enum RandomFactor {
    /// Normal with this mean and standard deviation (coded units).
    Normal(f64, f64),
    /// Each of this many levels equally likely.
    Levels(usize),
}

pub struct Problem<'a> {
    pub p: &'a Project,
    pub models: Vec<RespModel>,
    /// Decision factors (controlled, not fixed).
    pub cont: Vec<usize>,
    pub discrete: Vec<usize>,
    pub cats: Vec<usize>,
    pub mixture: Vec<usize>,
    /// Controlled factors in no response model; they stay at their centre.
    pub unused: Vec<usize>,
    pub base: Vec<Option<Coded>>,
    pub scenarios: Vec<Scenario>,
    /// The random factors that the scenarios discretise.
    pub random: Vec<(usize, RandomFactor)>,
    /// Sum of the free mixture components in pseudo-component units: 1 minus
    /// the share of the fixed components.
    pub mix_sum: f64,
    /// Block level combinations; predictions average the model row over them.
    blocks: Vec<Vec<(usize, Coded)>>,
    /// Constraints of the region; the search stays inside it.
    pub cons: crate::constraint::CodedConstraints,
    /// The search maximises the probability of meeting every goal.
    pub probability: bool,
}

/// Levels of the discrete and categorical decision factors for one search.
/// `disc` is `None` when the discrete factors are part of the continuous
/// search (and rounded to their levels afterwards).
#[derive(Clone)]
struct Combo {
    cats: Vec<usize>,
    disc: Option<Vec<f64>>,
}

#[derive(Clone, Debug)]
pub struct Evaluation {
    pub d: f64,
    pub soft: f64,
    /// Per model: (mean, sd over scenarios, desirability of mean).
    pub responses: Vec<(f64, f64, f64)>,
}

/// Settings of a simulation around a setting.
#[derive(Clone, Debug)]
pub struct Simulation {
    /// Standard deviation of each varied factor (index, coded units).
    pub sd: Vec<(usize, f64)>,
    /// Draw the coefficients from their sampling distribution.
    pub coefficients: bool,
    /// Draw single runs around the mean (residual variation).
    pub error: bool,
    pub runs: usize,
    pub seed: u64,
}

pub struct SimulationResult {
    /// Simulated responses of each model.
    pub responses: Vec<Vec<f64>>,
    /// Overall desirability of each simulated run.
    pub d: Vec<f64>,
    /// Models without a distribution of single runs (quasi-likelihood),
    /// simulated without run-to-run variation.
    pub no_run_model: Vec<bool>,
}

impl<'a> Problem<'a> {
    pub fn new(p: &'a Project, settings: &OptimizeSettings, models: Vec<RespModel>) -> Result<Problem<'a>, String> {
        for m in &models {
            check_spec(&m.spec).map_err(|e| format!("response {}: {e}", p.responses[m.index].name))?;
        }
        let mut base = crate::analysis::center_point(p);
        let mut cont = Vec::new();
        let mut discrete = Vec::new();
        let mut cats = Vec::new();
        let mut mixture = Vec::new();
        let mut random: Vec<(usize, Vec<(f64, Coded)>)> = Vec::new();
        let mut random_dists: Vec<(usize, RandomFactor)> = Vec::new();
        let mut block_levels: Vec<(usize, usize)> = Vec::new();
        let mut fixed_mix = 0.0;
        let span = p.mixture_coding().span();
        // Factors in some response model, with the parents of conditional
        // factors (they decide where the factor applies).
        let conds = crate::condition::coded_conditions(p);
        let mut used = vec![false; p.factors.len()];
        // Only responses with a goal enter the desirability, so only their
        // models decide which factors the search varies.
        let mut stack: Vec<usize> = models.iter().filter(|m| m.spec.goal != Goal::None).flat_map(|m| m.fit.input.layout.factors_used()).collect();
        while let Some(f) = stack.pop() {
            if f < used.len() && !used[f] {
                used[f] = true;
                if let Some(c) = &conds[f] {
                    stack.push(c.parent);
                }
            }
        }
        let mut unused = Vec::new();
        for (fi, f) in p.factors.iter().enumerate() {
            let fixed = settings.fixed.get(&f.id).and_then(|v| p.code(fi, v));
            if let (FactorKind::Discrete { levels }, Some(v), Role::Controlled) = (&f.kind, settings.fixed.get(&f.id), &f.role) {
                let x = match v {
                    Value::Num(x) => Some(*x),
                    Value::Text(t) => t.trim().parse::<f64>().ok(),
                };
                if !x.is_some_and(|x| levels.iter().any(|l| (l - x).abs() <= 1e-9 * l.abs().max(1.0))) {
                    let names: Vec<String> = levels.iter().map(|l| crate::format::num(*l, 6)).collect();
                    return Err(format!("the fixed value of {} is not one of its levels ({})", f.name, names.join(", ")));
                }
            }
            match f.role {
                Role::Controlled => {
                    if let Some(c) = fixed {
                        let inside = match (&f.kind, c) {
                            (FactorKind::Mixture { low, high }, Coded::Num(z)) => {
                                z >= -1e-9 && z <= (high - low) / span + 1e-9
                            }
                            (FactorKind::Continuous { .. } | FactorKind::Discrete { .. }, Coded::Num(z)) => z.abs() <= 1.0 + 1e-9,
                            _ => true,
                        };
                        if !inside {
                            let (lo, hi) = f.range();
                            return Err(format!(
                                "the fixed value of {} lies outside its range ({} to {})",
                                f.name,
                                crate::format::num(lo, 6),
                                crate::format::num(hi, 6)
                            ));
                        }
                        if f.is_mixture() {
                            fixed_mix += c.num();
                        }
                        base[fi] = Some(c);
                        continue;
                    }
                    // A factor in no model of a response with a goal has no
                    // effect on the desirability: it stays at its centre
                    // instead of taking an arbitrary value (which would also
                    // depend on the last bits of the rounding).
                    if !used[fi] && !f.is_mixture() {
                        unused.push(fi);
                        continue;
                    }
                    match f.kind {
                        FactorKind::Continuous { .. } => cont.push(fi),
                        FactorKind::Discrete { .. } => discrete.push(fi),
                        FactorKind::Categorical { .. } => cats.push(fi),
                        FactorKind::Mixture { .. } => mixture.push(fi),
                    }
                }
                Role::Block => {
                    base[fi] = Some(Coded::Level(0));
                    block_levels.push((fi, f.level_count().max(1)));
                }
                // A random effect: predictions are means over the whole plots.
                Role::WholePlot => base[fi] = Some(Coded::Level(0)),
                Role::Noise | Role::Environmental => {
                    let s = settings.env.get(&f.id);
                    let random_mode = s.map(|s| s.mode == "random").unwrap_or(f.role == Role::Noise);
                    if !random_mode {
                        if let Some(c) = s.and_then(|s| s.value.as_ref()).and_then(|v| p.code(fi, v)) {
                            base[fi] = Some(c);
                        }
                        continue;
                    }
                    if f.is_categorical() {
                        let k = f.level_count().max(1);
                        random.push((fi, (0..k).map(|l| (1.0 / k as f64, Coded::Level(l))).collect()));
                        random_dists.push((fi, RandomFactor::Levels(k)));
                    } else {
                        let (c, h) = f.center_half();
                        let obs = crate::analysis::factor_stats(p, fi);
                        let mean = s.and_then(|s| s.mean).or(obs.map(|o| o.0)).unwrap_or(c);
                        let sd = s.and_then(|s| s.sd).or(obs.map(|o| o.1)).unwrap_or(h / 2.0);
                        let (mc, sc) = ((mean - c) / h, sd / h);
                        random_dists.push((fi, RandomFactor::Normal(mc, sc)));
                        let r3 = 3f64.sqrt();
                        random.push((
                            fi,
                            vec![
                                (1.0 / 6.0, Coded::Num(mc - r3 * sc)),
                                (2.0 / 3.0, Coded::Num(mc)),
                                (1.0 / 6.0, Coded::Num(mc + r3 * sc)),
                            ],
                        ));
                    }
                }
            }
        }
        let mut scenarios: Vec<Scenario> = vec![(1.0, vec![])];
        let total: f64 = random.iter().map(|(_, v)| v.len() as f64).product();
        if total <= 243.0 {
            for (fi, nodes) in &random {
                let mut next = Vec::new();
                for (w, s) in &scenarios {
                    for (wn, c) in nodes {
                        let mut s2 = s.clone();
                        s2.push((*fi, *c));
                        next.push((w * wn, s2));
                    }
                }
                scenarios = next;
            }
        } else {
            let mut rng = Rng::new(99);
            scenarios.clear();
            for _ in 0..200 {
                let mut s = Vec::new();
                for (fi, nodes) in &random {
                    // Samples nodes by weight.
                    let u = rng.uniform();
                    let mut acc = 0.0;
                    let mut pick = nodes[0].1;
                    for (w, c) in nodes {
                        acc += w;
                        if u <= acc {
                            pick = *c;
                            break;
                        }
                    }
                    s.push((*fi, pick));
                }
                scenarios.push((1.0 / 200.0, s));
            }
        }
        if !models.iter().any(|m| m.spec.goal != Goal::None) {
            if models.is_empty() {
                return Err("no response has a fitted model; fit a model for at least one response (Analysis page)".into());
            }
            return Err("set a goal for at least one response (Responses page)".into());
        }
        let mix_sum = 1.0 - fixed_mix;
        if p.factors.iter().any(|f| f.is_mixture() && f.role == Role::Controlled) {
            let room: f64 = mixture
                .iter()
                .map(|&f| match p.factors[f].kind {
                    FactorKind::Mixture { low, high } => (high - low) / span,
                    _ => 0.0,
                })
                .sum();
            if mix_sum < -1e-9 || (mixture.is_empty() && mix_sum.abs() > 1e-9) || room < mix_sum - 1e-9 {
                return Err("the fixed mixture components leave no blend within the bounds that adds up to the mixture total".into());
            }
        }
        // Block level combinations (only the first level when there are very many).
        let mut blocks: Vec<Vec<(usize, Coded)>> = vec![vec![]];
        let nblocks: usize = block_levels.iter().map(|b| b.1).product();
        if !block_levels.is_empty() && nblocks <= 64 {
            for &(fi, k) in &block_levels {
                blocks = blocks
                    .into_iter()
                    .flat_map(|v| {
                        (0..k).map(move |l| {
                            let mut w = v.clone();
                            w.push((fi, Coded::Level(l)));
                            w
                        })
                    })
                    .collect();
            }
        }
        let cons = crate::constraint::CodedConstraints::new(p);
        let probability = settings.criterion == crate::project::SearchCriterion::Probability;
        Ok(Problem { p, models, cont, discrete, cats, mixture, unused, base, scenarios, random: random_dists, mix_sum: mix_sum.max(0.0), blocks, cons, probability })
    }

    /// Prediction of one response on the original scale. With block factors
    /// the model row is averaged over the block levels (the average block;
    /// with sum-to-zero coding the block columns average to zero).
    fn predict(&self, m: &RespModel, q: &mut [Option<Coded>]) -> f64 {
        self.model_row(m, q).map(|row| m.fit.response(m.fit.predict_row(&row).0)).unwrap_or(f64::NAN)
    }

    /// Model row of a response at `q`, averaged over the block levels.
    fn model_row(&self, m: &RespModel, q: &mut [Option<Coded>]) -> Option<Vec<f64>> {
        let layout = m.fit.layout();
        if self.blocks.len() <= 1 {
            layout.row(q)
        } else {
            let saved: Vec<Option<Coded>> = self.blocks[0].iter().map(|&(fi, _)| q[fi]).collect();
            let mut acc: Option<Vec<f64>> = None;
            for combo in &self.blocks {
                for &(fi, c) in combo {
                    q[fi] = Some(c);
                }
                match (layout.row(q), acc.as_mut()) {
                    (Some(r), Some(a)) => a.iter_mut().zip(&r).for_each(|(a, v)| *a += v),
                    (Some(r), None) => acc = Some(r),
                    (None, _) => {
                        acc = None;
                        break;
                    }
                }
            }
            for (&(fi, _), v) in self.blocks[0].iter().zip(saved) {
                q[fi] = v;
            }
            acc.map(|a| a.into_iter().map(|v| v / self.blocks.len() as f64).collect())
        }
    }

    pub fn evaluate(&self, pt: &[Option<Coded>]) -> Evaluation {
        let mut sums = vec![(0.0, 0.0); self.models.len()];
        let mut dsum = 0.0;
        let mut softsum = 0.0;
        let mut wsum = 0.0;
        let mut q = pt.to_vec();
        let total_imp: f64 = self.models.iter().filter(|m| m.spec.goal != Goal::None).map(|m| m.spec.importance).sum();
        for (w, sc) in &self.scenarios {
            for &(fi, c) in sc {
                q[fi] = Some(c);
            }
            let mut logd = 0.0;
            let mut zero = false;
            let mut soft = 0.0;
            for (mi, m) in self.models.iter().enumerate() {
                let y = self.predict(m, &mut q);
                sums[mi].0 += w * y;
                sums[mi].1 += w * y * y;
                if m.spec.goal != Goal::None {
                    let d = m.spec.d(y);
                    if d <= 0.0 {
                        zero = true;
                    } else {
                        logd += m.spec.importance / total_imp * d.ln();
                    }
                    soft += m.spec.importance / total_imp * m.spec.soft(y).min(1.0);
                }
            }
            dsum += w * if zero { 0.0 } else { logd.exp() };
            softsum += w * soft;
            wsum += w;
        }
        let responses = self
            .models
            .iter()
            .zip(&sums)
            .map(|(m, (s, s2))| {
                let mean = s / wsum;
                let var = (s2 / wsum - mean * mean).max(0.0);
                (mean, var.sqrt(), m.spec.d(mean))
            })
            .collect();
        Evaluation { d: dsum / wsum, soft: softsum / wsum, responses }
    }

    /// Prediction with confidence and prediction intervals of model `mi` at
    /// `pt` (block levels averaged; random factors as in `pt`).
    pub fn prediction(&self, mi: usize, pt: &[Option<Coded>], alpha: f64) -> Option<crate::model::fit::Prediction> {
        let m = &self.models[mi];
        let row = self.model_row(m, &mut pt.to_vec())?;
        Some(m.fit.predict_row_interval(&row, pt, alpha))
    }

    /// Probability that a new run at `pt` lies within the limits of each
    /// goal (NaN for a response without a goal or without a distribution of
    /// single runs), and within all of them: the product, as the responses
    /// are modelled independently. Both are averaged over the scenarios of
    /// the random factors.
    pub fn goal_probabilities(&self, pt: &[Option<Coded>]) -> (Vec<f64>, f64) {
        let mut probs = vec![0.0; self.models.len()];
        let mut joint = 0.0;
        let mut wsum = 0.0;
        let mut q = pt.to_vec();
        for (w, sc) in &self.scenarios {
            for &(fi, c) in sc {
                q[fi] = Some(c);
            }
            let mut all = 1.0;
            for (mi, m) in self.models.iter().enumerate() {
                let Some((lo, hi)) = m.spec.limits() else {
                    probs[mi] = f64::NAN;
                    continue;
                };
                let pr = self.model_row(m, &mut q).map_or(f64::NAN, |row| m.fit.predictive(&row, &q).prob_between(lo, hi));
                probs[mi] += w * pr;
                all *= pr;
            }
            joint += w * all;
            wsum += w;
        }
        (probs.into_iter().map(|v| v / wsum).collect(), joint / wsum)
    }

    /// Overall desirability of responses `ys` (one per model).
    pub fn overall_d(&self, ys: &[f64]) -> f64 {
        let total_imp: f64 = self.models.iter().filter(|m| m.spec.goal != Goal::None).map(|m| m.spec.importance).sum();
        let mut logd = 0.0;
        for (m, &y) in self.models.iter().zip(ys) {
            if m.spec.goal == Goal::None {
                continue;
            }
            let d = m.spec.d(y);
            if d <= 0.0 {
                return 0.0;
            }
            logd += m.spec.importance / total_imp * d.ln();
        }
        logd.exp()
    }

    /// Monte Carlo simulation of runs around the setting `pt`: factor
    /// variation, the random factors, and optionally the uncertainty of the
    /// coefficients and the variation of single runs. Returns the responses
    /// of each model and the overall desirability of each simulated run.
    pub fn simulate(&self, pt: &[Option<Coded>], s: &Simulation) -> SimulationResult {
        let mut rng = Rng::new(s.seed);
        // Per model: the kept coefficients, a factor F of their covariance
        // (F F' = Cov, from the eigen decomposition, which also holds for a
        // covariance that is only semi-definite) and the df of the
        // multivariate t of a linear model (infinite: normal).
        let draws: Vec<(Vec<f64>, Mat, f64)> = self
            .models
            .iter()
            .map(|m| {
                let beta = m.fit.kept_coefs();
                let (vals, vecs) = sym_eigen(&m.fit.xtx_inv);
                let k = beta.len();
                let mut f = Mat::zeros(k, k);
                for c in 0..k {
                    let sv = (vals[c].max(0.0) * m.fit.mse).sqrt();
                    for r in 0..k {
                        f[(r, c)] = vecs[(r, c)] * sv;
                    }
                }
                let df = if m.fit.glm.is_none() && m.fit.mixed.is_none() && m.fit.dispersion.is_none() { m.fit.df_resid } else { f64::INFINITY };
                (beta, f, df)
            })
            .collect();
        let run_models: Vec<crate::uncertainty::RunModel> = self.models.iter().map(|m| m.fit.run_model_at(pt)).collect();
        let nm = self.models.len();
        let mut responses = vec![Vec::with_capacity(s.runs); nm];
        let mut d = Vec::with_capacity(s.runs);
        let mut ys = vec![0.0; nm];
        let mut q = pt.to_vec();
        for _ in 0..s.runs {
            q.copy_from_slice(pt);
            for &(fi, sd) in &s.sd {
                if let Some(Coded::Num(z)) = q[fi] {
                    q[fi] = Some(Coded::Num(z + sd * rng.normal()));
                }
            }
            for &(fi, r) in &self.random {
                q[fi] = Some(match r {
                    RandomFactor::Normal(mean, sd) => Coded::Num(mean + sd * rng.normal()),
                    RandomFactor::Levels(k) => Coded::Level(rng.below(k)),
                });
            }
            for (mi, m) in self.models.iter().enumerate() {
                let (beta, f, df) = &draws[mi];
                let mut b = beta.clone();
                if s.coefficients && !b.is_empty() {
                    let z: Vec<f64> = (0..b.len()).map(|_| rng.normal()).collect();
                    let scale = if df.is_finite() && *df > 0.0 { (df / (2.0 * crate::uncertainty::gamma_draw(&mut rng, df / 2.0))).sqrt() } else { 1.0 };
                    for (r, br) in b.iter_mut().enumerate() {
                        *br += scale * (0..z.len()).map(|c| f[(r, c)] * z[c]).sum::<f64>();
                    }
                }
                ys[mi] = match self.model_row(m, &mut q) {
                    Some(row) => {
                        let eta: f64 = m.fit.decomp.kept.iter().zip(&b).map(|(&c, bc)| row[c] * bc).sum();
                        // With a variance model the spread of runs depends on the point.
                        let rm = if m.fit.dispersion.is_some() { m.fit.run_model_at(&q) } else { run_models[mi] };
                        match rm {
                            rm if s.error && !matches!(rm, crate::uncertainty::RunModel::None) => rm.sample(eta, &mut rng),
                            _ => m.fit.response(eta),
                        }
                    }
                    None => f64::NAN,
                };
                responses[mi].push(ys[mi]);
            }
            d.push(self.overall_d(&ys));
        }
        SimulationResult { responses, d, no_run_model: run_models.iter().map(|r| matches!(r, crate::uncertainty::RunModel::None)).collect() }
    }

    /// Search score: [`rank`] inside the constrained region, and below
    /// every feasible point (-1 minus the size of the violation) outside it,
    /// so that the search moves into the region and stays there.
    fn score(&self, pt: &[Option<Coded>]) -> f64 {
        if !self.cons.is_empty() && !self.cons.feasible(pt) {
            return -1.0 - self.cons.violation(pt);
        }
        let e = self.evaluate(pt);
        if self.probability {
            // The probability, with the desirability as a tie-breaker (and
            // a slope where the probability is flat at 0 or 1).
            let pj = self.goal_probabilities(pt).1;
            if pj.is_finite() {
                return pj + 1e-4 * rank(e.d, e.soft);
            }
        }
        rank(e.d, e.soft)
    }

    /// Upper bound of mixture component `f` in pseudo-component units.
    pub fn mix_upper(&self, f: usize) -> f64 {
        match self.p.factors[f].kind {
            FactorKind::Mixture { low, high } => ((high - low) / self.p.mixture_coding().span()).clamp(0.0, 1.0),
            _ => 1.0,
        }
    }

    /// Projects the free mixture coordinates (in the order of `self.mixture`)
    /// onto the bounded simplex with sum `mix_sum`. The coordinate `hold`
    /// keeps its value when given.
    fn project_mixture(&self, z: &mut [f64], hold: Option<usize>) {
        for _ in 0..50 {
            for (i, v) in z.iter_mut().enumerate() {
                *v = v.clamp(0.0, self.mix_upper(self.mixture[i]));
            }
            let s: f64 = z.iter().sum();
            let diff = self.mix_sum - s;
            if diff.abs() < 1e-12 {
                break;
            }
            let free: Vec<usize> = (0..z.len())
                .filter(|&i| Some(i) != hold)
                .filter(|&i| if diff > 0.0 { z[i] < self.mix_upper(self.mixture[i]) - 1e-12 } else { z[i] > 1e-12 })
                .collect();
            if free.is_empty() {
                break;
            }
            for &i in &free {
                z[i] += diff / free.len() as f64;
            }
        }
    }

    /// Feasible range (pseudo-component units) of the free mixture component
    /// at position `i` of `self.mixture`, given the bounds of the others.
    pub fn mixture_range(&self, i: usize) -> (f64, f64) {
        let others: f64 = self.mixture.iter().enumerate().filter(|&(j, _)| j != i).map(|(_, &f)| self.mix_upper(f)).sum();
        let lo = (self.mix_sum - others).max(0.0);
        let hi = self.mix_upper(self.mixture[i]).min(self.mix_sum);
        (lo, hi.max(lo))
    }

    /// Sets the free mixture component at position `i` of `self.mixture` to
    /// `z` and rescales the other free components in proportion to their
    /// values so that the blend keeps the mixture total (then projects onto
    /// their bounds).
    pub fn set_mixture(&self, pt: &mut [Option<Coded>], i: usize, z: f64) {
        let mut v: Vec<f64> = self.mixture.iter().map(|&f| pt[f].map(|c| c.num()).unwrap_or(0.0)).collect();
        let rest: f64 = v.iter().enumerate().filter(|&(j, _)| j != i).map(|(_, x)| x).sum();
        let target = (self.mix_sum - z).max(0.0);
        let k = v.len().saturating_sub(1).max(1) as f64;
        for (j, x) in v.iter_mut().enumerate() {
            *x = if j == i { z } else if rest > 1e-12 { *x * target / rest } else { target / k };
        }
        self.project_mixture(&mut v, Some(i));
        for (j, &f) in self.mixture.iter().enumerate() {
            pt[f] = Some(Coded::Num(v[j]));
        }
    }

    /// Builds the point from a continuous vector [cont..., discrete (unless
    /// fixed by the combination)..., mixture...].
    fn point_from(&self, x: &[f64], combo: &Combo) -> Vec<Option<Coded>> {
        let mut pt = self.base.clone();
        let mut k = 0;
        for &f in &self.cont {
            pt[f] = Some(Coded::Num(x[k].clamp(-1.0, 1.0)));
            k += 1;
        }
        match &combo.disc {
            Some(d) => {
                for (i, &f) in self.discrete.iter().enumerate() {
                    pt[f] = Some(Coded::Num(d[i]));
                }
            }
            None => {
                for &f in &self.discrete {
                    pt[f] = Some(Coded::Num(x[k].clamp(-1.0, 1.0)));
                    k += 1;
                }
            }
        }
        if !self.mixture.is_empty() {
            let mut z = x[k..k + self.mixture.len()].to_vec();
            self.project_mixture(&mut z, None);
            for (i, &f) in self.mixture.iter().enumerate() {
                pt[f] = Some(Coded::Num(z[i]));
            }
        }
        for (i, &f) in self.cats.iter().enumerate() {
            pt[f] = Some(Coded::Level(combo.cats[i]));
        }
        pt
    }

    fn dims(&self, combo: &Combo) -> usize {
        self.cont.len() + if combo.disc.is_some() { 0 } else { self.discrete.len() } + self.mixture.len()
    }

    fn snap(&self, pt: &mut [Option<Coded>]) {
        for &f in &self.discrete {
            let g: Vec<f64> = crate::design::level_grid(self.p, f, 0).iter().map(|c| c.num()).collect();
            if let Some(Coded::Num(x)) = pt[f] {
                pt[f] = Some(Coded::Num(crate::project::nearest(&g, x)));
            }
        }
    }

    /// Coordinate search over discrete and categorical levels.
    fn polish(&self, pt: &mut Vec<Option<Coded>>) -> f64 {
        let mut cur = self.score(pt);
        for _ in 0..20 {
            let mut improved = false;
            for &f in self.discrete.iter().chain(&self.cats) {
                for c in crate::design::level_grid(self.p, f, 0) {
                    let old = pt[f];
                    pt[f] = Some(c);
                    let s = self.score(pt);
                    if s > cur + 1e-12 {
                        cur = s;
                        improved = true;
                    } else {
                        pt[f] = old;
                    }
                }
            }
            if !improved {
                break;
            }
        }
        cur
    }

    fn x_from_point(&self, pt: &[Option<Coded>], combo: &Combo) -> Vec<f64> {
        let disc: &[usize] = if combo.disc.is_some() { &[] } else { &self.discrete };
        self.cont.iter().chain(disc).chain(&self.mixture).map(|&f| pt[f].map(|c| c.num()).unwrap_or(0.0)).collect()
    }

    /// The combination that holds the discrete and categorical levels of `pt`.
    fn combo_of(&self, pt: &[Option<Coded>]) -> Combo {
        Combo {
            cats: self.cats.iter().map(|&f| match pt[f] {
                Some(Coded::Level(l)) => l,
                _ => 0,
            }).collect(),
            disc: Some(self.discrete.iter().map(|&f| pt[f].map(|c| c.num()).unwrap_or(0.0)).collect()),
        }
    }

    /// Multi-start Nelder-Mead over the continuous coordinates for each
    /// combination of categorical levels (and of discrete levels when there
    /// are few combinations), followed by alternating level and continuous
    /// searches; returns distinct solutions sorted by D.
    pub fn solve(&self, nsol: usize, warm: Option<&[Option<Coded>]>) -> Vec<(Vec<Option<Coded>>, Evaluation)> {
        const MAX_COMBOS: usize = 48;
        let mut rng = Rng::new(2024);
        let level_counts = |fs: &[usize]| fs.iter().fold(1usize, |n, &f| n.saturating_mul(self.p.factors[f].level_count().max(1)));
        let enum_disc =
            !self.discrete.is_empty() && level_counts(&self.cats).saturating_mul(level_counts(&self.discrete)) <= MAX_COMBOS;
        let combos: Vec<Combo> = {
            let mut c: Vec<Vec<usize>> = vec![vec![]];
            for &f in &self.cats {
                let k = self.p.factors[f].level_count();
                c = c.into_iter().flat_map(|v| (0..k).map(move |l| {
                    let mut w = v.clone();
                    w.push(l);
                    w
                })).collect();
            }
            if c.len() > MAX_COMBOS {
                rng.shuffle(&mut c);
                c.truncate(MAX_COMBOS);
            }
            let mut d: Vec<Option<Vec<f64>>> = vec![None];
            if enum_disc {
                d = vec![Some(vec![])];
                for &f in &self.discrete {
                    let g: Vec<f64> = crate::design::level_grid(self.p, f, 0).iter().map(|c| c.num()).collect();
                    d = d.into_iter().flat_map(|v| {
                        g.iter().map(move |&x| {
                            let mut w = v.clone().unwrap_or_default();
                            w.push(x);
                            Some(w)
                        }).collect::<Vec<_>>()
                    }).collect();
                }
            }
            c.iter().flat_map(|cats| d.iter().map(|disc| Combo { cats: cats.clone(), disc: disc.clone() })).collect()
        };
        let mut found: Vec<(Vec<Option<Coded>>, f64)> = Vec::new();
        for combo in &combos {
            let dim = self.dims(combo);
            let mut starts: Vec<Vec<f64>> = Vec::new();
            if let Some(w) = warm {
                starts.push(self.x_from_point(w, combo));
            }
            for _ in 0..30 {
                let mut x: Vec<f64> = (0..dim - self.mixture.len()).map(|_| rng.uniform() * 2.0 - 1.0).collect();
                if !self.mixture.is_empty() {
                    let e: Vec<f64> = self.mixture.iter().map(|_| -rng.uniform().max(1e-12).ln()).collect();
                    let s: f64 = e.iter().sum();
                    x.extend(e.iter().map(|v| v / s * self.mix_sum));
                }
                starts.push(x);
            }
            let mut scored: Vec<(f64, Vec<f64>)> = starts.into_iter().map(|x| (self.score(&self.point_from(&x, combo)), x)).collect();
            scored.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (_, x0) in scored.into_iter().take(if dim == 0 { 1 } else { 8 }) {
                // Checkpoint once per refined start.
                if crate::cancel::cancelled() {
                    break;
                }
                let x = if dim == 0 {
                    x0
                } else {
                    nelder_mead(|x| -self.score(&self.point_from(x, combo)), &x0, 0.25, 300 * dim.max(1))
                };
                let mut pt = self.point_from(&x, combo);
                self.snap(&mut pt);
                let mut s = self.polish(&mut pt);
                // Rounding and level changes move the optimum of the
                // continuous coordinates: search them again with the levels
                // held, then the levels again, while the score improves.
                for _ in 0..3 {
                    let held = self.combo_of(&pt);
                    let d2 = self.dims(&held);
                    if d2 == 0 {
                        break;
                    }
                    let x0 = self.x_from_point(&pt, &held);
                    let x = nelder_mead(|x| -self.score(&self.point_from(x, &held)), &x0, 0.1, 300 * d2);
                    let mut p2 = self.point_from(&x, &held);
                    let s2 = self.polish(&mut p2);
                    if s2 > s + 1e-12 {
                        pt = p2;
                        s = s2;
                    } else {
                        break;
                    }
                }
                if self.cons.feasible(&pt) {
                    found.push((pt, s));
                }
            }
        }
        // Scores that differ only by rounding (plateaus where every goal is
        // met give many such ties) rank as equal, and the settings decide
        // among them, so the order does not depend on the last bits of the
        // floating-point library (native and WebAssembly builds differ there).
        let bucket = |s: f64| (s * 1e10).round();
        found.sort_by(|a, b| bucket(b.1).total_cmp(&bucket(a.1)).then_with(|| compare_points(&a.0, &b.0)));
        let mut out: Vec<(Vec<Option<Coded>>, Evaluation)> = Vec::new();
        for (pt, _) in found {
            let dup = out.iter().any(|(q, _)| {
                q.iter().zip(&pt).all(|(a, b)| match (a, b) {
                    (Some(Coded::Num(x)), Some(Coded::Num(y))) => (x - y).abs() < 0.04,
                    (a, b) => a == b,
                })
            });
            if !dup {
                let e = self.evaluate(&pt);
                out.push((pt, e));
            }
            if out.len() >= nsol {
                break;
            }
        }
        out
    }
}

impl Problem<'_> {
    /// Random points of the decision space (levels of discrete and
    /// categorical factors at random, mixtures uniform on the simplex) that
    /// satisfy the constraints.
    pub fn candidates(&self, n: usize, rng: &mut Rng) -> Vec<Vec<Option<Coded>>> {
        let mut out = Vec::with_capacity(n);
        let mut tries = 0;
        while out.len() < n && tries < 20 * n.max(1) {
            tries += 1;
            let combo = Combo {
                cats: self.cats.iter().map(|&f| rng.below(self.p.factors[f].level_count().max(1))).collect(),
                disc: None,
            };
            let dim = self.dims(&combo);
            let mut x: Vec<f64> = (0..dim - self.mixture.len()).map(|_| rng.uniform() * 2.0 - 1.0).collect();
            if !self.mixture.is_empty() {
                let e: Vec<f64> = self.mixture.iter().map(|_| -rng.uniform().max(1e-12).ln()).collect();
                let sum: f64 = e.iter().sum();
                x.extend(e.iter().map(|v| v / sum * self.mix_sum));
            }
            let mut pt = self.point_from(&x, &combo);
            self.snap(&mut pt);
            if self.cons.is_empty() || self.cons.feasible(&pt) {
                out.push(pt);
            }
        }
        out
    }

    /// Local search of `f` from `start`: Nelder-Mead over the continuous
    /// coordinates with the levels held, then the levels one at a time,
    /// while `f` improves. Points outside the constraints score -inf.
    pub fn refine_from<F: Fn(&[Option<Coded>]) -> f64>(&self, f: &F, start: &[Option<Coded>]) -> (Vec<Option<Coded>>, f64) {
        let score = |pt: &[Option<Coded>]| -> f64 {
            if !self.cons.is_empty() && !self.cons.feasible(pt) {
                return f64::NEG_INFINITY;
            }
            let v = f(pt);
            if v.is_finite() { v } else { f64::NEG_INFINITY }
        };
        let mut pt = start.to_vec();
        let mut best = score(&pt);
        for _ in 0..3 {
            let held = self.combo_of(&pt);
            let d = self.dims(&held);
            if d > 0 {
                let x0 = self.x_from_point(&pt, &held);
                let x = nelder_mead(|x| -score(&self.point_from(x, &held)), &x0, 0.1, 200 * d);
                let cand = self.point_from(&x, &held);
                let v = score(&cand);
                if v > best {
                    pt = cand;
                    best = v;
                }
            }
            let mut improved = false;
            for &fi in self.discrete.iter().chain(&self.cats) {
                for c in crate::design::level_grid(self.p, fi, 0) {
                    let old = pt[fi];
                    pt[fi] = Some(c);
                    let v = score(&pt);
                    if v > best + 1e-12 * best.abs().max(1.0) {
                        best = v;
                        improved = true;
                    } else {
                        pt[fi] = old;
                    }
                }
            }
            if !improved {
                break;
            }
        }
        (pt, best)
    }

    /// Maximum of `f` over the decision space: the best of `n_cand` random
    /// points, the `n_refine` best of them refined. Distinct results, best
    /// first.
    pub fn maximize<F: Fn(&[Option<Coded>]) -> f64>(&self, f: &F, n_cand: usize, n_refine: usize, seed: u64) -> Vec<(Vec<Option<Coded>>, f64)> {
        let mut rng = Rng::new(seed);
        let mut scored: Vec<(Vec<Option<Coded>>, f64)> = self.candidates(n_cand, &mut rng).into_iter().map(|pt| {
            let v = f(&pt);
            (pt, if v.is_finite() { v } else { f64::NEG_INFINITY })
        }).collect();
        let bucket = |s: f64| (s * 1e10).round();
        scored.sort_by(|a, b| bucket(b.1).total_cmp(&bucket(a.1)).then_with(|| compare_points(&a.0, &b.0)));
        let mut out: Vec<(Vec<Option<Coded>>, f64)> = Vec::new();
        for (pt, _) in scored.into_iter().take(n_refine.max(1)) {
            if crate::cancel::cancelled() {
                break;
            }
            let (q, v) = self.refine_from(f, &pt);
            if v.is_finite() {
                out.push((q, v));
            }
        }
        out.sort_by(|a, b| bucket(b.1).total_cmp(&bucket(a.1)).then_with(|| compare_points(&a.0, &b.0)));
        let mut distinct: Vec<(Vec<Option<Coded>>, f64)> = Vec::new();
        for (pt, v) in out {
            if !distinct.iter().any(|(q, _)| same_point(q, &pt)) {
                distinct.push((pt, v));
            }
        }
        distinct
    }

    /// Objective of model `mi` to minimise for the Pareto front: -y for
    /// Maximize, y for Minimize, |y - target| for Target, the distance
    /// outside the limits for In range.
    pub fn objective(&self, mi: usize, y: f64) -> f64 {
        let s = &self.models[mi].spec;
        match s.goal {
            Goal::Maximize => -y,
            Goal::Minimize => y,
            Goal::Target => (y - s.target).abs(),
            Goal::InRange => (s.lower - y).max(y - s.upper).max(0.0),
            Goal::None => f64::NAN,
        }
    }

    /// The Pareto front of the responses with goals: the points that no
    /// other point improves in one goal without worsening another. Random
    /// points of the decision space, then each point of the front moved
    /// towards the ideal point along its own direction (augmented Chebyshev
    /// scalarisation, which gives Pareto-optimal points). Returns the front
    /// (sorted by the first objective) and the objectives of every point
    /// evaluated.
    #[allow(clippy::type_complexity)]
    pub fn pareto(&self, n_cand: usize, n_refine: usize) -> Result<(Vec<(Vec<Option<Coded>>, Evaluation)>, Vec<Vec<f64>>), String> {
        let goals: Vec<usize> = (0..self.models.len()).filter(|&i| self.models[i].spec.goal != Goal::None).collect();
        if goals.len() < 2 {
            return Err("a Pareto front needs at least two responses with goals".into());
        }
        let objs = |e: &Evaluation| -> Vec<f64> { goals.iter().map(|&mi| self.objective(mi, e.responses[mi].0)).collect() };
        let mut rng = Rng::new(4242);
        let mut pool: Vec<(Vec<Option<Coded>>, Evaluation, Vec<f64>)> = self
            .candidates(n_cand, &mut rng)
            .into_iter()
            .map(|pt| {
                let e = self.evaluate(&pt);
                let o = objs(&e);
                (pt, e, o)
            })
            .filter(|(_, _, o)| o.iter().all(|v| v.is_finite()))
            .collect();
        if pool.is_empty() {
            return Err("no point of the region could be evaluated".into());
        }
        let k = goals.len();
        let ideal: Vec<f64> = (0..k).map(|j| pool.iter().map(|x| x.2[j]).fold(f64::INFINITY, f64::min)).collect();
        let nadir: Vec<f64> = (0..k).map(|j| pool.iter().map(|x| x.2[j]).fold(f64::NEG_INFINITY, f64::max)).collect();
        let range: Vec<f64> = (0..k).map(|j| (nadir[j] - ideal[j]).max(1e-12)).collect();
        let front_of = |pool: &[(Vec<Option<Coded>>, Evaluation, Vec<f64>)]| -> Vec<usize> {
            (0..pool.len()).filter(|&i| !(0..pool.len()).any(|j| j != i && dominates(&pool[j].2, &pool[i].2, &range))).collect()
        };
        let front = front_of(&pool);
        // Refine an evenly spread subset of the front.
        let mut order = front.clone();
        order.sort_by(|&a, &b| pool[a].2[0].total_cmp(&pool[b].2[0]).then_with(|| compare_points(&pool[a].0, &pool[b].0)));
        let step = (order.len() as f64 / n_refine.max(1) as f64).max(1.0);
        let picks: Vec<usize> = (0..n_refine.min(order.len())).map(|i| order[((i as f64 * step) as usize).min(order.len() - 1)]).collect();
        // Each refined point dominates (or equals) the point it started
        // from: its weighted distance from the ideal point is at most that
        // of the start in every goal. The front is made of refined points.
        let mut added = Vec::new();
        for i in picks {
            if crate::cancel::cancelled() {
                break;
            }
            let w: Vec<f64> = (0..k).map(|j| 1.0 / ((pool[i].2[j] - ideal[j]) / range[j]).max(1e-3)).collect();
            let g = |pt: &[Option<Coded>]| -> f64 {
                let o = objs(&self.evaluate(pt));
                let scaled: Vec<f64> = (0..k).map(|j| (o[j] - ideal[j]) / range[j]).collect();
                let worst = (0..k).map(|j| w[j] * scaled[j]).fold(f64::NEG_INFINITY, f64::max);
                -(worst + 1e-4 * scaled.iter().sum::<f64>())
            };
            let (q, v) = self.refine_from(&g, &pool[i].0);
            if v.is_finite() {
                let e = self.evaluate(&q);
                let o = objs(&e);
                added.push((q, e, o));
            }
        }
        let refined = !added.is_empty();
        let n_pool = pool.len();
        pool.extend(added);
        let front: Vec<usize> = front_of(&pool).into_iter().filter(|&i| !refined || i >= n_pool).collect();
        let all: Vec<Vec<f64>> = pool.iter().map(|x| goals.iter().map(|&mi| x.1.responses[mi].0).collect()).collect();
        let mut out: Vec<(Vec<Option<Coded>>, Evaluation, Vec<f64>)> = Vec::new();
        for i in front {
            if !out.iter().any(|(q, _, o)| same_point(q, &pool[i].0) || o.iter().zip(&pool[i].2).enumerate().all(|(j, (a, b))| (a - b).abs() <= 1e-9 * range[j])) {
                out.push(pool[i].clone());
            }
        }
        out.sort_by(|a, b| (a.2[0] * 1e10).round().total_cmp(&(b.2[0] * 1e10).round()).then_with(|| compare_points(&a.0, &b.0)));
        Ok((out.into_iter().map(|(pt, e, _)| (pt, e)).collect(), all))
    }
}

/// a dominates b (objectives to minimise): no worse in every objective and
/// better in one, beyond a tolerance relative to the range of each
/// objective (so that rounding does not decide).
fn dominates(a: &[f64], b: &[f64], range: &[f64]) -> bool {
    let tol = |j: usize| 1e-9 * range[j];
    a.iter().zip(b).enumerate().all(|(j, (x, y))| *x <= *y + tol(j)) && a.iter().zip(b).enumerate().any(|(j, (x, y))| *x < *y - tol(j))
}

/// Two points with the same levels and continuous coordinates within 1e-6.
fn same_point(a: &[Option<Coded>], b: &[Option<Coded>]) -> bool {
    a.iter().zip(b).all(|(x, y)| match (x, y) {
        (Some(Coded::Num(u)), Some(Coded::Num(v))) => (u - v).abs() < 1e-6,
        (x, y) => x == y,
    })
}

/// Expected improvement over `best` of a normal prediction with mean `mu`
/// and standard deviation `sd`: E[max(mu' - best, 0)] for a maximised
/// response (`maximize`), E[max(best - mu', 0)] for a minimised one; `xi`
/// is a margin that favours exploration.
pub fn expected_improvement(mu: f64, sd: f64, best: f64, maximize: bool, xi: f64) -> f64 {
    let gain = if maximize { mu - best - xi } else { best - mu - xi };
    if !(sd > 0.0) {
        return gain.max(0.0);
    }
    let z = gain / sd;
    gain * stats::normal_cdf(z) + sd * (-0.5 * z * z).exp() / (2.0 * std::f64::consts::PI).sqrt()
}

/// Lexicographic order of two points by their coded coordinates, rounded
/// to 1e-6 so that rounding differences do not decide the order.
fn compare_points(a: &[Option<Coded>], b: &[Option<Coded>]) -> std::cmp::Ordering {
    let key = |c: &Option<Coded>| match c {
        None => (0, 0.0),
        Some(Coded::Level(l)) => (1, *l as f64),
        Some(Coded::Num(x)) => (2, (x * 1e6).round()),
    };
    for (x, y) in a.iter().zip(b) {
        let (kx, ky) = (key(x), key(y));
        let o = kx.0.cmp(&ky.0).then(kx.1.total_cmp(&ky.1));
        if o != std::cmp::Ordering::Equal {
            return o;
        }
    }
    std::cmp::Ordering::Equal
}

/// Nelder-Mead minimisation.
pub fn nelder_mead<F: Fn(&[f64]) -> f64>(f: F, x0: &[f64], step: f64, max_iter: usize) -> Vec<f64> {
    let n = x0.len();
    let mut simplex: Vec<Vec<f64>> = vec![x0.to_vec()];
    for i in 0..n {
        let mut x = x0.to_vec();
        x[i] += if x[i] + step <= 1.0 { step } else { -step };
        simplex.push(x);
    }
    let mut vals: Vec<f64> = simplex.iter().map(|x| f(x)).collect();
    for _ in 0..max_iter {
        let mut idx: Vec<usize> = (0..=n).collect();
        idx.sort_by(|&a, &b| vals[a].partial_cmp(&vals[b]).unwrap_or(std::cmp::Ordering::Equal));
        simplex = idx.iter().map(|&i| simplex[i].clone()).collect();
        vals = idx.iter().map(|&i| vals[i]).collect();
        if (vals[n] - vals[0]).abs() < 1e-10 && {
            let spread: f64 = (0..n).map(|j| (simplex[n][j] - simplex[0][j]).abs()).fold(0.0, f64::max);
            spread < 1e-6
        } {
            break;
        }
        let centroid: Vec<f64> = (0..n).map(|j| simplex[..n].iter().map(|x| x[j]).sum::<f64>() / n as f64).collect();
        let lerp = |t: f64| -> Vec<f64> { (0..n).map(|j| centroid[j] + t * (simplex[n][j] - centroid[j])).collect() };
        let xr = lerp(-1.0);
        let fr = f(&xr);
        if fr < vals[0] {
            let xe = lerp(-2.0);
            let fe = f(&xe);
            if fe < fr {
                simplex[n] = xe;
                vals[n] = fe;
            } else {
                simplex[n] = xr;
                vals[n] = fr;
            }
        } else if fr < vals[n - 1] {
            simplex[n] = xr;
            vals[n] = fr;
        } else {
            let xc = if fr < vals[n] { lerp(-0.5) } else { lerp(0.5) };
            let fc = f(&xc);
            if fc < vals[n].min(fr) {
                simplex[n] = xc;
                vals[n] = fc;
            } else {
                for i in 1..=n {
                    for j in 0..n {
                        simplex[i][j] = simplex[0][j] + 0.5 * (simplex[i][j] - simplex[0][j]);
                    }
                    vals[i] = f(&simplex[i]);
                }
            }
        }
    }
    let best = (0..=n).min_by(|&a, &b| vals[a].partial_cmp(&vals[b]).unwrap_or(std::cmp::Ordering::Equal)).unwrap();
    simplex[best].clone()
}

/// Result of an adjustment-law computation for one environmental factor.
pub struct ControlLaw {
    pub env_values: Vec<f64>,
    pub settings: Vec<Vec<Option<Coded>>>,
    pub desirability: Vec<f64>,
    /// For each continuous decision factor: polynomial coefficients (actual
    /// units, ascending powers) and R^2.
    pub fits: Vec<(usize, Vec<f64>, f64)>,
}

/// Optimal decision settings as a function of one environmental factor.
pub fn control_law(p: &Project, settings: &OptimizeSettings, env_fi: usize, steps: usize) -> Result<ControlLaw, String> {
    let f = &p.factors[env_fi];
    if !f.is_numeric() {
        return Err("choose a numeric environmental factor".into());
    }
    let (lo, hi) = f.range();
    let mut env_values = Vec::new();
    let mut sols = Vec::new();
    let mut ds = Vec::new();
    let mut warm: Option<Vec<Option<Coded>>> = None;
    for i in 0..steps {
        let x = lo + (hi - lo) * i as f64 / (steps - 1) as f64;
        let mut s = settings.clone();
        s.env.insert(f.id, crate::project::EnvSetting { mode: "fixed".into(), value: Some(Value::Num(x)), mean: None, sd: None });
        let (models, _) = response_models(p);
        let prob = Problem::new(p, &s, models)?;
        let best = prob.solve(1, warm.as_deref());
        let Some((pt, e)) = best.into_iter().next() else { continue };
        warm = Some(pt.clone());
        env_values.push(x);
        sols.push(pt);
        ds.push(e.d);
    }
    // Polynomial fits of each numeric controlled setting that is not held
    // vs the factor.
    let mut fits = Vec::new();
    let decision: Vec<usize> = p
        .factors
        .iter()
        .enumerate()
        .filter(|(_, g)| g.role == Role::Controlled && !settings.fixed.contains_key(&g.id) && matches!(g.kind, FactorKind::Continuous { .. } | FactorKind::Discrete { .. } | FactorKind::Mixture { .. }))
        .map(|(i, _)| i)
        .collect();
    for &d in &decision {
        let ys: Vec<f64> = sols.iter().filter_map(|pt| p.decode(d, pt[d]?).as_num()).collect();
        if ys.len() != env_values.len() || ys.len() < 3 {
            continue;
        }
        let deg = if ys.len() >= 6 { 2 } else { 1 };
        let rows: Vec<Vec<f64>> = env_values.iter().map(|x| (0..=deg).map(|k| x.powi(k as i32)).collect()).collect();
        let x = crate::linalg::Mat::from_rows(&rows);
        let dec = crate::linalg::LsqDecomp::new(&x, 1e-10);
        let b = dec.solve(&ys);
        let mut coef = vec![0.0; deg + 1];
        for (k, &c) in dec.kept.iter().enumerate() {
            coef[c] = b[k];
        }
        let fitted: Vec<f64> = env_values.iter().map(|x| coef.iter().enumerate().map(|(k, c)| c * x.powi(k as i32)).sum()).collect();
        let m = stats::mean(&ys);
        let sst: f64 = ys.iter().map(|y| (y - m).powi(2)).sum();
        let sse: f64 = ys.iter().zip(&fitted).map(|(a, b)| (a - b).powi(2)).sum();
        let r2 = if sst > 1e-14 { 1.0 - sse / sst } else { 1.0 };
        fits.push((d, coef, r2));
    }
    Ok(ControlLaw { env_values, settings: sols, desirability: ds, fits })
}

#[cfg(test)]
mod tests {
    use super::rank;

    #[test]
    fn positive_d_ranks_above_zero_d() {
        for soft in [-5.0, 0.0, 0.7, 1.0, 1e6] {
            assert!(rank(1e-12, 0.0) > rank(0.0, soft), "soft = {soft}");
            assert!(rank(1e-300, 0.0) > rank(0.0, soft), "soft = {soft}");
        }
        assert!(rank(0.5, 0.0) > rank(0.1, 0.0));
    }
}
