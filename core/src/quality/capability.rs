//! Process capability of a measured characteristic against specification
//! limits: Cp, CPL, CPU, Cpk and Cpm from the within-subgroup standard
//! deviation, Pp, PPL, PPU and Ppk from the overall one, with confidence
//! intervals, and the observed and expected fractions out of
//! specification.
//!
//! The within-subgroup SD follows qcc: the average of R/d2(n) or of
//! S/c4(n) over the subgroups, or the pooled SD divided by c4(df + 1); for
//! individual values, the average moving range over d2(2). Confidence
//! intervals: chi-square for Cp and Pp, Bissell's normal approximation for
//! the one-sided indices and Cpk, and Boyles' chi-square for Cpm.

use super::{Data, Output, all_choices, choice_opt, fmt, numeric_choices, subgroups};
use crate::design::OptSpec;
use crate::plot::{Plot, Series, nice_axis};
use crate::stats;
use crate::table::Table;

pub fn options(p: &crate::project::Project) -> Vec<OptSpec> {
    let (num, def) = numeric_choices(p);
    let mut by = vec![(String::new(), "Consecutive runs".to_string())];
    by.extend(all_choices(p));
    vec![
        choice_opt("column", "Column", &def, &num, "The measured characteristic"),
        OptSpec::text("lower", "Lower specification limit", "", "Blank for none"),
        OptSpec::text("target", "Target", "", "Blank for the middle of the specification limits"),
        OptSpec::text("upper", "Upper specification limit", "", "Blank for none"),
        choice_opt("by", "Subgroups", "", &by, "Runs with the same value of a column form a subgroup"),
        OptSpec::int("size", "Subgroup size", 1, 1, 1000, "Consecutive runs in run order; 1 for individual values").when("by", ""),
        OptSpec::choice(
            "sigma",
            "Within-subgroup SD",
            "rbar",
            &[("rbar", "Average range"), ("sbar", "Average standard deviation"), ("pooled", "Pooled standard deviation")],
            "Estimate from subgroups of two or more values; individual values take the moving range",
        ),
        OptSpec::float("confidence", "Confidence level", 0.95, "Of the intervals of the indices"),
    ]
}

/// Within-subgroup standard deviation and a description of its estimate.
pub fn within_sd(groups: &[Vec<f64>], method: &str) -> Result<(f64, String), String> {
    let all_single = groups.iter().all(|g| g.len() == 1);
    if all_single {
        let x: Vec<f64> = groups.iter().map(|g| g[0]).collect();
        if x.len() < 2 {
            return Err("at least two values are needed".into());
        }
        let mr: f64 = x.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / (x.len() - 1) as f64;
        return Ok((mr / super::d2(2), format!("average moving range / d2(2) = {} / 1.128", fmt(mr, 5))));
    }
    if let Some(k) = groups.iter().position(|g| g.len() < 2) {
        return Err(format!("subgroup {} holds one value; the within-subgroup SD takes subgroups of two or more values", k + 1));
    }
    let m = groups.len() as f64;
    Ok(match method {
        "sbar" => {
            let s: f64 = groups.iter().map(|g| stats::std_dev(g) / super::c4(g.len() as f64)).sum::<f64>() / m;
            (s, "average of S/c4(n) over the subgroups".into())
        }
        "pooled" => {
            let (mut ss, mut df) = (0.0, 0.0);
            for g in groups {
                ss += stats::variance(g) * (g.len() - 1) as f64;
                df += (g.len() - 1) as f64;
            }
            ((ss / df).sqrt() / super::c4(df + 1.0), format!("pooled SD / c4({})", df + 1.0))
        }
        "rbar" => {
            if let Some(g) = groups.iter().find(|g| g.len() > 25) {
                return Err(format!("a subgroup holds {} values; the range takes up to 25, so choose the average or pooled standard deviation", g.len()));
            }
            let s: f64 = groups
                .iter()
                .map(|g| {
                    let (lo, hi) = g.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, &x| (a.0.min(x), a.1.max(x)));
                    (hi - lo) / super::d2(g.len())
                })
                .sum::<f64>()
                / m;
            (s, "average of R/d2(n) over the subgroups".into())
        }
        other => return Err(format!("unknown within-subgroup SD '{other}'; use rbar, sbar or pooled")),
    })
}

