//! Uncertainty of predictions: the distribution of the response of a new run
//! at a point, the probability that the run lies within given limits, and
//! random draws of single runs for simulation.

use std::sync::OnceLock;

use crate::linalg::{Mat, sym_eigen};
use crate::model::glm::linkinv;
use crate::project::{Distribution, Link, Transform};
use crate::rng::Rng;
use crate::stats;

/// Distribution of the response of a new run at a point.
#[derive(Clone, Copy, Debug)]
pub enum Predictive {
    /// Normal linear and mixed models: on the transformed scale the response
    /// is `loc + scale * T` with `df` degrees of freedom (the prediction
    /// interval's distribution); the response is its inverse transform.
    T { loc: f64, scale: f64, df: f64, transform: Transform },
    /// Generalised linear models: given the mean linkinv(eta), the response
    /// has the distribution of the family; eta is normal with mean `eta` and
    /// standard deviation `se`, the uncertainty of the fitted model.
    Glm { eta: f64, se: f64, model: GlmModel },
    /// No distribution of single runs (quasi-likelihood).
    None,
}

/// Distribution of single runs of a GLM response with a given mean.
#[derive(Clone, Copy, Debug)]
pub struct GlmModel {
    pub distribution: Distribution,
    pub link: Link,
    /// Binomial: trials of a new run; the response is the proportion.
    pub trials: f64,
    /// Negative binomial shape.
    pub theta: f64,
    /// Gamma dispersion (the shape is its inverse).
    pub dispersion: f64,
}

/// Distribution of single runs around the mean of a model, for simulation.
#[derive(Clone, Copy, Debug)]
pub enum RunModel {
    /// Normal on the transformed scale with this standard deviation.
    Normal { sd: f64, transform: Transform },
    Glm(GlmModel),
    None,
}

/// Bounds of the counts k with lo <= k / per <= hi; the limits count as met
/// within 1e-9 of a count (0.7 * 10 is 7.000000000000001).
fn count_bounds(lo: f64, hi: f64, per: f64) -> (f64, f64) {
    ((lo * per - 1e-9).ceil().max(0.0), (hi * per + 1e-9).floor())
}

impl GlmModel {
    /// Cumulative distribution of the count (or of the value for the gamma)
    /// at `k` for mean `mu`.
    fn cdf(&self, mu: f64, k: f64) -> f64 {
        if k < 0.0 {
            return 0.0;
        }
        if k.is_infinite() {
            return 1.0;
        }
        match self.distribution {
            Distribution::Binomial => {
                let m = self.trials;
                if k >= m || mu <= 0.0 {
                    1.0
                } else if mu >= 1.0 {
                    0.0
                } else {
                    stats::inc_beta(m - k, k + 1.0, 1.0 - mu)
                }
            }
            Distribution::Poisson => {
                if mu <= 0.0 { 1.0 } else { stats::inc_gamma_q(k + 1.0, mu) }
            }
            Distribution::NegativeBinomial => {
                if mu <= 0.0 { 1.0 } else { stats::inc_beta(self.theta, k + 1.0, self.theta / (self.theta + mu)) }
            }
            Distribution::Gamma => {
                let a = 1.0 / self.dispersion;
                if k <= 0.0 { 0.0 } else { stats::inc_gamma_p(a, a * k / mu) }
            }
            Distribution::Normal => f64::NAN,
        }
    }

    /// P(lo <= Y <= hi) for a single run with mean `mu`.
    pub fn prob_between(&self, mu: f64, lo: f64, hi: f64) -> f64 {
        if !(lo <= hi) {
            return 0.0;
        }
        let p = match self.distribution {
            Distribution::Gamma => self.cdf(mu, hi) - self.cdf(mu, lo),
            Distribution::Binomial => {
                let (a, b) = count_bounds(lo, hi, self.trials);
                if a > b { 0.0 } else { self.cdf(mu, b) - self.cdf(mu, a - 1.0) }
            }
            _ => {
                let (a, b) = count_bounds(lo, hi, 1.0);
                if a > b { 0.0 } else { self.cdf(mu, b) - self.cdf(mu, a - 1.0) }
            }
        };
        p.clamp(0.0, 1.0)
    }

