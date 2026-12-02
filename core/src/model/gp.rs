//! Gaussian-process (kriging) models for space-filling and computer
//! experiments: a constant mean plus a stationary Gaussian process with a
//! product correlation over the coded factors, as `DiceKriging::km` with
//! `formula = ~1`. Correlation functions (θ the range of each factor):
//!
//! - `gauss`: exp(-h² / (2 θ²))
//! - `matern5_2`: (1 + √5 |h| / θ + 5 h² / (3 θ²)) exp(-√5 |h| / θ)
//!
//! The ranges, and with a nugget the share α = σ² / (σ² + τ²) of the
//! process variance in the total, are estimated by maximum likelihood (the
//! mean and the variance concentrated out) with BFGS and exact gradients from
//! several starts. Predictions are the universal-kriging mean and standard
//! deviation (`predict.km(type = "UK")`), without the nugget.

use crate::linalg::{Mat, cholesky, chol_logdet, lower_inverse};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Kernel {
    #[default]
    Gauss,
    Matern52,
}

impl Kernel {
    pub fn label(self) -> &'static str {
        match self {
            Kernel::Gauss => "Gaussian",
            Kernel::Matern52 => "Matérn 5/2",
        }
    }
    pub fn parse(s: &str) -> Option<Kernel> {
        match s {
            "gauss" | "gaussian" => Some(Kernel::Gauss),
            "matern52" | "matern5_2" => Some(Kernel::Matern52),
            _ => None,
        }
    }
    /// Correlation in one dimension and its derivative with respect to θ.
    fn corr(self, h: f64, theta: f64) -> (f64, f64) {
        match self {
            Kernel::Gauss => {
                let c = (-h * h / (2.0 * theta * theta)).exp();
                (c, c * h * h / (theta * theta * theta))
            }
            Kernel::Matern52 => {
                let a = 5f64.sqrt() * h.abs() / theta;
                let e = (-a).exp();
                ((1.0 + a + a * a / 3.0) * e, a * a * (1.0 + a) / (3.0 * theta) * e)
            }
        }
    }
}

/// A Gaussian-process model as stored in the project.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct GpSpec {
    #[serde(default)]
    pub kernel: Kernel,
    /// Estimate a nugget (noise) variance; without it the predictor
    /// interpolates the data.
    #[serde(default)]
    pub nugget: bool,
}

/// A fitted Gaussian process.
#[derive(Clone, Debug)]
pub struct GpInfo {
    pub kernel: Kernel,
    pub nugget: bool,
    /// Coded design (one row per run) and responses.
    pub x: Mat,
    pub y: Vec<f64>,
    pub theta: Vec<f64>,
    /// Share of the process variance in the total (1 without a nugget).
    pub alpha: f64,
    pub beta: f64,
    /// Process variance σ² and nugget variance τ².
    pub sigma2: f64,
    pub tau2: f64,
    /// Log-likelihood at the estimates.
    pub loglik: f64,
    /// R^-1 (y - β) with R the correlation of the data (nugget included).
    w: Vec<f64>,
    /// Inverse Cholesky factor of R, and R^-1 1.
    linv: Mat,
    rinv_one: Vec<f64>,
    one_rinv_one: f64,
    /// Leave-one-out predictions and standard deviations.
    pub loo: Vec<f64>,
    pub loo_sd: Vec<f64>,
    /// Model-row columns of the factors: (column, factor index).
    pub cols: Vec<(usize, usize)>,
    /// Bounds of the ranges.
    pub lower: Vec<f64>,
    pub upper: Vec<f64>,
}

