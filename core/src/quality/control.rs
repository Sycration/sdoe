//! Control charts in run order: X̄–R, X̄–S, individuals and moving range,
//! p, np, c and u charts for counts, EWMA and CUSUM. The limits follow
//! qcc (3-sigma Shewhart limits; the subgroup sizes may vary), and come
//! from all subgroups or from the first k (phase I), with the later
//! subgroups checked against them.
//!
//! Tests for special causes: points beyond the limits and runs of 7 on one
//! side of the centre line (as qcc), the four Western Electric rules, or
//! the eight Nelson rules. A run test marks each point that completes the
//! pattern.

use super::capability::within_sd;
use super::{Data, Output, all_choices, choice_opt, fmt, numeric_choices, subgroups};
use crate::design::OptSpec;
use crate::expr::Col;
use crate::plot::{Plot, Series, nice_axis};
use crate::stats;
use crate::table::Table;

pub const CHARTS: [(&str, &str); 9] = [
    ("xbar_r", "X̄ and R"),
    ("xbar_s", "X̄ and S"),
    ("imr", "Individuals and moving range"),
    ("p", "p (fraction nonconforming)"),
    ("np", "np (number nonconforming)"),
    ("c", "c (nonconformities)"),
    ("u", "u (nonconformities per unit)"),
    ("ewma", "EWMA"),
    ("cusum", "CUSUM"),
];

pub fn options(p: &crate::project::Project) -> Vec<OptSpec> {
    let (num, def) = numeric_choices(p);
    let mut by = vec![(String::new(), "Consecutive runs".to_string())];
    by.extend(all_choices(p));
    let mut sizes = vec![(String::new(), "Constant".to_string())];
    sizes.extend(num.iter().cloned());
    let charts: Vec<(String, String)> = CHARTS.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    let mut v = vec![
        choice_opt("chart", "Chart", "xbar_r", &charts, ""),
        choice_opt("column", "Column", &def, &num, "Measured values, or counts for the p, np, c and u charts"),
    ];
    let var = "xbar_r|xbar_s|ewma|cusum";
    v.push(choice_opt("by", "Subgroups", "", &by, "Runs with the same value of a column form a subgroup").when("chart", var));
    v.push(OptSpec::int("size", "Subgroup size", 5, 1, 1000, "Consecutive runs in run order, without a subgroup column").when("chart", var));
    v.push(choice_opt("sizes", "Sample size", "", &sizes, "Units inspected per run: a column or a constant").when("chart", "p|np|u"));
    v.push(OptSpec::int("n", "Units per run", 50, 1, 1_000_000, "The constant sample size").when("chart", "p|np|u"));
    v.push(OptSpec::int("limits_from", "Limits from first", 0, 0, 100_000, "Subgroups for the centre line and limits; 0 for all"));
    v.push(OptSpec::choice(
        "rules",
        "Tests",
        "basic",
        &[("basic", "Limits and runs of 7"), ("western_electric", "Western Electric"), ("nelson", "Nelson")],
        "",
    ));
    v.push(OptSpec::float("lambda", "Weight λ", 0.2, "Weight of the newest subgroup").when("chart", "ewma"));
    v.push(OptSpec::float("h", "Decision interval h", 5.0, "In standard errors").when("chart", "cusum"));
    v.push(OptSpec::float("shift", "Shift to detect", 1.0, "In standard errors").when("chart", "cusum"));
    v
}

/// One chart: statistic, centre line and limits per point.
pub struct Chart {
    pub title: String,
    pub stats: Vec<f64>,
    pub center: Vec<f64>,
    pub lcl: Vec<f64>,
    pub ucl: Vec<f64>,
    /// Apply the tests (false: points beyond the limits only).
    pub tests: bool,
}

