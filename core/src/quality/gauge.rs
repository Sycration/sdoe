//! Measurement systems analysis.
//!
//! Gauge R&R by the ANOVA method (AIAG MSA): a balanced study of parts
//! measured repeatedly by operators, crossed (every operator measures every
//! part) or nested (each operator measures parts of their own). The
//! variance components come from the expected mean squares, with negative
//! estimates set to 0; in a crossed study the part × operator interaction
//! joins the error when its p-value exceeds a threshold (0.25 by default).
//!
//! Bias and linearity: measurements of reference parts with known values;
//! the bias at each reference value with a t test, and the straight line of
//! bias against reference value.

use super::{Data, Output, all_choices, choice_opt, fmt, fmt_p, guess_group, numeric_choices};
use crate::design::OptSpec;
use crate::expr::Col;
use crate::plot::{Plot, Series, category_axis, nice_axis};
use crate::stats;
use crate::table::Table;

pub fn options(p: &crate::project::Project) -> Vec<OptSpec> {
    let (num, def) = numeric_choices(p);
    let cols = all_choices(p);
    let part = guess_group(p, &["part", "sample", "item", "unit"], &[def.clone()]);
    let op = guess_group(p, &["operator", "appraiser", "analyst", "inspector", "lab"], &[def.clone(), part.clone()]);
    let mut ops = vec![(String::new(), "None".to_string())];
    ops.extend(cols.iter().cloned());
    vec![
        choice_opt("column", "Measurement", &def, &num, ""),
        choice_opt("part", "Part", &part, &cols, ""),
        choice_opt("operator", "Operator", &op, &ops, ""),
        OptSpec::choice("design", "Study", "crossed", &[("crossed", "Crossed"), ("nested", "Nested")], "Nested: each operator measures parts of their own"),
        OptSpec::text("tolerance", "Tolerance", "", "Upper minus lower specification limit; blank for none"),
        OptSpec::float("multiplier", "Study variation", 6.0, "Standard deviations in the study variation (6, or 5.15)"),
        OptSpec::float("alpha", "Remove interaction above p", 0.25, "Pool the part × operator interaction with the error above this p-value; 0 to keep it")
            .when("design", "crossed"),
    ]
}

/// Measurements by part and operator: cells[operator][part] = values.
struct Study {
    parts: Vec<String>,
    ops: Vec<String>,
    cells: Vec<Vec<Vec<f64>>>,
}

fn collect(d: &Data, col: &Col, part: &Col, op: Option<&Col>) -> Study {
    let mut s = Study { parts: Vec::new(), ops: Vec::new(), cells: Vec::new() };
    for &i in &d.runs {
        let (Some(x), Some(pl)) = (d.num(col, i), d.label(part, i)) else { continue };
        let ol = match op {
            Some(c) => match d.label(c, i) {
                Some(l) => l,
                None => continue,
            },
            None => String::new(),
        };
        let pi = s.parts.iter().position(|v| *v == pl).unwrap_or_else(|| {
            s.parts.push(pl);
            for row in s.cells.iter_mut() {
                row.push(Vec::new());
            }
            s.parts.len() - 1
        });
        let oi = s.ops.iter().position(|v| *v == ol).unwrap_or_else(|| {
            s.ops.push(ol);
            s.cells.push(vec![Vec::new(); s.parts.len()]);
            s.ops.len() - 1
        });
        s.cells[oi][pi].push(x);
    }
    // Parts and operators in the order of the levels of their columns.
    let rank = |c: Option<&Col>, names: &[String]| -> Vec<usize> {
        let mut idx: Vec<usize> = (0..names.len()).collect();
        if let Some(lv) = c.and_then(|c| crate::data::levels(d.p, c)) {
            idx.sort_by_key(|&k| lv.iter().position(|l| *l == names[k]).unwrap_or(usize::MAX));
        }
        idx
    };
    let (pr, or) = (rank(Some(part), &s.parts), rank(op, &s.ops));
    Study {
        parts: pr.iter().map(|&k| s.parts[k].clone()).collect(),
        ops: or.iter().map(|&k| s.ops[k].clone()).collect(),
        cells: or.iter().map(|&o| pr.iter().map(|&p| s.cells[o][p].clone()).collect()).collect(),
    }
}