fn corr_matrix(kernel: Kernel, x: &Mat, theta: &[f64], alpha: f64, grads: bool) -> (Mat, Vec<Mat>) {
    let (n, d) = (x.rows, x.cols);
    let mut r = Mat::zeros(n, n);
    let mut dr: Vec<Mat> = if grads { (0..d).map(|_| Mat::zeros(n, n)).collect() } else { Vec::new() };
    let mut parts = vec![(0.0, 0.0); d];
    for i in 0..n {
        r[(i, i)] = 1.0;
        for j in 0..i {
            let mut c = 1.0;
            for k in 0..d {
                parts[k] = kernel.corr(x[(i, k)] - x[(j, k)], theta[k]);
                c *= parts[k].0;
            }
            let v = alpha * c;
            r[(i, j)] = v;
            r[(j, i)] = v;
            if grads {
                for k in 0..d {
                    let mut g = alpha * parts[k].1;
                    for (m, pm) in parts.iter().enumerate() {
                        if m != k {
                            g *= pm.0;
                        }
                    }
                    dr[k][(i, j)] = g;
                    dr[k][(j, i)] = g;
                }
            }
        }
    }
    (r, dr)
}

/// Concentrated -2 log-likelihood (without the constant n (1 + ln 2π)) and,
/// with `grads`, its gradient in θ (and α with a nugget).
struct Lik {
    value: f64,
    grad: Vec<f64>,
    beta: f64,
    sigma2_total: f64,
    linv: Mat,
    w: Vec<f64>,
    rinv_one: Vec<f64>,
    one_rinv_one: f64,
}

fn neg2_loglik(kernel: Kernel, x: &Mat, y: &[f64], theta: &[f64], alpha: f64, nugget: bool, grads: bool) -> Option<Lik> {
    let n = y.len();
    let (r, dr) = corr_matrix(kernel, x, theta, alpha, grads);
    let l = cholesky(&r)?;
    let logdet = chol_logdet(&l);
    let linv = lower_inverse(&l);
    let rinv = linv.transpose().matmul(&linv);
    let one = vec![1.0; n];
    let rinv_one = rinv.mul_vec(&one);
    let one_rinv_one: f64 = rinv_one.iter().sum();
    let beta = rinv_one.iter().zip(y).map(|(a, b)| a * b).sum::<f64>() / one_rinv_one;
    let e: Vec<f64> = y.iter().map(|v| v - beta).collect();
    let w = rinv.mul_vec(&e);
    let q: f64 = e.iter().zip(&w).map(|(a, b)| a * b).sum();
    if !(q > 0.0) {
        return None;
    }
    let value = n as f64 * (q / n as f64).ln() + logdet;
    let mut grad = Vec::new();
    if grads {
        let deriv = |m: &Mat| -> f64 {
            // tr(R^-1 M) - n w'M w / q
            let mut tr = 0.0;
            for i in 0..n {
                for j in 0..n {
                    tr += rinv[(i, j)] * m[(j, i)];
                }
            }
            tr - n as f64 * m.quad_form(&w) / q
        };
        for m in &dr {
            grad.push(deriv(m));
        }
        if nugget {
            // dR/dα = C - I = (R - I) / α off the diagonal.
            let mut m = r.clone();
            for i in 0..n {
                m[(i, i)] = 0.0;
            }
            m.data.iter_mut().for_each(|v| *v /= alpha);
            grad.push(deriv(&m));
        }
    }
    Some(Lik { value, grad, beta, sigma2_total: q / n as f64, linv, w, rinv_one, one_rinv_one })
}

fn sigmoid(z: f64) -> f64 {
    1.0 / (1.0 + (-z).exp())
}

/// Smallest nugget share 1 − α.
const MIN_NUGGET: f64 = 1e-8;

