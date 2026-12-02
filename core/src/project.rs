//! Project data model: factors, responses, runs and per-response model specs.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Version of the project file format. Version 2 (0.3.0) adds optional
/// fields to version 1: constraints, model families, variance models,
/// nonlinear and Gaussian-process models, hard-to-change factors, the
/// whole-plot role, random blocks, derived responses and the optimiser's
/// criterion and simulation settings. Version 1 files open with these at
/// their defaults.
pub const FORMAT_VERSION: u32 = 2;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FactorKind {
    /// Real-valued factor on the interval [low, high].
    Continuous { low: f64, high: f64 },
    /// Numeric factor restricted to a finite set of values.
    Discrete { levels: Vec<f64> },
    /// Unordered named levels.
    Categorical { levels: Vec<String> },
    /// Mixture component (proportion of the mixture total) on [low, high].
    Mixture { low: f64, high: f64 },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Set by the experimenter during the experiment and in production.
    Controlled,
    /// Set during the experiment, but random in production (robust design).
    Noise,
    /// Not settable; measured and recorded for each run (covariate).
    Environmental,
    /// Blocking variable created by a design.
    Block,
    /// Groups runs that share the settings of the hard-to-change factors
    /// (whole plots of a split-plot design), or measurements on the same
    /// unit; a random effect in the analysis.
    WholePlot,
}

impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Role::Controlled => "Controlled",
            Role::Noise => "Noise",
            Role::Environmental => "Environmental",
            Role::Block => "Block",
            Role::WholePlot => "Whole plot",
        }
    }
    pub fn all() -> [Role; 5] {
        [Role::Controlled, Role::Noise, Role::Environmental, Role::Block, Role::WholePlot]
    }
    pub fn from_label(s: &str) -> Option<Role> {
        let s = s.trim().to_ascii_lowercase();
        Role::all().into_iter().find(|r| r.label().to_ascii_lowercase().starts_with(&s) && !s.is_empty())
    }
    /// True for roles whose values a design assigns.
    pub fn is_designed(self) -> bool {
        matches!(self, Role::Controlled | Role::Noise)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Factor {
    pub id: u64,
    pub symbol: String,
    pub name: String,
    #[serde(default)]
    pub units: String,
    pub kind: FactorKind,
    pub role: Role,
    /// Applies the factor only when another factor meets this condition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<crate::condition::Condition>,
    /// Hard to change: constant within the whole plots of a split-plot
    /// design.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hard_to_change: bool,
}

/// Value of a factor in coded (model) units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Coded {
    Num(f64),
    Level(usize),
}

impl Coded {
    pub fn num(self) -> f64 {
        match self {
            Coded::Num(v) => v,
            Coded::Level(i) => i as f64,
        }
    }
}

/// Value of a factor in actual units, as stored in runs.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Value {
    Num(f64),
    Text(String),
}

impl Value {
    pub fn as_num(&self) -> Option<f64> {
        match self {
            Value::Num(v) => Some(*v),
            Value::Text(_) => None,
        }
    }
}

impl Factor {
    pub fn is_numeric(&self) -> bool {
        !matches!(self.kind, FactorKind::Categorical { .. })
    }

    pub fn is_categorical(&self) -> bool {
        matches!(self.kind, FactorKind::Categorical { .. })
    }

    pub fn is_mixture(&self) -> bool {
        matches!(self.kind, FactorKind::Mixture { .. })
    }

    pub fn level_count(&self) -> usize {
        match &self.kind {
            FactorKind::Categorical { levels } => levels.len(),
            FactorKind::Discrete { levels } => levels.len(),
            _ => 0,
        }
    }

    pub fn cat_levels(&self) -> &[String] {
        match &self.kind {
            FactorKind::Categorical { levels } => levels,
            _ => &[],
        }
    }

    /// Lower and upper bound in actual units for numeric factors.
    pub fn range(&self) -> (f64, f64) {
        match &self.kind {
            FactorKind::Continuous { low, high } | FactorKind::Mixture { low, high } => (*low, *high),
            FactorKind::Discrete { levels } => {
                let lo = levels.iter().cloned().fold(f64::INFINITY, f64::min);
                let hi = levels.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                if lo.is_finite() { (lo, hi) } else { (0.0, 1.0) }
            }
            FactorKind::Categorical { .. } => (0.0, 1.0),
        }
    }

