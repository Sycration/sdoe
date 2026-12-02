//! Life data with right censoring: Weibull, lognormal, log-logistic and
//! exponential distributions fitted by maximum likelihood, optionally with
//! factor terms (an accelerated life model), as survival::survreg:
//! log T = x'β + σW, with W standard smallest extreme value (Weibull,
//! exponential with σ = 1), normal or logistic.
//!
//! Percentiles and reliabilities take Wald intervals on the log-time and
//! standardised scales; the probability plot shows Johnson's adjusted ranks
//! with Benard's approximation.

use super::{Data, Output, choice_opt, fmt, fmt_p, labelled_axis, numeric_choices};
use crate::design::OptSpec;
use crate::linalg::{Mat, inverse, solve};
use crate::model::terms::{ModelLayout, parse_formula};
use crate::plot::{Plot, Series};
use crate::stats;
use crate::table::Table;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dist {
    Weibull,
    Lognormal,
    Loglogistic,
    Exponential,
}

impl Dist {
    pub fn parse(s: &str) -> Result<Dist, String> {
        Ok(match s {
            "weibull" => Dist::Weibull,
            "lognormal" => Dist::Lognormal,
            "loglogistic" => Dist::Loglogistic,
            "exponential" => Dist::Exponential,
            _ => return Err(format!("unknown distribution '{s}'; use weibull, lognormal, loglogistic or exponential")),
        })
    }
    pub fn label(self) -> &'static str {
        match self {
            Dist::Weibull => "Weibull",
            Dist::Lognormal => "Lognormal",
            Dist::Loglogistic => "Log-logistic",
            Dist::Exponential => "Exponential",
        }
    }
    fn fixed_scale(self) -> bool {
        self == Dist::Exponential
    }
    /// Log density of W and its first two derivatives at z.
    fn log_density(self, z: f64) -> (f64, f64, f64) {
        match self {
            Dist::Weibull | Dist::Exponential => {
                let e = z.exp();
                (z - e, 1.0 - e, -e)
            }
            Dist::Lognormal => (-0.5 * z * z - 0.5 * (2.0 * std::f64::consts::PI).ln(), -z, -1.0),
            Dist::Loglogistic => {
                let f = logistic(z);
                (z - 2.0 * softplus(z), 1.0 - 2.0 * f, -2.0 * f * (1.0 - f))
            }
        }
    }
    /// Log survivor function of W and its first two derivatives at z.
    fn log_survival(self, z: f64) -> (f64, f64, f64) {
        match self {
            Dist::Weibull | Dist::Exponential => {
                let e = z.exp();
                (-e, -e, -e)
            }
            Dist::Lognormal => {
                let q = stats::normal_cdf(-z);
                let h = if q > 1e-300 { stats::normal_pdf(z) / q } else { z + 1.0 / z };
                (q.max(1e-300).ln(), -h, -h * (h - z))
            }
            Dist::Loglogistic => {
                let f = logistic(z);
                (-softplus(z), -f, -f * (1.0 - f))
            }
        }
    }
    /// Distribution function of W.
    pub fn cdf(self, z: f64) -> f64 {
        match self {
            Dist::Weibull | Dist::Exponential => -(-z.exp()).exp_m1(),
            Dist::Lognormal => stats::normal_cdf(z),
            Dist::Loglogistic => logistic(z),
        }
    }
    /// Quantile of W.
    pub fn quantile(self, p: f64) -> f64 {
        match self {
            Dist::Weibull | Dist::Exponential => (-(-p).ln_1p()).ln(),
            Dist::Lognormal => stats::normal_quantile(p),
            Dist::Loglogistic => (p / (1.0 - p)).ln(),
        }
    }
}

fn logistic(z: f64) -> f64 {
    if z >= 0.0 { 1.0 / (1.0 + (-z).exp()) } else { z.exp() / (1.0 + z.exp()) }
}

fn softplus(z: f64) -> f64 {
    if z > 30.0 { z + (-z).exp() } else { z.exp().ln_1p() }
}

