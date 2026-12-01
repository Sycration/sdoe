//! Normal model with a variance model (a double generalised linear model):
//! y_i ~ N(x_i'beta, phi_i) with log phi_i = z_i'gamma. The mean is fitted by
//! weighted least squares with weights 1 / phi, the variance model by
//! restricted maximum likelihood (Fisher scoring on the REML score with its
//! exact information, damped by Levenberg's method), as in Smyth's
//! `statmod::remlscore`.

use crate::linalg::{Mat, chol_logdet, cholesky, dot, inverse_spd};

pub struct DglmFit {
    pub beta: Vec<f64>,
    /// (X' W X)^-1 with W = diag(1 / phi): the covariance of beta.
    pub cov_beta: Mat,
    pub gamma: Vec<f64>,
    /// Inverse of the REML information of gamma.
    pub cov_gamma: Mat,
    pub phi: Vec<f64>,
    /// Leverages of the weighted fit.
    pub h: Vec<f64>,
    pub fitted: Vec<f64>,
    /// -2 REML log-likelihood (constants included).
    pub reml: f64,
    /// -2 log-likelihood at the estimates.
    pub ml: f64,
    pub iterations: usize,
}

struct Wls {
    beta: Vec<f64>,
    cov: Mat,
    fitted: Vec<f64>,
    d: Vec<f64>,
    /// Hat matrix of the weighted fit.
    hat: Mat,
    logdet: f64,
}

fn wls(x: &Mat, y: &[f64], w: &[f64]) -> Option<Wls> {
    let (n, p) = (x.rows, x.cols);
    let mut xw = Mat::zeros(n, p);
    for i in 0..n {
        let s = w[i].sqrt();
        for j in 0..p {
            xw[(i, j)] = x[(i, j)] * s;
        }
    }
    let g = xw.gram();
    let l = cholesky(&g)?;
    let cov = inverse_spd(&g)?;
    let xty: Vec<f64> = (0..p).map(|j| (0..n).map(|i| x[(i, j)] * w[i] * y[i]).sum()).collect();
    let beta = cov.mul_vec(&xty);
    let fitted = x.mul_vec(&beta);
    let d = y.iter().zip(&fitted).map(|(a, b)| (a - b).powi(2)).collect();
    // H = Xw (X'WX)^-1 Xw'.
    let a = xw.matmul(&cov);
    let mut hat = Mat::zeros(n, n);
    for i in 0..n {
        for k in 0..n {
            hat[(i, k)] = dot(a.row(i), xw.row(k));
        }
    }
    Some(Wls { beta, cov, fitted, d, hat, logdet: chol_logdet(&l) })
}

/// Weighted least squares of `y` on the columns of `z` with weights `w`.
fn wls_coef(z: &Mat, y: &[f64], w: &[f64]) -> Option<Vec<f64>> {
    let q = z.cols;
    let mut g = Mat::zeros(q, q);
    let mut r = vec![0.0; q];
    for i in 0..z.rows {
        for a in 0..q {
            r[a] += w[i] * z[(i, a)] * y[i];
            for b in 0..q {
                g[(a, b)] += w[i] * z[(i, a)] * z[(i, b)];
            }
        }
    }
    Some(inverse_spd(&g)?.mul_vec(&r))
}