/// Maps unconstrained z to the parameters (θ in the bounds, α in
/// [0.01, 1 − 1e-8]) and the derivative of each parameter with respect to
/// its z. The nugget share 1 − α is on a log scale, so that the search
/// resolves small nuggets (α near 1) as well as large ones.
fn params_of(z: &[f64], lower: &[f64], upper: &[f64], nugget: bool) -> (Vec<f64>, f64, Vec<f64>) {
    let d = lower.len();
    let mut theta = Vec::with_capacity(d);
    let mut jac = Vec::with_capacity(z.len());
    for k in 0..d {
        // Log scale between the bounds.
        let s = sigmoid(z[k]);
        let (a, b) = (lower[k].ln(), upper[k].ln());
        let t = (a + (b - a) * s).exp();
        theta.push(t);
        jac.push(t * (b - a) * s * (1.0 - s));
    }
    let alpha = if nugget {
        let s = sigmoid(z[d]);
        let (a, b) = (MIN_NUGGET.ln(), 0.99f64.ln());
        let u = (a + (b - a) * s).exp();
        jac.push(-u * (b - a) * s * (1.0 - s));
        1.0 - u
    } else {
        1.0
    };
    (theta, alpha, jac)
}

/// BFGS on f(z) with gradient g(z), from `z0`.
fn bfgs(f: &dyn Fn(&[f64]) -> Option<(f64, Vec<f64>)>, z0: &[f64]) -> Option<(Vec<f64>, f64)> {
    let m = z0.len();
    let mut z = z0.to_vec();
    let (mut fv, mut g) = f(&z)?;
    let mut h = Mat::identity(m);
    for _ in 0..300 {
        if crate::cancel::cancelled() {
            return None;
        }
        let gn = g.iter().map(|v| v.abs()).fold(0.0, f64::max);
        if gn < 1e-9 {
            break;
        }
        let mut dir: Vec<f64> = h.mul_vec(&g).iter().map(|v| -v).collect();
        let mut slope: f64 = dir.iter().zip(&g).map(|(a, b)| a * b).sum();
        if slope >= 0.0 {
            h = Mat::identity(m);
            dir = g.iter().map(|v| -v).collect();
            slope = -g.iter().map(|v| v * v).sum::<f64>();
        }
        // Step no longer than 3 in any coordinate.
        let big = dir.iter().map(|v| v.abs()).fold(0.0, f64::max);
        let mut step = if big > 3.0 { 3.0 / big } else { 1.0 };
        let mut next = None;
        for _ in 0..40 {
            let zt: Vec<f64> = z.iter().zip(&dir).map(|(a, b)| a + step * b).collect();
            if let Some((ft, gt)) = f(&zt) {
                if ft <= fv + 1e-4 * step * slope {
                    next = Some((zt, ft, gt));
                    break;
                }
            }
            step *= 0.5;
        }
        let Some((zn, fnew, gnew)) = next else { break };
        let s: Vec<f64> = zn.iter().zip(&z).map(|(a, b)| a - b).collect();
        let yv: Vec<f64> = gnew.iter().zip(&g).map(|(a, b)| a - b).collect();
        let sy: f64 = s.iter().zip(&yv).map(|(a, b)| a * b).sum();
        let done = (fv - fnew).abs() <= 1e-12 * (1.0 + fv.abs());
        z = zn;
        fv = fnew;
        g = gnew;
        if sy > 1e-12 {
            // H <- (I - ρ s y') H (I - ρ y s') + ρ s s'
            let rho = 1.0 / sy;
            let hy = h.mul_vec(&yv);
            let yhy: f64 = yv.iter().zip(&hy).map(|(a, b)| a * b).sum();
            for i in 0..m {
                for j in 0..m {
                    h[(i, j)] += -rho * (s[i] * hy[j] + hy[i] * s[j]) + (rho * rho * yhy + rho) * s[i] * s[j];
                }
            }
        }
        if done {
            break;
        }
    }
    Some((z, fv))
}

