//! Regression tests for the numerical fixes in `linalg` and `stats`.
//! Reference values come from R (`pbeta` with the small tail requested
//! directly, so that R's own cancellation does not enter).

use sdoe::linalg::{LsqDecomp, Mat, cholesky, determinant, inverse, inverse_spd, solve, sym_eigen};
use sdoe::stats::*;

fn rel(a: f64, b: f64) -> f64 {
    ((a - b) / b).abs()
}

fn hilbert(n: usize) -> Mat {
    Mat::from_rows(&(0..n).map(|i| (0..n).map(|j| 1.0 / (i + j + 1) as f64).collect()).collect::<Vec<_>>())
}

#[test]
fn inverse_rejects_ill_conditioned() {
    // Hilbert(8) has cond ~1.5e10: accepted and accurate to the expected level.
    let h8 = hilbert(8);
    let inv = inverse(&h8).expect("Hilbert(8) is invertible");
    let p = h8.matmul(&inv);
    for i in 0..8 {
        for j in 0..8 {
            let e = if i == j { 1.0 } else { 0.0 };
            assert!((p[(i, j)] - e).abs() < 1e-5);
        }
    }
    // Hilbert(12), cond ~1.7e16, and a 1e-14 perturbation of a rank-1 matrix.
    assert!(inverse(&hilbert(12)).is_none());
    assert!(inverse_spd(&hilbert(12)).is_none());
    assert!(inverse(&hilbert(14)).is_none());
    let near = Mat::from_rows(&[vec![1.0, 1.0], vec![1.0, 1.0 + 1e-14]]);
    assert!(inverse(&near).is_none());
    assert!(inverse_spd(&near).is_none());
}

#[test]
fn inverse_spd_is_scale_invariant() {
    // A well-conditioned matrix with wildly different column scales.
    let s = [1e-150, 1.0, 1e150];
    let base = Mat::from_rows(&[vec![4.0, 1.0, 0.5], vec![1.0, 3.0, 0.2], vec![0.5, 0.2, 2.0]]);
    let mut a = Mat::zeros(3, 3);
    for i in 0..3 {
        for j in 0..3 {
            a[(i, j)] = base[(i, j)] * s[i] * s[j];
        }
    }
    let inv = inverse_spd(&a).expect("scaled SPD matrix is invertible");
    let binv = inverse_spd(&base).unwrap();
    for i in 0..3 {
        for j in 0..3 {
            assert!(rel(inv[(i, j)] * s[i] * s[j], binv[(i, j)]) < 1e-12);
        }
    }
}

#[test]
fn shape_errors_do_not_panic() {
    let wide = Mat::from_rows(&[vec![1.0, 2.0, 3.0], vec![4.0, 5.0, 6.0]]);
    assert!(inverse(&wide).is_none());
    assert!(inverse_spd(&wide).is_none());
    assert!(cholesky(&wide).is_none());
    assert!(determinant(&wide).is_nan());
    assert!(sym_eigen(&wide).0.iter().all(|v| v.is_nan()));
    let a = Mat::from_rows(&[vec![2.0, 1.0], vec![1.0, 2.0]]);
    assert!(solve(&a, &[1.0, 2.0, 3.0]).is_none());
    let nan = Mat::from_rows(&[vec![f64::NAN, 1.0], vec![1.0, 2.0]]);
    assert!(sym_eigen(&nan).0.iter().all(|v| v.is_nan()));
    assert!(correlation(&[1.0, 2.0, 3.0], &[1.0, 2.0]).is_nan());
}

#[test]
fn solve_refines() {
    // Hilbert(9), cond ~4.9e11: refinement keeps the residual at rounding level.
    let h = hilbert(9);
    let x_true: Vec<f64> = (0..9).map(|i| (i + 1) as f64).collect();
    let b = h.mul_vec(&x_true);
    let x = solve(&h, &b).unwrap();
    let r: f64 = h.mul_vec(&x).iter().zip(&b).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
    assert!(r < 4e-15, "residual {r}");
}

#[test]
fn lsq_reports_nonfinite_columns() {
    let x = Mat::from_rows(&[
        vec![1.0, f64::NAN, 1.0],
        vec![1.0, 2.0, 2.0],
        vec![1.0, 3.0, 4.0],
        vec![1.0, 5.0, 3.0],
    ]);
    let d = LsqDecomp::new(&x, 1e-8);
    assert_eq!(d.kept, vec![0, 2]);
    assert_eq!(d.nonfinite, vec![1]);
    assert!(d.dropped.contains(&1));
    // An infinite column does not affect the scale test of the others.
    let x = Mat::from_rows(&[vec![1.0, f64::INFINITY], vec![1.0, 2.0], vec![1.0, 3.0]]);
    let d = LsqDecomp::new(&x, 1e-8);
    assert_eq!(d.kept, vec![0]);
    assert_eq!(d.nonfinite, vec![1]);
}

#[test]
fn t_large_df_keeps_precision() {
    // R: pbeta(t^2/(df+t^2), 0.5, df/2, lower.tail = FALSE)
    assert!(rel(t_two_sided_p(1e-5, 1e6), 0.99999202115638686) < 1e-12);
    assert!(rel(t_two_sided_p(1.0, 1e10), 0.31731050788711079) < 1e-10);
    assert!(rel(t_two_sided_p(2.5, 7.0), 0.040992218585752874) < 1e-12);
    assert!(rel(t_two_sided_p(40.0, 3.0), 3.4380680789158174e-05) < 1e-12);
    let q = t_quantile(0.975, 1e12);
    assert!(rel(q, normal_quantile(0.975)) < 1e-10, "{q}");
    assert!((t_cdf(q, 1e12) - 0.975).abs() < 1e-14);
    assert!(rel(t_quantile(0.975, 30.0), 2.0422724563012378) < 1e-12);
    assert!(rel(t_quantile(1e-10, 3.0), -2225.7692846830946) < 1e-10);
}

