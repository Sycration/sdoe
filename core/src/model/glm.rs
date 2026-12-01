//! Generalised linear models: iteratively reweighted least squares for the
//! binomial, Poisson, negative binomial and gamma distributions, with the
//! Firth correction for binomial (logit) and Poisson models.
//!
//! The binomial response is the proportion of successes, with the number of
//! trials as prior weight. Conventions follow R's `glm()` (deviance,
//! dispersion, AIC) and `MASS::glm.nb()` (theta by maximum likelihood).

use crate::linalg::{Mat, inverse_spd};
use crate::project::{Distribution, Family, Link};
use crate::stats;

/// Smallest probability or mean the links return, as in R's `binomial()`.
const EPS: f64 = f64::EPSILON;

pub fn linkinv(link: Link, eta: f64) -> f64 {
    match link {
        Link::Identity => eta,
        Link::Logit => {
            let e = eta.clamp(-30.0, 30.0);
            1.0 / (1.0 + (-e).exp())
        }
        Link::Probit => stats::normal_cdf(eta).clamp(EPS, 1.0 - EPS),
        Link::Cloglog => (-(-eta.min(700.0).exp()).exp_m1()).clamp(EPS, 1.0 - EPS),
        Link::Log => eta.min(700.0).exp().max(EPS),
    }
}

pub fn linkfun(link: Link, mu: f64) -> f64 {
    match link {
        Link::Identity => mu,
        Link::Logit => (mu / (1.0 - mu)).ln(),
        Link::Probit => stats::normal_quantile(mu),
        Link::Cloglog => (-(-mu).ln_1p()).ln(),
        Link::Log => mu.ln(),
    }
}

/// dμ/dη.
fn mu_eta(link: Link, eta: f64) -> f64 {
    match link {
        Link::Identity => 1.0,
        Link::Logit => {
            let e = eta.clamp(-30.0, 30.0);
            let m = 1.0 / (1.0 + (-e).exp());
            (m * (1.0 - m)).max(EPS)
        }
        Link::Probit => stats::normal_pdf(eta).max(EPS),
        Link::Cloglog => {
            let e = eta.min(700.0);
            (e - e.exp()).exp().max(EPS)
        }
        Link::Log => eta.min(700.0).exp().max(EPS),
    }
}

/// Variance function (per trial for the binomial).
fn variance(d: Distribution, mu: f64, theta: f64) -> f64 {
    match d {
        Distribution::Normal => 1.0,
        Distribution::Binomial => mu * (1.0 - mu),
        Distribution::Poisson => mu,
        Distribution::NegativeBinomial => mu + mu * mu / theta,
        Distribution::Gamma => mu * mu,
    }
}

/// y ln(y / mu), 0 at y = 0.
fn ylog(y: f64, mu: f64) -> f64 {
    if y > 0.0 { y * (y / mu).ln() } else { 0.0 }
}

/// Unit deviance of one observation (times its prior weight m).
fn unit_deviance(d: Distribution, y: f64, mu: f64, m: f64, theta: f64) -> f64 {
    match d {
        Distribution::Normal => m * (y - mu).powi(2),
        Distribution::Binomial => 2.0 * m * (ylog(y, mu) + ylog(1.0 - y, 1.0 - mu)),
        Distribution::Poisson => 2.0 * m * (ylog(y, mu) - (y - mu)),
        Distribution::NegativeBinomial => 2.0 * m * (ylog(y, mu) - (y + theta) * ((y + theta) / (mu + theta)).ln()),
        Distribution::Gamma => 2.0 * m * (-(y / mu).ln() + (y - mu) / mu),
    }
}

fn lchoose(n: f64, k: f64) -> f64 {
    stats::ln_gamma(n + 1.0) - stats::ln_gamma(k + 1.0) - stats::ln_gamma(n - k + 1.0)
}

