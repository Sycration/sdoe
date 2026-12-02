//! Exploratory plots of the run data before any model is fitted: a summary
//! of every column, distributions (histogram and normal quantile plot, or
//! level counts), box plots by group, a scatterplot matrix and a
//! correlation heat map.
//!
//! The runs are those not excluded (all runs with `excluded`), optionally
//! limited to the ones that satisfy a condition (`expr`). Quartiles are
//! R's default (type 7); skewness and kurtosis are the adjusted
//! Fisher–Pearson G1 and the excess kurtosis G2.

use crate::data::{key, levels, name};
use crate::expr::{Col, V, value};
use crate::format::num;
use crate::plot::{Axis, Heatmap, Plot, Series, category_axis, data_axis, nice_axis};
use crate::project::{Project, RunStatus};
use crate::stats;
use crate::table::Table;

/// Which runs to use.
pub struct Scope {
    pub excluded: bool,
    pub filter: Option<crate::expr::Expr>,
}

impl Scope {
    pub fn new(p: &Project, excluded: bool, filter: Option<&str>) -> Result<Scope, String> {
        let filter = match filter.map(str::trim).filter(|s| !s.is_empty()) {
            Some(t) => Some(crate::expr::parse(p, t)?),
            None => None,
        };
        Ok(Scope { excluded, filter })
    }
    pub fn runs(&self, p: &Project) -> Vec<usize> {
        (0..p.runs.len())
            .filter(|&i| self.excluded || p.runs[i].status != RunStatus::Excluded)
            .filter(|&i| self.filter.as_ref().is_none_or(|e| e.holds(p, &p.runs[i])))
            .collect()
    }
}

/// The columns that the plots take: factors, then responses.
pub fn columns(p: &Project) -> Vec<Col> {
    p.factors.iter().map(|f| Col::Factor(f.id)).chain(p.responses.iter().map(|r| Col::Response(r.id))).collect()
}

/// Values of a column for the runs: (run index, number) for a numeric
/// column, or (run index, level index) for a categorical one.
struct Data {
    rows: Vec<usize>,
    x: Vec<f64>,
    levels: Option<Vec<String>>,
    missing: usize,
}

fn data(p: &Project, runs: &[usize], c: &Col) -> Data {
    let lv = levels(p, c);
    let mut d = Data { rows: Vec::new(), x: Vec::new(), levels: lv.clone(), missing: 0 };
    for &i in runs {
        let v = value(p, &p.runs[i], c);
        let x = match (&v, &lv) {
            (V::Missing, _) => None,
            (V::Text(t), Some(l)) => l.iter().position(|x| x == t).map(|k| k as f64),
            (V::Num(x), _) => Some(*x),
            (V::Text(t), None) => crate::format::parse_num(t),
        };
        match x {
            Some(x) => {
                d.rows.push(i);
                d.x.push(x);
            }
            None => d.missing += 1,
        }
    }
    d
}

/// Quantile of sorted values by R's default definition (type 7).
pub fn quantile(sorted: &[f64], q: f64) -> f64 {
    let n = sorted.len();
    if n == 0 {
        return f64::NAN;
    }
    let h = (n - 1) as f64 * q;
    let lo = h.floor() as usize;
    let hi = (lo + 1).min(n - 1);
    sorted[lo] + (h - lo as f64) * (sorted[hi] - sorted[lo])
}

fn sorted(v: &[f64]) -> Vec<f64> {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    s
}

/// Adjusted skewness G1 and excess kurtosis G2 (NaN when n is too small).
pub fn shape(v: &[f64]) -> (f64, f64) {
    let n = v.len() as f64;
    let m = stats::mean(v);
    let (mut m2, mut m3, mut m4) = (0.0, 0.0, 0.0);
    for x in v {
        let d = x - m;
        m2 += d * d;
        m3 += d * d * d;
        m4 += d * d * d * d;
    }
    let (m2, m3, m4) = (m2 / n, m3 / n, m4 / n);
    let g1 = m3 / m2.powf(1.5);
    let g2 = m4 / (m2 * m2) - 3.0;
    let skew = if n > 2.0 && m2 > 0.0 { (n * (n - 1.0)).sqrt() / (n - 2.0) * g1 } else { f64::NAN };
    let kurt = if n > 3.0 && m2 > 0.0 { (n - 1.0) / ((n - 2.0) * (n - 3.0)) * ((n + 1.0) * g2 + 6.0) } else { f64::NAN };
    (skew, kurt)
}

