//! Linear mixed models with random intercepts: restricted maximum
//! likelihood (REML) for the variance components, generalised least squares
//! for the fixed effects, best linear unbiased predictions of the random
//! effects, and Satterthwaite degrees of freedom for tests and intervals.
//!
//! The covariance of the response is V = sigma^2 (I + sum_k gamma_k Z_k Z_k'),
//! where Z_k assigns each run to its group of random factor k (whole plots,
//! random blocks) and gamma_k = sigma_k^2 / sigma^2 is a variance ratio.

use crate::linalg::{Mat, cholesky, chol_logdet, dot, inverse_spd, sym_eigen};

/// Largest log variance ratio searched; smaller ratios than exp(-LOG_MIN)
/// count as 0 (a variance component on the boundary).
const LOG_MAX: f64 = 9.0;
const LOG_MIN: f64 = -14.0;
/// Variance ratios below this count as 0.
pub const MIN_RATIO: f64 = 1e-6;

/// I + sum_k gamma_k Z_k Z_k'.
fn vtilde(n: usize, groups: &[Vec<usize>], gammas: &[f64]) -> Mat {
    let mut v = Mat::identity(n);
    for (g, &gam) in groups.iter().zip(gammas) {
        if gam == 0.0 {
            continue;
        }
        for i in 0..n {
            for j in 0..n {
                if g[i] == g[j] {
                    v[(i, j)] += gam;
                }
            }
        }
    }
    v
}

/// Solves L z = b for lower-triangular L.
fn forward(l: &Mat, b: &[f64]) -> Vec<f64> {
    let n = b.len();
    let mut z = vec![0.0; n];
    for i in 0..n {
        let s: f64 = (0..i).map(|j| l[(i, j)] * z[j]).sum();
        z[i] = (b[i] - s) / l[(i, i)];
    }
    z
}

/// The GLS fit for fixed variance ratios: coefficients, (X' Vt^-1 X)^-1,
/// the weighted residual sum of squares, log det Vt and log det X'Vt^-1 X.
struct Gls {
    beta: Vec<f64>,
    cov: Mat,
    rss: f64,
    logdet_v: f64,
    logdet_xvx: f64,
    vinv_r: Vec<f64>,
}

fn gls(x: &Mat, y: &[f64], groups: &[Vec<usize>], gammas: &[f64]) -> Option<Gls> {
    let n = y.len();
    let p = x.cols;
    let v = vtilde(n, groups, gammas);
    let l = cholesky(&v)?;
    let ys = forward(&l, y);
    let mut xs = Mat::zeros(n, p);
    for j in 0..p {
        let c = forward(&l, &x.col(j));
        for i in 0..n {
            xs[(i, j)] = c[i];
        }
    }
    let g = xs.gram();
    let gi = inverse_spd(&g)?;
    let beta = gi.mul_vec(&xs.t_mul_vec(&ys));
    let fit = xs.mul_vec(&beta);
    let rs: Vec<f64> = ys.iter().zip(&fit).map(|(a, b)| a - b).collect();
    let rss = dot(&rs, &rs);
    let lg = cholesky(&g)?;
    // Vt^-1 r = L'^-1 (L^-1 r): back substitution with L'.
    let mut vinv_r = vec![0.0; n];
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n).map(|j| l[(j, i)] * vinv_r[j]).sum();
        vinv_r[i] = (rs[i] - s) / l[(i, i)];
    }
    Some(Gls { beta, cov: gi, rss, logdet_v: chol_logdet(&l), logdet_xvx: chol_logdet(&lg), vinv_r })
}

/// -2 times the REML log-likelihood with sigma^2 profiled out, for the
/// variance ratios `gammas` (constants included).
fn reml_profiled(x: &Mat, y: &[f64], groups: &[Vec<usize>], gammas: &[f64]) -> f64 {
    let n = y.len() as f64;
    let p = x.cols as f64;
    match gls(x, y, groups, gammas) {
        Some(g) if g.rss > 0.0 => {
            let s2 = g.rss / (n - p);
            (n - p) * (2.0 * std::f64::consts::PI * s2).ln() + (n - p) + g.logdet_v + g.logdet_xvx
        }
        _ => f64::INFINITY,
    }
}

