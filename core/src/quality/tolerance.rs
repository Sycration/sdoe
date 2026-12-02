//! Tolerance intervals and equivalence tests.
//!
//! A tolerance interval holds at least a proportion p of the population
//! with confidence γ. Normal intervals take exact factors: the noncentral t
//! quantile for one-sided intervals, and Odeh's integral for two-sided ones
//! (as tolerance::K.factor with method "EXACT"). Distribution-free
//! intervals take order statistics, with the confidence from the beta
//! distribution of their coverage.
//!
//! Equivalence by two one-sided t tests (TOST): of a mean against a target,
//! or of the difference of two group means (Welch or pooled), within
//! margins.

use super::{Data, Output, all_choices, choice_opt, fmt, fmt_p, gauss_legendre, gl_nodes, numeric_choices};
use crate::design::OptSpec;
use crate::plot::{Plot, Series, nice_axis};
use crate::stats;
use crate::table::Table;

pub fn options(p: &crate::project::Project) -> Vec<OptSpec> {
    let (num, def) = numeric_choices(p);
    vec![
        choice_opt("column", "Column", &def, &num, ""),
        OptSpec::choice("method", "Method", "normal", &[("normal", "Normal"), ("nonparametric", "Distribution-free")], ""),
        OptSpec::choice("sides", "Interval", "two", &[("two", "Two-sided"), ("lower", "Lower bound"), ("upper", "Upper bound")], ""),
        OptSpec::float("coverage", "Proportion covered", 0.90, "Proportion of the population inside the interval"),
        OptSpec::float("confidence", "Confidence level", 0.95, ""),
    ]
}

/// P(T ≤ t) for the noncentral t distribution with ν degrees of freedom
/// and noncentrality δ.
pub fn noncentral_t_cdf(t: f64, nu: f64, delta: f64) -> f64 {
    // T = (Z + δ) / S with S = sqrt(χ²_ν / ν): ∫ Φ(t s − δ) f_S(s) ds.
    let lc = std::f64::consts::LN_2 + 0.5 * nu * (0.5 * nu).ln() - stats::ln_gamma(0.5 * nu);
    let dens = |s: f64| if s <= 0.0 { 0.0 } else { (lc + (nu - 1.0) * s.ln() - 0.5 * nu * s * s).exp() };
    let hi = 1.0 + 14.0 / (2.0 * nu).sqrt() + 2.0;
    gauss_legendre(0.0, hi, 400, |s| stats::normal_cdf(t * s - delta) * dens(s))
}

/// Root of an increasing function on [lo, hi] by bisection.
fn bisect(mut lo: f64, mut hi: f64, f: impl Fn(f64) -> f64) -> f64 {
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if f(mid) < 0.0 { lo = mid } else { hi = mid }
        if hi - lo <= 1e-13 * hi.abs().max(1.0) {
            break;
        }
    }
    0.5 * (lo + hi)
}

/// Exact one-sided normal tolerance factor.
pub fn k_one_sided(n: usize, p: f64, conf: f64) -> f64 {
    let nf = n as f64;
    let delta = stats::normal_quantile(p) * nf.sqrt();
    let t = bisect(delta.min(0.0) - 10.0, delta.max(0.0) + 1e4f64.min(50.0 + 50.0 * delta.abs()), |t| noncentral_t_cdf(t, nf - 1.0, delta) - conf);
    t / nf.sqrt()
}

/// Exact two-sided normal tolerance factor (Odeh's integral).
pub fn k_two_sided(n: usize, p: f64, conf: f64) -> f64 {
    let nf = n as f64;
    let nu = nf - 1.0;
    // r(z): Φ(z + r) − Φ(z − r) = p.
    let rz = |z: f64| -> f64 {
        let mut r = stats::normal_quantile(0.5 + 0.5 * p) + z * 0.5;
        for _ in 0..60 {
            let g = stats::normal_cdf(z + r) - stats::normal_cdf(z - r) - p;
            let dg = stats::normal_pdf(z + r) + stats::normal_pdf(z - r);
            let step = g / dg;
            r = (r - step).max(r * 0.1);
            if step.abs() < 1e-14 * r.max(1.0) {
                break;
            }
        }
        r
    };
    let zmax = 12.0 / nf.sqrt();
    let nodes: Vec<(f64, f64, f64)> = gl_nodes(0.0, zmax, 200).into_iter().map(|(z, w)| (z, w, rz(z))).collect();
    let conf_of = |k: f64| -> f64 {
        let v: f64 = nodes.iter().map(|&(z, w, r)| w * stats::chisq_sf(nu * r * r / (k * k), nu) * (-0.5 * nf * z * z).exp()).sum();
        (2.0 * nf / std::f64::consts::PI).sqrt() * v
    };
    bisect(1e-3, 1e4, |k| conf_of(k) - conf)
}

