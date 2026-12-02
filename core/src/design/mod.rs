//! Experimental design generators.

pub mod augment;
pub mod covering;
pub mod evaluate;
pub mod factorial;
pub mod filling;
pub mod mixture;
pub mod nonlinear;
pub mod oarray;
pub mod optimal;
pub mod power;
pub mod recommend;
pub mod rsm;
pub mod screening;
pub mod splitplot;
pub mod sobol_table;
pub mod space;
pub mod taguchi;
pub mod vc;
pub mod vertices;

use crate::model::terms::Term;
use crate::project::{Coded, FactorKind, Project, Role, Value};
use serde::Serialize;
use serde_json::{Map, Value as Json, json};

/// One generated run, in coded units, indexed by project factor index.
#[derive(Clone, Debug)]
pub struct GenRun {
    pub coded: Vec<Option<Coded>>,
    pub point_type: String,
    pub block: usize,
    /// Known environmental values (actual units) per factor index.
    pub env: Vec<Option<Value>>,
    /// Whole plot of a split-plot design (counted from 0).
    pub whole_plot: Option<usize>,
}

impl GenRun {
    pub fn new(nf: usize, point_type: &str) -> GenRun {
        GenRun { coded: vec![None; nf], point_type: point_type.into(), block: 0, env: vec![None; nf], whole_plot: None }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Generated {
    pub method: String,
    pub runs: Vec<GenRun>,
    pub notes: Vec<String>,
    pub blocks: usize,
    pub model: Vec<Term>,
    /// Runs that already exist in the project and stay as they are (augmentation).
    pub keeps_existing: bool,
    /// New level lists of categorical factors (factor index, levels), set
    /// when the design is applied (the groups of variance-component designs).
    pub levels: Vec<(usize, Vec<String>)>,
    /// Number of new blocks the runs form after the existing blocks
    /// (`GenRun::block` counts from 0 within them); 0 for designs that set
    /// the blocks themselves.
    pub new_blocks: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct OptSpec {
    pub key: String,
    pub label: String,
    pub kind: &'static str,
    pub default: Json,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<(String, String)>,
    pub tooltip: String,
    /// The option applies only while another option has a given value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub when: Option<OptWhen>,
}

/// Condition of an option: option `key` has the value `value`, or one of
/// the values separated by `|`.
#[derive(Clone, Debug, Serialize)]
pub struct OptWhen {
    pub key: String,
    pub value: String,
}

impl OptSpec {
    pub fn int(key: &str, label: &str, default: i64, min: i64, max: i64, tip: &str) -> OptSpec {
        OptSpec {
            key: key.into(),
            label: label.into(),
            kind: "int",
            default: json!(default),
            min: Some(min as f64),
            max: Some(max as f64),
            choices: vec![],
            tooltip: tip.into(),
            when: None,
        }
    }
    pub fn float(key: &str, label: &str, default: f64, tip: &str) -> OptSpec {
        OptSpec { key: key.into(), label: label.into(), kind: "float", default: json!(default), min: None, max: None, choices: vec![], tooltip: tip.into(), when: None }
    }
    pub fn boolean(key: &str, label: &str, default: bool, tip: &str) -> OptSpec {
        OptSpec { key: key.into(), label: label.into(), kind: "bool", default: json!(default), min: None, max: None, choices: vec![], tooltip: tip.into(), when: None }
    }
    pub fn text(key: &str, label: &str, default: &str, tip: &str) -> OptSpec {
        OptSpec { key: key.into(), label: label.into(), kind: "text", default: json!(default), min: None, max: None, choices: vec![], tooltip: tip.into(), when: None }
    }
    pub fn choice(key: &str, label: &str, default: &str, choices: &[(&str, &str)], tip: &str) -> OptSpec {
        OptSpec {
            key: key.into(),
            label: label.into(),
            kind: "choice",
            default: json!(default),
            min: None,
            max: None,
            choices: choices.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
            tooltip: tip.into(),
            when: None,
        }
    }
    /// Marks the option as applying only while option `key` is `value`.
    pub fn when(mut self, key: &str, value: &str) -> OptSpec {
        self.when = Some(OptWhen { key: key.into(), value: value.into() });
        self
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct MethodSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    pub description: String,
    pub options: Vec<OptSpec>,
    pub available: bool,
    pub reason: String,
}

/// Accessor for design options with defaults.
pub struct Opts<'a>(pub &'a Map<String, Json>);

impl Opts<'_> {
    pub fn int(&self, k: &str, d: i64) -> i64 {
        match self.0.get(k) {
            Some(Json::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f.round() as i64)).unwrap_or(d),
            Some(Json::String(s)) => s.trim().parse().unwrap_or(d),
            _ => d,
        }
    }
    pub fn float(&self, k: &str, d: f64) -> f64 {
        match self.0.get(k) {
            Some(Json::Number(n)) => n.as_f64().unwrap_or(d),
            Some(Json::String(s)) => crate::format::parse_num(s).unwrap_or(d),
            _ => d,
        }
    }
    pub fn bool(&self, k: &str, d: bool) -> bool {
        match self.0.get(k) {
            Some(Json::Bool(b)) => *b,
            Some(Json::Number(n)) => n.as_f64().map(|v| v != 0.0).unwrap_or(d),
            Some(Json::String(s)) => matches!(s.as_str(), "true" | "1" | "yes"),
            _ => d,
        }
    }
    pub fn str(&self, k: &str, d: &str) -> String {
        match self.0.get(k) {
            Some(Json::String(s)) => s.clone(),
            Some(Json::Number(n)) => n.to_string(),
            Some(Json::Bool(b)) => b.to_string(),
            _ => d.to_string(),
        }
    }
}

/// Indices of factors a design assigns (controlled and noise).
pub fn designed(p: &Project) -> Vec<usize> {
    p.factors.iter().enumerate().filter(|(_, f)| f.role.is_designed()).map(|(i, _)| i).collect()
}

pub fn designed_non_mixture(p: &Project) -> Vec<usize> {
    designed(p).into_iter().filter(|&i| !p.factors[i].is_mixture()).collect()
}

/// Note for D-efficiency of models with mixture components, or None.
pub fn mixture_d_eff_note(p: &Project, terms: &[crate::model::terms::Term]) -> Option<String> {
    terms.iter().any(|t| t.factors().any(|f| p.factors[f].is_mixture())).then(|| {
        "With mixture components, D-efficiency stays far below 100 % even for the best designs (it is relative to an orthogonal design on the coded ±1 cube); compare it only between designs for the same model.".to_string()
    })
}

pub fn env_factors(p: &Project) -> Vec<usize> {
    p.factors.iter().enumerate().filter(|(_, f)| f.role == Role::Environmental).map(|(i, _)| i).collect()
}

/// Coded value of the low/high extreme of a factor for two-level designs.
pub fn two_level(p: &Project, fi: usize, high: bool) -> Result<Coded, String> {
    let f = &p.factors[fi];
    match &f.kind {
        FactorKind::Continuous { .. } | FactorKind::Discrete { .. } => Ok(Coded::Num(if high { 1.0 } else { -1.0 })),
        FactorKind::Categorical { levels } if levels.len() == 2 => Ok(Coded::Level(if high { 1 } else { 0 })),
        FactorKind::Categorical { levels } => Err(format!(
            "{} has {} levels; two-level designs need exactly 2 (use a full factorial or an optimal design)",
            f.name,
            levels.len()
        )),
        FactorKind::Mixture { .. } => Err(format!("{} is a mixture component; use a mixture design", f.name)),
    }
}

/// Coded values a factor can take on a grid (used by factorial and optimal designs).
pub fn level_grid(p: &Project, fi: usize, continuous_levels: usize) -> Vec<Coded> {
    let f = &p.factors[fi];
    match &f.kind {
        FactorKind::Continuous { .. } | FactorKind::Mixture { .. } => {
            let n = continuous_levels.max(2);
            (0..n).map(|i| Coded::Num(-1.0 + 2.0 * i as f64 / (n - 1) as f64)).collect()
        }
        FactorKind::Discrete { levels } => {
            let (c, h) = f.center_half();
            let mut v: Vec<f64> = levels.iter().map(|l| (l - c) / h).collect();
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            v.dedup();
            v.into_iter().map(Coded::Num).collect()
        }
        FactorKind::Categorical { levels } => (0..levels.len()).map(Coded::Level).collect(),
    }
}

/// Snaps coded numeric values of discrete factors to their nearest level.
pub fn snap_discrete(p: &Project, runs: &mut [GenRun]) -> bool {
    let mut changed = false;
    for (fi, f) in p.factors.iter().enumerate() {
        if let FactorKind::Discrete { .. } = f.kind {
            let grid: Vec<f64> = level_grid(p, fi, 0).into_iter().map(|c| c.num()).collect();
            for r in runs.iter_mut() {
                if let Some(Coded::Num(x)) = r.coded[fi] {
                    let s = crate::project::nearest(&grid, x);
                    if (s - x).abs() > 1e-12 {
                        changed = true;
                    }
                    r.coded[fi] = Some(Coded::Num(s));
                }
            }
        }
    }
    changed
}

/// Largest number of runs a generated design may have. Larger requests
/// return an error before any run is built.
pub const MAX_RUNS: usize = 100_000;

/// Returns an error naming `what` when `runs` (None for an overflow) exceeds
/// [`MAX_RUNS`].
pub fn check_runs(runs: Option<usize>, what: &str) -> Result<usize, String> {
    match runs {
        Some(n) if n <= MAX_RUNS => Ok(n),
        Some(n) => Err(format!("{what} would have {n} runs, more than {MAX_RUNS}")),
        None => Err(format!("{what} would have more than {MAX_RUNS} runs")),
    }
}

/// Number of runs of a full two-level factorial in `k` factors, or None when
/// 2^k does not fit in a usize.
pub fn two_level_count(k: usize) -> Option<usize> {
    1usize.checked_shl(k as u32).filter(|_| k < usize::BITS as usize)
}

/// Full two-level factorial in standard (Yates) order: first column
/// alternates fastest. Returns an error above [`MAX_RUNS`] runs.
pub fn two_level_full(k: usize) -> Result<Vec<Vec<i8>>, String> {
    let n = check_runs(two_level_count(k), &format!("a full two-level factorial in {k} factors"))?;
    Ok((0..n).map(|i| (0..k).map(|j| if (i >> j) & 1 == 1 { 1 } else { -1 }).collect()).collect())
}

/// Center points for continuous factors, cycling categorical factors through
/// their levels when present. The result is empty when a discrete factor has
/// no level at its center, because the run would repeat a non-center run.
pub fn center_runs(p: &Project, factors: &[usize], count: usize, nf: usize) -> Vec<GenRun> {
    let has_center = factors.iter().all(|&fi| match &p.factors[fi].kind {
        FactorKind::Discrete { .. } => level_grid(p, fi, 3).iter().any(|c| c.num().abs() < 1e-9),
        _ => true,
    });
    if !has_center {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in 0..count {
        let mut r = GenRun::new(nf, "center");
        for &fi in factors {
            let g = level_grid(p, fi, 3);
            r.coded[fi] = Some(match &p.factors[fi].kind {
                FactorKind::Categorical { .. } => g[i % g.len()],
                FactorKind::Discrete { .. } => {
                    let nums: Vec<f64> = g.iter().map(|c| c.num()).collect();
                    Coded::Num(crate::project::nearest(&nums, 0.0))
                }
                _ => Coded::Num(0.0),
            });
        }
        out.push(r);
    }
    out
}

pub fn replicate(runs: Vec<GenRun>, reps: usize, block_by_rep: bool) -> Vec<GenRun> {
    let mut out = Vec::new();
    for rep in 0..reps.max(1) {
        for r in &runs {
            let mut r = r.clone();
            if block_by_rep {
                r.block = rep;
            }
            out.push(r);
        }
    }
    out
}

/// Notes about environmental factors common to every design.
pub fn env_notes(p: &Project, notes: &mut Vec<String>) {
    let env = env_factors(p);
    if !env.is_empty() {
        let names: Vec<String> = env.iter().map(|&i| p.factors[i].name.clone()).collect();
        notes.push(format!(
            "Environmental factors ({}) are not set by the design; record their measured values for each run. The analysis includes them as covariates.",
            names.join(", ")
        ));
    }
}

/// Method catalogue with options tailored to the project.
pub fn methods(p: &Project) -> Vec<MethodSpec> {
    let d = designed(p);
    let dn = designed_non_mixture(p);
    let mix: Vec<usize> = d.iter().cloned().filter(|&i| p.factors[i].is_mixture()).collect();
    let k = dn.len();
    let cats_ok_2 = dn.iter().all(|&i| match &p.factors[i].kind {
        FactorKind::Categorical { levels } => levels.len() == 2,
        _ => true,
    });
    let numeric: Vec<usize> = dn.iter().cloned().filter(|&i| p.factors[i].is_numeric()).collect();
    let avail = |ok: bool, reason: &str| (ok, if ok { String::new() } else { reason.to_string() });
    let mut out = Vec::new();

    let (a, r) = avail(!dn.is_empty() && mix.is_empty(), "Requires controlled or noise factors and no mixture components.");
    out.push(MethodSpec {
        id: "full_factorial",
        name: "Full factorial",
        group: "Factorial",
        description: "Every combination of factor levels. Handles any mix of continuous, discrete and categorical factors.".into(),
        options: vec![
            OptSpec::int("levels", "Levels per continuous factor", 2, 2, 7, "Equally spaced levels between low and high"),
            OptSpec::int("center_points", "Center points", 0, 0, 50, "Added once per categorical level combination cycle"),
            OptSpec::int("replicates", "Replicates", 1, 1, 20, ""),
            OptSpec::boolean("block_replicates", "Block by replicate", false, "Each replicate becomes a block"),
        ],
        available: a,
        reason: r,
    });

    let (a, r) = avail(k >= 3 && mix.is_empty() && cats_ok_2, "Requires at least 3 two-level factors (categorical factors need exactly 2 levels).");
    let mut run_choices = vec![("auto".to_string(), "Smallest with minimum resolution".to_string())];
    let mut n = 2;
    while (1usize << n) <= (1usize << k.min(12)) && n <= 12 {
        if n < k && (1usize << n) > k {
            run_choices.push(((1usize << n).to_string(), format!("{} runs (1/{} fraction)", 1usize << n, 1usize << (k - n))));
        }
        n += 1;
    }
    out.push(MethodSpec {
        id: "fractional_factorial",
        name: "Fractional factorial (2-level)",
        group: "Factorial",
        description: "Regular 2^(k-p) fraction with minimum-aberration generators. Shows resolution and alias structure.".into(),
        options: vec![
            OptSpec {
                key: "runs".into(),
                label: "Runs".into(),
                kind: "choice",
                default: json!("auto"),
                min: None,
                max: None,
                choices: run_choices,
                tooltip: String::new(),
                when: None,
            },
            OptSpec::choice("resolution", "Minimum resolution", "4", &[("3", "III"), ("4", "IV"), ("5", "V")], "").when("runs", "auto"),
            OptSpec::text("generators", "Generators", "", "Optional, e.g. E=ABC, F=-BCD"),
            OptSpec::int("center_points", "Center points", 0, 0, 50, ""),
            OptSpec::int("replicates", "Replicates", 1, 1, 20, ""),
            OptSpec::boolean("foldover", "Fold over", false, "Adds the mirror image of the fraction to de-alias main effects"),
        ],
        available: a,
        reason: r,
    });

    let (a, r) = avail(k >= 2 && mix.is_empty() && cats_ok_2, "Requires at least 2 two-level factors.");
    out.push(MethodSpec {
        id: "plackett_burman",
        name: "Plackett-Burman",
        group: "Screening",
        description: "Two-level orthogonal screening design for main effects in a multiple of 4 runs.".into(),
        options: vec![
            OptSpec::int("runs", "Runs (0 = smallest)", 0, 0, 96, "A supported multiple of 4"),
            OptSpec::int("center_points", "Center points", 0, 0, 50, ""),
        ],
        available: a,
        reason: r,
    });

    let (a, r) = avail(k >= 2 && mix.is_empty(), "Requires at least 2 factors and no mixture components.");
    out.push(MethodSpec {
        id: "orthogonal_array",
        name: "Orthogonal array",
        group: "Screening",
        description: "Strength-2 orthogonal array for any mix of level counts: every pair of factors holds each combination of their levels equally often.".into(),
        options: vec![
            OptSpec::int("levels", "Levels per continuous factor", 2, 2, 13, ""),
            OptSpec::int("replicates", "Replicates", 1, 1, 20, ""),
        ],
        available: a,
        reason: r,
    });

    let (a, r) = avail(k >= 2 && mix.is_empty(), "Requires at least 2 factors and no mixture components.");
    out.push(MethodSpec {
        id: "covering_array",
        name: "Covering array",
        group: "Screening",
        description: "Configuration and software testing: every combination of the levels of any t factors appears in at least one run.".into(),
        options: vec![
            OptSpec::int("strength", "Strength", 2, 2, 6, "Number of factors whose level combinations are all covered"),
            OptSpec::int("levels", "Levels per continuous factor", 2, 2, 10, ""),
        ],
        available: a,
        reason: r,
    });

    let dsd_ok = k >= 3 && mix.is_empty() && dn.iter().all(|&i| !matches!(p.factors[i].kind, FactorKind::Categorical { .. }));
    let (a, r) = avail(dsd_ok, "Requires at least 3 continuous or discrete factors and no categorical factors.");
    out.push(MethodSpec {
        id: "dsd",
        name: "Definitive screening",
        group: "Screening",
        description: "Three-level screening design: main effects are clear of two-factor interactions, and quadratic effects are estimable.".into(),
        options: vec![OptSpec::int("extra_center", "Extra center points", 0, 0, 10, "")],
        available: a,
        reason: r,
    });

    let ncont = numeric.len();
    let (a, r) = avail(ncont >= 2 && mix.is_empty(), "Requires at least 2 numeric factors.");
    let def_center = rsm::ccd_default_center(ncont);
    out.push(MethodSpec {
        id: "ccd",
        name: "Central composite",
        group: "Response surface",
        description: "Factorial core plus axial and center points for quadratic models. Categorical factors are crossed with the design.".into(),
        options: vec![
            OptSpec::choice(
                "alpha",
                "Axial distance",
                "rotatable",
                &[
                    ("rotatable", "Rotatable"),
                    ("orthogonal", "Orthogonal"),
                    ("face", "Face-centered (α = 1)"),
                    ("spherical", "Spherical (α = √k)"),
                    ("practical", "Practical (α = k^¼)"),
                ],
                "",
            ),
            OptSpec::boolean("inscribed", "Inscribed (keep all points within ranges)", false, ""),
            OptSpec::choice("fraction", "Factorial core", "auto", &[("auto", "Resolution V fraction when smaller"), ("full", "Full factorial")], ""),
            OptSpec::int("center_points", "Center points", def_center, 0, 50, ""),
            OptSpec::choice("blocks", "Blocks", "1", &[("1", "None"), ("2", "Factorial / axial")], ""),
        ],
        available: a,
        reason: r,
    });

    let (a, r) = avail(ncont >= 3 && mix.is_empty(), "Requires at least 3 numeric factors.");
    out.push(MethodSpec {
        id: "box_behnken",
        name: "Box-Behnken",
        group: "Response surface",
        description: "Three-level response surface design without extreme corner points.".into(),
        options: vec![OptSpec::int("center_points", "Center points", rsm::bbd_default_center(ncont), 0, 50, "")],
        available: a,
        reason: r,
    });

    let env = env_factors(p);
    let mut opt_options = vec![
        OptSpec::choice("criterion", "Criterion", "D", &[("D", "D-optimal (parameter estimation)"), ("I", "I-optimal (prediction)"), ("A", "A-optimal")], ""),
        OptSpec::choice(
            "model",
            "Model",
            if k + mix.len() <= 6 { "quadratic" } else { "2fi" },
            &[("linear", "Linear"), ("2fi", "Two-factor interactions"), ("quadratic", "Quadratic"), ("cubic", "Cubic"), ("custom", "Custom formula")],
            "",
        ),
        OptSpec::text("formula", "Custom formula", "", "e.g. (A+B+C)^2 + A^2").when("model", "custom"),
        OptSpec::text("potential", "Potential terms", "", "Bayesian D-optimal design: terms that may matter, e.g. A*B + A*C or (A+B+C)^2; the runs may be fewer than all terms").when("criterion", "D"),
        OptSpec::float("tau", "Prior SD of potential terms", 1.0, "Smaller values give the potential terms less weight").when("criterion", "D"),
        OptSpec::int("runs", "Runs (0 = model terms + 6)", 0, 0, 1000, ""),
        OptSpec::boolean("augment", "Augment existing runs", false, "Keeps the current runs and adds new runs that complement them"),
        OptSpec::int("starts", "Random starts", 20, 1, 500, ""),
        OptSpec::int("seed", "Seed", 1, 0, 1_000_000_000, ""),
    ];
    if !env.is_empty() {
        opt_options.push(OptSpec::boolean(
            "env_interactions",
            "Environment × factor interactions",
            false,
            "Adds interactions between environmental and designed factors to the model",
        ));
        for &e in &env {
            opt_options.push(OptSpec::text(
                &format!("env_{}", p.factors[e].id),
                &format!("Known values of {}", p.factors[e].name),
                "",
                "Optional list of forecast or scheduled values, one per run (separated by commas, spaces or new lines). The design then plans the other factors around them.",
            ));
        }
    }
    let (a, r) = avail(!d.is_empty(), "Requires controlled or noise factors.");
    out.push(MethodSpec {
        id: "optimal",
        name: "Optimal (custom)",
        group: "Optimal",
        description: "Coordinate-exchange optimal design for any combination of continuous, discrete, categorical and mixture factors, any model and any run count. Plans around known environmental values and augments existing runs.".into(),
        options: opt_options,
        available: a,
        reason: r,
    });

    let numeric = d.iter().any(|&f| matches!(p.factors[f].kind, FactorKind::Continuous { .. } | FactorKind::Discrete { .. }));
    let (a, r) = avail(numeric, "Requires a continuous or discrete controlled or noise factor.");
    out.push(MethodSpec {
        id: "nonlinear_optimal",
        name: "Optimal (nonlinear model)",
        group: "Optimal",
        description: "Locally D-optimal design for a nonlinear model at guessed parameter values, e.g. the times to sample an exponential decay.".into(),
        options: vec![
            OptSpec::text("formula", "Model formula", "", "Nonlinear model in the factors (actual units) and parameters, e.g. a * exp(-k * Time) or V * S / (K + S)"),
            OptSpec::text("guesses", "Parameter guesses", "", "Best guesses of the parameters, e.g. a = 10, k = 0.3"),
            OptSpec::int("runs", "Runs (0 = 2 × parameters)", 0, 0, 1000, ""),
            OptSpec::int("starts", "Random starts", 20, 1, 500, ""),
            OptSpec::int("seed", "Seed", 1, 0, 1_000_000_000, ""),
        ],
        available: a,
        reason: r,
    });

    let hard = d.iter().filter(|&&f| p.factors[f].hard_to_change).count();
    let (a, r) = if hard == 0 {
        (false, "Requires a hard-to-change factor (Changes: Hard on the Setup page).".to_string())
    } else if !mix.is_empty() {
        (false, "Not available with mixture components.".to_string())
    } else {
        (true, String::new())
    };
    out.push(MethodSpec {
        id: "split_plot",
        name: "Split-plot (optimal)",
        group: "Optimal",
        description: "Optimal design in whole plots of equal size for experiments with hard-to-change factors: the hard-to-change factors stay constant within each whole plot and the others change run by run. The analysis treats the whole plots as a random effect (REML).".into(),
        options: vec![
            OptSpec::choice("criterion", "Criterion", "D", &[("D", "D-optimal (parameter estimation)"), ("I", "I-optimal (prediction)"), ("A", "A-optimal")], ""),
            OptSpec::choice(
                "model",
                "Model",
                if k <= 5 { "quadratic" } else { "2fi" },
                &[("linear", "Linear"), ("2fi", "Two-factor interactions"), ("quadratic", "Quadratic"), ("cubic", "Cubic"), ("custom", "Custom formula")],
                "",
            ),
            OptSpec::text("formula", "Custom formula", "", "e.g. (A+B+C)^2 + A^2").when("model", "custom"),
            OptSpec::int("whole_plots", "Whole plots (0 = automatic)", 0, 0, 500, ""),
            OptSpec::int("runs_per_plot", "Runs per whole plot", 4, 1, 100, ""),
            OptSpec::float("ratio", "Variance ratio (whole plot / residual)", 1.0, "The expected ratio of the whole-plot variance to the run-to-run variance; 1 suits most experiments"),
            OptSpec::int("starts", "Random starts", 10, 1, 500, ""),
            OptSpec::int("seed", "Seed", 1, 0, 1_000_000_000, ""),
        ],
        available: a,
        reason: r,
    });

    let rf = vc::random_factors(p);
    let (a, r) = avail(!rf.is_empty(), "Requires random factors: categorical factors with the role Whole plot or Block.");
    let mut vc_opts = vec![
        OptSpec::choice("structure", "Structure", "nested", &[("nested", "Nested (each within the one before)"), ("crossed", "Crossed (every combination)")], ""),
        OptSpec::int("replicates", "Replicates per cell", 2, 1, 100, "Measurements of each innermost group"),
    ];
    for &f in &rf {
        vc_opts.push(OptSpec::int(&format!("levels_{}", p.factors[f].id), &format!("{} groups", p.factors[f].name), p.factors[f].level_count().max(2) as i64, 1, 1000, "Nested: groups within each group of the factor before"));
    }
    out.push(MethodSpec {
        id: "variance_components",
        name: "Variance components",
        group: "Split plot",
        description: "Balanced nested or crossed layout of random factors (e.g. batches, samples within batches, replicate tests) to estimate their variance components.".into(),
        options: vc_opts,
        available: a,
        reason: r,
    });

    let (a, r) = avail(!dn.is_empty() && mix.is_empty(), "Requires controlled or noise factors.");
    out.push(MethodSpec {
        id: "lhs",
        name: "Latin hypercube",
        group: "Space filling",
        description: "Space-filling design for computer experiments or flexible modelling. Discrete and categorical factors are balanced.".into(),
        options: vec![
            OptSpec::int("runs", "Runs", (10 * k.max(1)) as i64, 2, 5000, ""),
            OptSpec::int("iterations", "Maximin iterations", 2000, 0, 200_000, ""),
            OptSpec::int("seed", "Seed", 1, 0, 1_000_000_000, ""),
        ],
        available: a,
        reason: r,
    });

    let (a, r) = avail(!dn.is_empty() && mix.is_empty(), "Requires controlled or noise factors and no mixture components.");
    out.push(MethodSpec {
        id: "uniform",
        name: "Uniform",
        group: "Space filling",
        description: "Latin hypercube with the smallest centred L2 discrepancy found: the runs cover the region evenly in every projection.".into(),
        options: vec![
            OptSpec::int("runs", "Runs", (10 * k.max(1)) as i64, 2, 2000, ""),
            OptSpec::int("iterations", "Exchange steps", 20_000, 0, 2_000_000, ""),
            OptSpec::int("seed", "Seed", 1, 0, 1_000_000_000, ""),
        ],
        available: a,
        reason: r.clone(),
    });
    out.push(MethodSpec {
        id: "sequence",
        name: "Sobol or Halton sequence",
        group: "Space filling",
        description: "Low-discrepancy sequence: deterministic points that fill the region evenly and can be extended run by run.".into(),
        options: vec![
            OptSpec::choice("sequence", "Sequence", "sobol", &[("sobol", "Sobol"), ("halton", "Halton")], ""),
            OptSpec::int("runs", "Runs", 16, 2, 100_000, "A Sobol sequence is best balanced for a power of 2"),
            OptSpec::int("skip", "Skip points", 0, 0, 1_000_000, "Points left out at the start of the sequence, e.g. to continue an earlier design"),
        ],
        available: a,
        reason: r,
    });
    let (a2, r2) = avail(!d.is_empty(), "Requires controlled or noise factors.");
    out.push(MethodSpec {
        id: "fff",
        name: "Fast flexible filling",
        group: "Space filling",
        description: "Cluster centres of a large sample of the region: fills constrained regions and handles categorical factors and mixture components.".into(),
        options: vec![
            OptSpec::int("runs", "Runs", (10 * k.max(1)) as i64, 2, 2000, ""),
            OptSpec::int("seed", "Seed", 1, 0, 1_000_000_000, ""),
        ],
        available: a2,
        reason: r2,
    });

    let (a, r) = avail(mix.len() >= 2, "Requires at least 2 mixture components.");
    out.push(MethodSpec {
        id: "simplex_lattice",
        name: "Simplex lattice",
        group: "Mixture",
        description: "Mixture blends on a regular lattice of the (pseudo-component) simplex.".into(),
        options: vec![
            OptSpec::int("degree", "Lattice degree", 2, 1, 6, ""),
            OptSpec::boolean("centroid", "Add overall centroid", true, ""),
            OptSpec::boolean("axial", "Add axial check blends", false, ""),
            OptSpec::int("replicates", "Replicates", 1, 1, 10, ""),
        ],
        available: a,
        reason: r.clone(),
    });
    out.push(MethodSpec {
        id: "simplex_centroid",
        name: "Simplex centroid",
        group: "Mixture",
        description: "All vertex, edge, face and overall centroids; supports the special cubic model.".into(),
        options: vec![
            OptSpec::boolean("axial", "Add axial check blends", false, ""),
            OptSpec::int("replicates", "Replicates", 1, 1, 10, ""),
        ],
        available: a,
        reason: r,
    });

    let (a, r) = avail(!dn.is_empty() && mix.is_empty(), "Requires controlled or noise factors.");
    out.push(MethodSpec {
        id: "taguchi",
        name: "Taguchi (robust parameter)",
        group: "Robust",
        description: "Orthogonal-array inner design for controlled factors crossed with an outer design for noise factors. Analyse with signal-to-noise ratios.".into(),
        options: vec![
            OptSpec::choice("levels", "Levels per continuous factor", "2", &[("2", "2"), ("3", "3")], ""),
            OptSpec::choice(
                "inner",
                "Inner array",
                "auto",
                &[
                    ("auto", "Smallest that fits"),
                    ("L4", "L4"),
                    ("L8", "L8"),
                    ("L9", "L9"),
                    ("L12", "L12"),
                    ("L16", "L16"),
                    ("L16b", "L16 (4-level)"),
                    ("L18", "L18"),
                    ("L25", "L25"),
                    ("L27", "L27"),
                    ("L32", "L32"),
                ],
                "",
            ),
            OptSpec::choice("outer", "Outer design", "auto", &[("auto", "Full factorial when small, else array"), ("full", "Full factorial"), ("array", "Orthogonal array")], ""),
        ],
        available: a,
        reason: r,
    });

    let has_linear = p.constraints.iter().any(|c| matches!(c, crate::constraint::Constraint::Linear { .. }));
    let ncont = dn.iter().filter(|&&i| matches!(p.factors[i].kind, FactorKind::Continuous { .. })).count();
    let (a, r) = avail(mix.len() >= 2 || (has_linear && ncont > 0), "Requires at least 2 mixture components, or continuous factors with linear constraints.");
    out.push(MethodSpec {
        id: "extreme_vertices",
        name: "Extreme vertices",
        group: "Constrained",
        description: "The vertices of the region of the mixture components and continuous factors, bounded by their ranges and the linear constraints, with edge midpoints and the centroid. Discrete and categorical factors are crossed with them.".into(),
        options: vec![
            OptSpec::boolean("edges", "Edge midpoints", true, "Adds the midpoint of every edge of the region, for quadratic models"),
            OptSpec::int("centroid", "Centroid runs", 1, 0, 10, "Runs at the centroid of the vertices"),
        ],
        available: a,
        reason: r,
    });

    augment_methods(p, &mut out);
    out
}

/// Methods that add runs to the existing ones.
fn augment_methods(p: &Project, out: &mut Vec<MethodSpec>) {
    let has_runs = p.runs.iter().any(|r| r.status != crate::project::RunStatus::Excluded);
    let d = designed(p);
    let mix = d.iter().any(|&i| p.factors[i].is_mixture());
    let dn = designed_non_mixture(p);
    let need = "Requires existing runs and controlled or noise factors, without mixture components.";
    let (a, r) = if has_runs && !dn.is_empty() && !mix { (true, String::new()) } else { (false, need.to_string()) };
    let block_tip = "The new runs form a new block, so that a shift between the existing and the new runs does not bias the effects";
    let mut fold_choices: Vec<(String, String)> = vec![("all".into(), "All factors".into())];
    for &f in &dn {
        let fac = &p.factors[f];
        if !matches!(&fac.kind, FactorKind::Categorical { levels } if levels.len() != 2) {
            fold_choices.push((fac.id.to_string(), format!("{}: {}", fac.symbol, fac.name)));
        }
    }
    let fold_refs: Vec<(&str, &str)> = fold_choices.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    out.push(MethodSpec {
        id: "foldover",
        name: "Fold-over",
        group: "Augment",
        description: "Adds the mirror image of the existing runs: for all factors it separates main effects from two-factor interactions in a resolution III fraction; for one factor it separates that factor and its interactions from their aliases.".into(),
        options: vec![
            OptSpec::choice("factor", "Fold over", "all", &fold_refs, ""),
            OptSpec::int("center_points", "Center points", 0, 0, 50, ""),
            OptSpec::boolean("block", "New block", true, block_tip),
        ],
        available: a,
        reason: r.clone(),
    });
    out.push(MethodSpec {
        id: "complementary_fraction",
        name: "Complementary fraction",
        group: "Augment",
        description: "Adds a fraction of the same size to an existing regular fraction, with the generator signs that give the combined design the highest resolution.".into(),
        options: vec![
            OptSpec::choice("resolution", "Resolution", "best", &[("best", "Highest"), ("4", "At least IV"), ("5", "At least V")], ""),
            OptSpec::int("center_points", "Center points", 0, 0, 50, ""),
            OptSpec::boolean("block", "New block", true, block_tip),
        ],
        available: a,
        reason: r.clone(),
    });
    let num = dn.iter().filter(|&&i| p.factors[i].is_numeric()).count();
    let (aa, ra) = if a && num >= 2 { (true, String::new()) } else { (false, format!("{need} At least 2 numeric factors.")) };
    out.push(MethodSpec {
        id: "axial",
        name: "Axial and center points",
        group: "Augment",
        description: "Adds axial and center points to a two-level factorial, which together form a central composite design for quadratic models.".into(),
        options: vec![
            OptSpec::choice(
                "alpha",
                "Axial distance",
                "rotatable",
                &[
                    ("rotatable", "Rotatable"),
                    ("orthogonal", "Orthogonal"),
                    ("face", "Face-centered (α = 1)"),
                    ("spherical", "Spherical (α = √k)"),
                    ("practical", "Practical (α = k^¼)"),
                ],
                "",
            ),
            OptSpec::int("center_points", "Center points", 2, 0, 50, ""),
            OptSpec::boolean("block", "New block", true, block_tip),
        ],
        available: aa,
        reason: ra,
    });
    let (ar, rr) = if has_runs && !d.is_empty() { (true, String::new()) } else { (false, "Requires existing runs and controlled or noise factors.".to_string()) };
    out.push(MethodSpec {
        id: "replicate",
        name: "Replicate runs",
        group: "Augment",
        description: "Adds copies of the existing runs, for a pure-error estimate and more power.".into(),
        options: vec![
            OptSpec::int("copies", "Copies", 1, 1, 10, ""),
            OptSpec::boolean("block", "Each copy as a new block", false, ""),
        ],
        available: ar,
        reason: rr,
    });
}

/// Checks every numeric option against the range of its option specification.
fn check_options(p: &Project, method: &str, opts: &Map<String, Json>) -> Result<(), String> {
    let Some(spec) = methods(p).into_iter().find(|m| m.id == method) else { return Ok(()) };
    for s in spec.options.iter().filter(|s| s.kind == "int") {
        let v = match opts.get(&s.key) {
            Some(Json::Number(n)) => n.as_f64(),
            Some(Json::String(t)) => t.trim().parse::<f64>().ok(),
            _ => None,
        };
        let Some(v) = v else { continue };
        let (lo, hi) = (s.min.unwrap_or(f64::MIN), s.max.unwrap_or(f64::MAX));
        if !v.is_finite() || v.round() < lo || v.round() > hi {
            return Err(format!("option '{}' must be between {} and {}, not {}", s.key, lo, hi, v));
        }
    }
    Ok(())
}

/// Checks that every designed factor has a range the design can vary.
fn check_factors(p: &Project) -> Result<(), String> {
    for i in designed(p) {
        let f = &p.factors[i];
        match &f.kind {
            FactorKind::Categorical { levels } if levels.len() < 2 => {
                return Err(format!("{} is categorical with {} level(s); it needs at least 2", f.name, levels.len()));
            }
            FactorKind::Discrete { levels } => {
                let mut v = levels.clone();
                v.sort_by(|a, b| a.total_cmp(b));
                v.dedup();
                if v.len() < 2 {
                    return Err(format!("{} is discrete with fewer than 2 distinct levels; it needs at least 2", f.name));
                }
            }
            FactorKind::Continuous { low, high } | FactorKind::Mixture { low, high } if !low.is_finite() || !high.is_finite() => {
                return Err(format!("{} needs finite bounds, not {low} and {high}", f.name));
            }
            FactorKind::Continuous { low, high } | FactorKind::Mixture { low, high } if low >= high => {
                return Err(format!("{} has a low bound ({low}) that is not below its high bound ({high})", f.name));
            }
            FactorKind::Mixture { low, high } if *low < 0.0 || *high > p.mixture_total + 1e-12 => {
                return Err(format!(
                    "{} has bounds ({low} to {high}) outside the range 0 to the mixture total ({}) that a mixture component can take",
                    f.name, p.mixture_total
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Generates a design.
pub fn generate(p: &Project, method: &str, opts: &Map<String, Json>) -> Result<Generated, String> {
    check_options(p, method, opts)?;
    check_factors(p)?;
    let o = Opts(opts);
    let mut g = match method {
        "full_factorial" => factorial::full_factorial(p, &o),
        "fractional_factorial" => factorial::fractional(p, &o),
        "plackett_burman" => screening::plackett_burman(p, &o),
        "orthogonal_array" => oarray::generate(p, &o),
        "covering_array" => covering::generate(p, &o),
        "dsd" => screening::definitive_screening(p, &o),
        "ccd" => rsm::ccd(p, &o),
        "box_behnken" => rsm::box_behnken(p, &o),
        "optimal" => optimal::generate(p, &o),
        "split_plot" => splitplot::generate(p, &o),
        "nonlinear_optimal" => nonlinear::generate(p, &o),
        "variance_components" => vc::generate(p, &o),
        "lhs" => space::latin_hypercube(p, &o),
        "uniform" => filling::uniform(p, &o),
        "sequence" => filling::sequence(p, &o),
        "fff" => filling::fast_flexible(p, &o),
        "simplex_lattice" => mixture::lattice(p, &o),
        "simplex_centroid" => mixture::centroid(p, &o),
        "taguchi" => taguchi::crossed(p, &o),
        "extreme_vertices" => vertices::extreme_vertices(p, &o),
        "foldover" => augment::foldover(p, &o),
        "complementary_fraction" => augment::complementary_fraction(p, &o),
        "axial" => augment::axial(p, &o),
        "replicate" => augment::replicate(p, &o),
        _ => Err(format!("unknown design method '{method}'")),
    }?;
    g.method = methods(p).into_iter().find(|m| m.id == method).map(|m| m.name.to_string()).unwrap_or_default();
    if g.blocks == 0 {
        g.blocks = g.runs.iter().map(|r| r.block + 1).max().unwrap_or(1);
    }
    env_notes(p, &mut g.notes);
    apply_conditions(p, method, &mut g);
    apply_constraints(p, method, &mut g)?;
    Ok(g)
}

/// Leaves out the generated runs that break the constraints of the project.
/// Optimal and extreme-vertices designs are built inside the constrained
/// region; for the other design types a note gives the number of runs left
/// out. An error when no run is left.
fn apply_constraints(p: &Project, method: &str, g: &mut Generated) -> Result<(), String> {
    let cc = crate::constraint::CodedConstraints::new(p);
    if cc.is_empty() {
        return Ok(());
    }
    let total = g.runs.len();
    let point = |r: &GenRun| -> Vec<Option<Coded>> {
        (0..p.factors.len()).map(|f| r.coded[f].or_else(|| r.env[f].as_ref().and_then(|v| p.code(f, v)))).collect()
    };
    g.runs.retain(|r| cc.feasible(&point(r)));
    let dropped = total - g.runs.len();
    if g.runs.is_empty() {
        return Err(format!(
            "every run of this design breaks the constraints ({total} runs); use an optimal, extreme vertices or fast flexible filling design, which are built inside the constrained region"
        ));
    }
    if dropped > 0 && matches!(method, "extreme_vertices" | "fff") {
        g.notes.push(format!(
            "{dropped} of the {total} points break constraints that the vertices do not follow (linear constraints with discrete factors, excluded combinations with several comparisons) and were left out."
        ));
    } else if dropped > 0 {
        g.notes.push(format!(
            "{dropped} of the {total} runs break the constraints and were left out, so the design loses its balance; optimal and extreme vertices designs are built inside the constrained region."
        ));
    } else if !matches!(method, "optimal" | "extreme_vertices" | "fff") {
        g.notes.push("Every run satisfies the constraints.".into());
    }
    Ok(())
}

/// Clears the values of conditional factors in runs where they do not
/// apply. In full factorials, runs that become copies of other runs this
/// way are dropped, so every valid combination appears once per replicate.
fn apply_conditions(p: &Project, method: &str, g: &mut Generated) {
    use crate::condition::{activity, coded_conditions, describe};
    let conds = coded_conditions(p);
    if !crate::condition::any(&conds) {
        return;
    }
    let nf = p.factors.len();
    let mut cleared: Vec<(Vec<Option<Coded>>, GenRun)> = Vec::with_capacity(g.runs.len());
    for r in g.runs.drain(..) {
        let original = r.coded.clone();
        let mut r = r;
        let mut pt = r.coded.clone();
        for f in 0..nf {
            if pt[f].is_none() {
                pt[f] = r.env[f].as_ref().and_then(|v| p.code(f, v));
            }
        }
        for (f, a) in activity(&conds, &pt).into_iter().enumerate() {
            if a == Some(false) {
                r.coded[f] = None;
                r.env[f] = None;
            }
        }
        cleared.push((original, r));
    }
    let same = |a: &GenRun, b: &GenRun| a.coded == b.coded && a.block == b.block && a.point_type == b.point_type && a.env == b.env;
    let mut kept: Vec<(Vec<Option<Coded>>, GenRun)> = Vec::with_capacity(cleared.len());
    let mut dropped = 0;
    for (orig, r) in cleared {
        let duplicate = method == "full_factorial" && kept.iter().any(|(o, k)| same(k, &r) && *o != orig);
        if duplicate {
            dropped += 1;
        } else {
            kept.push((orig, r));
        }
    }
    g.runs = kept.into_iter().map(|(_, r)| r).collect();
    let n = g.runs.len();
    for f in designed(p) {
        if conds[f].is_none() {
            continue;
        }
        let set = g.runs.iter().filter(|r| r.coded[f].is_some()).count();
        let name = &p.factors[f].name;
        let cond = describe(p, f);
        g.notes.push(if set == 0 {
            format!("{name} applies only when {cond}, which holds in none of the runs; {name} is not set in this design.")
        } else {
            format!("{name} applies only when {cond}: set in {set} of {n} runs and left blank in the others.")
        });
    }
    if dropped > 0 {
        g.notes.push(format!("{dropped} combinations differ only in factors that do not apply and were left out."));
    }
    if !matches!(method, "optimal" | "full_factorial") {
        g.notes.push("In this design type, the points are placed without regard to the conditions. Optimal designs are built with the conditions taken into account.".into());
    }
}