/// -2 REML log-likelihood for variances theta = (sigma^2, sigma_1^2, ...).
fn reml_theta(x: &Mat, y: &[f64], groups: &[Vec<usize>], theta: &[f64]) -> f64 {
    let n = y.len() as f64;
    let p = x.cols as f64;
    let s2 = theta[0];
    if !(s2 > 0.0) || theta[1..].iter().any(|&t| t < 0.0) {
        return f64::INFINITY;
    }
    let gammas: Vec<f64> = theta[1..].iter().map(|t| t / s2).collect();
    match gls(x, y, groups, &gammas) {
        Some(g) => (n - p) * (2.0 * std::f64::consts::PI).ln() + (n - p) * s2.ln() + g.logdet_v + g.logdet_xvx + g.rss / s2,
        None => f64::INFINITY,
    }
}

/// Exact derivatives with respect to the variances theta = (sigma^2,
/// sigma_1^2, ...) listed in `active`.
struct Derivs {
    /// Gradient and Hessian of the -2 REML log-likelihood.
    grad: Vec<f64>,
    hess: Mat,
    /// Derivatives of Cov(beta).
    dcov: Vec<Mat>,
}

/// V is linear in theta, V = sum_i theta_i V_i with V_0 = I and
/// V_k = Z_k Z_k', so with P = V^-1 - V^-1 X (X'V^-1 X)^-1 X'V^-1 and u = P y:
///   dD/dtheta_i = tr(P V_i) - u' V_i u,
///   d2D/dtheta_i dtheta_j = -tr(P V_i P V_j) + 2 (V_i u)' P (V_j u),
///   dCov(beta)/dtheta_i = B' V_i B with B = V^-1 X Cov(beta).
/// Finite differences of the deviance carry its rounding error divided by
/// the squared step, so the results would depend on the last bits of the
/// logarithms of the platform.
fn derivs(x: &Mat, y: &[f64], groups: &[Vec<usize>], theta: &[f64], active: &[usize]) -> Option<Derivs> {
    let n = y.len();
    let s2 = theta[0];
    let gam: Vec<f64> = theta[1..].iter().map(|t| t / s2).collect();
    let mut v = vtilde(n, groups, &gam);
    for e in v.data.iter_mut() {
        *e *= s2;
    }
    let vi = inverse_spd(&v)?;
    let vix = vi.matmul(x);
    let cov = inverse_spd(&x.transpose().matmul(&vix))?;
    let b = vix.matmul(&cov);
    let mut pm = vi;
    for r in 0..n {
        for c in 0..n {
            pm[(r, c)] -= dot(b.row(r), vix.row(c));
        }
    }
    // V_i w: w itself for the residual variance, else each entry replaced by
    // the sum over its group.
    let apply = |i: usize, w: &[f64]| -> Vec<f64> {
        if i == 0 {
            return w.to_vec();
        }
        let g = &groups[i - 1];
        let mut s = vec![0.0; g.iter().copied().max().map_or(0, |m| m + 1)];
        for r in 0..n {
            s[g[r]] += w[r];
        }
        (0..n).map(|r| s[g[r]]).collect()
    };
    // Row r of P V_i is V_i times row r of P (both are symmetric).
    let pv: Vec<Mat> = active
        .iter()
        .map(|&i| {
            let mut m = Mat::zeros(n, n);
            for r in 0..n {
                m.row_mut(r).copy_from_slice(&apply(i, pm.row(r)));
            }
            m
        })
        .collect();
    let u = pm.mul_vec(y);
    let w: Vec<Vec<f64>> = active.iter().map(|&i| apply(i, &u)).collect();
    let pw: Vec<Vec<f64>> = w.iter().map(|wi| pm.mul_vec(wi)).collect();
    let m = active.len();
    let grad: Vec<f64> = (0..m).map(|a| pv[a].trace() - dot(&u, &w[a])).collect();
    let mut hess = Mat::zeros(m, m);
    for a in 0..m {
        for c in 0..=a {
            let mut tr = 0.0;
            for r in 0..n {
                for s in 0..n {
                    tr += pv[a][(r, s)] * pv[c][(s, r)];
                }
            }
            let h = -tr + 2.0 * dot(&w[a], &pw[c]);
            hess[(a, c)] = h;
            hess[(c, a)] = h;
        }
    }
    let dcov = active
        .iter()
        .map(|&i| {
            if i == 0 {
                return b.gram();
            }
            let g = &groups[i - 1];
            let mut zb = Mat::zeros(g.iter().copied().max().map_or(0, |m| m + 1), x.cols);
            for r in 0..n {
                for c in 0..x.cols {
                    zb[(g[r], c)] += b[(r, c)];
                }
            }
            zb.gram()
        })
        .collect();
    Some(Derivs { grad, hess, dcov })
}

