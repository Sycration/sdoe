//! Probability distributions and descriptive statistics.

use std::f64::consts::PI;

/// Natural logarithm of the absolute value of the gamma function, ln|Γ(x)|
/// (Lanczos approximation, g = 7). Non-positive integers give +∞.
pub fn ln_gamma(x: f64) -> f64 {
    const G: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    if x < 0.5 {
        if x == x.floor() {
            return f64::INFINITY;
        }
        // Reflection: Γ(x) Γ(1 - x) = π / sin(πx).
        (PI / (PI * x).sin().abs()).ln() - ln_gamma(1.0 - x)
    } else {
        let x = x - 1.0;
        let mut a = G[0];
        let t = x + 7.5;
        for (i, g) in G.iter().enumerate().skip(1) {
            a += g / (x + i as f64);
        }
        0.5 * (2.0 * PI).ln() + (x + 0.5) * t.ln() - t + a.ln()
    }
}

/// Continued fraction for the incomplete beta function (modified Lentz).
fn beta_cf(a: f64, b: f64, x: f64) -> f64 {
    const FPMIN: f64 = 1e-300;
    let qab = a + b;
    let qap = a + 1.0;
    let qam = a - 1.0;
    let mut c = 1.0;
    let mut d = 1.0 - qab * x / qap;
    if d.abs() < FPMIN {
        d = FPMIN;
    }
    d = 1.0 / d;
    let mut h = d;
    // Near the mode the fraction needs on the order of √max(a, b) terms.
    let iterations = 10_000 + (100.0 * a.max(b).max(0.0).sqrt()).min(1e8) as usize;
    for m in 1..iterations {
        let m = m as f64;
        let m2 = 2.0 * m;
        let aa = m * (b - m) * x / ((qam + m2) * (a + m2));
        d = 1.0 + aa * d;
        if d.abs() < FPMIN {
            d = FPMIN;
        }
        c = 1.0 + aa / c;
        if c.abs() < FPMIN {
            c = FPMIN;
        }
        d = 1.0 / d;
        h *= d * c;
        let aa = -(a + m) * (qab + m) * x / ((a + m2) * (qap + m2));
        d = 1.0 + aa * d;
        if d.abs() < FPMIN {
            d = FPMIN;
        }
        c = 1.0 + aa / c;
        if c.abs() < FPMIN {
            c = FPMIN;
        }
        d = 1.0 / d;
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < 1e-15 {
            break;
        }
    }
    h
}

/// Stirling-series remainder δ(x) = ln Γ(x) - [(x - 1/2) ln x - x + ln(2π)/2]
/// for x >= 8, accurate to about 1e-17.
fn stirling_delta(x: f64) -> f64 {
    let r = 1.0 / x;
    let r2 = r * r;
    r * (1.0 / 12.0 - r2 * (1.0 / 360.0 - r2 * (1.0 / 1260.0 - r2 * (1.0 / 1680.0 - r2 / 1188.0))))
}

/// ln Γ(a) - ln Γ(a + b) for a >= 8 and b > 0, without forming the two large
/// logarithms separately.
fn ln_gamma_ratio(a: f64, b: f64) -> f64 {
    let ab = a + b;
    -(a - 0.5) * (b / a).ln_1p() - b * ab.ln() + b + stirling_delta(a) - stirling_delta(ab)
}

/// ln B(a, b) = ln Γ(a) + ln Γ(b) - ln Γ(a + b).
pub fn ln_beta(a: f64, b: f64) -> f64 {
    let (lo, hi) = if a < b { (a, b) } else { (b, a) };
    if lo >= 8.0 {
        let ab = a + b;
        0.5 * (2.0 * PI).ln() + (a - 0.5) * (a / ab).ln() + (b - 0.5) * (b / ab).ln() - 0.5 * ab.ln()
            + stirling_delta(a)
            + stirling_delta(b)
            - stirling_delta(ab)
    } else if hi >= 8.0 {
        ln_gamma(lo) + ln_gamma_ratio(hi, lo)
    } else {
        ln_gamma(a) + ln_gamma(b) - ln_gamma(a + b)
    }
}