/// Fits the model; `x` and `z` must have full column rank.
pub fn fit(x: &Mat, y: &[f64], z: &Mat) -> Result<DglmFit, String> {
    let n = y.len();
    let q = z.cols;
    if n <= x.cols {
        return Err("the variance model needs more runs than mean coefficients".into());
    }
    let singular = || "the mean model is singular with the weights of the variance model".to_string();
    let const_ = n as f64 * (2.0 * std::f64::consts::PI).ln();
    // Start: unweighted fit, then least squares of log(d / (1 - h)) + 1.27
    // (the mean of the log of a chi-square on 1 df is -1.27) with weights
    // 1 - h.
    let f0 = wls(x, y, &vec![1.0; n]).ok_or_else(singular)?;
    let h0: Vec<f64> = (0..n).map(|i| f0.hat[(i, i)]).collect();
    if f0.d.iter().zip(&h0).any(|(d, h)| !(*d > 0.0) || !(*h < 1.0)) {
        return Err("the variance model needs residuals that are not 0 (a run with leverage 1 or a perfect fit)".into());
    }
    let zd: Vec<f64> = f0.d.iter().zip(&h0).map(|(d, h)| (d / (1.0 - h)).ln() + 1.27).collect();
    let wd: Vec<f64> = h0.iter().map(|h| 1.0 - h).collect();
    let mut gam = wls_coef(z, &zd, &wd).ok_or("the variance model is singular")?;
    let phi_of = |g: &[f64]| -> Vec<f64> { (0..n).map(|i| dot(z.row(i), g).exp()).collect() };
    let dev_of = |f: &Wls, phi: &[f64]| f.d.iter().zip(phi).map(|(d, p)| d / p + p.ln()).sum::<f64>() + const_ + f.logdet;
    let mut phi = phi_of(&gam);
    let mut fm = wls(x, y, &phi.iter().map(|p| 1.0 / p).collect::<Vec<_>>()).ok_or_else(singular)?;
    let mut dev = dev_of(&fm, &phi);
    let mut lambda = 0.0;
    let mut info = Mat::zeros(q, q);
    let mut iterations = 0;
    for iter in 1..=500 {
        iterations = iter;
        let h: Vec<f64> = (0..n).map(|i| fm.hat[(i, i)]).collect();
        // Information 1/2 Z' ((I - H) o (I - H)) Z and score
        // 1/2 Z' (d / phi - (1 - h)).
        for a in 0..q {
            for b in 0..=a {
                let mut s = 0.0;
                for i in 0..n {
                    for k in 0..n {
                        let m = if i == k { 1.0 - fm.hat[(i, k)] } else { -fm.hat[(i, k)] };
                        s += z[(i, a)] * m * m * z[(k, b)];
                    }
                }
                info[(a, b)] = s / 2.0;
                info[(b, a)] = s / 2.0;
            }
        }
        let maxinfo = (0..q).map(|a| info[(a, a)]).fold(0.0, f64::max);
        if iter == 1 {
            lambda = (0..q).map(|a| info[(a, a)]).sum::<f64>().abs() / q as f64 / q as f64;
        }
        let zd: Vec<f64> = (0..n).map(|i| (fm.d[i] - (1.0 - h[i]) * phi[i]) / phi[i]).collect();
        let dl: Vec<f64> = (0..q).map(|a| (0..n).map(|i| z[(i, a)] * zd[i]).sum::<f64>() / 2.0).collect();
        let gam_old = gam.clone();
        let dev_old = dev;
        let mut levels = 0;
        let mut dgam;
        loop {
            levels += 1;
            let mut m = info.clone();
            for a in 0..q {
                m[(a, a)] += lambda;
            }
            dgam = inverse_spd(&m).ok_or("the variance model is singular")?.mul_vec(&dl);
            gam = gam_old.iter().zip(&dgam).map(|(g, d)| g + d).collect();
            phi = phi_of(&gam);
            if let Some(f) = wls(x, y, &phi.iter().map(|p| 1.0 / p).collect::<Vec<_>>()) {
                let dv = dev_of(&f, &phi);
                if dv < dev_old - 1e-15 {
                    fm = f;
                    dev = dv;
                    break;
                }
            }
            if lambda / maxinfo > 1e15 {
                gam = gam_old.clone();
                phi = phi_of(&gam);
                break;
            }
            lambda *= 2.0;
        }
        if lambda / maxinfo > 1e15 {
            break;
        }
        if levels == 1 {
            lambda /= 10.0;
        }
        if dot(&dl, &dgam) < 1e-14 {
            break;
        }
    }
    // Undamped Fisher scoring to the zero of the score: the deviance only
    // fixes the optimum to the square root of its rounding.
    let info_score = |fm: &Wls, phi: &[f64]| -> (Mat, Vec<f64>) {
        let mut info = Mat::zeros(q, q);
        for a in 0..q {
            for b in 0..=a {
                let mut s = 0.0;
                for i in 0..n {
                    for k in 0..n {
                        let m = if i == k { 1.0 - fm.hat[(i, k)] } else { -fm.hat[(i, k)] };
                        s += z[(i, a)] * m * m * z[(k, b)];
                    }
                }
                info[(a, b)] = s / 2.0;
                info[(b, a)] = s / 2.0;
            }
        }
        let dl = (0..q).map(|a| (0..n).map(|i| z[(i, a)] * (fm.d[i] / phi[i] - (1.0 - fm.hat[(i, i)]))).sum::<f64>() / 2.0).collect();
        (info, dl)
    };
    for _ in 0..20 {
        let (inf, dl) = info_score(&fm, &phi);
        let Some(step) = inverse_spd(&inf).map(|m| m.mul_vec(&dl)) else { break };
        let next: Vec<f64> = gam.iter().zip(&step).map(|(g, d)| g + d).collect();
        let nphi = phi_of(&next);
        let Some(f) = wls(x, y, &nphi.iter().map(|p| 1.0 / p).collect::<Vec<_>>()) else { break };
        gam = next;
        phi = nphi;
        fm = f;
        let scale = 1.0 + gam.iter().fold(0.0f64, |m, g| m.max(g.abs()));
        if step.iter().all(|d| d.abs() < 1e-13 * scale) {
            break;
        }
    }
    let (info, _) = info_score(&fm, &phi);
    let dev = dev_of(&fm, &phi);
    let cov_gamma = inverse_spd(&info).ok_or("the variance model is singular")?;
    let h: Vec<f64> = (0..n).map(|i| fm.hat[(i, i)]).collect();
    let ml = fm.d.iter().zip(&phi).map(|(d, p)| d / p + p.ln()).sum::<f64>() + const_;
    Ok(DglmFit { beta: fm.beta, cov_beta: fm.cov, gamma: gam, cov_gamma, phi, h, fitted: fm.fitted, reml: dev, ml, iterations })
}