const SIG: usize = 5;

fn n_text(x: f64) -> String {
    if x.is_finite() { num(x, SIG) } else { String::new() }
}

/// Summary of every column: N, missing, mean, SD, min, median, max; for a
/// categorical column the number of levels and the most frequent one.
pub fn summary(p: &Project, scope: &Scope) -> Table {
    let runs = scope.runs(p);
    let mut t = Table::new(&["Column", "N", "Missing", "Mean", "SD", "Min", "Median", "Max", "Levels"], &[false, true, true, true, true, true, true, true, false]);
    for c in columns(p) {
        let d = data(p, &runs, &c);
        let n = d.x.len();
        let row = match &d.levels {
            Some(l) => {
                let mut counts = vec![0usize; l.len()];
                for x in &d.x {
                    counts[*x as usize] += 1;
                }
                let top = (0..l.len()).max_by_key(|&k| (counts[k], usize::MAX - k)).filter(|&k| counts[k] > 0);
                let lv = match top {
                    Some(k) => format!("{} (most often {}: {})", l.len(), l[k], counts[k]),
                    None => l.len().to_string(),
                };
                vec![name(p, &c), n.to_string(), d.missing.to_string(), String::new(), String::new(), String::new(), String::new(), String::new(), lv]
            }
            None => {
                let s = sorted(&d.x);
                vec![
                    name(p, &c),
                    n.to_string(),
                    d.missing.to_string(),
                    n_text(if n > 0 { stats::mean(&s) } else { f64::NAN }),
                    n_text(if n > 1 { stats::std_dev(&s) } else { f64::NAN }),
                    n_text(s.first().copied().unwrap_or(f64::NAN)),
                    n_text(quantile(&s, 0.5)),
                    n_text(s.last().copied().unwrap_or(f64::NAN)),
                    String::new(),
                ]
            }
        };
        t.push(row, &key(&c), if d.missing > 0 { "bad" } else { "" });
    }
    t
}

/// Class width and start of a histogram with about Sturges' number of
/// classes, on round numbers.
pub fn classes(s: &[f64]) -> (f64, f64, usize) {
    let (lo, hi) = (s[0], s[s.len() - 1]);
    if hi <= lo {
        return (lo - 0.5, 1.0, 1);
    }
    let k = ((s.len() as f64).log2() + 1.0).ceil().max(1.0);
    let w = crate::plot::nice_num((hi - lo) / k, true);
    let start = (lo / w).floor() * w;
    let mut n = ((hi - start) / w).floor() as usize + 1;
    // A value on the upper edge of the last class belongs to it.
    if start + (n - 1) as f64 * w >= hi && n > 1 && (hi - start) / w == (n - 1) as f64 {
        n -= 1;
    }
    (start, w, n.max(1))
}

fn histogram(s: &[f64], label: &str) -> Plot {
    let (start, w, k) = classes(s);
    let mut counts = vec![0.0; k];
    for &v in s {
        let i = (((v - start) / w).floor().max(0.0) as usize).min(k - 1);
        counts[i] += 1.0;
    }
    let xs: Vec<f64> = (0..k).map(|i| start + (i as f64 + 0.5) * w).collect();
    let ymax = counts.iter().cloned().fold(0.0, f64::max);
    Plot {
        title: "Histogram".into(),
        x_label: label.into(),
        y_label: "Runs".into(),
        x: nice_axis(start, start + k as f64 * w, 6, false),
        y: nice_axis(0.0, ymax.max(1.0), 4, true),
        series: vec![Series::new("", "histogram", xs, counts, 0)],
        kind: "xy",
        ..Default::default()
    }
}