/// ln of x^a y^b / B(a, b), the prefactor of the incomplete beta continued
/// fraction, with y = 1 - x given separately. For large a and b the terms
/// are combined around the mode a / (a + b), so the result keeps its
/// absolute precision instead of losing it to the cancellation of large
/// logarithms.
fn beta_prefactor_ln(a: f64, b: f64, x: f64, y: f64) -> f64 {
    if a.min(b) >= 8.0 {
        let ab = a + b;
        // x (a + b) / a - 1 = (x b - y a) / a, and likewise for y.
        let d = x * b - y * a;
        a * (d / a).ln_1p() + b * (-d / b).ln_1p() + 0.5 * (a * b / ab).ln() - 0.5 * (2.0 * PI).ln()
            - (stirling_delta(a) + stirling_delta(b) - stirling_delta(ab))
    } else {
        let lx = if x > 0.5 { (-y).ln_1p() } else { x.ln() };
        let ly = if y > 0.5 { (-x).ln_1p() } else { y.ln() };
        a * lx + b * ly - ln_beta(a, b)
    }
}

/// Both tails of the regularised incomplete beta function: returns
/// (I_x(a, b), 1 - I_x(a, b)) with y = 1 - x passed in exactly. The smaller
/// tail comes directly from the continued fraction, so it keeps its relative
/// precision; the larger one is 1 minus the smaller one.
pub fn beta_tails(a: f64, b: f64, x: f64, y: f64) -> (f64, f64) {
    if x.is_nan() || y.is_nan() || a.is_nan() || b.is_nan() || !(a > 0.0) || !(b > 0.0) {
        return (f64::NAN, f64::NAN);
    }
    if x <= 0.0 {
        return (0.0, 1.0);
    }
    if y <= 0.0 {
        return (1.0, 0.0);
    }
    let bt = beta_prefactor_ln(a, b, x, y).exp();
    if x < (a + 1.0) / (a + b + 2.0) {
        let lower = (bt * beta_cf(a, b, x) / a).clamp(0.0, 1.0);
        (lower, 1.0 - lower)
    } else {
        let upper = (bt * beta_cf(b, a, y) / b).clamp(0.0, 1.0);
        (1.0 - upper, upper)
    }
}

/// Regularised incomplete beta function I_x(a, b). Returns NaN for a <= 0
/// or b <= 0.
pub fn inc_beta(a: f64, b: f64, x: f64) -> f64 {
    beta_tails(a, b, x, 1.0 - x).0
}

/// Iteration limit of the incomplete gamma series and continued fraction:
/// both need on the order of √a terms for large shape `a`.
fn gamma_iterations(a: f64) -> usize {
    10_000 + (100.0 * a.max(0.0).sqrt()).min(1e8) as usize
}

/// e^-x x^a / Γ(a), the prefactor of the incomplete gamma series and
/// continued fraction. For large a the exponent is formed as
/// a (ln(1 + t) - t) with t = (x - a) / a, which avoids the cancellation of
/// -x + a ln x - ln Γ(a) when all three terms are large.
fn gamma_prefactor(a: f64, x: f64) -> f64 {
    if a >= 8.0 {
        let t = (x - a) / a;
        (a * (t.ln_1p() - t) + 0.5 * a.ln() - 0.5 * (2.0 * PI).ln() - stirling_delta(a)).exp()
    } else {
        (-x + a * x.ln() - ln_gamma(a)).exp()
    }
}

/// Series for P(a, x), used for x < a + 1.
fn gamma_series(a: f64, x: f64) -> f64 {
    let mut ap = a;
    let mut sum = 1.0 / a;
    let mut del = sum;
    for _ in 0..gamma_iterations(a) {
        ap += 1.0;
        del *= x / ap;
        sum += del;
        if del.abs() < sum.abs() * 1e-16 {
            break;
        }
    }
    sum * gamma_prefactor(a, x)
}