/// A fitted model.
pub struct LifeFit {
    pub dist: Dist,
    /// Coefficients of the model columns (intercept first).
    pub beta: Vec<f64>,
    pub log_scale: f64,
    /// Covariance of (β, log σ), or of β alone for the exponential.
    pub cov: Mat,
    /// Log-likelihood on the time scale (with the Jacobian of log t).
    pub loglik: f64,
    pub iterations: usize,
}

impl LifeFit {
    pub fn scale(&self) -> f64 {
        self.log_scale.exp()
    }
    fn npar(&self) -> usize {
        self.beta.len() + usize::from(!self.dist.fixed_scale())
    }
    /// Log of the 100p-th percentile at model row x, and its SE.
    pub fn log_percentile(&self, x: &[f64], p: f64) -> (f64, f64) {
        let w = self.dist.quantile(p);
        let mu = crate::linalg::dot(x, &self.beta);
        let mut g: Vec<f64> = x.to_vec();
        if !self.dist.fixed_scale() {
            g.push(self.scale() * w);
        }
        (mu + self.scale() * w, self.cov.quad_form(&g).max(0.0).sqrt())
    }
    /// Standardised log time z at time t and model row x, and its SE.
    pub fn z_at(&self, x: &[f64], t: f64) -> (f64, f64) {
        let s = self.scale();
        let z = (t.ln() - crate::linalg::dot(x, &self.beta)) / s;
        let mut g: Vec<f64> = x.iter().map(|v| -v / s).collect();
        if !self.dist.fixed_scale() {
            g.push(-z);
        }
        (z, self.cov.quad_form(&g).max(0.0).sqrt())
    }
}

/// Log-likelihood, gradient and Hessian at (β, τ) with τ = log σ.
fn derivs(dist: Dist, x: &Mat, y: &[f64], event: &[bool], beta: &[f64], tau: f64) -> (f64, Vec<f64>, Mat) {
    let p = beta.len();
    let free = !dist.fixed_scale();
    let k = p + usize::from(free);
    let s = tau.exp();
    let mut ll = 0.0;
    let mut g = vec![0.0; k];
    let mut h = Mat::zeros(k, k);
    for i in 0..y.len() {
        let xi = x.row(i);
        let mu = crate::linalg::dot(xi, beta);
        let z = (y[i] - mu) / s;
        let (a, a1, a2) = if event[i] { dist.log_density(z) } else { dist.log_survival(z) };
        let e = if event[i] { 1.0 } else { 0.0 };
        ll += a - e * (tau + y[i]);
        let dmu = -a1 / s;
        let dmumu = a2 / (s * s);
        for r in 0..p {
            g[r] += dmu * xi[r];
            for c in 0..p {
                h[(r, c)] += dmumu * xi[r] * xi[c];
            }
        }
        if free {
            g[p] += -a1 * z - e;
            let dmt = (a2 * z + a1) / s;
            for r in 0..p {
                h[(r, p)] += dmt * xi[r];
                h[(p, r)] += dmt * xi[r];
            }
            h[(p, p)] += a2 * z * z + a1 * z;
        }
    }
    (ll, g, h)
}