/// Normal quantile plot with the line through the quartiles (as R's
/// `qqline`).
fn normal_plot(d: &Data, label: &str) -> Plot {
    let mut idx: Vec<usize> = (0..d.x.len()).collect();
    idx.sort_by(|&a, &b| d.x[a].partial_cmp(&d.x[b]).unwrap_or(std::cmp::Ordering::Equal));
    let n = idx.len();
    let a = if n <= 10 { 0.375 } else { 0.5 };
    let q: Vec<f64> = (1..=n).map(|i| stats::normal_quantile((i as f64 - a) / (n as f64 + 1.0 - 2.0 * a))).collect();
    let ys: Vec<f64> = idx.iter().map(|&i| d.x[i]).collect();
    let s = sorted(&d.x);
    let (q1, q3) = (quantile(&s, 0.25), quantile(&s, 0.75));
    let (z1, z3) = (stats::normal_quantile(0.25), stats::normal_quantile(0.75));
    let slope = (q3 - q1) / (z3 - z1);
    let icpt = q1 - slope * z1;
    let (qa, qb) = (q.first().copied().unwrap_or(-1.0), q.last().copied().unwrap_or(1.0));
    let mut pts = Series::new("", "points", q.clone(), ys.clone(), 0);
    pts.ids = idx.iter().map(|&i| d.rows[i] as i64).collect();
    let mut line = Series::new("", "line", vec![qa, qb], vec![icpt + slope * qa, icpt + slope * qb], -2);
    line.dashed = true;
    Plot {
        title: "Normal quantile plot".into(),
        x_label: "Normal quantile".into(),
        y_label: label.into(),
        x: data_axis(&q, 5),
        y: data_axis(&ys, 5),
        series: vec![line, pts],
        kind: "xy",
        ..Default::default()
    }
}

/// Distribution of one column: histogram, normal quantile plot and
/// statistics; for a categorical column, the counts of its levels.
pub fn distribution(p: &Project, scope: &Scope, c: &Col) -> Result<(Vec<Plot>, Table), String> {
    let runs = scope.runs(p);
    let d = data(p, &runs, c);
    let label = name(p, c);
    if d.x.is_empty() {
        return Err(format!("{label} has no values in these runs"));
    }
    if let Some(l) = &d.levels {
        let mut counts = vec![0.0; l.len()];
        for x in &d.x {
            counts[*x as usize] += 1.0;
        }
        let n = d.x.len() as f64;
        let mut t = Table::new(&["Level", "Runs", "%"], &[false, true, true]);
        for (k, lv) in l.iter().enumerate() {
            t.push(vec![lv.clone(), num(counts[k], 10), num(100.0 * counts[k] / n, 4)], "", "");
        }
        t.push(vec!["Missing".into(), d.missing.to_string(), String::new()], "", if d.missing > 0 { "bad" } else { "muted" });
        let ymax = counts.iter().cloned().fold(0.0, f64::max);
        let plot = Plot {
            title: "Runs per level".into(),
            x_label: label,
            y_label: "Runs".into(),
            x: category_axis(l),
            y: nice_axis(0.0, ymax.max(1.0), 4, false),
            series: vec![Series::new("", "bars", (0..l.len()).map(|k| k as f64).collect(), counts, 0)],
            kind: "xy",
            ..Default::default()
        };
        return Ok((vec![plot], t));
    }
    let s = sorted(&d.x);
    let n = s.len() as f64;
    let mean = stats::mean(&s);
    let sd = if s.len() > 1 { stats::std_dev(&s) } else { f64::NAN };
    let (skew, kurt) = shape(&s);
    let mut t = Table::new(&["Statistic", "Value"], &[false, true]);
    for (k, v) in [
        ("N", n),
        ("Missing", d.missing as f64),
        ("Mean", mean),
        ("SD", sd),
        ("SE of mean", sd / n.sqrt()),
        ("Min", s[0]),
        ("Lower quartile", quantile(&s, 0.25)),
        ("Median", quantile(&s, 0.5)),
        ("Upper quartile", quantile(&s, 0.75)),
        ("Max", s[s.len() - 1]),
        ("Skewness", skew),
        ("Excess kurtosis", kurt),
    ] {
        t.push(vec![k.into(), n_text(v)], "", "");
    }
    Ok((vec![histogram(&s, &label), normal_plot(&d, &label)], t))
}