/// Golden-section minimisation on [a, b].
fn golden(f: &dyn Fn(f64) -> f64, mut a: f64, mut b: f64) -> f64 {
    let r = (5f64.sqrt() - 1.0) / 2.0;
    let mut c = b - r * (b - a);
    let mut d = a + r * (b - a);
    let (mut fc, mut fd) = (f(c), f(d));
    for _ in 0..200 {
        if (b - a).abs() < 1e-11 {
            break;
        }
        if fc < fd {
            b = d;
            d = c;
            fd = fc;
            c = b - r * (b - a);
            fc = f(c);
        } else {
            a = c;
            c = d;
            fc = fd;
            d = a + r * (b - a);
            fd = f(d);
        }
    }
    0.5 * (a + b)
}

/// REML estimates of the variance ratios (0 for components on the
/// boundary).
pub fn reml_ratios(x: &Mat, y: &[f64], groups: &[Vec<usize>]) -> Vec<f64> {
    let k = groups.len();
    let crit = |logs: &[f64]| {
        let gam: Vec<f64> = logs.iter().map(|&l| if l <= LOG_MIN { 0.0 } else { l.min(LOG_MAX).exp() }).collect();
        reml_profiled(x, y, groups, &gam)
    };
    let mut logs = vec![0.0; k];
    if k == 1 {
        // A coarse scan first: the profile can have a local minimum.
        let mut best = (f64::INFINITY, 0.0);
        let mut l = LOG_MIN;
        while l <= LOG_MAX {
            let v = crit(&[l]);
            if v < best.0 {
                best = (v, l);
            }
            l += 0.5;
        }
        logs[0] = golden(&|l| crit(&[l]), (best.1 - 0.5).max(LOG_MIN), (best.1 + 0.5).min(LOG_MAX));
    } else {
        logs = crate::optimize::nelder_mead(|v| crit(v), &logs, 1.0, 2000);
        // Coordinate refinement.
        for _ in 0..20 {
            for i in 0..k {
                let lo = (logs[i] - 2.0).max(LOG_MIN);
                let hi = (logs[i] + 2.0).min(LOG_MAX);
                let base = logs.clone();
                logs[i] = golden(
                    &|l| {
                        let mut t = base.clone();
                        t[i] = l;
                        crit(&t)
                    },
                    lo,
                    hi,
                );
            }
        }
    }
    let mut gam: Vec<f64> = logs.iter().map(|&l| l.clamp(LOG_MIN, LOG_MAX).exp()).collect();
    // Newton steps with exact derivatives on the variances off the boundary:
    // the profile is often flat, and the derivative-free search stops where
    // the criterion changes by less than its rounding, at a point that
    // depends on that rounding.
    let free: Vec<usize> = (0..k).filter(|&i| logs[i] > LOG_MIN + 0.5 && logs[i] < LOG_MAX - 0.5).collect();
    if !free.is_empty()
        && let Some(g) = gls(x, y, groups, &gam)
    {
        let s2 = g.rss / (y.len() - x.cols) as f64;
        let mut theta: Vec<f64> = std::iter::once(s2).chain(gam.iter().map(|v| v * s2)).collect();
        let active: Vec<usize> = std::iter::once(0).chain(free.iter().map(|i| i + 1)).collect();
        let mut f0 = reml_theta(x, y, groups, &theta);
        for _ in 0..30 {
            let Some(d) = derivs(x, y, groups, &theta, &active) else { break };
            let Some(hi) = inverse_spd(&d.hess) else { break };
            let step = hi.mul_vec(&d.grad);
            if active.iter().zip(&step).any(|(&i, s)| !s.is_finite() || s.abs() > 0.5 * theta[i]) {
                break;
            }
            let mut t = theta.clone();
            for (&i, s) in active.iter().zip(&step) {
                t[i] -= s;
            }
            // Near the optimum the criterion only changes by rounding.
            let f1 = reml_theta(x, y, groups, &t);
            if !(f1 <= f0 + 1e-9 * f0.abs().max(1.0)) {
                break;
            }
            theta = t;
            f0 = f1;
            if active.iter().zip(&step).all(|(&i, s)| s.abs() <= 1e-13 * theta[i]) {
                break;
            }
        }
        for &i in &free {
            gam[i] = theta[i + 1] / theta[0];
        }
    }
    // Ratios below MIN_RATIO count as 0; a component at the lower end of the
    // search is on the boundary when 0 fits at least as well.
    for i in 0..k {
        if logs[i] <= LOG_MIN + 0.5 {
            let mut z = gam.clone();
            z[i] = 0.0;
            if reml_profiled(x, y, groups, &z) <= reml_profiled(x, y, groups, &gam) + 1e-9 {
                gam = z;
            }
        }
    }
    for g in gam.iter_mut() {
        if *g < MIN_RATIO {
            *g = 0.0;
        }
    }
    gam
}