/// Maximum likelihood fit of log times `y` (event: failure observed) on
/// model matrix `x`.
pub fn fit(dist: Dist, x: &Mat, y: &[f64], event: &[bool]) -> Result<LifeFit, String> {
    let n = y.len();
    let p = x.cols;
    if event.iter().filter(|&&e| e).count() == 0 {
        return Err("the data hold no failures".into());
    }
    // Start: least squares on all log times.
    let xtx = x.gram();
    let xty = x.t_mul_vec(y);
    let mut beta = solve(&xtx, &xty).ok_or("the model terms are not estimable from these runs")?;
    let res: Vec<f64> = (0..n).map(|i| y[i] - crate::linalg::dot(x.row(i), &beta)).collect();
    let mut tau = if dist.fixed_scale() {
        0.0
    } else {
        let v = res.iter().map(|r| r * r).sum::<f64>() / (n as f64 - p as f64).max(1.0);
        (v.sqrt().max(1e-3) * if dist == Dist::Loglogistic { 0.55 } else { 0.8 }).ln()
    };
    let free = !dist.fixed_scale();
    let k = p + usize::from(free);
    let (mut ll, mut g, mut h) = derivs(dist, x, y, event, &beta, tau);
    let mut it = 0;
    let mut lambda = 0.0f64;
    let gmax = |g: &[f64]| g.iter().map(|v| v.abs()).fold(0.0, f64::max);
    while it < 200 && gmax(&g) > 1e-9 * ll.abs().max(1.0) {
        it += 1;
        // Newton step on −H, damped while −H is not positive definite.
        let mut step = None;
        for _ in 0..30 {
            let mut a = Mat::zeros(k, k);
            for r in 0..k {
                for c in 0..k {
                    a[(r, c)] = -h[(r, c)];
                }
                a[(r, r)] += lambda * (1.0 + a[(r, r)].abs());
            }
            if crate::linalg::cholesky(&a).is_some() {
                step = solve(&a, &g);
                break;
            }
            lambda = if lambda == 0.0 { 1e-4 } else { lambda * 10.0 };
        }
        let Some(step) = step else { return Err("the likelihood could not be maximised".into()) };
        let mut t = 1.0;
        let mut accepted = false;
        for _ in 0..40 {
            let nb: Vec<f64> = (0..p).map(|j| beta[j] + t * step[j]).collect();
            let nt = if free { tau + t * step[p] } else { 0.0 };
            let (nll, ng, nh) = derivs(dist, x, y, event, &nb, nt);
            if nll.is_finite() && nll >= ll - 1e-12 * ll.abs().max(1.0) {
                beta = nb;
                tau = nt;
                ll = nll;
                g = ng;
                h = nh;
                accepted = true;
                lambda *= 0.1;
                break;
            }
            t *= 0.5;
        }
        if !accepted {
            lambda = if lambda == 0.0 { 1e-3 } else { lambda * 10.0 };
            if lambda > 1e8 {
                break;
            }
        }
    }
    if !free {
        tau = 0.0;
    }
    let mut neg = Mat::zeros(k, k);
    for r in 0..k {
        for c in 0..k {
            neg[(r, c)] = -h[(r, c)];
        }
    }
    let cov = inverse(&neg).ok_or("the information matrix is singular: the model terms are not estimable from the failures")?;
    Ok(LifeFit { dist, beta, log_scale: tau, cov, loglik: ll, iterations: it })
}

pub fn options(p: &crate::project::Project) -> Vec<OptSpec> {
    let (num, def) = numeric_choices(p);
    let status = num
        .iter()
        .find(|(_, n)| {
            let n = n.to_lowercase();
            n.starts_with("status") || n.starts_with("failed") || n.starts_with("failure") || n.starts_with("censor") || n.starts_with("event")
        })
        .map(|c| c.0.clone())
        .unwrap_or_default();
    let time = num.iter().find(|c| c.0 != status && c.0.starts_with("response:")).map(|c| c.0.clone()).unwrap_or(def);
    let mut st = vec![(String::new(), "All failures".to_string())];
    st.extend(num.iter().cloned());
    vec![
        choice_opt("column", "Time", &time, &num, "Time, cycles or distance to failure or to the end of the test"),
        choice_opt("status", "Status", &status, &st, "1 for a failure, 0 for a unit still running (censored)"),
        OptSpec::choice(
            "distribution",
            "Distribution",
            "weibull",
            &[("weibull", "Weibull"), ("lognormal", "Lognormal"), ("loglogistic", "Log-logistic"), ("exponential", "Exponential")],
            "",
        ),
        OptSpec::text("formula", "Terms", "", "Factor terms such as A + B, in coded units; blank for one distribution"),
        OptSpec::text("percentiles", "Percentiles", "10, 50", "Percent failed, such as 10 for the B10 life"),
        OptSpec::text("times", "Reliability at", "", "Times, separated by commas"),
        OptSpec::float("confidence", "Confidence level", 0.95, ""),
    ]
}