impl GpInfo {
    /// Fits the process to the coded design `x` and responses `y`.
    pub fn fit(kernel: Kernel, nugget: bool, x: &Mat, y: &[f64], cols: Vec<(usize, usize)>) -> Result<GpInfo, String> {
        let (n, d) = (x.rows, x.cols);
        if d == 0 {
            return Err("a Gaussian process needs at least one factor".into());
        }
        if n < d + 3 {
            return Err(format!("{n} runs for {d} factors; a Gaussian process needs at least {}", d + 3));
        }
        // Bounds of the ranges: from 1e-3 to 2 times the span of each factor
        // in the data (DiceKriging's upper bound).
        let mut lower = Vec::new();
        let mut upper = Vec::new();
        for k in 0..d {
            let c = x.col(k);
            let span = c.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - c.iter().cloned().fold(f64::INFINITY, f64::min);
            if !(span > 0.0) {
                return Err("a factor of the Gaussian process is constant over the runs".into());
            }
            lower.push(1e-3 * span);
            upper.push(2.0 * span);
        }
        let nz = d + usize::from(nugget);
        let obj = |z: &[f64]| -> Option<(f64, Vec<f64>)> {
            let (theta, alpha, jac) = params_of(z, &lower, &upper, nugget);
            let lk = neg2_loglik(kernel, x, y, &theta, alpha, nugget, true)?;
            Some((lk.value, lk.grad.iter().zip(&jac).map(|(g, j)| g * j).collect()))
        };
        if !nugget {
            // Runs at the same settings make the correlation matrix singular.
            let mut dup = 0;
            for i in 0..n {
                if (0..i).any(|j| (0..d).all(|k| (x[(i, k)] - x[(j, k)]).abs() <= 1e-12 * (upper[k] / 2.0))) {
                    dup += 1;
                }
            }
            if dup > 0 {
                return Err(format!(
                    "{dup} runs repeat the factor settings of other runs; a Gaussian process without a nugget interpolates and cannot take them: turn on the nugget"
                ));
            }
        }
        // Starts: Halton points in the z box (-2, 2), plus the centre; with
        // a nugget, also starts with a small and a large nugget.
        let mut starts: Vec<Vec<f64>> = vec![vec![0.0; nz]];
        for h in crate::design::filling::halton(11, nz, 1) {
            starts.push(h.iter().map(|u| -2.0 + 4.0 * u).collect());
        }
        if nugget {
            for h in crate::design::filling::halton(4, d, 7) {
                for zn in [-5.0, 5.0] {
                    let mut s: Vec<f64> = h.iter().map(|u| -2.0 + 4.0 * u).collect();
                    s.push(zn);
                    starts.push(s);
                }
            }
        }
        let mut best: Option<(Vec<f64>, f64)> = None;
        for s in &starts {
            if let Some((z, v)) = bfgs(&obj, s) {
                if v.is_finite() && best.as_ref().is_none_or(|b| v < b.1 - 1e-10 * (1.0 + b.1.abs())) {
                    best = Some((z, v));
                }
            }
        }
        let (z, _) = best.ok_or("the likelihood of the Gaussian process cannot be computed (singular correlation matrix); add a nugget")?;
        let (theta, alpha, _) = params_of(&z, &lower, &upper, nugget);
        Self::with_params(kernel, nugget, x, y, &theta, alpha, cols, lower, upper)
    }