/// A fitted mixed model on the estimable columns `x`.
#[derive(Clone, Debug)]
pub struct MixedFit {
    pub beta: Vec<f64>,
    /// (X' Vt^-1 X)^-1: Cov(beta) is sigma^2 times this.
    pub cov_unscaled: Mat,
    pub sigma2: f64,
    pub gammas: Vec<f64>,
    /// -2 REML log-likelihood.
    pub reml: f64,
    /// -2 log-likelihood (maximum likelihood for the coefficients and
    /// sigma^2 at the REML variance ratios), for AICc and BIC.
    pub ml: f64,
    pub fitted_marginal: Vec<f64>,
    pub fitted: Vec<f64>,
    pub resid: Vec<f64>,
    /// Best linear unbiased predictions per random factor and group.
    pub blups: Vec<Vec<f64>>,
    /// Indices into theta = (sigma^2, sigma_1^2, ...) of the parameters off
    /// the boundary, their asymptotic covariance (twice the inverse Hessian of
    /// the REML deviance) and the derivatives of Cov(beta) with respect to
    /// them.
    pub active: Vec<usize>,
    pub a_cov: Option<Mat>,
    pub dcov: Vec<Mat>,
}

pub fn fit(x: &Mat, y: &[f64], groups: &[Vec<usize>]) -> Result<MixedFit, String> {
    let n = y.len();
    let p = x.cols;
    if n <= p {
        return Err("the mixed model needs more runs than coefficients".into());
    }
    let gammas = reml_ratios(x, y, groups);
    let g = gls(x, y, groups, &gammas).ok_or("the model matrix is singular for this response")?;
    let sigma2 = g.rss / (n - p) as f64;
    let reml = reml_profiled(x, y, groups, &gammas);
    let ml = n as f64 * (2.0 * std::f64::consts::PI * g.rss / n as f64).ln() + n as f64 + g.logdet_v;
    let fitted_marginal = x.mul_vec(&g.beta);
    // BLUP of group j of factor k: gamma_k * sum over its runs of Vt^-1 r.
    let mut blups = Vec::new();
    let mut fitted = fitted_marginal.clone();
    for (gk, &gam) in groups.iter().zip(&gammas) {
        let ng = gk.iter().copied().max().map(|m| m + 1).unwrap_or(0);
        let mut u = vec![0.0; ng];
        for i in 0..n {
            u[gk[i]] += gam * g.vinv_r[i];
        }
        for i in 0..n {
            fitted[i] += u[gk[i]];
        }
        blups.push(u);
    }
    let resid: Vec<f64> = y.iter().zip(&fitted).map(|(a, b)| a - b).collect();
    // Satterthwaite machinery on theta = (sigma^2, sigma_k^2).
    let theta: Vec<f64> = std::iter::once(sigma2).chain(gammas.iter().map(|g| g * sigma2)).collect();
    let active: Vec<usize> = (0..theta.len()).filter(|&i| i == 0 || theta[i] > 0.0).collect();
    let (a_cov, dcov) = match derivs(x, y, groups, &theta, &active) {
        Some(d) => {
            let a_cov = inverse_spd(&d.hess).map(|mut a| {
                for v in a.data.iter_mut() {
                    *v *= 2.0;
                }
                a
            });
            (a_cov, d.dcov)
        }
        None => (None, vec![]),
    };
    Ok(MixedFit { beta: g.beta, cov_unscaled: g.cov, sigma2, gammas, reml, ml, fitted_marginal, fitted, resid, blups, active, a_cov, dcov })
}