pub fn run(d: &Data) -> Result<Output, String> {
    let col = d.col("column", "column")?;
    let by = d.opt_col("by")?;
    let size = d.o.int("size", 1).max(1) as usize;
    let (lsl, usl) = (d.opt_num("lower")?, d.opt_num("upper")?);
    if lsl.is_none() && usl.is_none() {
        return Err("enter a lower or an upper specification limit".into());
    }
    if let (Some(l), Some(u)) = (lsl, usl) {
        if l >= u {
            return Err("the lower specification limit must be below the upper one".into());
        }
    }
    let target = match d.opt_num("target")? {
        Some(t) => Some(t),
        None => lsl.zip(usl).map(|(l, u)| 0.5 * (l + u)),
    };
    let conf = d.o.float("confidence", 0.95);
    if !(conf > 0.0 && conf < 1.0) {
        return Err("the confidence level must lie between 0 and 1".into());
    }
    let (_, groups, _) = subgroups(d, &col, by.as_ref(), size);
    let x: Vec<f64> = groups.iter().flatten().copied().collect();
    let n = x.len();
    if n < 2 {
        return Err(format!("{} has fewer than two values in the runs", d.name(&col)));
    }
    let (sw, how) = within_sd(&groups, &d.o.str("sigma", "rbar"))?;
    let so = stats::std_dev(&x);
    let mean = stats::mean(&x);
    if !(sw > 0.0) || !(so > 0.0) {
        return Err("the values do not vary".into());
    }
    let nf = n as f64;
    let alpha = 1.0 - conf;
    let z = stats::normal_quantile(1.0 - alpha / 2.0);
    let chi_lo = (stats::chisq_quantile(alpha / 2.0, nf - 1.0) / (nf - 1.0)).sqrt();
    let chi_hi = (stats::chisq_quantile(1.0 - alpha / 2.0, nf - 1.0) / (nf - 1.0)).sqrt();
    let bissell = |c: f64| -> (f64, f64) {
        let h = z * (1.0 / (9.0 * nf * c * c) + 1.0 / (2.0 * (nf - 1.0))).sqrt();
        (c * (1.0 - h), c * (1.0 + h))
    };
    let pct = (100.0 * conf).round();
    let mut t = Table::new(&["Index", "Value", &format!("Lower {pct}%"), &format!("Upper {pct}%")], &[false, true, true, true]);
    let push = |t: &mut Table, name: &str, v: f64, ci: (f64, f64)| {
        t.push(vec![name.into(), fmt(v, 4), fmt(ci.0, 4), fmt(ci.1, 4)], name, "");
    };
    let indices = |t: &mut Table, s: f64, names: [&str; 4]| -> Option<f64> {
        let cp = lsl.zip(usl).map(|(l, u)| (u - l) / (6.0 * s));
        let cpl = lsl.map(|l| (mean - l) / (3.0 * s));
        let cpu = usl.map(|u| (u - mean) / (3.0 * s));
        if let Some(c) = cp {
            push(t, names[0], c, (c * chi_lo, c * chi_hi));
        }
        if let Some(c) = cpl {
            push(t, names[1], c, bissell(c));
        }
        if let Some(c) = cpu {
            push(t, names[2], c, bissell(c));
        }
        let k = match (cpl, cpu) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) | (None, Some(a)) => a,
            _ => f64::NAN,
        };
        push(t, names[3], k, bissell(k));
        cp
    };
    let cp = indices(&mut t, sw, ["Cp", "CPL", "CPU", "Cpk"]);
    if let (Some(cp), Some(tg)) = (cp, target) {
        let dv = (mean - tg) / sw;
        let cpm = cp / (1.0 + dv * dv).sqrt();
        let df = nf * (1.0 + dv * dv) / (1.0 + 2.0 * dv * dv);
        push(
            &mut t,
            "Cpm",
            cpm,
            (cpm * (stats::chisq_quantile(alpha / 2.0, df) / df).sqrt(), cpm * (stats::chisq_quantile(1.0 - alpha / 2.0, df) / df).sqrt()),
        );
    }
    indices(&mut t, so, ["Pp", "PPL", "PPU", "Ppk"]);
    // Fractions out of specification, in parts per million.
    let mut f = Table::new(&["", "Below LSL (ppm)", "Above USL (ppm)", "Total (ppm)"], &[false, true, true, true]);
    let ppm = |below: Option<f64>, above: Option<f64>| -> Vec<String> {
        let b = below.map(|v| v * 1e6);
        let a = above.map(|v| v * 1e6);
        vec![
            b.map(|v| fmt(v, 4)).unwrap_or_default(),
            a.map(|v| fmt(v, 4)).unwrap_or_default(),
            fmt(b.unwrap_or(0.0) + a.unwrap_or(0.0), 4),
        ]
    };
    let mut row = vec!["Observed".to_string()];
    row.extend(ppm(lsl.map(|l| x.iter().filter(|&&v| v < l).count() as f64 / nf), usl.map(|u| x.iter().filter(|&&v| v > u).count() as f64 / nf)));
    f.push(row, "observed", "");
    for (lab, s) in [("Expected within", sw), ("Expected overall", so)] {
        let mut row = vec![lab.to_string()];
        row.extend(ppm(lsl.map(|l| stats::normal_cdf((l - mean) / s)), usl.map(|u| stats::normal_cdf((mean - u) / s))));
        f.push(row, lab, "");
    }
    let mut s = Table::new(&["", "Value"], &[false, true]);
    for (k, v) in [
        ("N", n.to_string()),
        ("Subgroups", groups.len().to_string()),
        ("Mean", fmt(mean, 6)),
        ("SD within", fmt(sw, 5)),
        ("SD overall", fmt(so, 5)),
        ("LSL", lsl.map(|v| fmt(v, 6)).unwrap_or_default()),
        ("Target", target.map(|v| fmt(v, 6)).unwrap_or_default()),
        ("USL", usl.map(|v| fmt(v, 6)).unwrap_or_default()),
    ] {
        s.push(vec![k.into(), v], k, "");
    }
    let plot = histogram(&x, mean, sw, so, lsl, target, usl, &d.name(&col));
    Ok(Output {
        plots: vec![plot],
        tables: vec![("Summary".into(), s), ("Capability".into(), t), ("Out of specification".into(), f)],
        notes: vec![
            format!("SD within: {how}. SD overall: the sample standard deviation of all {n} values."),
            "The indices and expected fractions assume a normal distribution of the values (Explore page, Distribution, to check).".into(),
        ],
    })
}