#[test]
fn t_extreme_quantiles_are_consistent() {
    // df < 1 with extreme p: the quantile is either infinite (beyond f64) or
    // reproduces p through the CDF.
    for &(p, df) in &[(0.975, 1e-3), (1e-100, 0.5), (1e-300, 1.0), (0.975, 1e300), (0.999, 0.05)] {
        let q = t_quantile(p, df);
        assert!(!q.is_nan(), "p={p} df={df}");
        if q.is_finite() {
            let c = t_cdf(q, df);
            assert!(rel(c, p) < 1e-9 || (1.0 - c - (1.0 - p)).abs() < 1e-12, "p={p} df={df} q={q} cdf={c}");
        }
    }
    // R: qt(1e-300, 1) = -tan(pi/2 - pi*1e-300) = -3.18e299
    assert!(rel(t_quantile(1e-300, 1.0), -1.0 / (std::f64::consts::PI * 1e-300)) < 1e-9);
    assert!(!t_cdf(1e200, 3.0).is_nan());
    assert_eq!(t_cdf(1e200, 3.0), 1.0);
}

#[test]
fn f_tails_keep_precision() {
    // R: pbeta(1/(1e16+1), 0.5, 5e5, lower.tail = FALSE)
    assert!(rel(f_cdf(1e10, 1e6, 1.0), 0.99999202115638686) < 1e-12);
    assert!(rel(f_sf(1e-8, 1.0, 1e6), 0.99992021156399979) < 1e-12);
    assert!(rel(f_cdf(1e-300, 2.0, 3.0), 1.0000000000000237e-300) < 1e-12);
    // Infinite degrees of freedom: chi-square limits.
    assert!(rel(f_cdf(4.0, 2.0, f64::INFINITY), 0.98168436111126578) < 1e-12);
    assert!(rel(f_cdf(0.5, f64::INFINITY, 4.0), 0.091578194443670935) < 1e-12);
    assert!(rel(f_sf(3.2, 3.0, 12.0), 0.062277550565349664) < 1e-10);
    // A quantile reproduces its probability through the CDF.
    for &(p, d1, d2) in &[(0.95, 1e-3, 5.0), (1e-10, 3.0, 7.0), (1.0 - 1e-10, 3.0, 7.0), (0.5, 1e6, 1e6)] {
        let q = f_quantile(p, d1, d2);
        assert!(q.is_finite(), "p={p}");
        if p > 0.5 {
            assert!(rel(f_sf(q, d1, d2), 1.0 - p) < 1e-8, "p={p} q={q}");
        } else {
            assert!(rel(f_cdf(q, d1, d2), p) < 1e-8, "p={p} q={q}");
        }
    }
}

#[test]
fn noncentral_f_small_tail_and_edges() {
    // R: sum(dpois(j, 40) * pbeta(3000/3020, 1.5 + j, 10, lower.tail = FALSE))
    assert!(rel(noncentral_f_sf(1000.0, 3.0, 20.0, 80.0), 3.0281665890654042e-12) < 1e-8);
    assert!(rel(noncentral_f_sf(3.0, 4.0, 10.0, 8.0), 0.48822012119518166) < 1e-10);
    assert_eq!(noncentral_f_sf(f64::INFINITY, 3.0, 20.0, 5.0), 0.0);
    assert!(noncentral_f_sf(2.0, 3.0, 20.0, f64::NAN).is_nan());
}

#[test]
fn incomplete_gamma_large_shape() {
    // R: pgamma(1e10, 1e10), pgamma(1e8 + 1e4, 1e8), pgamma(1e12, 1e12)
    assert!(rel(inc_gamma_p(1e10, 1e10), 0.50000132980760137) < 1e-10);
    // R: pgamma(1e8 + k * 1e4, shape = 1e8) and the upper tails; the Rust
    // argument order is (shape, x), k = 1, 3, 5, 6, 10
    assert!(rel(inc_gamma_p(1e8, 1e8 + 1e4), 0.84134474647179891) < 1e-9);
    assert!(rel(inc_gamma_q(1e8, 1e8 + 3e4), 0.0013510801016019564) < 1e-8);
    assert!(rel(inc_gamma_q(1e8, 1e8 + 5e4), 2.8784296868527812e-07) < 1e-6);
    assert!(rel(inc_gamma_q(1e8, 1e8 + 6e4), 9.9369848273425569e-10) < 1e-8);
    assert!(rel(inc_gamma_q(1e8, 1e8 + 1e5), 7.8778561785784111e-24) < 1e-8);
    assert!(rel(inc_gamma_p(1e8, 1e8 - 3e4), 0.0013487164491615515) < 1e-8);
    assert!(rel(inc_beta(1e9, 1e9, 0.5), 0.5) < 1e-10);
    // R: pbeta(0.50001, 1e9, 1e9)
    assert!(rel(inc_beta(1e9, 1e9, 0.50001), 0.81445331523124576) < 1e-9);
    // R: pbeta(0.3, 50, 80) and its upper tail
    let (lo, up) = beta_tails(50.0, 80.0, 0.3, 0.7);
    assert!(rel(lo, 0.020700287911373343) < 1e-12);
    assert!(rel(up, 0.97929971208862665) < 1e-12);
    assert!(inc_beta(0.0, 1.0, 0.5).is_nan());
}

#[test]
fn normal_quantile_subnormal() {
    // R: qnorm(1e-320), qnorm(1e-300)
    assert!(rel(normal_quantile(1e-320), -38.269125343032648) < 1e-8);
    assert!(rel(normal_quantile(1e-300), -37.047096299361201) < 1e-12);
}