/// Points that fail a test: (point index, test numbers).
pub fn signals(c: &Chart, rules: &str) -> Vec<(usize, Vec<u8>)> {
    let n = c.stats.len();
    let mut hits: Vec<Vec<u8>> = vec![Vec::new(); n];
    let mark = |i: usize, r: u8, hits: &mut Vec<Vec<u8>>| {
        if !hits[i].contains(&r) {
            hits[i].push(r);
        }
    };
    for i in 0..n {
        if c.stats[i] > c.ucl[i] || c.stats[i] < c.lcl[i] {
            mark(i, 1, &mut hits);
        }
    }
    if c.tests {
        // Side of the centre line (0 on it) and distance in sigmas.
        let side: Vec<i32> = (0..n).map(|i| (c.stats[i] - c.center[i]).partial_cmp(&0.0).map(|o| o as i32).unwrap_or(0)).collect();
        let zone: Vec<f64> = (0..n)
            .map(|i| {
                let s = (c.ucl[i] - c.center[i]) / 3.0;
                if s > 0.0 { (c.stats[i] - c.center[i]) / s } else { 0.0 }
            })
            .collect();
        // Points i where the `len` points ending at i satisfy `f`.
        let window = |len: usize, f: &dyn Fn(&[usize]) -> bool| -> Vec<usize> {
            (len.max(1) - 1..n).filter(|&i| f(&(i + 1 - len..=i).collect::<Vec<_>>())).collect()
        };
        let same_side = |len: usize| window(len, &|w: &[usize]| side[w[0]] != 0 && w.iter().all(|&k| side[k] == side[w[0]]));
        let k_of = |len: usize, k: usize, lim: f64| {
            window(len, &|w: &[usize]| {
                let last = w[w.len() - 1];
                let s = zone[last].signum();
                zone[last].abs() > lim && w.iter().filter(|&&j| zone[j].abs() > lim && zone[j].signum() == s).count() >= k
            })
        };
        let rule_list: Vec<(u8, Vec<usize>)> = match rules {
            "western_electric" => vec![(2, k_of(3, 2, 2.0)), (3, k_of(5, 4, 1.0)), (4, same_side(8))],
            "nelson" => vec![
                (2, same_side(9)),
                (3, window(6, &|w: &[usize]| w.windows(2).all(|p| c.stats[p[1]] > c.stats[p[0]]) || w.windows(2).all(|p| c.stats[p[1]] < c.stats[p[0]]))),
                (
                    4,
                    window(14, &|w: &[usize]| {
                        let d: Vec<f64> = w.windows(2).map(|p| c.stats[p[1]] - c.stats[p[0]]).collect();
                        d.iter().all(|&x| x != 0.0) && d.windows(2).all(|q| q[0].signum() != q[1].signum())
                    }),
                ),
                (5, k_of(3, 2, 2.0)),
                (6, k_of(5, 4, 1.0)),
                (7, window(15, &|w: &[usize]| w.iter().all(|&k| zone[k].abs() < 1.0))),
                (8, window(8, &|w: &[usize]| w.iter().all(|&k| zone[k].abs() > 1.0) && w.iter().any(|&k| zone[k] > 0.0) && w.iter().any(|&k| zone[k] < 0.0))),
            ],
            _ => vec![(2, same_side(7))],
        };
        for (r, pts) in rule_list {
            for i in pts {
                mark(i, r, &mut hits);
            }
        }
    }
    hits.into_iter().enumerate().filter(|(_, h)| !h.is_empty()).map(|(i, mut h)| {
        h.sort();
        (i, h)
    }).collect()
}

fn rule_text(rules: &str, r: u8) -> &'static str {
    match (rules, r) {
        (_, 1) => "beyond the limits",
        ("western_electric", 2) | ("nelson", 5) => "2 of 3 beyond 2σ on one side",
        ("western_electric", 3) | ("nelson", 6) => "4 of 5 beyond 1σ on one side",
        ("western_electric", 4) => "8 in a row on one side",
        ("nelson", 2) => "9 in a row on one side",
        ("nelson", 3) => "6 in a row increasing or decreasing",
        ("nelson", 4) => "14 in a row alternating",
        ("nelson", 7) => "15 in a row within 1σ",
        ("nelson", 8) => "8 in a row beyond 1σ",
        _ => "7 in a row on one side",
    }
}

/// d3(n) for the subgroup sizes, computed once per size.
fn d3_of(sizes: &[usize]) -> impl Fn(usize) -> f64 {
    let mut cache: Vec<(usize, f64)> = Vec::new();
    for &n in sizes {
        if !cache.iter().any(|c| c.0 == n) {
            cache.push((n, super::d3(n)));
        }
    }
    move |n| cache.iter().find(|c| c.0 == n).map(|c| c.1).unwrap_or(f64::NAN)
}