#[allow(clippy::too_many_arguments)]
fn histogram(x: &[f64], mean: f64, sw: f64, so: f64, lsl: Option<f64>, target: Option<f64>, usl: Option<f64>, label: &str) -> Plot {
    let mut s = x.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let (start, w, k) = crate::explore::classes(&s);
    let mut counts = vec![0.0; k];
    for &v in &s {
        counts[(((v - start) / w).floor().max(0.0) as usize).min(k - 1)] += 1.0;
    }
    let mut lo = start.min(mean - 3.5 * so.max(sw));
    let mut hi = (start + k as f64 * w).max(mean + 3.5 * so.max(sw));
    for v in [lsl, target, usl].into_iter().flatten() {
        lo = lo.min(v);
        hi = hi.max(v);
    }
    let pad = 0.03 * (hi - lo);
    let (lo, hi) = (lo - pad, hi + pad);
    let xs: Vec<f64> = (0..k).map(|i| start + (i as f64 + 0.5) * w).collect();
    let nw = s.len() as f64 * w;
    let grid: Vec<f64> = (0..=200).map(|i| lo + (hi - lo) * i as f64 / 200.0).collect();
    let curve = |sd: f64| -> Vec<f64> { grid.iter().map(|&g| nw * stats::normal_pdf((g - mean) / sd) / sd).collect() };
    let (cw, co) = (curve(sw), curve(so));
    let ymax = counts.iter().chain(&cw).chain(&co).cloned().fold(1.0, f64::max);
    let mut series = vec![Series::new("", "histogram", xs, counts, -1)];
    series.push(Series::new("Within", "line", grid.clone(), cw, 0));
    let mut o = Series::new("Overall", "line", grid, co, 1);
    o.dashed = true;
    series.push(o);
    let limits: Vec<f64> = [lsl, usl].into_iter().flatten().collect();
    if !limits.is_empty() {
        let mut l = Series::new("Specification limits", "vline", limits, vec![], -3);
        l.dashed = true;
        series.push(l);
    }
    if let Some(t) = target {
        series.push(Series::new("Target", "vline", vec![t], vec![], -2));
    }
    Plot {
        title: "Capability".into(),
        x_label: label.into(),
        y_label: "Runs".into(),
        x: nice_axis(lo, hi, 6, false),
        y: nice_axis(0.0, ymax * 1.05, 4, true),
        series,
        kind: "xy",
        legend: true,
        ..Default::default()
    }
}
