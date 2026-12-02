//! Quality tools next to the designed experiment: process capability,
//! control charts, measurement systems analysis (gauge R&R, bias and
//! linearity), life data with censoring, tolerance intervals and
//! equivalence tests.
//!
//! Each analysis takes columns of the Runs sheet (factors and responses)
//! and a map of options, and returns plots, tables and notes. The runs are
//! those not excluded (all runs with `excluded`), optionally limited by a
//! condition, in run order.

pub mod capability;
pub mod control;
pub mod gauge;
pub mod life;
pub mod tolerance;

use crate::data::{key, levels, name, parse_key};
use crate::design::{OptSpec, Opts};
use crate::explore::{Scope, columns};
use crate::expr::{Col, V, value};
use crate::plot::Plot;
use crate::project::Project;
use crate::table::Table;
use serde_json::{Map, Value as Json, json};

/// Result of an analysis.
#[derive(Default)]
pub struct Output {
    pub plots: Vec<Plot>,
    pub tables: Vec<(String, Table)>,
    pub notes: Vec<String>,
}

impl Output {
    pub fn to_json(&self) -> Json {
        json!({
            "plots": self.plots,
            "tables": self.tables.iter().map(|(t, tab)| json!({"title": t, "table": tab})).collect::<Vec<_>>(),
            "notes": self.notes,
        })
    }
}

/// The analyses: (id, name).
pub const KINDS: [(&str, &str); 7] = [
    ("capability", "Process capability"),
    ("control", "Control chart"),
    ("gauge", "Gauge R&R"),
    ("linearity", "Gauge bias and linearity"),
    ("life", "Life data"),
    ("tolerance", "Tolerance interval"),
    ("equivalence", "Equivalence test"),
];

/// Options of an analysis, with the column choices of the project.
pub fn options(p: &Project, kind: &str) -> Result<Vec<OptSpec>, String> {
    Ok(match kind {
        "capability" => capability::options(p),
        "control" => control::options(p),
        "gauge" => gauge::options(p),
        "linearity" => gauge::linearity_options(p),
        "life" => life::options(p),
        "tolerance" => tolerance::options(p),
        "equivalence" => tolerance::equivalence_options(p),
        _ => return Err(unknown(kind)),
    })
}

fn unknown(kind: &str) -> String {
    format!("unknown analysis '{kind}'; use {}", KINDS.iter().map(|k| k.0).collect::<Vec<_>>().join(", "))
}

/// Runs an analysis.
pub fn run(p: &Project, kind: &str, o: &Map<String, Json>, scope: &Scope) -> Result<Output, String> {
    let d = Data { p, runs: scope_runs(p, scope), o: Opts(o) };
    match kind {
        "capability" => capability::run(&d),
        "control" => control::run(&d),
        "gauge" => gauge::run(&d),
        "linearity" => gauge::linearity(&d),
        "life" => life::run(&d),
        "tolerance" => tolerance::run(&d),
        "equivalence" => tolerance::equivalence(&d),
        _ => Err(unknown(kind)),
    }
}

fn scope_runs(p: &Project, scope: &Scope) -> Vec<usize> {
    let mut r = scope.runs(p);
    r.sort_by_key(|&i| (p.runs[i].run_order, i));
    r
}

/// The project, the runs in run order and the options of an analysis.
pub struct Data<'a> {
    pub p: &'a Project,
    pub runs: Vec<usize>,
    pub o: Opts<'a>,
}

impl Data<'_> {
    /// The column of option `k`; an error names the option `what`.
    pub fn col(&self, k: &str, what: &str) -> Result<Col, String> {
        let s = self.o.str(k, "");
        if s.is_empty() {
            return Err(format!("choose the {what}"));
        }
        parse_key(self.p, &s)
    }
    /// The column of option `k`, or None when the option is empty.
    pub fn opt_col(&self, k: &str) -> Result<Option<Col>, String> {
        let s = self.o.str(k, "");
        if s.is_empty() { Ok(None) } else { parse_key(self.p, &s).map(Some) }
    }
    /// A number option that may be empty (None).
    pub fn opt_num(&self, k: &str) -> Result<Option<f64>, String> {
        match self.o.0.get(k) {
            None | Some(Json::Null) => Ok(None),
            Some(Json::Number(n)) => Ok(n.as_f64()),
            Some(Json::String(s)) if s.trim().is_empty() => Ok(None),
            Some(Json::String(s)) => crate::format::parse_num(s).map(Some).ok_or_else(|| format!("'{s}' is not a number")),
            Some(v) => Err(format!("'{k}' must be a number, not {v}")),
        }
    }
    pub fn name(&self, c: &Col) -> String {
        name(self.p, c)
    }
    /// Numeric value of a column in run `i` (a run index), if any.
    pub fn num(&self, c: &Col, i: usize) -> Option<f64> {
        match value(self.p, &self.p.runs[i], c) {
            V::Num(x) => Some(x).filter(|x| x.is_finite()),
            V::Text(t) => crate::format::parse_num(&t),
            V::Missing => None,
        }
    }
    /// Text of a column in run `i` (a group label), if any.
    pub fn label(&self, c: &Col, i: usize) -> Option<String> {
        match value(self.p, &self.p.runs[i], c) {
            V::Num(x) => Some(crate::format::num(x, 10)),
            V::Text(t) if !t.trim().is_empty() => Some(t),
            _ => None,
        }
    }
}