/// Log-likelihood, as R's `family()$aic` and `MASS::glm.nb()` define it
/// (the gamma uses the dispersion deviance / n).
fn loglik(d: Distribution, y: &[f64], mu: &[f64], m: &[f64], theta: f64, deviance: f64) -> f64 {
    let n = y.len();
    let mut ll = 0.0;
    match d {
        Distribution::Normal => return f64::NAN,
        Distribution::Binomial => {
            for i in 0..n {
                let (k, t) = ((m[i] * y[i]).round(), m[i].round());
                ll += lchoose(t, k) + if k > 0.0 { k * mu[i].ln() } else { 0.0 } + if t - k > 0.0 { (t - k) * (1.0 - mu[i]).ln() } else { 0.0 };
            }
        }
        Distribution::Poisson => {
            for i in 0..n {
                ll += m[i] * (if y[i] > 0.0 { y[i] * mu[i].ln() } else { 0.0 } - mu[i] - stats::ln_gamma(y[i] + 1.0));
            }
        }
        Distribution::NegativeBinomial => {
            for i in 0..n {
                let yi = y[i];
                ll += m[i]
                    * (stats::ln_gamma(theta + yi) - stats::ln_gamma(theta) - stats::ln_gamma(yi + 1.0) + theta * theta.ln()
                        + if yi > 0.0 { yi * mu[i].ln() } else { 0.0 }
                        - (theta + yi) * (theta + mu[i]).ln());
            }
        }
        Distribution::Gamma => {
            let wsum: f64 = m.iter().sum();
            let disp = deviance / wsum;
            let shape = 1.0 / disp;
            for i in 0..n {
                let scale = mu[i] * disp;
                ll += m[i] * ((shape - 1.0) * y[i].ln() - y[i] / scale - stats::ln_gamma(shape) - shape * scale.ln());
            }
        }
    }
    ll
}

/// Result of a GLM fit on the kept columns of the model matrix.
#[derive(Clone, Debug)]
pub struct GlmFit {
    pub beta: Vec<f64>,
    /// (X'WX)^-1 at the estimate.
    pub cov_unscaled: Mat,
    pub eta: Vec<f64>,
    pub mu: Vec<f64>,
    /// Working weights at the estimate.
    pub w: Vec<f64>,
    pub deviance: f64,
    /// Signed deviance residuals.
    pub dev_resid: Vec<f64>,
    /// Pearson residuals.
    pub pearson: Vec<f64>,
    pub leverage: Vec<f64>,
    pub loglik: f64,
    /// Negative binomial: the shape theta; otherwise infinity.
    pub theta: f64,
    pub converged: bool,
    pub iterations: usize,
    /// Binomial: fitted probabilities numerically 0 or 1 (separation).
    pub separated: bool,
}

/// Weighted least squares X'WX and its inverse, and the coefficients for
/// working response z.
fn wls(x: &Mat, w: &[f64], z: &[f64]) -> Option<(Vec<f64>, Mat)> {
    let (n, p) = (x.rows, x.cols);
    let mut g = Mat::zeros(p, p);
    let mut b = vec![0.0; p];
    for i in 0..n {
        for a in 0..p {
            let xa = x[(i, a)] * w[i];
            b[a] += xa * z[i];
            for c in a..p {
                g[(a, c)] += xa * x[(i, c)];
            }
        }
    }
    for a in 0..p {
        for c in 0..a {
            g[(a, c)] = g[(c, a)];
        }
    }
    let gi = inverse_spd(&g)?;
    Some((gi.mul_vec(&b), gi))
}

fn hat(x: &Mat, w: &[f64], gi: &Mat) -> Vec<f64> {
    (0..x.rows)
        .map(|i| {
            let row: Vec<f64> = (0..x.cols).map(|j| x[(i, j)]).collect();
            w[i] * gi.quad_form(&row)
        })
        .collect()
}