/// Continued fraction for Q(a, x) (modified Lentz), used for x >= a + 1.
fn gamma_cf(a: f64, x: f64) -> f64 {
    const FPMIN: f64 = 1e-300;
    let mut b = x + 1.0 - a;
    let mut c = 1.0 / FPMIN;
    let mut d = 1.0 / b;
    let mut h = d;
    for i in 1..gamma_iterations(a) {
        let an = -(i as f64) * (i as f64 - a);
        b += 2.0;
        d = an * d + b;
        if d.abs() < FPMIN {
            d = FPMIN;
        }
        c = b + an / c;
        if c.abs() < FPMIN {
            c = FPMIN;
        }
        d = 1.0 / d;
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < 1e-16 {
            break;
        }
    }
    gamma_prefactor(a, x) * h
}

/// Chooses the series for P over the continued fraction for Q. The fraction
/// converges unreliably within a few standard deviations (√a) above the
/// mean for large a, so the series covers that band; Q = 1 - P there is
/// at least about 1e-7 and keeps about 9 significant digits.
fn use_gamma_series(a: f64, x: f64) -> bool {
    x < a + 1.0 || (a > 50.0 && x < a + 5.0 * a.sqrt())
}

/// Regularised lower incomplete gamma function P(a, x).
pub fn inc_gamma_p(a: f64, x: f64) -> f64 {
    if x.is_nan() || a.is_nan() || a <= 0.0 {
        return f64::NAN;
    }
    if x <= 0.0 {
        return 0.0;
    }
    if x.is_infinite() {
        return 1.0;
    }
    if use_gamma_series(a, x) { gamma_series(a, x) } else { 1.0 - gamma_cf(a, x) }
}

/// Regularised upper incomplete gamma function Q(a, x) = 1 - P(a, x),
/// computed without cancellation where Q is small.
pub fn inc_gamma_q(a: f64, x: f64) -> f64 {
    if x.is_nan() || a.is_nan() || a <= 0.0 {
        return f64::NAN;
    }
    if x <= 0.0 {
        return 1.0;
    }
    if x.is_infinite() {
        return 0.0;
    }
    if use_gamma_series(a, x) { 1.0 - gamma_series(a, x) } else { gamma_cf(a, x) }
}

pub fn erf(x: f64) -> f64 {
    if x >= 0.0 { inc_gamma_p(0.5, x * x) } else { -inc_gamma_p(0.5, x * x) }
}

/// Complementary error function 1 - erf(x), accurate in relative terms for
/// large positive x.
pub fn erfc(x: f64) -> f64 {
    if x >= 0.0 { inc_gamma_q(0.5, x * x) } else { 1.0 + inc_gamma_p(0.5, x * x) }
}

/// Standard normal CDF. The tail beyond |x| comes from Q(1/2, x²/2), so
/// lower-tail values keep full relative precision.
pub fn normal_cdf(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    let tail = 0.5 * inc_gamma_q(0.5, 0.5 * x * x);
    if x < 0.0 { tail } else { 1.0 - tail }
}

pub fn normal_pdf(x: f64) -> f64 {
    (-0.5 * x * x).exp() / (2.0 * PI).sqrt()
}