/// Choices of the numeric columns, then the default (the first response
/// that is numeric, else the first numeric column).
pub fn numeric_choices(p: &Project) -> (Vec<(String, String)>, String) {
    let cols: Vec<Col> = columns(p).into_iter().filter(|c| levels(p, c).is_none()).collect();
    let def = cols.iter().find(|c| matches!(c, Col::Response(_))).or(cols.first()).map(key).unwrap_or_default();
    (cols.iter().map(|c| (key(c), name(p, c))).collect(), def)
}

/// Choices of every column.
pub fn all_choices(p: &Project) -> Vec<(String, String)> {
    columns(p).iter().map(|c| (key(c), name(p, c))).collect()
}

/// A choice option from owned choices.
pub fn choice_opt(key: &str, label: &str, default: &str, choices: &[(String, String)], tip: &str) -> OptSpec {
    let refs: Vec<(&str, &str)> = choices.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    OptSpec::choice(key, label, default, &refs, tip)
}

/// The first categorical factor whose name starts with one of `names`
/// (case-insensitive), else the first categorical column, else "".
pub fn guess_group(p: &Project, names: &[&str], skip: &[String]) -> String {
    let cols: Vec<Col> = columns(p).into_iter().filter(|c| !skip.contains(&key(c))).collect();
    for n in names {
        if let Some(c) = cols.iter().find(|c| name(p, c).to_lowercase().starts_with(n)) {
            return key(c);
        }
    }
    cols.iter().find(|c| levels(p, c).is_some()).map(key).unwrap_or_default()
}

/// Number with `sig` significant digits; empty for NaN, "∞" for infinity.
pub fn fmt(x: f64, sig: usize) -> String {
    if x.is_infinite() {
        return if x > 0.0 { "∞".into() } else { "−∞".into() };
    }
    crate::format::num(x, sig)
}

/// A p-value as text.
pub fn fmt_p(p: f64) -> String {
    if p.is_nan() {
        String::new()
    } else if p < 0.0001 {
        "< 0.0001".into()
    } else {
        crate::format::num(p, 4)
    }
}

/// Groups of the values of `col` in the runs, by the labels of `by` in
/// order of first appearance, or in consecutive runs of `size`. Runs with
/// a missing value or label are left out.
pub fn subgroups(d: &Data, col: &Col, by: Option<&Col>, size: usize) -> (Vec<String>, Vec<Vec<f64>>, Vec<Vec<usize>>) {
    let mut labels: Vec<String> = Vec::new();
    let mut groups: Vec<Vec<f64>> = Vec::new();
    let mut runs: Vec<Vec<usize>> = Vec::new();
    match by {
        Some(b) => {
            for &i in &d.runs {
                let (Some(x), Some(l)) = (d.num(col, i), d.label(b, i)) else { continue };
                match labels.iter().position(|v| *v == l) {
                    Some(k) => {
                        groups[k].push(x);
                        runs[k].push(i);
                    }
                    None => {
                        labels.push(l);
                        groups.push(vec![x]);
                        runs.push(vec![i]);
                    }
                }
            }
        }
        None => {
            let size = size.max(1);
            let vals: Vec<(usize, f64)> = d.runs.iter().filter_map(|&i| d.num(col, i).map(|x| (i, x))).collect();
            for (k, ch) in vals.chunks(size).enumerate() {
                labels.push((k + 1).to_string());
                groups.push(ch.iter().map(|v| v.1).collect());
                runs.push(ch.iter().map(|v| v.0).collect());
            }
        }
    }
    (labels, groups, runs)
}