/// Fits a GLM by IRLS. `x` holds the kept model columns, `y` the response
/// (proportions for the binomial), `m` the prior weights (trials for the
/// binomial). `theta` fixes the negative binomial shape; None estimates it.
pub fn fit(x: &Mat, y: &[f64], m: &[f64], fam: &Family, theta: Option<f64>) -> Result<GlmFit, String> {
    let d = fam.distribution;
    let link = fam.link();
    if d == Distribution::NegativeBinomial && theta.is_none() {
        return fit_negbin(x, y, m, fam);
    }
    let theta = theta.unwrap_or(f64::INFINITY);
    let n = y.len();
    let p = x.cols;
    let mut mu: Vec<f64> = (0..n)
        .map(|i| match d {
            Distribution::Binomial => (m[i] * y[i] + 0.5) / (m[i] + 1.0),
            Distribution::Poisson | Distribution::NegativeBinomial => y[i] + 0.1,
            _ => y[i],
        })
        .collect();
    let mut eta: Vec<f64> = mu.iter().map(|&v| linkfun(link, v)).collect();
    let dev_of = |mu: &[f64]| (0..n).map(|i| unit_deviance(d, y[i], mu[i], m[i], theta)).sum::<f64>();
    let mut dev = dev_of(&mu);
    let mut beta = vec![0.0; p];
    let mut lev = vec![0.0; n];
    let mut converged = false;
    let mut it = 0;
    let max_iter = 200;
    while it < max_iter {
        it += 1;
        let me: Vec<f64> = eta.iter().map(|&e| mu_eta(link, e)).collect();
        let w: Vec<f64> = (0..n).map(|i| m[i] * me[i] * me[i] / variance(d, mu[i], theta).max(EPS)).collect();
        let z: Vec<f64> = (0..n)
            .map(|i| {
                // Firth: the adjusted score adds h (1/2 - mu) per trial
                // (binomial, logit) or h / 2 (Poisson, log).
                let adj = if fam.firth {
                    match d {
                        Distribution::Binomial => lev[i] * (0.5 - mu[i]) / m[i],
                        _ => lev[i] / 2.0,
                    }
                } else {
                    0.0
                };
                eta[i] + (y[i] - mu[i] + adj) / me[i]
            })
            .collect();
        let Some((mut new_beta, gi)) = wls(x, &w, &z) else {
            return Err("the model matrix is singular for this response".into());
        };
        let new_eta_of = |b: &[f64]| x.mul_vec(b);
        let mut new_eta = new_eta_of(&new_beta);
        let mut new_mu: Vec<f64> = new_eta.iter().map(|&e| linkinv(link, e)).collect();
        let mut new_dev = dev_of(&new_mu);
        // Step halving while the deviance is not finite (or, without Firth,
        // rises).
        let mut halvings = 0;
        while (!new_dev.is_finite() || (!fam.firth && it > 1 && new_dev > dev * (1.0 + 1e-12) + 1e-12)) && halvings < 30 {
            for j in 0..p {
                new_beta[j] = 0.5 * (new_beta[j] + beta[j]);
            }
            new_eta = new_eta_of(&new_beta);
            new_mu = new_eta.iter().map(|&e| linkinv(link, e)).collect();
            new_dev = dev_of(&new_mu);
            halvings += 1;
        }
        let change = if fam.firth {
            new_beta.iter().zip(&beta).map(|(a, b)| (a - b).abs() / (b.abs() + 1e-3)).fold(0.0, f64::max)
        } else {
            (new_dev - dev).abs() / (new_dev.abs() + 0.1)
        };
        beta = new_beta;
        eta = new_eta;
        mu = new_mu;
        dev = new_dev;
        if fam.firth {
            let me: Vec<f64> = eta.iter().map(|&e| mu_eta(link, e)).collect();
            let w: Vec<f64> = (0..n).map(|i| m[i] * me[i] * me[i] / variance(d, mu[i], theta).max(EPS)).collect();
            if let Some((_, gi2)) = wls(x, &w, &z) {
                lev = hat(x, &w, &gi2);
            } else {
                lev = hat(x, &w, &gi);
            }
        }
        if it > 1 && change < 1e-13 {
            converged = true;
            break;
        }
    }
    let me: Vec<f64> = eta.iter().map(|&e| mu_eta(link, e)).collect();
    let w: Vec<f64> = (0..n).map(|i| m[i] * me[i] * me[i] / variance(d, mu[i], theta).max(EPS)).collect();
    let (_, cov) = wls(x, &w, &eta).ok_or("the model matrix is singular for this response")?;
    let leverage = hat(x, &w, &cov);
    let dev_resid: Vec<f64> = (0..n).map(|i| (y[i] - mu[i]).signum() * unit_deviance(d, y[i], mu[i], m[i], theta).max(0.0).sqrt()).collect();
    let pearson: Vec<f64> = (0..n).map(|i| (y[i] - mu[i]) * (m[i] / variance(d, mu[i], theta).max(EPS)).sqrt()).collect();
    let separated = d == Distribution::Binomial && mu.iter().any(|&v| v < 1e-8 || v > 1.0 - 1e-8) && !fam.firth;
    let ll = loglik(d, y, &mu, m, theta, dev);
    Ok(GlmFit { beta, cov_unscaled: cov, eta, mu, w, deviance: dev, dev_resid, pearson, leverage, loglik: ll, theta, converged, iterations: it, separated })
}