/// Inverse of the standard normal CDF (Acklam's algorithm with one Halley
/// step). Upper-half probabilities use the symmetry q(p) = -q(1 - p); 1 - p
/// is exact for p >= 0.5.
pub fn normal_quantile(p: f64) -> f64 {
    if p.is_nan() {
        return f64::NAN;
    }
    if p <= 0.0 {
        return f64::NEG_INFINITY;
    }
    if p >= 1.0 {
        return f64::INFINITY;
    }
    if p > 0.5 {
        return -normal_quantile(1.0 - p);
    }
    const A: [f64; 6] = [
        -3.969683028665376e+01,
        2.209460984245205e+02,
        -2.759285104469687e+02,
        1.383577518672690e+02,
        -3.066479806614716e+01,
        2.506628277459239e+00,
    ];
    const B: [f64; 5] = [
        -5.447609879822406e+01,
        1.615858368580409e+02,
        -1.556989798598866e+02,
        6.680131188771972e+01,
        -1.328068155288572e+01,
    ];
    const C: [f64; 6] = [
        -7.784894002430293e-03,
        -3.223964580411365e-01,
        -2.400758277161838e+00,
        -2.549732539343734e+00,
        4.374664141464968e+00,
        2.938163982698783e+00,
    ];
    const D: [f64; 4] = [
        7.784695709041462e-03,
        3.224671290700398e-01,
        2.445134137142996e+00,
        3.754408661907416e+00,
    ];
    let plow = 0.02425;
    let x = if p < plow {
        let q = (-2.0 * p.ln()).sqrt();
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    };
    let e = normal_cdf(x) - p;
    let u = e * (2.0 * PI).sqrt() * (x * x / 2.0).exp();
    let refined = x - u / (1.0 + x * u / 2.0);
    // For subnormal p the Halley step overflows; the unrefined value has a
    // relative error below 1.2e-9.
    if refined.is_finite() { refined } else { x }
}

/// Probability that a Student t variable with `df` degrees of freedom
/// exceeds |t| (one tail). The beta arguments df / (df + t²) and
/// t² / (df + t²) are both formed directly, without squaring t when |t| is
/// large, so neither one loses precision by subtraction from 1 or overflows.
fn t_tail(t: f64, df: f64) -> f64 {
    if df.is_infinite() {
        return normal_cdf(-t.abs());
    }
    let at = t.abs();
    if at.is_infinite() {
        return 0.0;
    }
    if df > 1e8 {
        // First-order expansion in 1/df (error O(df^-2)); the beta continued
        // fraction converges slowly for such large parameters.
        return normal_cdf(-at) + normal_pdf(at) * (at * at * at + at) / (4.0 * df);
    }
    let (x, y) = if at >= 1.0 {
        let r = df / at / at;
        if r < 1e-280 {
            // x = r / (1 + r) is near or below the smallest f64. The lower
            // tail is then x^a / (a B(a, b)) to first order, formed in logs.
            let a = df / 2.0;
            let ln_x = df.ln() - 2.0 * at.ln();
            return 0.5 * (a * ln_x - a.ln() - ln_beta(a, 0.5)).exp();
        }
        (r / (1.0 + r), 1.0 / (1.0 + r))
    } else {
        let s = at * at;
        (df / (df + s), s / (df + s))
    };
    0.5 * beta_tails(df / 2.0, 0.5, x, y).0
}

/// Student t cumulative distribution.
pub fn t_cdf(t: f64, df: f64) -> f64 {
    if t.is_nan() || df.is_nan() || df <= 0.0 {
        return f64::NAN;
    }
    let tail = t_tail(t, df);
    if t > 0.0 { 1.0 - tail } else { tail }
}

/// Two-sided p-value of a t statistic. A NaN statistic (e.g. from a zero
/// standard error) gives NaN.
pub fn t_two_sided_p(t: f64, df: f64) -> f64 {
    if t.is_nan() || df.is_nan() || df <= 0.0 {
        return f64::NAN;
    }
    (2.0 * t_tail(t, df)).min(1.0)
}

/// Both tails (CDF, survival) of the F distribution at f > 0 with finite
/// d1 and d2. The beta arguments d1 f / (d1 f + d2) and d2 / (d1 f + d2) are
/// formed from whichever ratio is at most 1, so neither overflows or loses
/// precision by subtraction from 1.
fn f_tails(f: f64, d1: f64, d2: f64) -> (f64, f64) {
    let r = d1 / d2 * f;
    let (x, y) = if r.is_finite() && r <= 1.0 {
        (r / (1.0 + r), 1.0 / (1.0 + r))
    } else {
        let s = d2 / d1 / f;
        (1.0 / (1.0 + s), s / (1.0 + s))
    };
    beta_tails(d1 / 2.0, d2 / 2.0, x, y)
}