/// An ANOVA row: source, df, SS.
struct Row {
    name: String,
    df: f64,
    ss: f64,
}

pub fn run(d: &Data) -> Result<Output, String> {
    let col = d.col("column", "measurement")?;
    let part = d.col("part", "part column")?;
    let op = d.opt_col("operator")?;
    let nested = d.o.str("design", "crossed") == "nested" && op.is_some();
    let tol = d.opt_num("tolerance")?;
    let k = d.o.float("multiplier", 6.0);
    let alpha = d.o.float("alpha", 0.25);
    if !(k > 0.0) {
        return Err("the study variation must be a positive number of standard deviations".into());
    }
    if tol.is_some_and(|t| !(t > 0.0)) {
        return Err("the tolerance must be positive".into());
    }
    let s = collect(d, &col, &part, op.as_ref());
    let (o, pn) = (s.ops.len(), s.parts.len());
    let x: Vec<f64> = s.cells.iter().flatten().flatten().copied().collect();
    let grand = stats::mean(&x);
    let total_ss: f64 = x.iter().map(|v| (v - grand).powi(2)).sum();
    // Replicates, and the parts of each operator in a nested study.
    let mut r = 0usize;
    let mut used: Vec<Vec<usize>> = vec![Vec::new(); o];
    for (oi, row) in s.cells.iter().enumerate() {
        for (pi, c) in row.iter().enumerate() {
            if c.is_empty() {
                continue;
            }
            used[oi].push(pi);
            if r == 0 {
                r = c.len();
            } else if c.len() != r {
                return Err(format!("the study is not balanced: part {} has {} and other cells {} measurements", s.parts[pi], c.len(), r));
            }
        }
    }
    if r < 2 {
        return Err("each part needs at least two measurements by each operator".into());
    }
    let rf = r as f64;
    let cell_mean = |oi: usize, pi: usize| stats::mean(&s.cells[oi][pi]);
    let mut rows: Vec<Row> = Vec::new();
    let ms = |row: &Row| row.ss / row.df;
    let vc: Vec<(String, f64)>;
    let mut notes = Vec::new();
    let error_ss: f64 = s.cells.iter().flatten().map(|c| { let m = stats::mean(c); c.iter().map(|v| (v - m).powi(2)).sum::<f64>() }).sum();
    if nested {
        let p_per = used[0].len();
        if used.iter().any(|u| u.len() != p_per) {
            return Err("the study is not balanced: the operators measure different numbers of parts".into());
        }
        if p_per < 2 {
            return Err("each operator needs at least two parts".into());
        }
        for pi in 0..pn {
            if (0..o).filter(|&oi| !s.cells[oi][pi].is_empty()).count() > 1 {
                return Err(format!("part {} is measured by more than one operator; choose the crossed study", s.parts[pi]));
            }
        }
        let pf = p_per as f64;
        let op_means: Vec<f64> = (0..o).map(|oi| stats::mean(&used[oi].iter().flat_map(|&pi| s.cells[oi][pi].clone()).collect::<Vec<_>>())).collect();
        let ss_o: f64 = op_means.iter().map(|m| pf * rf * (m - grand).powi(2)).sum();
        let ss_p: f64 = (0..o).map(|oi| used[oi].iter().map(|&pi| rf * (cell_mean(oi, pi) - op_means[oi]).powi(2)).sum::<f64>()).sum();
        rows.push(Row { name: "Operator".into(), df: o as f64 - 1.0, ss: ss_o });
        rows.push(Row { name: "Part (Operator)".into(), df: o as f64 * (pf - 1.0), ss: ss_p });
        rows.push(Row { name: "Repeatability".into(), df: o as f64 * pf * (rf - 1.0), ss: error_ss });
        let (mo, mp, me) = (ms(&rows[0]), ms(&rows[1]), ms(&rows[2]));
        let ve = me;
        let vp = ((mp - me) / rf).max(0.0);
        let vo = ((mo - mp) / (pf * rf)).max(0.0);
        vc = vec![("Repeatability".into(), ve), ("Reproducibility".into(), vo), ("Operator".into(), vo), ("Part-to-part".into(), vp)];
    } else {
        if pn < 2 {
            return Err("the study needs at least two parts".into());
        }
        if used.iter().any(|u| u.len() != pn) {
            return Err("the study is not balanced: not every operator measures every part (choose the nested study if each operator has parts of their own)".into());
        }
        let pf = pn as f64;
        let of = o as f64;
        let part_means: Vec<f64> = (0..pn).map(|pi| (0..o).map(|oi| cell_mean(oi, pi)).sum::<f64>() / of).collect();
        let op_means: Vec<f64> = (0..o).map(|oi| (0..pn).map(|pi| cell_mean(oi, pi)).sum::<f64>() / pf).collect();
        let ss_p: f64 = part_means.iter().map(|m| of * rf * (m - grand).powi(2)).sum();
        rows.push(Row { name: "Part".into(), df: pf - 1.0, ss: ss_p });
        if op.is_none() || o < 2 {
            rows.push(Row { name: "Repeatability".into(), df: pf * (rf - 1.0), ss: error_ss });
            let (mp, me) = (ms(&rows[0]), ms(&rows[1]));
            let vp = ((mp - me) / rf).max(0.0);
            vc = vec![("Repeatability".into(), me), ("Part-to-part".into(), vp)];
        } else {
            let ss_o: f64 = op_means.iter().map(|m| pf * rf * (m - grand).powi(2)).sum();
            let ss_po: f64 = (0..o).map(|oi| (0..pn).map(|pi| rf * (cell_mean(oi, pi) - part_means[pi] - op_means[oi] + grand).powi(2)).sum::<f64>()).sum();
            let df_po = (pf - 1.0) * (of - 1.0);
            let df_e = pf * of * (rf - 1.0);
            let p_int = stats::f_sf((ss_po / df_po) / (error_ss / df_e), df_po, df_e);
            rows.push(Row { name: "Operator".into(), df: of - 1.0, ss: ss_o });
            if alpha > 0.0 && p_int > alpha {
                rows.push(Row { name: "Repeatability".into(), df: df_po + df_e, ss: ss_po + error_ss });
                notes.push(format!("The part × operator interaction (p = {}) is pooled with the repeatability (threshold {}).", fmt_p(p_int), fmt(alpha, 3)));
                let (mp, mo, me) = (ms(&rows[0]), ms(&rows[1]), ms(&rows[2]));
                let ve = me;
                let vo = ((mo - me) / (pf * rf)).max(0.0);
                let vp = ((mp - me) / (of * rf)).max(0.0);
                vc = vec![("Repeatability".into(), ve), ("Reproducibility".into(), vo), ("Operator".into(), vo), ("Part-to-part".into(), vp)];
            } else {
                rows.push(Row { name: "Part × Operator".into(), df: df_po, ss: ss_po });
                rows.push(Row { name: "Repeatability".into(), df: df_e, ss: error_ss });
                let (mp, mo, mpo, me) = (ms(&rows[0]), ms(&rows[1]), ms(&rows[2]), ms(&rows[3]));
                let ve = me;
                let vpo = ((mpo - me) / rf).max(0.0);
                let vo = ((mo - mpo) / (pf * rf)).max(0.0);
                let vp = ((mp - mpo) / (of * rf)).max(0.0);
                vc = vec![
                    ("Repeatability".into(), ve),
                    ("Reproducibility".into(), vo + vpo),
                    ("Operator".into(), vo),
                    ("Part × Operator".into(), vpo),
                    ("Part-to-part".into(), vp),
                ];
            }
        }
    }
    rows.push(Row { name: "Total".into(), df: x.len() as f64 - 1.0, ss: total_ss });
    // ANOVA table: F against the interaction (crossed, kept) or the
    // next term down (nested), else against the error.
    let mut at = Table::new(&["Source", "DF", "SS", "MS", "F", "p"], &[false, true, true, true, true, true]);
    let nrows = rows.len();
    let err = nrows - 2;
    for (i, row) in rows.iter().enumerate() {
        let msv = row.ss / row.df;
        let denom = if i == err || i == nrows - 1 {
            None
        } else if nested {
            Some(i + 1)
        } else if rows.iter().any(|r| r.name == "Part × Operator") && i < 2 {
            Some(2)
        } else {
            Some(err)
        };
        let (f, p) = match denom {
            Some(j) => {
                let f = msv / (rows[j].ss / rows[j].df);
                (fmt(f, 5), fmt_p(stats::f_sf(f, row.df, rows[j].df)))
            }
            None => (String::new(), String::new()),
        };
        let ms_txt = if i == nrows - 1 { String::new() } else { fmt(msv, 5) };
        at.push(vec![row.name.clone(), fmt(row.df, 6), fmt(row.ss, 6), ms_txt, f, p], &row.name, if i == nrows - 1 { "muted" } else { "" });
    }
    // Variance components.
    let grr: f64 = vc[0].1 + if vc.len() > 2 { vc[1].1 } else { 0.0 };
    let partv = vc.last().unwrap().1;
    let totalv = grr + partv;
    if !(totalv > 0.0) {
        return Err("the measurements do not vary".into());
    }
    let mut list: Vec<(String, f64, bool)> = vec![("Total gauge R&R".into(), grr, true)];
    for (i, (n, v)) in vc.iter().enumerate() {
        let sub = i == 0 || (vc.len() > 2 && i == 1);
        let indent = !sub && i < vc.len() - 1;
        list.push((if indent { format!("   {n}") } else { n.clone() }, *v, false));
    }
    list.push(("Total variation".into(), totalv, true));
    let mut cols = vec!["Source", "Variance", "% Contribution", "SD", "Study variation", "% Study variation"];
    if tol.is_some() {
        cols.push("% Tolerance");
    }
    let numeric: Vec<bool> = cols.iter().enumerate().map(|(i, _)| i > 0).collect();
    let mut vt = Table::new(&cols, &numeric);
    for (n, v, strong) in &list {
        let sd = v.sqrt();
        let mut row = vec![n.clone(), fmt(*v, 5), fmt(100.0 * v / totalv, 4), fmt(sd, 5), fmt(k * sd, 5), fmt(100.0 * sd / totalv.sqrt(), 4)];
        if let Some(t) = tol {
            row.push(fmt(100.0 * k * sd / t, 4));
        }
        vt.push(row, n.trim(), if *strong { "strong" } else { "" });
    }
    let ndc = if grr > 0.0 { ((2.0f64).sqrt() * (partv / grr).sqrt()).floor().max(1.0) } else { f64::INFINITY };
    let pct_sv = 100.0 * (grr / totalv).sqrt();
    notes.insert(
        0,
        format!(
            "{} parts{}, {} measurements each; gauge R&R {} % of the study variation{}; number of distinct categories {}.",
            if nested { used[0].len() * o } else { pn },
            if op.is_some() && o > 1 { format!(", {o} operators") } else { String::new() },
            r,
            fmt(pct_sv, 3),
            tol.map(|t| format!(", {} % of the tolerance", fmt(100.0 * k * grr.sqrt() / t, 3))).unwrap_or_default(),
            if ndc.is_finite() { format!("{ndc}") } else { "∞".into() }
        ),
    );
    notes.push("AIAG guidance: below 10 % of the study variation the system is acceptable, 10 to 30 % may be acceptable, above 30 % is not; 5 or more distinct categories.".into());
    // Plots: components, measurements by part, by operator, interaction.
    let mut plots = Vec::new();
    let names: Vec<String> = ["Gauge R&R", "Repeatability", "Reproducibility", "Part-to-part"]
        .into_iter()
        .filter(|n| *n != "Reproducibility" || vc.len() > 2)
        .map(String::from)
        .collect();
    let vals: Vec<f64> = names
        .iter()
        .map(|n| match n.as_str() {
            "Gauge R&R" => grr,
            "Repeatability" => vc[0].1,
            "Reproducibility" => vc[1].1,
            _ => partv,
        })
        .collect();
    let xs: Vec<f64> = (0..names.len()).map(|i| i as f64).collect();
    let off = if tol.is_some() { 0.27 } else { 0.18 };
    let mut series = vec![
        Series::new("% Contribution", "bars", xs.iter().map(|x| x - off).collect(), vals.iter().map(|v| 100.0 * v / totalv).collect(), 0),
        Series::new("% Study variation", "bars", if tol.is_some() { xs.clone() } else { xs.iter().map(|x| x + off).collect() }, vals.iter().map(|v| 100.0 * (v / totalv).sqrt()).collect(), 1),
    ];
    if let Some(t) = tol {
        series.push(Series::new("% Tolerance", "bars", xs.iter().map(|x| x + off).collect(), vals.iter().map(|v| 100.0 * k * v.sqrt() / t).collect(), 2));
    }
    // Room above the bars for the legend.
    let ymax = 1.3 * series.iter().flat_map(|s| s.y.iter()).cloned().fold(100.0, f64::max);
    plots.push(Plot {
        title: "Components of variation".into(),
        x_label: String::new(),
        y_label: "Percent".into(),
        x: category_axis(&names),
        y: nice_axis(0.0, ymax, 5, true),
        series,
        kind: "xy",
        legend: true,
        ..Default::default()
    });
    let label = d.name(&col);
    // By part.
    let part_order: Vec<usize> = if nested { used.iter().flatten().copied().collect() } else { (0..pn).collect() };
    let pnames: Vec<String> = part_order.iter().map(|&pi| s.parts[pi].clone()).collect();
    let (mut px, mut py) = (Vec::new(), Vec::new());
    let mut means = Vec::new();
    for (k2, &pi) in part_order.iter().enumerate() {
        let v: Vec<f64> = (0..o).flat_map(|oi| s.cells[oi][pi].clone()).collect();
        for y in &v {
            px.push(k2 as f64);
            py.push(*y);
        }
        means.push(stats::mean(&v));
    }
    let (lo, hi) = crate::plot::finite_range(&py);
    let pad = if hi > lo { 0.05 * (hi - lo) } else { 1.0 };
    let xi: Vec<f64> = (0..part_order.len()).map(|i| i as f64).collect();
    plots.push(Plot {
        title: format!("By {}", d.name(&part)),
        x_label: d.name(&part),
        y_label: label.clone(),
        x: category_axis(&pnames),
        y: nice_axis(lo - pad, hi + pad, 5, false),
        series: vec![Series::new("", "points", px, py, -1), Series::new("Mean", "line", xi.clone(), means.clone(), 0), Series::new("", "points", xi, means, 0)],
        kind: "xy",
        ..Default::default()
    });
    if let (Some(opc), true) = (&op, o > 1) {
        let (mut ox, mut oy) = (Vec::new(), Vec::new());
        let mut om = Vec::new();
        for (oi, row) in s.cells.iter().enumerate() {
            let v: Vec<f64> = row.iter().flatten().copied().collect();
            for y in &v {
                ox.push(oi as f64);
                oy.push(*y);
            }
            om.push(stats::mean(&v));
        }
        let oxs: Vec<f64> = (0..o).map(|i| i as f64).collect();
        plots.push(Plot {
            title: format!("By {}", d.name(opc)),
            x_label: d.name(opc),
            y_label: label.clone(),
            x: category_axis(&s.ops),
            y: nice_axis(lo - pad, hi + pad, 5, false),
            series: vec![Series::new("", "points", ox, oy, -1), Series::new("Mean", "line", oxs.clone(), om.clone(), 0), Series::new("", "points", oxs, om, 0)],
            kind: "xy",
            ..Default::default()
        });
        if !nested {
            let mut series = Vec::new();
            for oi in 0..o {
                let xs: Vec<f64> = (0..pn).map(|i| i as f64).collect();
                let ys: Vec<f64> = (0..pn).map(|pi| cell_mean(oi, pi)).collect();
                series.push(Series::new(&s.ops[oi], "line", xs.clone(), ys.clone(), oi as i32));
                series.push(Series::new("", "points", xs, ys, oi as i32));
            }
            plots.push(Plot {
                title: format!("{} × {}", d.name(&part), d.name(opc)),
                x_label: d.name(&part),
                y_label: format!("Mean {label}"),
                x: category_axis(&s.parts),
                // Room above the lines for the legend.
                y: nice_axis(lo - pad, hi + pad + 0.25 * (hi - lo), 5, false),
                series,
                kind: "xy",
                legend: true,
                ..Default::default()
            });
        }
    }
    Ok(Output { plots, tables: vec![("Analysis of variance".into(), at), ("Gauge R&R".into(), vt)], notes })
}