pub fn run(d: &Data) -> Result<Output, String> {
    let chart = d.o.str("chart", "xbar_r");
    let col = d.col("column", "column")?;
    let rules = d.o.str("rules", "basic");
    let k0 = d.o.int("limits_from", 0).max(0) as usize;
    let label = d.name(&col);
    let (charts, labels, extra, notes) = match chart.as_str() {
        "xbar_r" | "xbar_s" | "ewma" | "cusum" => {
            let by = d.opt_col("by")?;
            let size = d.o.int("size", 5).max(1) as usize;
            let (labels, groups, _) = subgroups(d, &col, by.as_ref(), size);
            variables(d, &chart, &labels, &groups, k0)?
        }
        "imr" => {
            let (labels, groups, _) = subgroups(d, &col, None, 1);
            variables(d, "imr", &labels, &groups, k0)?
        }
        "p" | "np" | "c" | "u" => attributes(d, &chart, &col, k0)?,
        other => return Err(format!("unknown chart '{other}'; use {}", CHARTS.iter().map(|c| c.0).collect::<Vec<_>>().join(", "))),
    };
    let mut out = Output { notes, ..Default::default() };
    let mut lim = Table::new(&["Chart", "Centre", "LCL", "UCL"], &[false, true, true, true]);
    let mut sig = Table::new(&["Chart", "Subgroup", "Value", "Test"], &[false, false, true, false]);
    let range = |v: &[f64]| -> String {
        let (lo, hi) = v.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, &x| (a.0.min(x), a.1.max(x)));
        if (hi - lo).abs() <= 1e-12 * hi.abs().max(1.0) { fmt(lo, 6) } else { format!("{} to {}", fmt(lo, 5), fmt(hi, 5)) }
    };
    let mut count = 0;
    for (ci, c) in charts.iter().enumerate() {
        lim.push(vec![c.title.clone(), range(&c.center), range(&c.lcl), range(&c.ucl)], &c.title, "");
        let s = signals(c, if chart == "ewma" || chart == "cusum" { "none" } else { &rules });
        count += s.len();
        for (i, r) in &s {
            sig.push(
                vec![c.title.clone(), labels[*i].clone(), fmt(c.stats[*i], 6), r.iter().map(|&x| rule_text(&rules, x)).collect::<Vec<_>>().join("; ")],
                &i.to_string(),
                "bad",
            );
        }
        out.plots.push(plot(c, &s, &label, k0, extra.get(ci).and_then(|e| e.as_ref())));
    }
    out.tables.push(("Limits".into(), lim));
    out.notes.push(if count == 0 { "No point fails a test.".into() } else { format!("{count} points fail a test.") });
    if count > 0 {
        out.tables.push(("Signals".into(), sig));
    }
    Ok(out)
}

type Built = (Vec<Chart>, Vec<String>, Vec<Option<Series>>, Vec<String>);

fn phase<T: Clone>(v: &[T], k0: usize) -> Vec<T> {
    if k0 == 0 || k0 >= v.len() { v.to_vec() } else { v[..k0].to_vec() }
}