    /// A single run with mean `mu`: the count by inversion of its cumulative
    /// distribution (a proportion for the binomial), the gamma value by
    /// Marsaglia and Tsang's method.
    pub fn sample(&self, mu: f64, rng: &mut Rng) -> f64 {
        match self.distribution {
            Distribution::Gamma => {
                let a = 1.0 / self.dispersion;
                gamma_draw(rng, a) * mu / a
            }
            Distribution::Binomial => {
                let u = rng.uniform();
                let m = self.trials;
                invert_discrete(u, |k| self.cdf(mu, k), (m * mu + 5.0 * (m * mu * (1.0 - mu)).sqrt() + 5.0).min(m), m) / m
            }
            Distribution::Poisson | Distribution::NegativeBinomial => {
                let u = rng.uniform();
                let var = if self.distribution == Distribution::Poisson { mu } else { mu + mu * mu / self.theta };
                invert_discrete(u, |k| self.cdf(mu, k), mu + 5.0 * var.sqrt() + 5.0, f64::INFINITY)
            }
            Distribution::Normal => f64::NAN,
        }
    }
}

/// Smallest count k with cdf(k) >= u: doubling from `start` until the upper
/// end holds, then bisection.
fn invert_discrete(u: f64, cdf: impl Fn(f64) -> f64, start: f64, max: f64) -> f64 {
    let mut hi = start.floor().max(0.0).min(max);
    while hi < max && cdf(hi) < u {
        hi = (2.0 * hi + 1.0).min(max);
    }
    let mut lo = -1.0;
    while hi - lo > 1.0 {
        let mid = (0.5 * (lo + hi)).floor();
        if cdf(mid) >= u {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    hi
}

/// Gamma variate with shape `a` and scale 1 (Marsaglia and Tsang; shapes
/// below 1 through a + 1 and U^(1/a)).
pub fn gamma_draw(rng: &mut Rng, a: f64) -> f64 {
    if a < 1.0 {
        let u = rng.uniform().max(1e-300);
        return gamma_draw(rng, a + 1.0) * u.powf(1.0 / a);
    }
    let d = a - 1.0 / 3.0;
    let c = 1.0 / (9.0 * d).sqrt();
    loop {
        let x = rng.normal();
        let v = 1.0 + c * x;
        if v <= 0.0 {
            continue;
        }
        let v = v * v * v;
        let u = rng.uniform();
        if u < 1.0 - 0.0331 * x.powi(4) || u.max(1e-300).ln() < 0.5 * x * x + d * (1.0 - v + v.ln()) {
            return d * v;
        }
    }
}

/// Nodes and weights of Gauss-Hermite quadrature for the standard normal
/// distribution (Golub-Welsch, 40 nodes): sum w f(x) approximates E f(Z).
fn hermite() -> &'static [(f64, f64)] {
    static NODES: OnceLock<Vec<(f64, f64)>> = OnceLock::new();
    NODES.get_or_init(|| {
        let n = 40;
        let mut j = Mat::zeros(n, n);
        for k in 1..n {
            let b = (k as f64).sqrt();
            j[(k - 1, k)] = b;
            j[(k, k - 1)] = b;
        }
        let (vals, vecs) = sym_eigen(&j);
        let mut nodes: Vec<(f64, f64)> = (0..n).map(|i| (vals[i], vecs[(0, i)] * vecs[(0, i)])).collect();
        nodes.sort_by(|a, b| a.0.total_cmp(&b.0));
        nodes
    })
}

/// P(lo <= inverse(Z) <= hi) for Z with distribution function `cdf`. The
/// inverse transform is monotone on each side of 0, so the z axis is cut
/// where it crosses a limit (at the transformed limits) and at 0 for the
/// transforms with a pole; each piece lies entirely within or outside the
/// limits, which a point inside it decides.
fn interval_prob(tr: Transform, lo: f64, hi: f64, cdf: &dyn Fn(f64) -> f64) -> f64 {
    if !(lo <= hi) {
        return 0.0;
    }
    let mut cuts: Vec<f64> = [tr.apply(lo), tr.apply(hi)].into_iter().filter(|z| z.is_finite()).collect();
    if tr.decreasing() {
        cuts.push(0.0);
    }
    cuts.sort_by(f64::total_cmp);
    cuts.dedup();
    let at = |z: f64| {
        if z == f64::NEG_INFINITY {
            0.0
        } else if z == f64::INFINITY {
            1.0
        } else {
            cdf(z)
        }
    };
    let mut p = 0.0;
    let mut prev = f64::NEG_INFINITY;
    for k in 0..=cuts.len() {
        let next = cuts.get(k).copied().unwrap_or(f64::INFINITY);
        let mid = match (prev.is_finite(), next.is_finite()) {
            (true, true) => 0.5 * (prev + next),
            (true, false) => prev + prev.abs().max(1.0),
            (false, true) => next - next.abs().max(1.0),
            (false, false) => 0.0,
        };
        let y = tr.inverse(mid);
        if y >= lo && y <= hi {
            p += at(next) - at(prev);
        }
        prev = next;
    }
    p.clamp(0.0, 1.0)
}

impl Predictive {
    /// P(lo <= Y <= hi) for the response Y of a new run; either limit may
    /// be infinite. NaN without a distribution.
    pub fn prob_between(&self, lo: f64, hi: f64) -> f64 {
        match *self {
            Predictive::T { loc, scale, df, transform } => {
                if !(df > 0.0) || !loc.is_finite() || !(scale >= 0.0) {
                    return f64::NAN;
                }
                let cdf = |z: f64| {
                    if scale > 0.0 {
                        stats::t_cdf((z - loc) / scale, df)
                    } else if z >= loc {
                        1.0
                    } else {
                        0.0
                    }
                };
                interval_prob(transform, lo, hi, &cdf)
            }
            Predictive::Glm { eta, se, model } => {
                if !eta.is_finite() || !(se >= 0.0) {
                    return f64::NAN;
                }
                let p: f64 = hermite().iter().map(|&(x, w)| w * model.prob_between(linkinv(model.link, eta + se * x), lo, hi)).sum();
                p.clamp(0.0, 1.0)
            }
            Predictive::None => f64::NAN,
        }
    }
}

impl RunModel {
    /// A single run around the linear predictor `eta` (transformed scale or
    /// link scale), on the response scale.
    pub fn sample(&self, eta: f64, rng: &mut Rng) -> f64 {
        match *self {
            RunModel::Normal { sd, transform } => transform.inverse(eta + sd * rng.normal()),
            RunModel::Glm(m) => m.sample(linkinv(m.link, eta), rng),
            RunModel::None => f64::NAN,
        }
    }
}

/// Quantile of sorted values (R's default, type 7: linear interpolation
/// between order statistics).
pub fn quantile_sorted(s: &[f64], p: f64) -> f64 {
    if s.is_empty() {
        return f64::NAN;
    }
    let h = (s.len() - 1) as f64 * p;
    let i = h.floor() as usize;
    let j = (i + 1).min(s.len() - 1);
    // Equal neighbours (infinite ones too) need no interpolation.
    if s[i] == s[j] {
        return s[i];
    }
    s[i] + (h - i as f64) * (s[j] - s[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hermite_integrates_normal_moments() {
        let m = |k: i32| hermite().iter().map(|&(x, w)| w * x.powi(k)).sum::<f64>();
        assert!((m(0) - 1.0).abs() < 1e-13);
        assert!(m(1).abs() < 1e-12);
        assert!((m(2) - 1.0).abs() < 1e-12);
        assert!((m(4) - 3.0).abs() < 1e-11);
    }

    #[test]
    fn interval_probability_of_transformed_t() {
        let t = |transform| Predictive::T { loc: 1.0, scale: 0.5, df: 8.0, transform };
        // Untransformed: P(0 <= Y <= 2) = 2 F(2) - 1.
        let p = t(Transform::None).prob_between(0.0, 2.0);
        assert!((p - (2.0 * stats::t_cdf(2.0, 8.0) - 1.0)).abs() < 1e-14);
        // Log: Y = exp(Z), limits below 0 do not bind.
        let p = t(Transform::Ln).prob_between(-5.0, 1f64.exp());
        assert!((p - 0.5).abs() < 1e-14);
        // Inverse: Y = 1 / Z for Z > 0 and ∞ for Z <= 0 (beyond every
        // positive response), so P(Y >= 1) = P(Z <= 1) and
        // P(Y <= 2) = P(Z >= 0.5).
        let p = t(Transform::Inverse).prob_between(1.0, f64::INFINITY);
        assert!((p - 0.5).abs() < 1e-14);
        let p = t(Transform::Inverse).prob_between(0.0, 2.0);
        assert!((p - (1.0 - stats::t_cdf(-1.0, 8.0))).abs() < 1e-14);
        // Square root: Y = max(Z, 0)^2 is 0 for Z <= 0.
        let p = t(Transform::Sqrt).prob_between(0.0, 1.0);
        assert!((p - 0.5).abs() < 1e-14);
    }

    #[test]
    fn discrete_limits_include_the_counts_on_them() {
        let m = GlmModel { distribution: Distribution::Poisson, link: Link::Log, trials: 1.0, theta: f64::INFINITY, dispersion: 1.0 };
        let mu: f64 = 3.0;
        let pmf = |k: i32| (-mu).exp() * mu.powi(k) / (1..=k).map(f64::from).product::<f64>();
        assert!((m.prob_between(mu, 2.0, 4.0) - (pmf(2) + pmf(3) + pmf(4))).abs() < 1e-12);
        assert!((m.prob_between(mu, f64::NEG_INFINITY, 0.0) - pmf(0)).abs() < 1e-12);
        let b = GlmModel { distribution: Distribution::Binomial, link: Link::Logit, trials: 10.0, theta: f64::INFINITY, dispersion: 1.0 };
        // 0.7 of 10 trials is 7 successes, included.
        let p7 = 120.0 * 0.4f64.powi(7) * 0.6f64.powi(3);
        let p_ge7: f64 = (7..=10).map(|k| {
            let c = [1.0, 10.0, 45.0, 120.0, 210.0, 252.0, 210.0, 120.0, 45.0, 10.0, 1.0][k as usize];
            c * 0.4f64.powi(k) * 0.6f64.powi(10 - k)
        }).sum();
        assert!((b.prob_between(0.4, 0.7, 1.0) - p_ge7).abs() < 1e-12, "{} {p7}", b.prob_between(0.4, 0.7, 1.0));
    }

    #[test]
    fn samples_follow_their_distribution() {
        let mut rng = Rng::new(7);
        let n = 20000;
        let g = GlmModel { distribution: Distribution::NegativeBinomial, link: Link::Log, trials: 1.0, theta: 2.0, dispersion: 1.0 };
        let v: Vec<f64> = (0..n).map(|_| g.sample(4.0, &mut rng)).collect();
        let m = stats::mean(&v);
        let var = stats::variance(&v);
        assert!((m - 4.0).abs() < 4.0 * (12.0f64 / n as f64).sqrt(), "{m}");
        assert!((var - 12.0).abs() < 1.5, "{var}");
        let gm = GlmModel { distribution: Distribution::Gamma, link: Link::Log, trials: 1.0, theta: 1.0, dispersion: 0.25 };
        let v: Vec<f64> = (0..n).map(|_| gm.sample(2.0, &mut rng)).collect();
        assert!((stats::mean(&v) - 2.0).abs() < 0.03);
        assert!((stats::variance(&v) - 1.0).abs() < 0.06);
        let s: Vec<f64> = (0..n).map(|_| gamma_draw(&mut rng, 0.5)).collect();
        assert!((stats::mean(&s) - 0.5).abs() < 0.03);
    }
}