/// Both tails (CDF, survival) of the F distribution, including infinite
/// degrees of freedom: d2 = ∞ gives χ²(d1) / d1, d1 = ∞ gives d2 / χ²(d2),
/// and both infinite give a point mass at 1.
fn f_both(f: f64, d1: f64, d2: f64) -> (f64, f64) {
    if f <= 0.0 {
        return (0.0, 1.0);
    }
    if f.is_infinite() {
        return (1.0, 0.0);
    }
    match (d1.is_infinite(), d2.is_infinite()) {
        (false, false) => f_tails(f, d1, d2),
        (false, true) => (inc_gamma_p(d1 / 2.0, d1 * f / 2.0), inc_gamma_q(d1 / 2.0, d1 * f / 2.0)),
        (true, false) => (inc_gamma_q(d2 / 2.0, d2 / f / 2.0), inc_gamma_p(d2 / 2.0, d2 / f / 2.0)),
        (true, true) => if f < 1.0 { (0.0, 1.0) } else { (1.0, 0.0) },
    }
}

fn f_args_invalid(f: f64, d1: f64, d2: f64) -> bool {
    d1.is_nan() || d2.is_nan() || !(d1 > 0.0) || !(d2 > 0.0) || f.is_nan()
}

/// Upper tail probability of the F distribution.
pub fn f_sf(f: f64, d1: f64, d2: f64) -> f64 {
    if f_args_invalid(f, d1, d2) {
        return f64::NAN;
    }
    f_both(f, d1, d2).1
}

/// Lower tail probability (CDF) of the F distribution, computed directly so
/// that small values keep their relative precision.
pub fn f_cdf(f: f64, d1: f64, d2: f64) -> f64 {
    if f_args_invalid(f, d1, d2) {
        return f64::NAN;
    }
    f_both(f, d1, d2).0
}

/// Solves `g(x) = target` for x > 0, where `g` is non-decreasing, by
/// bisection on a logarithmic scale while the bracket spans more than a
/// factor of 4 and on a linear scale after that. Returns +∞ when no finite x
/// reaches the target and 0 when every positive x exceeds it.
fn solve_positive<G: Fn(f64) -> f64>(g: G, target: f64) -> f64 {
    let (mut lo, mut hi) = (1.0, 1.0);
    if g(hi) < target {
        while g(hi) < target {
            lo = hi;
            hi *= 2.0;
            if !hi.is_finite() {
                return f64::INFINITY;
            }
        }
    } else {
        while g(lo) >= target {
            hi = lo;
            lo *= 0.5;
            if lo == 0.0 {
                return 0.0;
            }
        }
    }
    for _ in 0..4000 {
        let mid = if hi > 4.0 * lo { (lo * hi).sqrt() } else { 0.5 * (lo + hi) };
        if mid <= lo || mid >= hi {
            break;
        }
        if g(mid) < target {
            lo = mid;
        } else {
            hi = mid;
        }
        if hi - lo <= 2.0 * f64::EPSILON * hi {
            break;
        }
    }
    0.5 * (lo + hi)
}

/// Quantile of the Student t distribution. The search runs on the tail
/// probability min(p, 1 - p), so both tails keep their relative precision.
pub fn t_quantile(p: f64, df: f64) -> f64 {
    if p.is_nan() || df.is_nan() || df <= 0.0 {
        return f64::NAN;
    }
    if p <= 0.0 {
        return f64::NEG_INFINITY;
    }
    if p >= 1.0 {
        return f64::INFINITY;
    }
    if p == 0.5 {
        return 0.0;
    }
    let q = if p < 0.5 { p } else { 1.0 - p };
    let t = solve_positive(|t| -t_tail(t, df), -q);
    if p < 0.5 { -t } else { t }
}