fn variables(d: &Data, chart: &str, labels: &[String], groups: &[Vec<f64>], k0: usize) -> Result<Built, String> {
    let m = groups.len();
    if m < 2 {
        return Err("a control chart takes at least two subgroups".into());
    }
    let sizes: Vec<usize> = groups.iter().map(|g| g.len()).collect();
    let individual = sizes.iter().all(|&n| n == 1);
    let base = phase(groups, k0);
    let means: Vec<f64> = groups.iter().map(|g| stats::mean(g)).collect();
    let bn: f64 = base.iter().map(|g| g.len() as f64).sum();
    let center = base.iter().map(|g| g.iter().sum::<f64>()).sum::<f64>() / bn;
    let method = match chart {
        "xbar_s" => "sbar",
        _ if base.iter().any(|g| g.len() > 25) => "pooled",
        _ => "rbar",
    };
    if !individual && chart == "imr" {
        return Err("the individuals chart takes one value per subgroup".into());
    }
    let (sigma, how) = within_sd(&base, method)?;
    let mut notes = vec![format!("Process SD {} ({how}).", fmt(sigma, 5))];
    if k0 > 0 && k0 < m {
        notes.push(format!("Centre lines and limits from the first {k0} of {m} subgroups."));
    }
    let nf: Vec<f64> = sizes.iter().map(|&n| n as f64).collect();
    let all_sizes: Vec<usize> = sizes.iter().copied().chain([2]).collect();
    let sd = d3_of(&all_sizes);
    Ok(match chart {
        "ewma" | "cusum" => {
            let what = if individual { "values" } else { "subgroup means" };
            if chart == "ewma" {
                let lambda = d.o.float("lambda", 0.2);
                if !(lambda > 0.0 && lambda <= 1.0) {
                    return Err("λ must lie in (0, 1]".into());
                }
                let mut z = Vec::with_capacity(m);
                let mut prev = center;
                for x in &means {
                    prev = lambda * x + (1.0 - lambda) * prev;
                    z.push(prev);
                }
                let half: Vec<f64> =
                    (0..m).map(|i| 3.0 * (sigma * sigma / nf[i] * (lambda / (2.0 - lambda)) * (1.0 - (1.0 - lambda).powi(2 * (i as i32 + 1)))).sqrt()).collect();
                let c = Chart {
                    title: "EWMA".into(),
                    stats: z,
                    center: vec![center; m],
                    lcl: half.iter().map(|h| center - h).collect(),
                    ucl: half.iter().map(|h| center + h).collect(),
                    tests: false,
                };
                let raw = Series::new(&format!("Observed {what}"), "points", (1..=m).map(|i| i as f64).collect(), means.clone(), -1);
                notes.push(format!("λ = {}; the EWMA starts at the centre line.", fmt(lambda, 4)));
                (vec![c], labels.to_vec(), vec![Some(raw)], notes)
            } else {
                let h = d.o.float("h", 5.0);
                let shift = d.o.float("shift", 1.0);
                if !(h > 0.0) {
                    return Err("the decision interval must be positive".into());
                }
                let z: Vec<f64> = (0..m).map(|i| (means[i] - center) / (sigma / nf[i].sqrt())).collect();
                let (mut up, mut lo) = (Vec::with_capacity(m), Vec::with_capacity(m));
                let (mut cp, mut cn) = (0.0f64, 0.0f64);
                for zi in &z {
                    cp = (cp + zi - shift / 2.0).max(0.0);
                    cn = (cn - zi - shift / 2.0).max(0.0);
                    up.push(cp);
                    lo.push(-cn);
                }
                let c = Chart { title: "CUSUM above".into(), stats: up, center: vec![0.0; m], lcl: vec![f64::NEG_INFINITY; m], ucl: vec![h; m], tests: false };
                let c2 = Chart { title: "CUSUM below".into(), stats: lo, center: vec![0.0; m], lcl: vec![-h; m], ucl: vec![f64::INFINITY; m], tests: false };
                notes.push(format!("Standardised {what}; reference value k = {} and decision interval h = {}, in standard errors.", fmt(shift / 2.0, 4), fmt(h, 4)));
                (vec![c, c2], labels.to_vec(), vec![], notes)
            }
        }
        "imr" => {
            let x = means;
            let mr: Vec<f64> = std::iter::once(f64::NAN).chain(x.windows(2).map(|w| (w[1] - w[0]).abs())).collect();
            let bm: Vec<f64> = phase(&mr, k0).into_iter().skip(1).collect();
            let mrbar = stats::mean(&bm);
            let i_chart = Chart { title: "Individuals".into(), stats: x, center: vec![center; m], lcl: vec![center - 3.0 * sigma; m], ucl: vec![center + 3.0 * sigma; m], tests: true };
            let mr_chart = Chart {
                title: "Moving range".into(),
                stats: mr,
                center: vec![mrbar; m],
                lcl: vec![(mrbar - 3.0 * sd(2) * sigma).max(0.0); m],
                ucl: vec![mrbar + 3.0 * sd(2) * sigma; m],
                tests: true,
            };
            (vec![i_chart, mr_chart], labels.to_vec(), vec![], notes)
        }
        _ => {
            if individual {
                return Err("subgroups of one value: choose the individuals chart, or a subgroup size of two or more".into());
            }
            let se: Vec<f64> = nf.iter().map(|n| sigma / n.sqrt()).collect();
            let xbar = Chart {
                title: "X̄".into(),
                stats: means,
                center: vec![center; m],
                lcl: se.iter().map(|s| center - 3.0 * s).collect(),
                ucl: se.iter().map(|s| center + 3.0 * s).collect(),
                tests: true,
            };
            let disp = if chart == "xbar_s" {
                let s: Vec<f64> = groups.iter().map(|g| stats::std_dev(g)).collect();
                let bs = phase(&s, k0);
                let bsz = phase(&nf, k0);
                let cs = bs.iter().zip(&bsz).map(|(a, b)| a * b).sum::<f64>() / bsz.iter().sum::<f64>();
                let half: Vec<f64> = nf.iter().map(|&n| 3.0 * sigma * (1.0 - super::c4(n).powi(2)).sqrt()).collect();
                Chart { title: "S".into(), stats: s, center: vec![cs; m], lcl: half.iter().map(|h| (cs - h).max(0.0)).collect(), ucl: half.iter().map(|h| cs + h).collect(), tests: true }
            } else {
                let r: Vec<f64> = groups
                    .iter()
                    .map(|g| g.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - g.iter().cloned().fold(f64::INFINITY, f64::min))
                    .collect();
                let br = phase(&r, k0);
                let bsz = phase(&nf, k0);
                let cr = br.iter().zip(&bsz).map(|(a, b)| a * b).sum::<f64>() / bsz.iter().sum::<f64>();
                let half: Vec<f64> = sizes.iter().map(|&n| 3.0 * sd(n) * sigma).collect();
                Chart { title: "R".into(), stats: r, center: vec![cr; m], lcl: half.iter().map(|h| (cr - h).max(0.0)).collect(), ucl: half.iter().map(|h| cr + h).collect(), tests: true }
            };
            (vec![xbar, disp], labels.to_vec(), vec![], notes)
        }
    })
}