    /// Linear coding `coded = (actual - center) / half` for numeric factors
    /// (excluding mixture components, which use pseudo-component coding).
    pub fn center_half(&self) -> (f64, f64) {
        let (lo, hi) = self.range();
        let half = (hi - lo) / 2.0;
        ((lo + hi) / 2.0, if half.abs() < 1e-300 { 1.0 } else { half })
    }

    pub fn level_index(&self, text: &str) -> Option<usize> {
        let t = text.trim();
        self.cat_levels()
            .iter()
            .position(|l| l == t)
            .or_else(|| self.cat_levels().iter().position(|l| l.eq_ignore_ascii_case(t)))
    }
}

/// Pseudo-component coding parameters for mixture factors.
#[derive(Clone, Debug, Default)]
pub struct MixtureCoding {
    pub total: f64,
    pub lower_sum: f64,
}

impl MixtureCoding {
    pub fn span(&self) -> f64 {
        let s = self.total - self.lower_sum;
        if s.abs() < 1e-300 { 1.0 } else { s }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Goal {
    #[default]
    None,
    Maximize,
    Minimize,
    Target,
    InRange,
}

impl Goal {
    pub fn label(self) -> &'static str {
        match self {
            Goal::None => "None",
            Goal::Maximize => "Maximize",
            Goal::Minimize => "Minimize",
            Goal::Target => "Target",
            Goal::InRange => "In range",
        }
    }
    pub fn all() -> [Goal; 5] {
        [Goal::None, Goal::Maximize, Goal::Minimize, Goal::Target, Goal::InRange]
    }
    pub fn from_label(s: &str) -> Option<Goal> {
        let s = s.trim().to_ascii_lowercase();
        Goal::all().into_iter().find(|g| g.label().to_ascii_lowercase() == s)
            .or_else(|| Goal::all().into_iter().find(|g| !s.is_empty() && g.label().to_ascii_lowercase().starts_with(&s)))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Response {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub units: String,
    #[serde(default)]
    pub goal: Goal,
    #[serde(default)]
    pub lower: Option<f64>,
    #[serde(default)]
    pub target: Option<f64>,
    #[serde(default)]
    pub upper: Option<f64>,
    /// Desirability shape exponent.
    #[serde(default = "one")]
    pub weight: f64,
    /// Relative importance in the overall desirability (1..5).
    #[serde(default = "three")]
    pub importance: f64,
    /// Formula of a derived response (see `expr`), empty for a measured one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub formula: String,
}

fn one() -> f64 {
    1.0
}
fn three() -> f64 {
    3.0
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    #[default]
    Planned,
    Done,
    Excluded,
    /// Measured, left out of the fits and used to validate them (to
    /// compare models).
    Validation,
    /// Measured, left out of the fits and used to test the chosen model.
    Test,
}

impl RunStatus {
    pub const ALL: [RunStatus; 5] = [RunStatus::Planned, RunStatus::Done, RunStatus::Validation, RunStatus::Test, RunStatus::Excluded];

    pub fn label(self) -> &'static str {
        match self {
            RunStatus::Planned => "Planned",
            RunStatus::Done => "Done",
            RunStatus::Excluded => "Excluded",
            RunStatus::Validation => "Validation",
            RunStatus::Test => "Test",
        }
    }

    /// Runs that the models are fitted to (and that designs build on).
    pub fn is_fitted(self) -> bool {
        matches!(self, RunStatus::Planned | RunStatus::Done)
    }

    /// Measured runs left out of the fits to validate or test them.
    pub fn is_held_out(self) -> bool {
        matches!(self, RunStatus::Validation | RunStatus::Test)
    }

    pub fn from_label(s: &str) -> Option<RunStatus> {
        let s = s.trim().to_ascii_lowercase();
        RunStatus::ALL
            .into_iter()
            .find(|r| !s.is_empty() && r.label().to_ascii_lowercase().starts_with(&s))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Run {
    pub id: u64,
    pub std_order: u32,
    pub run_order: u32,
    #[serde(default)]
    pub point_type: String,
    #[serde(default)]
    pub status: RunStatus,
    /// Factor values keyed by factor id; an absent key is a missing value.
    #[serde(default)]
    pub settings: BTreeMap<u64, Value>,
    /// Response values keyed by response id.
    #[serde(default)]
    pub responses: BTreeMap<u64, f64>,
    #[serde(default)]
    pub note: String,
}

/// One model term: a product of factor powers, keyed by factor id.
/// The empty product is the intercept.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TermSpec(pub Vec<(u64, u32)>);

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(tag = "type", content = "lambda", rename_all = "snake_case")]
pub enum Transform {
    #[default]
    None,
    Ln,
    Log10,
    Sqrt,
    Inverse,
    Power(f64),
}

/// Largest magnitude of the lambda of a power transform.
pub const MAX_POWER_LAMBDA: f64 = 10.0;

fn is_odd_integer(l: f64) -> bool {
    l.is_finite() && l.fract() == 0.0 && l.abs() % 2.0 == 1.0
}

impl Transform {
    pub fn label(self) -> String {
        match self {
            Transform::None => "None".into(),
            Transform::Ln => "Ln".into(),
            Transform::Log10 => "Log10".into(),
            Transform::Sqrt => "Square root".into(),
            Transform::Inverse => "Inverse".into(),
            Transform::Power(l) => format!("Power {}", crate::format::num(l, 4)),
        }
    }

    pub fn parse(s: &str) -> Option<Transform> {
        let t = s.trim().to_ascii_lowercase();
        Some(match t.as_str() {
            "none" | "" => Transform::None,
            "ln" | "log" => Transform::Ln,
            "log10" => Transform::Log10,
            "sqrt" | "square root" => Transform::Sqrt,
            "inverse" | "1/y" => Transform::Inverse,
            _ => {
                let rest = t.strip_prefix("power").unwrap_or(&t).trim();
                let l: f64 = rest.parse().ok()?;
                // the Box-Cox search covers -3 to 3; larger magnitudes only
                // overflow the fit
                if !l.is_finite() || l.abs() > MAX_POWER_LAMBDA {
                    return None;
                }
                Transform::Power(l)
            }
        })
    }

    /// True when the transform can be stored: a power needs a finite lambda
    /// with a magnitude of at most `MAX_POWER_LAMBDA`.
    pub fn is_valid(self) -> bool {
        match self {
            Transform::Power(l) => l.is_finite() && l.abs() <= MAX_POWER_LAMBDA,
            _ => true,
        }
    }

    pub fn apply(self, y: f64) -> f64 {
        match self {
            Transform::None => y,
            Transform::Ln => if y > 0.0 { y.ln() } else { f64::NAN },
            Transform::Log10 => if y > 0.0 { y.log10() } else { f64::NAN },
            Transform::Sqrt => if y >= 0.0 { y.sqrt() } else { f64::NAN },
            // Negative powers apply to positive responses only: across 0,
            // 1/y puts large positive and large negative values together.
            Transform::Inverse => if y > 0.0 { 1.0 / y } else { f64::NAN },
            Transform::Power(l) => {
                if l == 0.0 {
                    if y > 0.0 { y.ln() } else { f64::NAN }
                } else if y > 0.0 || (y < 0.0 && l > 0.0 && is_odd_integer(l)) {
                    // a negative y keeps its sign only for a positive odd
                    // integer power; negative powers need positive responses
                    y.powf(l)
                } else if y == 0.0 && l > 0.0 {
                    0.0
                } else {
                    f64::NAN
                }
            }
        }
    }

    pub fn inverse(self, z: f64) -> f64 {
        match self {
            Transform::None => z,
            Transform::Ln => z.exp(),
            Transform::Log10 => 10f64.powf(z),
            Transform::Sqrt => if z >= 0.0 { z * z } else { 0.0 },
            // Inverse and negative powers take positive responses, and
            // y -> ∞ as z -> 0 from above: z <= 0 lies beyond every response.
            Transform::Inverse => if z > 0.0 { 1.0 / z } else { f64::INFINITY },
            Transform::Power(l) => {
                if l == 0.0 {
                    z.exp()
                } else if z > 0.0 {
                    z.powf(1.0 / l)
                } else if l < 0.0 {
                    f64::INFINITY
                } else if is_odd_integer(l) {
                    -(-z).powf(1.0 / l)
                } else {
                    0.0
                }
            }
        }
    }

    /// Smallest interval that holds the back-transformed values of every z in
    /// [a, b]. Inverse and negative powers have a pole at z = 0, so an
    /// interval that contains 0 maps to an unbounded one; the other inverses
    /// are non-decreasing and map the end points.
    ///
    /// Negative powers are fitted to positive responses only, so an interval
    /// that holds the pole keeps the positive branch: z in (0, b] gives
    /// [inverse(b), ∞).
    pub fn inverse_interval(self, a: f64, b: f64) -> (f64, f64) {
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        // The inverse is monotone (z <= 0 maps to ∞ for the decreasing ones).
        if self.decreasing() { (self.inverse(b), self.inverse(a)) } else { (self.inverse(a), self.inverse(b)) }
    }

    /// True when the inverse transform reverses ordering.
    pub fn decreasing(self) -> bool {
        matches!(self, Transform::Inverse) || matches!(self, Transform::Power(l) if l < 0.0)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct ModelSpec {
    pub terms: Vec<TermSpec>,
    #[serde(default)]
    pub transform: Transform,
    /// Distribution of the response; normal when left out.
    #[serde(default, skip_serializing_if = "Family::is_normal")]
    pub family: Family,
    /// Block factors enter as random effects instead of fixed effects.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub random_blocks: bool,
    /// Terms of the variance model, log σ² = z'γ (normal responses; the
    /// intercept is always in it). Empty: a constant variance.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dispersion: Vec<TermSpec>,
    /// A user-defined nonlinear model, used instead of the terms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonlinear: Option<crate::model::nonlin::NonlinearSpec>,
    /// A Gaussian-process model over the factors of the terms, used instead
    /// of the linear model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gp: Option<crate::model::gp::GpSpec>,
}

/// Distribution of a response.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Distribution {
    #[default]
    Normal,
    Binomial,
    Poisson,
    NegativeBinomial,
    Gamma,
}

impl Distribution {
    pub fn all() -> [Distribution; 5] {
        [Distribution::Normal, Distribution::Binomial, Distribution::Poisson, Distribution::NegativeBinomial, Distribution::Gamma]
    }

    pub fn label(self) -> &'static str {
        match self {
            Distribution::Normal => "Normal",
            Distribution::Binomial => "Binomial",
            Distribution::Poisson => "Poisson",
            Distribution::NegativeBinomial => "Negative binomial",
            Distribution::Gamma => "Gamma",
        }
    }

    pub fn parse(s: &str) -> Option<Distribution> {
        let t = s.trim().to_ascii_lowercase().replace(['-', '_'], " ");
        Distribution::all().into_iter().find(|d| d.label().to_ascii_lowercase() == t)
    }

    /// Links the distribution allows; the first is the default.
    pub fn links(self) -> &'static [Link] {
        match self {
            Distribution::Normal => &[Link::Identity],
            Distribution::Binomial => &[Link::Logit, Link::Probit, Link::Cloglog],
            Distribution::Poisson | Distribution::NegativeBinomial | Distribution::Gamma => &[Link::Log],
        }
    }
}

/// Link function of a generalised linear model.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Link {
    Identity,
    Logit,
    Probit,
    Cloglog,
    Log,
}

impl Link {
    pub fn label(self) -> &'static str {
        match self {
            Link::Identity => "Identity",
            Link::Logit => "Logit",
            Link::Probit => "Probit",
            Link::Cloglog => "Complementary log-log",
            Link::Log => "Log",
        }
    }