/// Quantile of the F distribution. Lower-half probabilities are solved on
/// the CDF and upper-half ones on the upper tail, so both keep their
/// relative precision.
pub fn f_quantile(p: f64, d1: f64, d2: f64) -> f64 {
    if p.is_nan() || d1.is_nan() || d2.is_nan() || d1 <= 0.0 || d2 <= 0.0 {
        return f64::NAN;
    }
    if p <= 0.0 {
        return 0.0;
    }
    if p >= 1.0 {
        return f64::INFINITY;
    }
    if p <= 0.5 {
        solve_positive(|f| f_cdf(f, d1, d2), p)
    } else {
        let q = 1.0 - p;
        solve_positive(|f| -f_sf(f, d1, d2), -q)
    }
}

/// Upper tail of the noncentral F distribution with noncentrality `lambda`,
/// as the Poisson mixture Σ_j w_j (1 - I_x(d1/2 + j, d2/2)). The upper tails
/// are summed directly, so small results keep their relative precision.
pub fn noncentral_f_sf(f: f64, d1: f64, d2: f64, lambda: f64) -> f64 {
    if f_args_invalid(f, d1, d2) || lambda.is_nan() || lambda.is_infinite() {
        return f64::NAN;
    }
    if lambda <= 0.0 {
        return f_sf(f, d1, d2);
    }
    if f <= 0.0 {
        return 1.0;
    }
    if f.is_infinite() {
        return 0.0;
    }
    if d1.is_infinite() || d2.is_infinite() {
        return f64::NAN;
    }
    let r = d1 / d2 * f;
    let (x, y) = if r.is_finite() && r <= 1.0 {
        (r / (1.0 + r), 1.0 / (1.0 + r))
    } else {
        let s = d2 / d1 / f;
        (1.0 / (1.0 + s), s / (1.0 + s))
    };
    let half = lambda / 2.0;
    let jmax = (half + 12.0 * half.sqrt() + 60.0) as usize;
    let mut sf = 0.0;
    for j in 0..=jmax {
        let jf = j as f64;
        let w = (-half + jf * half.ln() - ln_gamma(jf + 1.0)).exp();
        if w < 1e-300 && jf > half {
            break;
        }
        sf += w * beta_tails(d1 / 2.0 + jf, d2 / 2.0, x, y).1;
    }
    sf.clamp(0.0, 1.0)
}

pub fn mean(v: &[f64]) -> f64 {
    if v.is_empty() { f64::NAN } else { v.iter().sum::<f64>() / v.len() as f64 }
}

/// Sample variance (n - 1 denominator).
pub fn variance(v: &[f64]) -> f64 {
    if v.len() < 2 {
        return f64::NAN;
    }
    let m = mean(v);
    v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (v.len() - 1) as f64
}

pub fn std_dev(v: &[f64]) -> f64 {
    variance(v).sqrt()
}

pub fn median(v: &[f64]) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = s.len();
    if n % 2 == 1 { s[n / 2] } else { 0.5 * (s[n / 2 - 1] + s[n / 2]) }
}

/// Pearson correlation. Slices of different lengths give NaN.
pub fn correlation(a: &[f64], b: &[f64]) -> f64 {
    if a.len() != b.len() {
        return f64::NAN;
    }
    let ma = mean(a);
    let mb = mean(b);
    let mut sab = 0.0;
    let mut saa = 0.0;
    let mut sbb = 0.0;
    for (x, y) in a.iter().zip(b) {
        sab += (x - ma) * (y - mb);
        saa += (x - ma).powi(2);
        sbb += (y - mb).powi(2);
    }
    if saa <= 0.0 || sbb <= 0.0 { 0.0 } else { sab / (saa * sbb).sqrt() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol * b.abs().max(1e-300) || (a - b).abs() < 1e-14
    }

    #[test]
    fn reference_values() {
        // Reference values from scipy.stats.
        assert!(close(normal_cdf(1.96), 0.9750021048517795, 1e-12));
        assert!(close(normal_quantile(0.975), 1.959963984540054, 1e-12));
        assert!(close(t_quantile(0.975, 10.0), 2.228138851986274, 1e-10));
        assert!(close(t_two_sided_p(2.5, 7.0), 0.04099221858575289, 1e-10));
        assert!(close(f_sf(3.2, 3.0, 12.0), 0.062277550565349664, 1e-9));
        assert!(close(f_quantile(0.95, 2.0, 10.0), 4.1028210151304, 1e-9));
        assert!(close(noncentral_f_sf(4.0, 2.0, 10.0, 5.0), 0.3990889477193408, 1e-7));
        assert!(close(ln_gamma(4.5), 2.4537365708424423, 1e-12));
    }
}