fn attributes(d: &Data, chart: &str, col: &Col, k0: usize) -> Result<Built, String> {
    let size_col = if chart == "c" { None } else { d.opt_col("sizes")? };
    let n_const = d.o.int("n", 50).max(1) as f64;
    let mut labels = Vec::new();
    let (mut x, mut n) = (Vec::new(), Vec::new());
    for &i in &d.runs {
        let Some(v) = d.num(col, i) else { continue };
        let ni = match &size_col {
            Some(c) => match d.num(c, i) {
                Some(s) if s > 0.0 => s,
                _ => continue,
            },
            None => n_const,
        };
        if v < 0.0 {
            return Err(format!("{} holds a negative count", d.name(col)));
        }
        if (chart == "p" || chart == "np") && v > ni {
            return Err(format!("a count of {} exceeds the sample size {}", fmt(v, 6), fmt(ni, 6)));
        }
        labels.push((labels.len() + 1).to_string());
        x.push(v);
        n.push(ni);
    }
    let m = x.len();
    if m < 2 {
        return Err("a control chart takes at least two subgroups".into());
    }
    let (bx, bn) = (phase(&x, k0), phase(&n, k0));
    let rate = bx.iter().sum::<f64>() / bn.iter().sum::<f64>();
    let mut notes = Vec::new();
    if k0 > 0 && k0 < m {
        notes.push(format!("Centre line and limits from the first {k0} of {m} subgroups."));
    }
    let c = match chart {
        "p" => {
            let h: Vec<f64> = n.iter().map(|ni| 3.0 * (rate * (1.0 - rate) / ni).sqrt()).collect();
            notes.push(format!("Average fraction nonconforming p̄ = {}.", fmt(rate, 5)));
            Chart {
                title: "p".into(),
                stats: x.iter().zip(&n).map(|(a, b)| a / b).collect(),
                center: vec![rate; m],
                lcl: h.iter().map(|h| (rate - h).max(0.0)).collect(),
                ucl: h.iter().map(|h| (rate + h).min(1.0)).collect(),
                tests: true,
            }
        }
        "np" => Chart {
            title: "np".into(),
            stats: x.clone(),
            center: n.iter().map(|ni| ni * rate).collect(),
            lcl: n.iter().map(|ni| (ni * rate - 3.0 * (ni * rate * (1.0 - rate)).sqrt()).max(0.0)).collect(),
            ucl: n.iter().map(|ni| (ni * rate + 3.0 * (ni * rate * (1.0 - rate)).sqrt()).min(*ni)).collect(),
            tests: true,
        },
        "c" => {
            let cbar = stats::mean(&bx);
            Chart {
                title: "c".into(),
                stats: x.clone(),
                center: vec![cbar; m],
                lcl: vec![(cbar - 3.0 * cbar.sqrt()).max(0.0); m],
                ucl: vec![cbar + 3.0 * cbar.sqrt(); m],
                tests: true,
            }
        }
        _ => {
            let h: Vec<f64> = n.iter().map(|ni| 3.0 * (rate / ni).sqrt()).collect();
            Chart {
                title: "u".into(),
                stats: x.iter().zip(&n).map(|(a, b)| a / b).collect(),
                center: vec![rate; m],
                lcl: h.iter().map(|h| (rate - h).max(0.0)).collect(),
                ucl: h.iter().map(|h| rate + h).collect(),
                tests: true,
            }
        }
    };
    Ok((vec![c], labels, vec![], notes))
}