fn parse_list(s: &str) -> Result<Vec<f64>, String> {
    s.split([',', ';', ' ']).filter(|t| !t.trim().is_empty()).map(|t| crate::format::parse_num(t.trim()).ok_or_else(|| format!("'{t}' is not a number"))).collect()
}

pub fn run(d: &Data) -> Result<Output, String> {
    let p = d.p;
    let col = d.col("column", "time column")?;
    let status = d.opt_col("status")?;
    let dist = Dist::parse(&d.o.str("distribution", "weibull"))?;
    let conf = d.o.float("confidence", 0.95);
    if !(conf > 0.0 && conf < 1.0) {
        return Err("the confidence level must lie between 0 and 1".into());
    }
    let z = stats::normal_quantile(1.0 - (1.0 - conf) / 2.0);
    let pct = (100.0 * conf).round();
    let terms = parse_formula(p, &d.o.str("formula", ""))?;
    let layout = ModelLayout::new(p, &terms);
    if !layout.intercept {
        return Err("life models take an intercept; mixture terms are not supported".into());
    }
    let mut rows: Vec<Vec<f64>> = Vec::new();
    let (mut t, mut ev, mut used) = (Vec::new(), Vec::new(), Vec::new());
    let mut skipped = 0;
    for &i in &d.runs {
        let Some(ti) = d.num(&col, i) else { continue };
        if !(ti > 0.0) {
            return Err(format!("{} holds a time of {} (times must be positive)", d.name(&col), fmt(ti, 6)));
        }
        let e = match &status {
            Some(c) => match d.num(c, i) {
                Some(v) if v == 1.0 => true,
                Some(v) if v == 0.0 => false,
                Some(v) => return Err(format!("{} holds {} (use 1 for a failure and 0 for a censored unit)", d.name(c), fmt(v, 6))),
                None => continue,
            },
            None => true,
        };
        let Some(row) = layout.row(&p.coded_run(&p.runs[i])) else {
            skipped += 1;
            continue;
        };
        rows.push(row);
        t.push(ti);
        ev.push(e);
        used.push(i);
    }
    let n = t.len();
    let nfail = ev.iter().filter(|&&e| e).count();
    if n < 2 || nfail < 1 {
        return Err("at least two units and one failure are needed".into());
    }
    let x = Mat::from_rows(&rows);
    let y: Vec<f64> = t.iter().map(|v: &f64| v.ln()).collect();
    if nfail < x.cols + usize::from(!dist.fixed_scale()) {
        return Err(format!("{nfail} failures cannot estimate {} parameters", x.cols + usize::from(!dist.fixed_scale())));
    }
    let f = fit(dist, &x, &y, &ev)?;
    let k = f.npar();
    // Parameters on the log-time scale.
    let mut pt = Table::new(&["Parameter", "Estimate", "SE", "z", "p", &format!("Lower {pct}%"), &format!("Upper {pct}%")], &[false, true, true, true, true, true, true]);
    for (j, c) in layout.columns.iter().enumerate() {
        let (b, se) = (f.beta[j], f.cov[(j, j)].sqrt());
        pt.push(vec![c.label.clone(), fmt(b, 6), fmt(se, 4), fmt(b / se, 4), fmt_p(stats::normal_two_sided_p(b / se)), fmt(b - z * se, 5), fmt(b + z * se, 5)], &c.label, "");
    }
    if !dist.fixed_scale() {
        let j = f.beta.len();
        let se = f.cov[(j, j)].sqrt();
        pt.push(vec!["Log(scale)".into(), fmt(f.log_scale, 6), fmt(se, 4), String::new(), String::new(), fmt(f.log_scale - z * se, 5), fmt(f.log_scale + z * se, 5)], "log_scale", "");
    }
    let mut tables = vec![("Parameters (log time)".into(), pt)];
    // Natural parameters without factor terms.
    if terms.is_empty() {
        let mut nt = Table::new(&["Parameter", "Estimate", &format!("Lower {pct}%"), &format!("Upper {pct}%")], &[false, true, true, true]);
        let (b0, se0) = (f.beta[0], f.cov[(0, 0)].sqrt());
        let st = if dist.fixed_scale() { 0.0 } else { f.cov[(1, 1)].sqrt() };
        match dist {
            Dist::Weibull | Dist::Exponential => {
                if dist == Dist::Weibull {
                    nt.push(vec!["Shape β".into(), fmt(1.0 / f.scale(), 5), fmt((-f.log_scale - z * st).exp(), 5), fmt((-f.log_scale + z * st).exp(), 5)], "shape", "");
                }
                nt.push(
                    vec![if dist == Dist::Weibull { "Scale η (characteristic life)" } else { "Mean life" }.into(), fmt(b0.exp(), 6), fmt((b0 - z * se0).exp(), 6), fmt((b0 + z * se0).exp(), 6)],
                    "scale",
                    "",
                );
                if dist == Dist::Exponential {
                    nt.push(vec!["Failure rate".into(), fmt((-b0).exp(), 6), fmt((-b0 - z * se0).exp(), 6), fmt((-b0 + z * se0).exp(), 6)], "rate", "");
                }
            }
            Dist::Lognormal | Dist::Loglogistic => {
                nt.push(vec!["Location (log time)".into(), fmt(b0, 6), fmt(b0 - z * se0, 6), fmt(b0 + z * se0, 6)], "location", "");
                nt.push(vec!["Scale (log time)".into(), fmt(f.scale(), 5), fmt((f.log_scale - z * st).exp(), 5), fmt((f.log_scale + z * st).exp(), 5)], "scale", "");
                nt.push(vec!["Median".into(), fmt(b0.exp(), 6), fmt((b0 - z * se0).exp(), 6), fmt((b0 + z * se0).exp(), 6)], "median", "");
            }
        }
        tables.push((format!("{} parameters", dist.label()), nt));
    }
    // Settings: one without terms, else each distinct model row in the data.
    let mut settings: Vec<(String, Vec<f64>, Vec<usize>)> = Vec::new();
    for (k2, row) in rows.iter().enumerate() {
        match settings.iter().position(|s| s.1.iter().zip(row).all(|(a, b)| (a - b).abs() < 1e-9)) {
            Some(j) => settings[j].2.push(k2),
            None => {
                let name = if terms.is_empty() {
                    String::new()
                } else {
                    layout
                        .factors_used()
                        .iter()
                        .map(|&fi| format!("{} = {}", p.factors[fi].name, crate::analysis::display_value(p, fi, p.coded_run(&p.runs[used[k2]])[fi])))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                settings.push((name, row.clone(), vec![k2]));
            }
        }
    }
    let percents = parse_list(&d.o.str("percentiles", "10, 50"))?;
    if let Some(q) = percents.iter().find(|&&q| !(q > 0.0 && q < 100.0)) {
        return Err(format!("percentile {} is not between 0 and 100", fmt(*q, 4)));
    }
    let times = parse_list(&d.o.str("times", ""))?;
    if let Some(v) = times.iter().find(|&&v| !(v > 0.0)) {
        return Err(format!("time {} is not positive", fmt(*v, 4)));
    }
    let lead: Vec<&str> = if terms.is_empty() { vec![] } else { vec!["Setting"] };
    let (lower_h, upper_h) = (format!("Lower {pct}%"), format!("Upper {pct}%"));
    if !percents.is_empty() {
        let mut cols = lead.clone();
        cols.extend(["Percent", "Time", lower_h.as_str(), upper_h.as_str()]);
        let cols_s: Vec<String> = cols.iter().map(|s| s.to_string()).collect();
        let cref: Vec<&str> = cols_s.iter().map(|s| s.as_str()).collect();
        let numeric: Vec<bool> = cref.iter().map(|c| *c != "Setting").collect();
        let mut qt = Table::new(&cref, &numeric);
        for s in &settings {
            for &q in &percents {
                let (lq, se) = f.log_percentile(&s.1, q / 100.0);
                let mut row = if terms.is_empty() { vec![] } else { vec![s.0.clone()] };
                row.extend([fmt(q, 4), fmt(lq.exp(), 6), fmt((lq - z * se).exp(), 6), fmt((lq + z * se).exp(), 6)]);
                qt.push(row, "", "");
            }
        }
        tables.push(("Percentiles".into(), qt));
    }
    if !times.is_empty() {
        let mut cols = lead.clone();
        cols.extend(["Time", "Reliability", lower_h.as_str(), upper_h.as_str()]);
        let cols_s: Vec<String> = cols.iter().map(|s| s.to_string()).collect();
        let cref: Vec<&str> = cols_s.iter().map(|s| s.as_str()).collect();
        let numeric: Vec<bool> = cref.iter().map(|c| *c != "Setting").collect();
        let mut rt = Table::new(&cref, &numeric);
        for s in &settings {
            for &tv in &times {
                let (zz, se) = f.z_at(&s.1, tv);
                let mut row = if terms.is_empty() { vec![] } else { vec![s.0.clone()] };
                row.extend([fmt(tv, 6), fmt(1.0 - dist.cdf(zz), 5), fmt(1.0 - dist.cdf(zz + z * se), 5), fmt(1.0 - dist.cdf(zz - z * se), 5)]);
                rt.push(row, "", "");
            }
        }
        tables.push(("Reliability".into(), rt));
    }
    // Goodness of fit and the test of the terms.
    let mut gt = Table::new(&["", "Value"], &[false, true]);
    gt.push(vec!["Units".into(), n.to_string()], "n", "");
    gt.push(vec!["Failures".into(), nfail.to_string()], "failures", "");
    gt.push(vec!["Log-likelihood".into(), fmt(f.loglik, 7)], "loglik", "");
    gt.push(vec!["AIC".into(), fmt(-2.0 * f.loglik + 2.0 * k as f64, 7)], "aic", "");
    let mut notes = vec![format!(
        "{} distribution; {} of {} units failed, {} censored. Log-likelihood on the time scale, as survreg.",
        dist.label(),
        nfail,
        n,
        n - nfail
    )];
    if !terms.is_empty() {
        let x0 = Mat::from_rows(&vec![vec![1.0]; n]);
        if let Ok(f0) = fit(dist, &x0, &y, &ev) {
            let lr = 2.0 * (f.loglik - f0.loglik);
            let df = (f.beta.len() - 1) as f64;
            gt.push(vec!["Likelihood ratio χ²".into(), fmt(lr, 5)], "lr", "");
            gt.push(vec!["DF".into(), fmt(df, 3)], "df", "");
            gt.push(vec!["p".into(), fmt_p(stats::chisq_sf(lr.max(0.0), df))], "p", "");
        }
        notes.push("Coefficients in coded units: each term moves the log of every percentile by its coefficient.".into());
    }
    if skipped > 0 {
        notes.push(format!("{skipped} runs miss a factor value of the terms and are left out."));
    }
    tables.insert(0, ("Fit".into(), gt));
    let plot = probability_plot(&f, &t, &ev, &settings, terms.is_empty(), z, &d.name(&col));
    Ok(Output { plots: vec![plot], tables, notes })
}

/// Johnson's adjusted ranks with Benard's median ranks: (time, F) of each
/// failure, from times and events of one group.
pub fn plotting_positions(t: &[f64], ev: &[bool]) -> Vec<(f64, f64)> {
    let n = t.len();
    let mut idx: Vec<usize> = (0..n).collect();
    // Failures before censored units at the same time.
    idx.sort_by(|&a, &b| t[a].partial_cmp(&t[b]).unwrap().then(ev[b].cmp(&ev[a])));
    let nf = n as f64;
    let mut prev = 0.0;
    let mut out = Vec::new();
    for (k, &i) in idx.iter().enumerate() {
        if !ev[i] {
            continue;
        }
        let reverse = (n - k) as f64;
        let rank = prev + (nf + 1.0 - prev) / (1.0 + reverse);
        prev = rank;
        out.push((t[i], (rank - 0.3) / (nf + 0.4)));
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn probability_plot(f: &LifeFit, t: &[f64], ev: &[bool], settings: &[(String, Vec<f64>, Vec<usize>)], single: bool, z: f64, label: &str) -> Plot {
    let dist = f.dist;
    let (tmin, tmax) = t.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, &v| (a.0.min(v), a.1.max(v)));
    let mut series = Vec::new();
    let mut ys: Vec<f64> = Vec::new();
    let (lo, hi) = ((tmin.ln() - 0.3 * (tmax / tmin).ln().max(0.5)), (tmax.ln() + 0.3 * (tmax / tmin).ln().max(0.5)));
    let grid: Vec<f64> = (0..=80).map(|i| lo + (hi - lo) * i as f64 / 80.0).collect();
    for (si, s) in settings.iter().enumerate() {
        let color = if single { 0 } else { si as i32 };
        let gt: Vec<f64> = s.2.iter().map(|&k| t[k]).collect();
        let ge: Vec<bool> = s.2.iter().map(|&k| ev[k]).collect();
        let pos = plotting_positions(&gt, &ge);
        let py: Vec<f64> = pos.iter().map(|p| dist.quantile(p.1)).collect();
        ys.extend(py.iter().copied());
        let line: Vec<f64> = grid.iter().map(|&lt| f.z_at(&s.1, lt.exp()).0).collect();
        if single {
            let se: Vec<f64> = grid.iter().map(|&lt| f.z_at(&s.1, lt.exp()).1).collect();
            let mut band = Series::new(&format!("{}% confidence", fmt(100.0 * (2.0 * stats::normal_cdf(z) - 1.0), 3)), "band", grid.clone(), line.iter().zip(&se).map(|(a, b)| a - z * b).collect(), 0);
            band.y2 = line.iter().zip(&se).map(|(a, b)| a + z * b).collect();
            series.push(band);
        }
        series.push(Series::new(if single { "Fit" } else { "" }, "line", grid.clone(), line, color));
        series.push(Series::new(if single { "Failures" } else { &s.0 }, "points", pos.iter().map(|p| p.0.ln()).collect(), py, color));
    }
    // Probability axis: percentages on the scale of W.
    let probs = [0.001, 0.01, 0.02, 0.05, 0.1, 0.2, 0.3, 0.5, 0.632, 0.7, 0.8, 0.9, 0.95, 0.99, 0.999];
    let (ylo, yhi) = crate::plot::finite_range(&ys);
    let ylo = ylo.min(dist.quantile(0.05)) - 0.4;
    let yhi = yhi.max(dist.quantile(0.9)) + 0.4;
    let yt: Vec<(f64, String)> = probs
        .iter()
        .filter(|&&q| if matches!(dist, Dist::Weibull | Dist::Exponential) { q != 0.7 } else { q != 0.632 })
        .map(|&q| (dist.quantile(q), format!("{}", fmt(100.0 * q, 3))))
        .collect();
    let mut xt = Vec::new();
    let (e0, e1) = ((lo / std::f64::consts::LN_10).floor() as i32, (hi / std::f64::consts::LN_10).ceil() as i32);
    let few = e1 - e0 > 3;
    for e in e0..=e1 {
        for m in if few { vec![1.0] } else { vec![1.0, 2.0, 5.0] } {
            let v = m * 10f64.powi(e);
            xt.push((v.ln(), fmt(v, 4)));
        }
    }
    let mut ref_line = Series::new("", "hline", vec![], vec![], -1);
    if matches!(dist, Dist::Weibull | Dist::Exponential) {
        ref_line.y = vec![0.0];
        ref_line.dashed = true;
    }
    series.insert(0, ref_line);
    Plot {
        title: format!("{} probability plot", dist.label()),
        x_label: label.into(),
        y_label: "Percent failed".into(),
        x: labelled_axis(lo, hi, &xt),
        y: labelled_axis(ylo, yhi, &yt),
        series,
        kind: "xy",
        legend: true,
        ..Default::default()
    }
}