/// Upper tail of the chi-square distribution with `df` degrees of freedom.
pub fn chisq_sf(x: f64, df: f64) -> f64 {
    if x.is_nan() || df.is_nan() || df <= 0.0 {
        return f64::NAN;
    }
    if x <= 0.0 {
        return 1.0;
    }
    inc_gamma_q(df / 2.0, x / 2.0)
}

/// Two-sided p-value of a standard normal statistic.
pub fn normal_two_sided_p(z: f64) -> f64 {
    if z.is_nan() {
        return f64::NAN;
    }
    erfc(z.abs() / std::f64::consts::SQRT_2)
}

/// Digamma function ψ(x) for x > 0: recurrence up to x >= 10, then the
/// asymptotic series.
pub fn digamma(mut x: f64) -> f64 {
    if !(x > 0.0) {
        return f64::NAN;
    }
    let mut r = 0.0;
    while x < 10.0 {
        r -= 1.0 / x;
        x += 1.0;
    }
    let f = 1.0 / (x * x);
    r + x.ln() - 0.5 / x - f * (1.0 / 12.0 - f * (1.0 / 120.0 - f * (1.0 / 252.0 - f * (1.0 / 240.0 - f * (1.0 / 132.0 - f * (691.0 / 32760.0 - f / 12.0))))))
}

/// Trigamma function ψ'(x) for x > 0, by the same method.
pub fn trigamma(mut x: f64) -> f64 {
    if !(x > 0.0) {
        return f64::NAN;
    }
    let mut r = 0.0;
    while x < 10.0 {
        r += 1.0 / (x * x);
        x += 1.0;
    }
    let f = 1.0 / (x * x);
    r + 1.0 / x + f / 2.0 + f / x * (1.0 / 6.0 - f * (1.0 / 30.0 - f * (1.0 / 42.0 - f * (1.0 / 30.0 - f * (5.0 / 66.0 - f * (691.0 / 2730.0 - f * 7.0 / 6.0))))))
}

/// Upper tail of the noncentral chi-square distribution, as the Poisson
/// mixture of central chi-square tails.
pub fn noncentral_chisq_sf(x: f64, df: f64, lambda: f64) -> f64 {
    if x.is_nan() || df.is_nan() || lambda.is_nan() || df <= 0.0 || lambda < 0.0 {
        return f64::NAN;
    }
    if lambda == 0.0 {
        return chisq_sf(x, df);
    }
    if x <= 0.0 {
        return 1.0;
    }
    let half = lambda / 2.0;
    let jmax = (half + 12.0 * half.sqrt() + 60.0) as usize;
    let mut sf = 0.0;
    for j in 0..=jmax {
        let jf = j as f64;
        let w = (-half + jf * half.ln() - ln_gamma(jf + 1.0)).exp();
        if w < 1e-300 && jf > half {
            break;
        }
        sf += w * chisq_sf(x, df + 2.0 * jf);
    }
    sf.clamp(0.0, 1.0)
}

/// Quantile of the chi-square distribution.
pub fn chisq_quantile(p: f64, df: f64) -> f64 {
    if !(p > 0.0 && p < 1.0) || !(df > 0.0) {
        return f64::NAN;
    }
    let (mut lo, mut hi) = (0.0, df.max(1.0));
    while 1.0 - chisq_sf(hi, df) < p {
        hi *= 2.0;
    }
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if 1.0 - chisq_sf(mid, df) < p {
            lo = mid;
        } else {
            hi = mid;
        }
        if hi - lo <= 1e-14 * hi {
            break;
        }
    }
    0.5 * (lo + hi)
}