/// Groups of a box plot: the levels of a categorical column, or the
/// distinct values of a numeric one (at most 12).
fn groups(p: &Project, runs: &[usize], by: &Col) -> Result<(Vec<String>, Vec<Option<usize>>), String> {
    let d = data(p, runs, by);
    let mut g: Vec<Option<usize>> = vec![None; p.runs.len()];
    if let Some(l) = d.levels {
        for (k, &r) in d.rows.iter().enumerate() {
            g[r] = Some(d.x[k] as usize);
        }
        return Ok((l, g));
    }
    let vals = {
        let mut v = sorted(&d.x);
        v.dedup();
        v
    };
    if vals.len() > 12 {
        return Err(format!("{} has {} different values; group by a column with at most 12", name(p, by), vals.len()));
    }
    for (k, &r) in d.rows.iter().enumerate() {
        g[r] = vals.iter().position(|v| *v == d.x[k]);
    }
    Ok((vals.iter().map(|v| num(*v, 10)).collect(), g))
}

/// Box plots of a numeric column, one per group of `by` (one box without):
/// boxes from the lower to the upper quartile with the median, whiskers to
/// the most extreme values within 1.5 IQR, points beyond them, and the mean.
pub fn box_plot(p: &Project, scope: &Scope, c: &Col, by: Option<&Col>) -> Result<(Plot, Table), String> {
    let runs = scope.runs(p);
    let d = data(p, &runs, c);
    let label = name(p, c);
    if d.levels.is_some() {
        return Err(format!("{label} is categorical; a box plot needs a numeric column"));
    }
    if d.x.is_empty() {
        return Err(format!("{label} has no values in these runs"));
    }
    let (names, member) = match by {
        Some(b) => groups(p, &runs, b)?,
        None => (vec![String::new()], vec![Some(0); p.runs.len()]),
    };
    let mut boxes = Series::new("", "segments", vec![], vec![], 0);
    let mut medians = Series::new("", "segments", vec![], vec![], 0);
    let mut whiskers = Series::new("", "segments", vec![], vec![], -2);
    let mut outliers = Series::new("", "points", vec![], vec![], 0);
    let mut means = Series::new("Mean", "points", vec![], vec![], 1);
    let mut t = Table::new(&["Group", "N", "Mean", "SD", "Min", "Lower quartile", "Median", "Upper quartile", "Max"], &[false, true, true, true, true, true, true, true, true]);
    let mut all = Vec::new();
    for (gi, gname) in names.iter().enumerate() {
        let members: Vec<(usize, f64)> = d.rows.iter().zip(&d.x).filter(|(r, _)| member[**r] == Some(gi)).map(|(r, x)| (*r, *x)).collect();
        let v: Vec<f64> = members.iter().map(|m| m.1).collect();
        let s = sorted(&v);
        let label = if by.is_some() { gname.clone() } else { "All".into() };
        if s.is_empty() {
            t.push(vec![label, "0".into(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new()], "", "muted");
            continue;
        }
        let (q1, med, q3) = (quantile(&s, 0.25), quantile(&s, 0.5), quantile(&s, 0.75));
        let iqr = q3 - q1;
        let lo = s.iter().cloned().find(|x| *x >= q1 - 1.5 * iqr).unwrap_or(s[0]);
        let hi = s.iter().rev().cloned().find(|x| *x <= q3 + 1.5 * iqr).unwrap_or(s[s.len() - 1]);
        let x = gi as f64;
        let w = 0.3;
        for (xa, ya, xb, yb) in [(x - w, q1, x + w, q1), (x + w, q1, x + w, q3), (x + w, q3, x - w, q3), (x - w, q3, x - w, q1)] {
            boxes.x.extend([xa, xb]);
            boxes.y.extend([ya, yb]);
        }
        medians.x.extend([x - w, x + w]);
        medians.y.extend([med, med]);
        for (ya, yb) in [(q1, lo), (q3, hi)] {
            whiskers.x.extend([x, x]);
            whiskers.y.extend([ya, yb]);
        }
        for (ya, yb) in [(lo, lo), (hi, hi)] {
            whiskers.x.extend([x - w / 2.0, x + w / 2.0]);
            whiskers.y.extend([ya, yb]);
        }
        for (r, v) in &members {
            if *v < lo || *v > hi {
                outliers.x.push(x);
                outliers.y.push(*v);
                outliers.ids.push(*r as i64);
            }
        }
        let mean = stats::mean(&s);
        means.x.push(x);
        means.y.push(mean);
        all.extend_from_slice(&s);
        t.push(
            vec![
                label,
                s.len().to_string(),
                n_text(mean),
                n_text(if s.len() > 1 { stats::std_dev(&s) } else { f64::NAN }),
                n_text(s[0]),
                n_text(q1),
                n_text(med),
                n_text(q3),
                n_text(s[s.len() - 1]),
            ],
            "",
            "",
        );
    }
    medians.dashed = false;
    let x_axis = if by.is_some() { category_axis(&names) } else { Axis { min: -0.5, max: 0.5, ticks: vec![], hidden: false } };
    let plot = Plot {
        title: String::new(),
        x_label: by.map(|b| name(p, b)).unwrap_or_default(),
        y_label: label,
        x: x_axis,
        y: data_axis(&all, 6),
        series: vec![whiskers, boxes, medians, outliers, means],
        kind: "xy",
        legend: true,
        ..Default::default()
    };
    Ok((plot, t))
}

/// Axis of a column in the scatterplot matrix.
fn col_axis(d: &Data) -> Axis {
    match &d.levels {
        Some(l) => category_axis(l),
        None => data_axis(&d.x, 4),
    }
}

/// Scatterplot matrix: plot (i, j) shows column j across and column i up,
/// from the runs where both have values; the diagonal holds histograms
/// (level counts for categorical columns). Row-major, `cols.len()`²
/// plots.
pub fn scatter_matrix(p: &Project, scope: &Scope, cols: &[Col]) -> Result<Vec<Plot>, String> {
    if cols.len() < 2 {
        return Err("choose at least two columns".into());
    }
    if cols.len() > 8 {
        return Err("choose at most 8 columns".into());
    }
    let runs = scope.runs(p);
    let ds: Vec<Data> = cols.iter().map(|c| data(p, &runs, c)).collect();
    let names: Vec<String> = cols.iter().map(|c| name(p, c)).collect();
    let mut plots = Vec::new();
    for i in 0..cols.len() {
        for j in 0..cols.len() {
            let mut pl = if i == j {
                // The histogram (level counts) on the column's own scale in
                // both directions, so that the row keeps its tick labels:
                // the tallest class reaches 90 % of the axis.
                let d = &ds[i];
                let ax = col_axis(d);
                let mut s = Series::new("", "band", vec![], vec![], 0);
                if !d.x.is_empty() {
                    let (start, w, counts) = match &d.levels {
                        Some(l) => {
                            let mut c = vec![0.0; l.len()];
                            for x in &d.x {
                                c[*x as usize] += 1.0;
                            }
                            (-0.35, 1.0, c)
                        }
                        None => {
                            let sx = sorted(&d.x);
                            let (start, w, k) = classes(&sx);
                            let mut c = vec![0.0; k];
                            for &v in &sx {
                                c[(((v - start) / w).floor().max(0.0) as usize).min(k - 1)] += 1.0;
                            }
                            (start, w, c)
                        }
                    };
                    let cmax = counts.iter().cloned().fold(0.0, f64::max).max(1.0);
                    let (lo, span) = (ax.min.min(ax.max), (ax.max - ax.min).abs());
                    let width = if d.levels.is_some() { 0.7 } else { w };
                    for (k, c) in counts.iter().enumerate() {
                        let x0 = start + k as f64 * w;
                        let top = lo + 0.9 * span * c / cmax;
                        s.x.extend([x0, x0 + width, f64::NAN]);
                        s.y.extend([top, top, f64::NAN]);
                        s.y2.extend([lo, lo, f64::NAN]);
                    }
                }
                Plot { x: ax.clone(), y: ax, series: vec![s], kind: "xy", ..Default::default() }
            } else {
                let (dx, dy) = (&ds[j], &ds[i]);
                let mut s = Series::new("", "points", vec![], vec![], 0);
                for (k, r) in dx.rows.iter().enumerate() {
                    if let Some(m) = dy.rows.iter().position(|q| q == r) {
                        s.x.push(dx.x[k]);
                        s.y.push(dy.x[m]);
                        s.ids.push(*r as i64);
                    }
                }
                Plot { x: col_axis(dx), y: col_axis(dy), series: vec![s], kind: "xy", ..Default::default() }
            };
            if i == cols.len() - 1 {
                pl.x_label = names[j].clone();
            }
            if j == 0 {
                pl.y_label = names[i].clone();
            }
            plots.push(pl);
        }
    }
    Ok(plots)
}

/// Pearson correlations of numeric columns from the runs where both have
/// values, with the p-value of r = 0 (t test on n − 2 df).
pub fn correlation(p: &Project, scope: &Scope, cols: &[Col]) -> Result<(Plot, Table), String> {
    let runs = scope.runs(p);
    let cols: Vec<&Col> = cols.iter().filter(|c| levels(p, c).is_none()).collect();
    if cols.len() < 2 {
        return Err("choose at least two numeric columns".into());
    }
    let ds: Vec<Data> = cols.iter().map(|c| data(p, &runs, c)).collect();
    let names: Vec<String> = cols.iter().map(|c| name(p, c)).collect();
    let k = cols.len();
    let mut r = vec![f64::NAN; k * k];
    let mut t = Table::new(&["Column", "With", "N", "r", "p"], &[false, false, true, true, true]);
    for i in 0..k {
        r[i * k + i] = 1.0;
        for j in (i + 1)..k {
            let (mut a, mut b) = (Vec::new(), Vec::new());
            for (m, row) in ds[i].rows.iter().enumerate() {
                if let Some(q) = ds[j].rows.iter().position(|x| x == row) {
                    a.push(ds[i].x[m]);
                    b.push(ds[j].x[q]);
                }
            }
            let n = a.len();
            let rij = if n > 2 { stats::correlation(&a, &b) } else { f64::NAN };
            r[i * k + j] = rij;
            r[j * k + i] = rij;
            let pv = if rij.is_finite() && n > 2 {
                if rij.abs() >= 1.0 { 0.0 } else { stats::t_two_sided_p(rij * ((n - 2) as f64 / (1.0 - rij * rij)).sqrt(), (n - 2) as f64) }
            } else {
                f64::NAN
            };
            t.push(vec![names[i].clone(), names[j].clone(), n.to_string(), n_text(rij), crate::format::pval(pv)], "", if pv < 0.05 { "strong" } else { "" });
        }
    }
    let mut labels = Series::new("", "labels", vec![], vec![], -2);
    for j in 0..k {
        for i in 0..k {
            let v = r[j * k + i];
            if v.is_finite() {
                labels.x.push(i as f64);
                labels.y.push(j as f64);
                labels.labels.push(format!("{v:.2}"));
            }
        }
    }
    let plot = Plot {
        title: String::new(),
        x: category_axis(&names),
        y: Axis { min: k as f64 - 0.5, max: -0.5, ticks: category_axis(&names).ticks, hidden: false },
        heatmap: Some(Heatmap {
            nx: k,
            ny: k,
            x0: 0.0,
            x1: k as f64 - 1.0,
            y0: 0.0,
            y1: k as f64 - 1.0,
            values: r,
            vmin: -1.0,
            vmax: 1.0,
            diverging: true,
            row_labels: names.clone(),
            col_labels: names,
        }),
        series: vec![labels],
        kind: "matrix",
        value_range: Some((-1.0, 1.0)),
        ..Default::default()
    };
    Ok((plot, t))
}