pub fn run(d: &Data) -> Result<Output, String> {
    let col = d.col("column", "column")?;
    let method = d.o.str("method", "normal");
    let sides = d.o.str("sides", "two");
    let p = d.o.float("coverage", 0.90);
    let conf = d.o.float("confidence", 0.95);
    if !(p > 0.0 && p < 1.0) || !(conf > 0.0 && conf < 1.0) {
        return Err("the proportion and the confidence level must lie between 0 and 1".into());
    }
    let x: Vec<f64> = d.runs.iter().filter_map(|&i| d.num(&col, i)).collect();
    let n = x.len();
    if n < 2 {
        return Err(format!("{} has fewer than two values in the runs", d.name(&col)));
    }
    let (mean, sd) = (stats::mean(&x), stats::std_dev(&x));
    let mut sorted = x.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mut t = Table::new(&["", "Value"], &[false, true]);
    let mut notes = Vec::new();
    let (lo, hi): (Option<f64>, Option<f64>);
    t.push(vec!["N".into(), n.to_string()], "n", "");
    let what = format!("at least {} % of the population with {} % confidence", fmt(100.0 * p, 4), fmt(100.0 * conf, 4));
    if method == "nonparametric" {
        let nf = n as f64;
        // Largest r with enough confidence; r = 1 is the extreme value.
        let (r, achieved) = if sides == "two" {
            let c = |r: usize| 1.0 - stats::inc_beta(nf - 2.0 * r as f64 + 1.0, 2.0 * r as f64, p);
            let mut best = (1, c(1));
            for r in 1..=n / 2 {
                if c(r) >= conf {
                    best = (r, c(r));
                } else {
                    break;
                }
            }
            best
        } else {
            let c = |r: usize| stats::inc_beta(r as f64, nf - r as f64 + 1.0, 1.0 - p);
            let mut best = (1, c(1));
            for r in 1..=n {
                if c(r) >= conf {
                    best = (r, c(r));
                } else {
                    break;
                }
            }
            best
        };
        lo = (sides != "upper").then(|| sorted[r - 1]);
        hi = (sides != "lower").then(|| sorted[n - r]);
        let ord = match sides.as_str() {
            "two" => format!("x({}) to x({})", r, n - r + 1),
            "lower" => format!("x({r})"),
            _ => format!("x({})", n - r + 1),
        };
        t.push(vec!["Order statistics".into(), ord], "order", "");
        t.push(vec!["Achieved confidence".into(), fmt(achieved, 5)], "achieved", if achieved < conf { "bad" } else { "" });
        if achieved < conf {
            notes.push(format!(
                "{n} values are too few for {what}: the interval from the extreme values has {} % confidence.",
                fmt(100.0 * achieved, 4)
            ));
        }
    } else {
        let k = if sides == "two" { k_two_sided(n, p, conf) } else { k_one_sided(n, p, conf) };
        t.push(vec!["Mean".into(), fmt(mean, 6)], "mean", "");
        t.push(vec!["SD".into(), fmt(sd, 5)], "sd", "");
        t.push(vec!["k".into(), fmt(k, 6)], "k", "");
        lo = (sides != "upper").then(|| mean - k * sd);
        hi = (sides != "lower").then(|| mean + k * sd);
        notes.push("The normal interval assumes normally distributed values (Explore page, Distribution, to check).".into());
    }
    t.push(vec!["Lower".into(), lo.map(|v| fmt(v, 6)).unwrap_or_default()], "lower", "strong");
    t.push(vec!["Upper".into(), hi.map(|v| fmt(v, 6)).unwrap_or_default()], "upper", "strong");
    notes.insert(0, format!("The interval holds {what}."));
    let (start, w, kk) = crate::explore::classes(&sorted);
    let mut counts = vec![0.0; kk];
    for &v in &sorted {
        counts[(((v - start) / w).floor().max(0.0) as usize).min(kk - 1)] += 1.0;
    }
    let mut xl = start;
    let mut xh = start + kk as f64 * w;
    for v in [lo, hi].into_iter().flatten() {
        xl = xl.min(v);
        xh = xh.max(v);
    }
    let pad = 0.05 * (xh - xl);
    let mut lim = Series::new("Tolerance interval", "vline", [lo, hi].into_iter().flatten().collect(), vec![], -3);
    lim.dashed = true;
    let ymax = counts.iter().cloned().fold(1.0, f64::max);
    let plot = Plot {
        title: "Tolerance interval".into(),
        x_label: d.name(&col),
        y_label: "Runs".into(),
        x: nice_axis(xl - pad, xh + pad, 6, false),
        y: nice_axis(0.0, ymax, 4, true),
        series: vec![Series::new("", "histogram", (0..kk).map(|i| start + (i as f64 + 0.5) * w).collect(), counts, -1), lim],
        kind: "xy",
        legend: true,
        ..Default::default()
    };
    Ok(Output { plots: vec![plot], tables: vec![("Tolerance interval".into(), t)], notes })
}