    pub fn parse(s: &str) -> Option<Link> {
        let t = s.trim().to_ascii_lowercase();
        [Link::Identity, Link::Logit, Link::Probit, Link::Cloglog, Link::Log]
            .into_iter()
            .find(|l| l.label().to_ascii_lowercase() == t || format!("{l:?}").to_ascii_lowercase() == t)
    }
}

/// Distribution, link and fitting options of a response's model.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Family {
    #[serde(default)]
    pub distribution: Distribution,
    /// None: the default link of the distribution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<Link>,
    /// Binomial: id of the response that holds the number of trials of each
    /// run (the response then counts successes). None: one trial per run,
    /// responses between 0 and 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trials: Option<u64>,
    /// Binomial and Poisson: dispersion estimated from the Pearson
    /// statistic (quasi-likelihood) instead of fixed at 1.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quasi: bool,
    /// Binomial (logit) and Poisson: Firth's bias-reducing penalised
    /// likelihood.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub firth: bool,
}

impl Family {
    pub fn is_normal(&self) -> bool {
        self.distribution == Distribution::Normal
    }

    pub fn link(&self) -> Link {
        self.link.unwrap_or(self.distribution.links()[0])
    }

    /// Checks the combination of options.
    pub fn check(&self) -> Result<(), String> {
        let d = self.distribution;
        if !d.links().contains(&self.link()) {
            return Err(format!("the {} distribution does not use the {} link", d.label().to_lowercase(), self.link().label().to_lowercase()));
        }
        if self.trials.is_some() && d != Distribution::Binomial {
            return Err("only binomial responses have trials".into());
        }
        if self.quasi && !matches!(d, Distribution::Binomial | Distribution::Poisson) {
            return Err("an estimated dispersion (quasi-likelihood) applies to binomial and Poisson responses".into());
        }
        if self.firth && !matches!((d, self.link()), (Distribution::Binomial, Link::Logit) | (Distribution::Poisson, Link::Log)) {
            return Err("the Firth correction applies to binomial responses with the logit link and to Poisson responses".into());
        }
        if self.firth && self.quasi {
            return Err("the Firth correction and an estimated dispersion cannot be combined".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct DesignInfo {
    pub method: String,
    #[serde(default)]
    pub notes: Vec<String>,
    /// Model the design supports, used as the default analysis model.
    #[serde(default)]
    pub model: Vec<TermSpec>,
}

/// Settings for one environmental or noise factor during optimisation.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct EnvSetting {
    /// "fixed" or "random".
    pub mode: String,
    #[serde(default)]
    pub value: Option<Value>,
    #[serde(default)]
    pub mean: Option<f64>,
    #[serde(default)]
    pub sd: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct OptimizeSettings {
    #[serde(default)]
    pub env: BTreeMap<u64, EnvSetting>,
    /// Controlled factors held at a fixed value during optimisation.
    #[serde(default)]
    pub fixed: BTreeMap<u64, Value>,
    /// Settings of the simulation around a solution; None: the defaults.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub simulation: Option<SimulationSettings>,
    /// What the search maximises.
    #[serde(default, skip_serializing_if = "SearchCriterion::is_default")]
    pub criterion: SearchCriterion,
}

/// What the optimiser maximises.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SearchCriterion {
    /// The overall desirability of the predicted means.
    #[default]
    Desirability,
    /// The probability that a new run meets every goal (desirability as a
    /// tie-breaker).
    Probability,
}

impl SearchCriterion {
    pub fn is_default(&self) -> bool {
        *self == SearchCriterion::Desirability
    }
}

/// Settings of the Monte Carlo simulation around a solution.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SimulationSettings {
    /// Standard deviation of controlled factors around their setting, in
    /// actual units, by factor id.
    #[serde(default)]
    pub sd: BTreeMap<u64, f64>,
    /// Draw the coefficients of the models from their sampling distribution.
    #[serde(default = "yes")]
    pub coefficients: bool,
    /// Draw single runs around the predicted mean.
    #[serde(default = "yes")]
    pub error: bool,
    #[serde(default = "default_sim_runs")]
    pub runs: usize,
}

fn yes() -> bool {
    true
}

fn default_sim_runs() -> usize {
    10000
}

impl Default for SimulationSettings {
    fn default() -> Self {
        SimulationSettings { sd: BTreeMap::new(), coefficients: true, error: true, runs: default_sim_runs() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Project {
    pub format: u32,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub factors: Vec<Factor>,
    #[serde(default)]
    pub responses: Vec<Response>,
    #[serde(default)]
    pub runs: Vec<Run>,
    #[serde(default)]
    pub models: BTreeMap<u64, ModelSpec>,
    #[serde(default = "one")]
    pub mixture_total: f64,
    #[serde(default)]
    pub design: Option<DesignInfo>,
    #[serde(default)]
    pub optimize: OptimizeSettings,
    /// Constraints on the region.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub constraints: Vec<crate::constraint::Constraint>,
    pub next_id: u64,
}

impl Default for Project {
    fn default() -> Self {
        Project {
            format: FORMAT_VERSION,
            title: String::new(),
            notes: String::new(),
            factors: Vec::new(),
            responses: Vec::new(),
            runs: Vec::new(),
            models: BTreeMap::new(),
            mixture_total: 1.0,
            design: None,
            optimize: OptimizeSettings::default(),
            constraints: Vec::new(),
            next_id: 1,
        }
    }
}

impl Project {
    pub fn new_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    pub fn factor_index(&self, id: u64) -> Option<usize> {
        self.factors.iter().position(|f| f.id == id)
    }

    pub fn response_index(&self, id: u64) -> Option<usize> {
        self.responses.iter().position(|r| r.id == id)
    }

    pub fn mixture_coding(&self) -> MixtureCoding {
        let lower_sum = self
            .factors
            .iter()
            .filter_map(|f| match f.kind {
                FactorKind::Mixture { low, .. } => Some(low),
                _ => None,
            })
            .sum();
        MixtureCoding { total: self.mixture_total, lower_sum }
    }

    /// Converts an actual value to coded units.
    pub fn code(&self, fi: usize, v: &Value) -> Option<Coded> {
        let f = &self.factors[fi];
        match (&f.kind, v) {
            (FactorKind::Categorical { .. }, Value::Text(t)) => f.level_index(t).map(Coded::Level),
            (FactorKind::Categorical { levels }, Value::Num(n)) => {
                let t = crate::format::num(*n, 12);
                levels.iter().position(|l| *l == t).map(Coded::Level)
            }
            (FactorKind::Mixture { low, .. }, Value::Num(x)) => {
                let mc = self.mixture_coding();
                Some(Coded::Num((x - low) / mc.span()))
            }
            (_, Value::Num(x)) => {
                let (c, h) = f.center_half();
                Some(Coded::Num((x - c) / h))
            }
            (_, Value::Text(t)) => t.trim().parse::<f64>().ok().and_then(|x| self.code(fi, &Value::Num(x))),
        }
    }

    /// Converts a coded value back to actual units. Numbers are rounded to 12
    /// significant digits, so that e.g. 1.2 is stored as 1.2 and not as
    /// 1.1999999999999997 after the round trip through coded units.
    pub fn decode(&self, fi: usize, c: Coded) -> Value {
        let f = &self.factors[fi];
        match (&f.kind, c) {
            (FactorKind::Categorical { levels }, Coded::Level(i)) => {
                Value::Text(levels.get(i).cloned().unwrap_or_default())
            }
            (FactorKind::Categorical { levels }, Coded::Num(x)) => {
                let i = (x.round().max(0.0) as usize).min(levels.len().saturating_sub(1));
                Value::Text(levels.get(i).cloned().unwrap_or_default())
            }
            (FactorKind::Mixture { low, .. }, c) => {
                let mc = self.mixture_coding();
                Value::Num(clean(low + c.num() * mc.span()))
            }
            (FactorKind::Discrete { levels }, c) => {
                let (ce, h) = f.center_half();
                let x = ce + c.num() * h;
                Value::Num(nearest(levels, x))
            }
            (_, c) => {
                let (ce, h) = f.center_half();
                Value::Num(clean(ce + c.num() * h))
            }
        }
    }

    /// Coded values for every factor of a run (None for missing values).
    pub fn coded_run(&self, run: &Run) -> Vec<Option<Coded>> {
        (0..self.factors.len())
            .map(|fi| run.settings.get(&self.factors[fi].id).and_then(|v| self.code(fi, v)))
            .collect()
    }

    pub fn next_symbol(&self) -> String {
        for i in 0.. {
            let s = symbol_for(i);
            if !self.factors.iter().any(|f| f.symbol.eq_ignore_ascii_case(&s)) {
                return s;
            }
        }
        unreachable!()
    }

    pub fn renumber_std_order_if_empty(&mut self) {
        if self.runs.iter().all(|r| r.std_order == 0) {
            for (i, r) in self.runs.iter_mut().enumerate() {
                r.std_order = i as u32 + 1;
            }
        }
    }
}

pub fn nearest(levels: &[f64], x: f64) -> f64 {
    levels
        .iter()
        .cloned()
        .min_by(|a, b| (a - x).abs().partial_cmp(&(b - x).abs()).unwrap_or(std::cmp::Ordering::Equal))
        .unwrap_or(x)
}

/// Symbols A..Z, then AA, AB, ... (I and O are skipped as in common DOE
/// practice to avoid confusion with 1 and 0).
pub fn symbol_for(i: usize) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
    let n = LETTERS.len();
    if i < n {
        (LETTERS[i] as char).to_string()
    } else {
        let a = (i / n) - 1;
        let b = i % n;
        format!("{}{}", symbol_for(a), LETTERS[b] as char)
    }
}

/// Rounds `x` to 12 significant digits (removes rounding noise of the coding).
fn clean(x: f64) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    format!("{x:.11e}").parse().unwrap_or(x)
}