/// Negative binomial: alternates the fit for fixed theta and the maximum
/// likelihood estimate of theta, as `MASS::glm.nb()`.
fn fit_negbin(x: &Mat, y: &[f64], m: &[f64], fam: &Family) -> Result<GlmFit, String> {
    let pois = Family { distribution: Distribution::Poisson, link: Some(Link::Log), ..Default::default() };
    let start = fit(x, y, m, &pois, None)?;
    let mut theta = theta_ml(y, &start.mu, m, None);
    let mut cur = fit(x, y, m, fam, Some(theta))?;
    for _ in 0..200 {
        let t2 = theta_ml(y, &cur.mu, m, Some(theta));
        let next = fit(x, y, m, fam, Some(t2))?;
        let done = (t2 - theta).abs() <= 1e-12 * t2.abs().max(1.0) && (next.loglik - cur.loglik).abs() <= 1e-12 * cur.loglik.abs().max(1.0);
        theta = t2;
        cur = next;
        if done {
            break;
        }
    }
    if !theta.is_finite() || theta > 1e8 {
        return Err("the negative binomial shape grows without bound: the counts show no extra variation; use the Poisson distribution".into());
    }
    Ok(cur)
}

/// Maximum likelihood estimate of the negative binomial shape for fixed
/// means, by Newton's method from the moment estimate.
fn theta_ml(y: &[f64], mu: &[f64], m: &[f64], start: Option<f64>) -> f64 {
    let n: f64 = m.iter().sum();
    let mut t = start.unwrap_or_else(|| n / y.iter().zip(mu).zip(m).map(|((y, mu), w)| w * (y / mu - 1.0).powi(2)).sum::<f64>());
    if !(t.is_finite() && t > 0.0) {
        t = 1.0;
    }
    for _ in 0..200 {
        let mut score = 0.0;
        let mut info = 0.0;
        for i in 0..y.len() {
            let (yi, mi, w) = (y[i], mu[i], m[i]);
            score += w * (stats::digamma(t + yi) - stats::digamma(t) + t.ln() + 1.0 - (t + mi).ln() - (yi + t) / (mi + t));
            info += w * (-stats::trigamma(t + yi) + stats::trigamma(t) - 1.0 / t + 2.0 / (mi + t) - (yi + t) / (mi + t).powi(2));
        }
        let step = score / info;
        let mut next = t + step;
        if !(next > 0.0) {
            next = t / 2.0;
        }
        let done = (next - t).abs() <= 1e-14 * t.max(1.0);
        t = next;
        if done || t > 1e10 {
            break;
        }
    }
    t
}

/// Dispersion: the Pearson statistic over the residual df for the gamma and
/// quasi-likelihood models, 1 otherwise.
pub fn dispersion(fam: &Family, g: &GlmFit, df_resid: f64) -> f64 {
    if estimated_dispersion(fam) {
        if df_resid > 0.0 { g.pearson.iter().map(|r| r * r).sum::<f64>() / df_resid } else { f64::NAN }
    } else {
        1.0
    }
}

pub fn estimated_dispersion(fam: &Family) -> bool {
    fam.quasi || fam.distribution == Distribution::Gamma
}

/// Number of parameters for AIC: the coefficients plus the theta of the
/// negative binomial or the dispersion of the gamma.
pub fn parameter_count(fam: &Family, rank: usize) -> f64 {
    rank as f64 + if matches!(fam.distribution, Distribution::NegativeBinomial | Distribution::Gamma) { 1.0 } else { 0.0 }
}