    /// The process with given ranges and α.
    #[allow(clippy::too_many_arguments)]
    pub fn with_params(kernel: Kernel, nugget: bool, x: &Mat, y: &[f64], theta: &[f64], alpha: f64, cols: Vec<(usize, usize)>, lower: Vec<f64>, upper: Vec<f64>) -> Result<GpInfo, String> {
        let n = y.len();
        let lk = neg2_loglik(kernel, x, y, theta, alpha, nugget, false).ok_or("singular correlation matrix")?;
        let total = lk.sigma2_total;
        let loglik = -0.5 * (lk.value + n as f64 * (1.0 + (2.0 * std::f64::consts::PI).ln()));
        // Leave-one-out with the trend re-estimated: Q = R^-1 - R^-1 1 1'R^-1 / (1'R^-1 1);
        // e_i = (Q y)_i / Q_ii, var_i = σ²_total / Q_ii.
        let rinv = lk.linv.transpose().matmul(&lk.linv);
        let mut q = rinv.clone();
        for i in 0..n {
            for j in 0..n {
                q[(i, j)] -= lk.rinv_one[i] * lk.rinv_one[j] / lk.one_rinv_one;
            }
        }
        let qy = q.mul_vec(y);
        let loo: Vec<f64> = (0..n).map(|i| y[i] - qy[i] / q[(i, i)]).collect();
        let loo_sd: Vec<f64> = (0..n).map(|i| (total / q[(i, i)]).sqrt()).collect();
        Ok(GpInfo {
            kernel,
            nugget,
            x: x.clone(),
            y: y.to_vec(),
            theta: theta.to_vec(),
            alpha,
            beta: lk.beta,
            sigma2: alpha * total,
            tau2: (1.0 - alpha) * total,
            loglik,
            w: lk.w,
            linv: lk.linv,
            rinv_one: lk.rinv_one,
            one_rinv_one: lk.one_rinv_one,
            loo,
            loo_sd,
            cols,
            lower,
            upper,
        })
    }

    /// Universal-kriging mean and standard deviation at the coded point
    /// `xc` (the nugget not included).
    pub fn predict(&self, xc: &[f64]) -> (f64, f64) {
        let n = self.x.rows;
        let d = self.x.cols;
        let total = self.sigma2 + self.tau2;
        // Correlations with the data (relative to the total variance).
        let c: Vec<f64> = (0..n)
            .map(|i| {
                let mut v = self.alpha;
                for k in 0..d {
                    v *= self.kernel.corr(xc[k] - self.x[(i, k)], self.theta[k]).0;
                }
                v
            })
            .collect();
        let mean = self.beta + c.iter().zip(&self.w).map(|(a, b)| a * b).sum::<f64>();
        let lc = self.linv.mul_vec(&c);
        let crc: f64 = lc.iter().map(|v| v * v).sum();
        let one_rc: f64 = self.rinv_one.iter().zip(&c).map(|(a, b)| a * b).sum();
        let s2 = total * (self.alpha - crc + (1.0 - one_rc).powi(2) / self.one_rinv_one);
        (mean, s2.max(0.0).sqrt())
    }

    /// Coded point of a model row.
    pub fn x_of_row(&self, row: &[f64]) -> Vec<f64> {
        self.cols.iter().map(|&(c, _)| row[c]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradient_matches_differences() {
        let x = Mat::from_rows(&[vec![-1.0, -0.6], vec![-0.3, 0.9], vec![0.2, -0.1], vec![0.8, 0.5], vec![1.0, -1.0], vec![-0.7, 0.1], vec![0.4, 0.95]]);
        let y = [1.2, 0.4, 0.9, 1.7, 2.2, 0.8, 1.1];
        for kernel in [Kernel::Gauss, Kernel::Matern52] {
            for nugget in [false, true] {
                let (lo, hi) = (vec![0.002, 0.002], vec![4.0, 4.0]);
                let z = vec![0.3, -0.4, 0.5];
                let z = &z[..2 + usize::from(nugget)];
                let f = |z: &[f64]| {
                    let (t, a, j) = params_of(z, &lo, &hi, nugget);
                    let l = neg2_loglik(kernel, &x, &y, &t, a, nugget, true).unwrap();
                    (l.value, l.grad.iter().zip(&j).map(|(g, j)| g * j).collect::<Vec<f64>>())
                };
                let (_, g) = f(z);
                for k in 0..z.len() {
                    let h = 1e-6;
                    let mut zp = z.to_vec();
                    zp[k] += h;
                    let mut zm = z.to_vec();
                    zm[k] -= h;
                    let num = (f(&zp).0 - f(&zm).0) / (2.0 * h);
                    assert!((g[k] - num).abs() < 1e-5 * (1.0 + num.abs()), "{kernel:?} {nugget} {k}: {} vs {num}", g[k]);
                }
            }
        }
    }
}