/// A limit as a line: flat for a constant limit, steps otherwise.
fn limit_series(name: &str, v: &[f64], color: i32, dashed: bool) -> Option<Series> {
    if v.iter().all(|x| !x.is_finite()) {
        return None;
    }
    let constant = v.iter().all(|x| (x - v[0]).abs() <= 1e-12 * v[0].abs().max(1.0));
    let mut s = if constant {
        Series::new(name, "hline", vec![], vec![v[0]], color)
    } else {
        let (mut xs, mut ys) = (Vec::new(), Vec::new());
        for (i, &y) in v.iter().enumerate() {
            xs.extend([i as f64 + 0.5, i as f64 + 1.5]);
            ys.extend([y, y]);
        }
        Series::new(name, "line", xs, ys, color)
    };
    s.dashed = dashed;
    Some(s)
}

fn plot(c: &Chart, sig: &[(usize, Vec<u8>)], label: &str, k0: usize, extra: Option<&Series>) -> Plot {
    let m = c.stats.len();
    let xs: Vec<f64> = (1..=m).map(|i| i as f64).collect();
    let mut series = Vec::new();
    if let Some(e) = extra {
        series.push(e.clone());
    }
    series.extend(limit_series("Centre", &c.center, -2, false));
    series.extend(limit_series("Lower limit", &c.lcl.iter().map(|&v| if v.is_finite() { v } else { f64::NAN }).collect::<Vec<_>>(), -3, true));
    series.extend(limit_series("Upper limit", &c.ucl.iter().map(|&v| if v.is_finite() { v } else { f64::NAN }).collect::<Vec<_>>(), -3, true));
    series.push(Series::new(&c.title, "line", xs.clone(), c.stats.clone(), 0));
    series.push(Series::new("", "points", xs.clone(), c.stats.clone(), 0));
    if !sig.is_empty() {
        series.push(Series::new("Signal", "points", sig.iter().map(|s| xs[s.0]).collect(), sig.iter().map(|s| c.stats[s.0]).collect(), -3));
    }
    if k0 > 0 && k0 < m {
        let mut v = Series::new("", "vline", vec![k0 as f64 + 0.5], vec![], -1);
        v.dashed = true;
        series.push(v);
    }
    let mut vals: Vec<f64> = c.stats.iter().chain(&c.lcl).chain(&c.ucl).chain(&c.center).copied().filter(|v| v.is_finite()).collect();
    if let Some(e) = extra {
        vals.extend(e.y.iter().copied().filter(|v| v.is_finite()));
    }
    let (lo, hi) = crate::plot::finite_range(&vals);
    let pad = if hi > lo { 0.05 * (hi - lo) } else { 1.0 };
    Plot {
        title: c.title.clone(),
        x_label: "Subgroup".into(),
        y_label: if c.title == "X̄" || c.title == "Individuals" { label.into() } else { c.title.clone() },
        x: nice_axis(0.5, m as f64 + 0.5, 8, false),
        y: nice_axis(lo - pad, hi + pad, 5, false),
        series,
        kind: "xy",
        legend: false,
        ..Default::default()
    }
}