impl MixedFit {
    /// Satterthwaite degrees of freedom of the contrast l' beta (kept
    /// columns). With `new_run`, of the variance of a new observation in a
    /// new group: l' Cov(beta) l + sigma^2 + sum_k sigma_k^2.
    pub fn df(&self, l: &[f64], new_run: bool) -> f64 {
        let Some(a) = &self.a_cov else { return f64::NAN };
        let mut v = self.sigma2 * self.cov_unscaled.quad_form(l);
        let mut g: Vec<f64> = self.dcov.iter().map(|d| d.quad_form(l)).collect();
        if new_run {
            v += self.sigma2 * (1.0 + self.gammas.iter().sum::<f64>());
            for gi in g.iter_mut() {
                *gi += 1.0;
            }
        }
        let den = a.quad_form(&g);
        if den > 0.0 { 2.0 * v * v / den } else { f64::NAN }
    }

    /// F test of the rows of `lmat` (contrasts over the kept columns): the
    /// statistic, its numerator df and the Satterthwaite denominator df
    /// (lmerTest's method for several df: the eigen decomposition of the
    /// contrast covariance, one df per eigenvector, and
    /// E = sum nu_m / (nu_m - 2) over nu_m > 2, ddf = 2E / (E - q)).
    pub fn f_test(&self, lmat: &[Vec<f64>]) -> (f64, f64, f64) {
        let q = lmat.len();
        if q == 0 {
            return (f64::NAN, 0.0, f64::NAN);
        }
        let mut m = Mat::zeros(q, q);
        for a in 0..q {
            for b in 0..q {
                m[(a, b)] = self.sigma2 * self.cov_unscaled.bilinear(&lmat[a], &lmat[b]);
            }
        }
        let lb: Vec<f64> = lmat.iter().map(|l| dot(l, &self.beta)).collect();
        let (vals, vecs) = sym_eigen(&m);
        let mut f = 0.0;
        let mut nus = Vec::new();
        for i in 0..q {
            let d = vals[i];
            if !(d > 1e-12 * vals[0].abs().max(1e-300)) {
                continue;
            }
            let pv: Vec<f64> = (0..q).map(|r| vecs[(r, i)]).collect();
            let li: Vec<f64> = (0..self.beta.len()).map(|c| (0..q).map(|r| pv[r] * lmat[r][c]).sum()).collect();
            let t = dot(&pv, &lb);
            f += t * t / d;
            nus.push(self.df(&li, false));
        }
        let qe = nus.len() as f64;
        if qe == 0.0 {
            return (f64::NAN, 0.0, f64::NAN);
        }
        let f = f / qe;
        let ddf = if nus.len() == 1 {
            nus[0]
        } else {
            let e: f64 = nus.iter().filter(|&&v| v > 2.0).map(|v| v / (v - 2.0)).sum();
            if e > qe { 2.0 * e / (e - qe) } else { f64::NAN }
        };
        (f, qe, ddf)
    }
}

/// The data multiplied by L^-1, with L L' = I + sum_k gamma_k Z_k Z_k':
/// least squares on the result is generalised least squares with these
/// variance ratios.
pub fn whiten(x: &Mat, y: &[f64], groups: &[Vec<usize>], gammas: &[f64]) -> Option<(Mat, Vec<f64>)> {
    let n = y.len();
    let l = cholesky(&vtilde(n, groups, gammas))?;
    let ys = forward(&l, y);
    let mut xs = Mat::zeros(n, x.cols);
    for j in 0..x.cols {
        let c = forward(&l, &x.col(j));
        for i in 0..n {
            xs[(i, j)] = c[i];
        }
    }
    Some((xs, ys))
}

/// Group index of each row from the values of a random factor (equal keys
/// share a group); groups are numbered in order of first appearance.
pub fn group_indices(keys: &[i64]) -> Vec<usize> {
    let mut seen: Vec<i64> = Vec::new();
    keys.iter()
        .map(|k| match seen.iter().position(|s| s == k) {
            Some(i) => i,
            None => {
                seen.push(*k);
                seen.len() - 1
            }
        })
        .collect()
}