pub fn equivalence_options(p: &crate::project::Project) -> Vec<OptSpec> {
    let (num, def) = numeric_choices(p);
    let mut by = vec![(String::new(), "None (against a target)".to_string())];
    by.extend(all_choices(p));
    vec![
        choice_opt("column", "Column", &def, &num, ""),
        choice_opt("by", "Groups", "", &by, "A column with two values: the difference of the second group from the first"),
        OptSpec::text("target", "Target", "0", "The value the mean is compared with").when("by", ""),
        OptSpec::text("lower", "Lower margin", "", "Smallest difference that counts as equivalent, such as −0.5"),
        OptSpec::text("upper", "Upper margin", "", "Largest difference that counts as equivalent, such as 0.5"),
        OptSpec::float("alpha", "Significance level", 0.05, "Of each one-sided test; the interval has confidence 1 − 2α"),
        OptSpec::choice("variance", "Variances", "welch", &[("welch", "Unequal (Welch)"), ("pooled", "Equal (pooled)")], ""),
    ]
}

pub fn equivalence(d: &Data) -> Result<Output, String> {
    let col = d.col("column", "column")?;
    let by = d.opt_col("by")?;
    let (lo, hi) = match (d.opt_num("lower")?, d.opt_num("upper")?) {
        (Some(a), Some(b)) if a < b => (a, b),
        (Some(_), Some(_)) => return Err("the lower margin must be below the upper one".into()),
        _ => return Err("enter the lower and upper margins".into()),
    };
    let alpha = d.o.float("alpha", 0.05);
    if !(alpha > 0.0 && alpha < 0.5) {
        return Err("the significance level must lie between 0 and 0.5".into());
    }
    let (est, se, df, label, ns): (f64, f64, f64, String, String) = match &by {
        None => {
            let target = d.opt_num("target")?.unwrap_or(0.0);
            let x: Vec<f64> = d.runs.iter().filter_map(|&i| d.num(&col, i)).collect();
            if x.len() < 2 {
                return Err(format!("{} has fewer than two values in the runs", d.name(&col)));
            }
            let n = x.len() as f64;
            (stats::mean(&x) - target, stats::std_dev(&x) / n.sqrt(), n - 1.0, format!("Mean − {}", fmt(target, 6)), x.len().to_string())
        }
        Some(b) => {
            let (labels, groups, _) = super::subgroups(d, &col, Some(b), 1);
            let mut order: Vec<usize> = (0..labels.len()).collect();
            if let Some(lv) = crate::data::levels(d.p, b) {
                order.sort_by_key(|&k| lv.iter().position(|l| *l == labels[k]).unwrap_or(usize::MAX));
            }
            if order.len() != 2 {
                return Err(format!("{} takes {} values in the runs; a condition (Where) can keep two", d.name(b), order.len()));
            }
            let (a, c) = (&groups[order[0]], &groups[order[1]]);
            if a.len() < 2 || c.len() < 2 {
                return Err("each group needs at least two values".into());
            }
            let (na, nc) = (a.len() as f64, c.len() as f64);
            let (va, vc) = (stats::variance(a), stats::variance(c));
            let diff = stats::mean(c) - stats::mean(a);
            let (se, df) = if d.o.str("variance", "welch") == "pooled" {
                let sp = ((na - 1.0) * va + (nc - 1.0) * vc) / (na + nc - 2.0);
                ((sp * (1.0 / na + 1.0 / nc)).sqrt(), na + nc - 2.0)
            } else {
                let (qa, qc) = (va / na, vc / nc);
                ((qa + qc).sqrt(), (qa + qc).powi(2) / (qa * qa / (na - 1.0) + qc * qc / (nc - 1.0)))
            };
            (diff, se, df, format!("{} − {}", labels[order[1]], labels[order[0]]), format!("{} and {}", a.len(), c.len()))
        }
    };
    if !(se > 0.0) {
        return Err("the values do not vary".into());
    }
    let tl = (est - lo) / se;
    let tu = (est - hi) / se;
    let pl = 1.0 - stats::t_cdf(tl, df);
    let pu = stats::t_cdf(tu, df);
    let tq = stats::t_quantile(1.0 - alpha, df);
    let (cl, cu) = (est - tq * se, est + tq * se);
    let level = fmt(100.0 * (1.0 - 2.0 * alpha), 4);
    let mut t = Table::new(&["", "Value"], &[false, true]);
    for (k, v) in [
        ("N".to_string(), ns),
        (label.clone(), fmt(est, 6)),
        ("SE".into(), fmt(se, 5)),
        ("DF".into(), fmt(df, 5)),
        (format!("Lower {level}%"), fmt(cl, 6)),
        (format!("Upper {level}%"), fmt(cu, 6)),
        (format!("t (difference > {})", fmt(lo, 6)), fmt(tl, 5)),
        (format!("p (difference > {})", fmt(lo, 6)), fmt_p(pl)),
        (format!("t (difference < {})", fmt(hi, 6)), fmt(tu, 5)),
        (format!("p (difference < {})", fmt(hi, 6)), fmt_p(pu)),
    ] {
        t.push(vec![k.clone(), v], &k, "");
    }
    let equivalent = pl.max(pu) < alpha;
    let notes = vec![if equivalent {
        format!("Equivalent: both one-sided tests reject at α = {} (p = {}); the {level} % interval lies inside the margins.", fmt(alpha, 3), fmt_p(pl.max(pu)))
    } else {
        format!("Equivalence is not shown at α = {} (p = {}); the {level} % interval reaches past a margin.", fmt(alpha, 3), fmt_p(pl.max(pu)))
    }];
    let span = (hi - lo).max(cu - cl);
    let xl = lo.min(cl) - 0.15 * span;
    let xh = hi.max(cu) + 0.15 * span;
    let mut margins = Series::new("Margins", "vline", vec![lo, hi], vec![], -3);
    margins.dashed = true;
    let plot = Plot {
        title: "Equivalence".into(),
        x_label: label,
        y_label: String::new(),
        x: nice_axis(xl, xh, 6, false),
        y: crate::plot::Axis { min: 0.0, max: 1.0, ticks: vec![], hidden: true },
        series: vec![
            margins,
            Series::new("", "vline", vec![0.0], vec![], -2),
            Series::new(&format!("{level}% interval"), "segments", vec![cl, cu], vec![0.5, 0.5], if equivalent { 0 } else { 1 }),
            Series::new("Estimate", "points", vec![est], vec![0.5], if equivalent { 0 } else { 1 }),
        ],
        kind: "xy",
        legend: true,
        ..Default::default()
    };
    Ok(Output { plots: vec![plot], tables: vec![("Two one-sided tests".into(), t)], notes })
}