/// Bias-correction constant c4(n) of the sample standard deviation.
pub fn c4(n: f64) -> f64 {
    if n < 2.0 {
        return f64::NAN;
    }
    (2.0 / (n - 1.0)).sqrt() * (crate::stats::ln_gamma(n / 2.0) - crate::stats::ln_gamma((n - 1.0) / 2.0)).exp()
}

/// d2(n), the mean range of n standard normal values, as tabulated to
/// three decimals (ASTM E2587, the table of qcc); computed for n > 25.
pub fn d2(n: usize) -> f64 {
    const T: [f64; 24] = [
        1.128, 1.693, 2.059, 2.326, 2.534, 2.704, 2.847, 2.970, 3.078, 3.173, 3.258, 3.336, 3.407, 3.472, 3.532, 3.588, 3.640, 3.689, 3.735, 3.778, 3.819,
        3.858, 3.895, 3.931,
    ];
    if (2..=25).contains(&n) {
        return T[n - 2];
    }
    if n < 2 {
        return f64::NAN;
    }
    // ∫ 1 − Φ(x)^n − (1 − Φ(x))^n dx.
    gauss_legendre(-9.0, 9.0, 400, |x| {
        let f = crate::stats::normal_cdf(x);
        1.0 - f.powi(n as i32) - (1.0 - f).powi(n as i32)
    })
}

/// d3(n), the standard deviation of the range of n standard normal values.
pub fn d3(n: usize) -> f64 {
    if n < 2 {
        return f64::NAN;
    }
    // E[R²] = 2 ∫∫_{x<y} 1 − Φ(y)^n − (1 − Φ(x))^n + (Φ(y) − Φ(x))^n dy dx.
    let nn = n as i32;
    let er2 = 2.0
        * gauss_legendre(-9.0, 9.0, 120, |x| {
            let fx = crate::stats::normal_cdf(x);
            gauss_legendre(x, 9.0, 60, |y| {
                let fy = crate::stats::normal_cdf(y);
                1.0 - fy.powi(nn) - (1.0 - fx).powi(nn) + (fy - fx).powi(nn)
            })
        });
    let m = gauss_legendre(-9.0, 9.0, 400, |x| {
        let f = crate::stats::normal_cdf(x);
        1.0 - f.powi(nn) - (1.0 - f).powi(nn)
    });
    (er2 - m * m).max(0.0).sqrt()
}

/// Nodes and weights of Gauss–Legendre quadrature on [a, b] with 8 nodes
/// on each of `panels` panels.
pub fn gl_nodes(a: f64, b: f64, panels: usize) -> Vec<(f64, f64)> {
    const X: [f64; 4] = [0.183_434_642_495_649_8, 0.525_532_409_916_329, 0.796_666_477_413_626_7, 0.960_289_856_497_536_3];
    const W: [f64; 4] = [0.362_683_783_378_362, 0.313_706_645_877_887_3, 0.222_381_034_453_374_5, 0.101_228_536_290_376_26];
    let h = (b - a) / panels as f64;
    let mut v = Vec::with_capacity(8 * panels);
    for k in 0..panels {
        let c = a + (k as f64 + 0.5) * h;
        for j in 0..4 {
            let dx = 0.5 * h * X[j];
            v.push((c - dx, 0.5 * h * W[j]));
            v.push((c + dx, 0.5 * h * W[j]));
        }
    }
    v
}

/// ∫_a^b f by Gauss–Legendre with 8 nodes on each of `panels` panels.
pub fn gauss_legendre(a: f64, b: f64, panels: usize, f: impl Fn(f64) -> f64) -> f64 {
    gl_nodes(a, b, panels).into_iter().map(|(x, w)| w * f(x)).sum()
}

/// Plot axis with ticks at given values and labels.
pub fn labelled_axis(min: f64, max: f64, ticks: &[(f64, String)]) -> crate::plot::Axis {
    crate::plot::Axis {
        min,
        max,
        ticks: ticks.iter().filter(|t| t.0 >= min - 1e-12 && t.0 <= max + 1e-12).map(|(v, l)| crate::plot::Tick { v: *v, label: l.clone() }).collect(),
        hidden: false,
    }
}

/// The analyses as a list of {id, name}.
pub fn kind_names() -> Json {
    json!(KINDS.iter().map(|(id, n)| json!({"id": id, "name": n})).collect::<Vec<_>>())
}