pub fn linearity_options(p: &crate::project::Project) -> Vec<OptSpec> {
    let (num, def) = numeric_choices(p);
    let reference = num.iter().find(|(_, n)| {
        let n = n.to_lowercase();
        n.starts_with("reference") || n.starts_with("master") || n.starts_with("standard")
    });
    let rdef = reference.map(|r| r.0.clone()).or_else(|| num.iter().find(|c| c.0 != def).map(|c| c.0.clone())).unwrap_or_default();
    let mdef = num.iter().find(|c| c.0 != rdef && c.0.starts_with("response:")).map(|c| c.0.clone()).unwrap_or(def);
    vec![
        choice_opt("column", "Measurement", &mdef, &num, ""),
        choice_opt("reference", "Reference value", &rdef, &num, "The known value of each part"),
        OptSpec::text("variation", "Process variation", "", "Study variation of the process (6 SD) for the percentages; blank for none"),
        OptSpec::float("confidence", "Confidence level", 0.95, "Of the band around the line"),
    ]
}

pub fn linearity(d: &Data) -> Result<Output, String> {
    let col = d.col("column", "measurement")?;
    let refc = d.col("reference", "reference column")?;
    let pv = d.opt_num("variation")?;
    let conf = d.o.float("confidence", 0.95);
    if pv.is_some_and(|v| !(v > 0.0)) {
        return Err("the process variation must be positive".into());
    }
    let mut pts: Vec<(f64, f64)> = Vec::new();
    for &i in &d.runs {
        if let (Some(m), Some(r)) = (d.num(&col, i), d.num(&refc, i)) {
            pts.push((r, m - r));
        }
    }
    let n = pts.len();
    if n < 3 {
        return Err("at least three measurements of reference parts are needed".into());
    }
    let mut refs: Vec<f64> = Vec::new();
    for &(r, _) in &pts {
        if !refs.iter().any(|&v| v == r) {
            refs.push(r);
        }
    }
    refs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    // Bias at each reference value, and overall.
    let mut bt = Table::new(&["Reference", "N", "Bias", "SD", "% Bias", "t", "p"], &[true, true, true, true, true, true, true]);
    let mut means = Vec::new();
    let pct = |b: f64| pv.map(|v| fmt(100.0 * b.abs() / v, 4)).unwrap_or_default();
    let mut test = |label: String, b: &[f64], tag: &str, emph: &str| {
        let m = stats::mean(b);
        let k = b.len();
        let sd = if k > 1 { stats::std_dev(b) } else { f64::NAN };
        let t = m / (sd / (k as f64).sqrt());
        let p = if k > 1 && sd > 0.0 { stats::t_two_sided_p(t, k as f64 - 1.0) } else { f64::NAN };
        bt.push(vec![label, k.to_string(), fmt(m, 5), fmt(sd, 4), pct(m), if t.is_finite() { fmt(t, 4) } else { String::new() }, fmt_p(p)], tag, emph);
        m
    };
    for &r in &refs {
        let b: Vec<f64> = pts.iter().filter(|p| p.0 == r).map(|p| p.1).collect();
        means.push(test(fmt(r, 6), &b, &fmt(r, 10), ""));
    }
    let all: Vec<f64> = pts.iter().map(|p| p.1).collect();
    test("Average".into(), &all, "average", "strong");
    if refs.len() < 2 {
        return Err("linearity takes at least two reference values".into());
    }
    // Least squares line of bias on reference value.
    let xs: Vec<f64> = pts.iter().map(|p| p.0).collect();
    let (mx, my) = (stats::mean(&xs), stats::mean(&all));
    let sxx: f64 = xs.iter().map(|x| (x - mx).powi(2)).sum();
    let sxy: f64 = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    let slope = sxy / sxx;
    let icpt = my - slope * mx;
    let sse: f64 = pts.iter().map(|p| (p.1 - icpt - slope * p.0).powi(2)).sum();
    let df = n as f64 - 2.0;
    let s = (sse / df).sqrt();
    let se_slope = s / sxx.sqrt();
    let se_icpt = s * (1.0 / n as f64 + mx * mx / sxx).sqrt();
    let r2 = if all.iter().any(|&b| b != my) { 1.0 - sse / all.iter().map(|b| (b - my).powi(2)).sum::<f64>() } else { f64::NAN };
    let mut lt = Table::new(&["Term", "Estimate", "SE", "t", "p"], &[false, true, true, true, true]);
    for (name, est, se) in [("Intercept", icpt, se_icpt), ("Slope", slope, se_slope)] {
        let t = est / se;
        lt.push(vec![name.into(), fmt(est, 5), fmt(se, 4), fmt(t, 4), fmt_p(stats::t_two_sided_p(t, df))], name, "");
    }
    let mut notes = vec![format!("Bias = measurement − reference. Line: S = {}, R² = {} %.", fmt(s, 4), fmt(100.0 * r2, 4))];
    if let Some(v) = pv {
        notes.push(format!(
            "Linearity |slope| × process variation = {} ({} % of the process variation).",
            fmt(slope.abs() * v, 4),
            fmt(100.0 * slope.abs(), 4)
        ));
    }
    // Plot: bias against reference, averages, line with confidence band.
    let tq = stats::t_quantile(1.0 - (1.0 - conf) / 2.0, df);
    let (lo, hi) = (refs[0], refs[refs.len() - 1]);
    let pad = 0.05 * (hi - lo);
    let grid: Vec<f64> = (0..=60).map(|i| lo - pad + (hi - lo + 2.0 * pad) * i as f64 / 60.0).collect();
    let fit: Vec<f64> = grid.iter().map(|x| icpt + slope * x).collect();
    let half: Vec<f64> = grid.iter().map(|x| tq * s * (1.0 / n as f64 + (x - mx).powi(2) / sxx).sqrt()).collect();
    let mut band = Series::new(&format!("{}% confidence", (100.0 * conf).round()), "band", grid.clone(), fit.iter().zip(&half).map(|(f, h)| f - h).collect(), 0);
    band.y2 = fit.iter().zip(&half).map(|(f, h)| f + h).collect();
    let yv: Vec<f64> = all.iter().copied().chain(band.y.iter().copied()).chain(band.y2.iter().copied()).chain([0.0]).collect();
    let (ylo, yhi) = crate::plot::finite_range(&yv);
    let ypad = if yhi > ylo { 0.05 * (yhi - ylo) } else { 1.0 };
    let plot = Plot {
        title: "Bias and linearity".into(),
        x_label: d.name(&refc),
        y_label: "Bias".into(),
        x: nice_axis(lo - pad, hi + pad, 6, false),
        y: nice_axis(ylo - ypad, yhi + ypad, 5, false),
        series: vec![
            band,
            Series::new("", "hline", vec![], vec![0.0], -2),
            Series::new("Regression", "line", grid, fit, 0),
            Series::new("Bias", "points", xs, all, -1),
            Series::new("Average bias", "points", refs.clone(), means, -3),
        ],
        kind: "xy",
        legend: true,
        ..Default::default()
    };
    Ok(Output { plots: vec![plot], tables: vec![("Bias".into(), bt), ("Linearity".into(), lt)], notes })
}
