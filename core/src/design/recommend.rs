//! Design selection: candidate designs for the goal of a study and the
//! factors of the project, each generated to give its run count, ranked by
//! the guidance of `docs/designs.md` (Choosing a design) and kept within a
//! run budget.

use super::{Generated, designed, designed_non_mixture, generate, methods, vc};
use crate::project::{FactorKind, Project, Role};
use serde::Serialize;
use serde_json::{Value as Json, json};

pub const GOALS: [(&str, &str); 8] = [
    ("screening", "Find the active factors among many"),
    ("interactions", "Estimate main effects and interactions"),
    ("optimisation", "Model curvature and find the best settings"),
    ("mixture", "Find the best blend of components"),
    ("robustness", "Make the response insensitive to noise factors"),
    ("space_filling", "Explore the region evenly (simulations, flexible models)"),
    ("configuration", "Test every combination of a few settings (software, configurations)"),
    ("variance", "Estimate variance components of random factors"),
];

#[derive(Clone, Debug, Serialize)]
pub struct Recommendation {
    pub method: String,
    pub name: String,
    pub options: Json,
    pub runs: usize,
    pub reason: String,
    /// False when the design exceeds the budget (listed after the others).
    pub within_budget: bool,
}

struct Facts {
    k: usize,
    numeric: usize,
    categorical: usize,
    two_level_cat: bool,
    max_levels: usize,
    mixture: usize,
    hard: bool,
    constraints: bool,
    noise: bool,
    random: usize,
}

fn facts(p: &Project) -> Facts {
    let dn = designed_non_mixture(p);
    let cat: Vec<usize> = dn.iter().copied().filter(|&f| p.factors[f].is_categorical()).collect();
    Facts {
        k: dn.len(),
        numeric: dn.iter().filter(|&&f| matches!(p.factors[f].kind, FactorKind::Continuous { .. } | FactorKind::Discrete { .. })).count(),
        categorical: cat.len(),
        two_level_cat: cat.iter().all(|&f| p.factors[f].level_count() == 2),
        max_levels: cat.iter().map(|&f| p.factors[f].level_count()).max().unwrap_or(0),
        mixture: designed(p).iter().filter(|&&f| p.factors[f].is_mixture()).count(),
        hard: designed(p).iter().any(|&f| p.factors[f].hard_to_change),
        constraints: !p.constraints.is_empty(),
        noise: p.factors.iter().any(|f| f.role == Role::Noise),
        random: vc::random_factors(p).len(),
    }
}

/// Candidates for a goal: (method, options, reason), best first.
fn candidates(goal: &str, f: &Facts, budget: Option<usize>) -> Vec<(&'static str, Json, String)> {
    let mut c: Vec<(&'static str, Json, String)> = Vec::new();
    let runs_opt = |default: usize| budget.map_or(default, |b| b.max(2));
    match goal {
        "screening" => {
            if f.constraints || f.mixture > 0 {
                c.push(("optimal", json!({"criterion": "D", "model": "linear"}), "Constraints or mixture components: an optimal design for the main effects places the runs inside the region.".into()));
            }
            if f.numeric >= 6 && f.categorical == 0 {
                c.push(("dsd", json!({}), "Six or more numeric factors: a definitive screening design keeps main effects clear of two-factor interactions and detects curvature, in about 2k + 1 runs.".into()));
            }
            if f.two_level_cat && f.k >= 5 {
                c.push(("fractional_factorial", json!({"resolution": "4"}), "A resolution IV fraction keeps main effects clear of two-factor interactions.".into()));
            }
            if f.two_level_cat && f.k >= 2 {
                c.push(("plackett_burman", json!({}), "Fewest runs for main effects of two-level factors (multiple of 4 runs); interactions are partly aliased with them.".into()));
            }
            if !f.two_level_cat || f.max_levels > 2 {
                c.push(("orthogonal_array", json!({"levels": 2}), "Categorical factors with more than two levels: a mixed-level orthogonal array balances every pair of factors.".into()));
            }
            if f.numeric >= 3 && f.categorical == 0 && f.numeric < 6 {
                c.push(("dsd", json!({}), "A definitive screening design also estimates the curvature of each factor.".into()));
            }
            c.push(("optimal", json!({"criterion": "D", "model": "linear"}), "An optimal design for the main effects fits any run budget and factor mix.".into()));
        }
        "interactions" => {
            if f.hard {
                c.push(("split_plot", json!({"model": "2fi"}), "Hard-to-change factors: a split-plot design changes them only between whole plots.".into()));
            }
            if f.constraints || f.mixture > 0 {
                c.push(("optimal", json!({"criterion": "D", "model": "2fi"}), "Constraints: an optimal design for the two-factor interaction model stays inside the region.".into()));
            }
            if f.k <= 5 && f.mixture == 0 {
                c.push(("full_factorial", json!({"levels": 2, "center_points": if f.categorical == 0 { 3 } else { 0 }}), "Up to five factors: the full factorial estimates every interaction; centre points give an error estimate and a curvature check.".into()));
            }
            if f.two_level_cat && f.k >= 5 && f.mixture == 0 {
                c.push(("fractional_factorial", json!({"resolution": "5"}), "A resolution V fraction estimates all two-factor interactions with fewer runs than the full factorial.".into()));
            }
            c.push(("optimal", json!({"criterion": "D", "model": "2fi"}), "An optimal design for the two-factor interaction model, for any run budget.".into()));
            // A budget below the interaction model: the interactions as
            // potential terms of a Bayesian design.
            let p2fi = 1 + f.k + f.k * (f.k.saturating_sub(1)) / 2;
            if let Some(b) = budget.filter(|&b| b < p2fi && b > f.k + 1 && f.mixture == 0) {
                c.insert(0, ("optimal", json!({"criterion": "D", "model": "linear", "potential": "", "runs": b}), format!("The budget is below the {p2fi} coefficients of the interaction model: a Bayesian D-optimal design estimates the main effects and as many interactions (potential terms) as the runs allow.")));
            }
        }
        "optimisation" => {
            if f.hard {
                c.push(("split_plot", json!({"model": "quadratic"}), "Hard-to-change factors: a split-plot design for the quadratic model.".into()));
            }
            if f.mixture > 0 || f.constraints || f.categorical > 0 {
                c.push(("optimal", json!({"criterion": "I", "model": "quadratic"}), "Constraints, mixture components or categorical factors: an I-optimal design predicts best over the region.".into()));
            }
            if (2..=6).contains(&f.numeric) && f.categorical == 0 && f.mixture == 0 {
                c.push(("ccd", json!({}), "Two to six numeric factors: a central composite design gives precise quadratic models (axial points extend beyond the ranges when rotatable).".into()));
            }
            if (3..=7).contains(&f.numeric) && f.categorical == 0 && f.mixture == 0 {
                c.push(("box_behnken", json!({}), "Three to seven factors with hard range limits: a Box-Behnken design stays inside the ranges and avoids the corners.".into()));
            }
            if f.numeric >= 6 && f.categorical == 0 && f.mixture == 0 {
                c.push(("dsd", json!({}), "Many factors: a definitive screening design fits quadratic models of the few active ones.".into()));
            }
            c.push(("optimal", json!({"criterion": "I", "model": "quadratic"}), "An I-optimal design for the quadratic model, for any run budget.".into()));
        }
        "mixture" if f.mixture >= 2 => {
            if f.constraints || f.k > 0 {
                c.push(("optimal", json!({"criterion": "I", "model": "quadratic"}), "Process factors or constraints with the blend: an optimal mixture(-process) design.".into()));
            }
            c.push(("extreme_vertices", json!({}), "Bounded or constrained components: the vertices, edges and centre of the feasible region.".into()));
            if !f.constraints && f.k == 0 {
                c.push(("simplex_lattice", json!({"degree": 2, "centroid": true}), "A simplex lattice of degree 2 with the centroid fits the quadratic (Scheffé) blending model.".into()));
                c.push(("simplex_centroid", json!({}), "A simplex centroid design fits the special cubic model.".into()));
            }
        }
        "robustness" => {
            if f.noise {
                c.push(("taguchi", json!({}), "Noise factors: a crossed inner × outer array varies the noise factors at every setting of the controlled ones.".into()));
                c.push(("optimal", json!({"criterion": "D", "model": "2fi"}), "A combined array: an optimal design for the controlled × noise interactions, analysed for robust settings.".into()));
            } else {
                c.push(("optimal", json!({"criterion": "D", "model": "2fi"}), "Without noise factors, robustness comes from the variance of replicated runs: an optimal design, analysed with a variance model.".into()));
            }
        }
        "space_filling" => {
            if f.constraints || f.mixture > 0 || f.categorical > 0 {
                c.push(("fff", json!({"runs": runs_opt(10 * f.k.max(1))}), "Constraints, mixture components or categorical factors: a fast flexible filling design fills the feasible region.".into()));
            }
            c.push(("lhs", json!({"runs": runs_opt(10 * f.k.max(1))}), "A maximin Latin hypercube spreads the runs apart and covers every factor's range evenly.".into()));
            c.push(("uniform", json!({"runs": runs_opt(10 * f.k.max(1))}), "A uniform design minimises the discrepancy: even coverage in every projection.".into()));
            c.push(("sequence", json!({"sequence": "sobol", "runs": runs_opt(16usize.max((10 * f.k).next_power_of_two()))}), "A Sobol sequence can be extended run by run later (Skip points).".into()));
        }
        "configuration" => {
            c.push(("covering_array", json!({"strength": 2}), "Strength 2: every pair of settings appears in some run, which finds most faults caused by two settings together.".into()));
            if f.k >= 3 {
                c.push(("covering_array", json!({"strength": 3}), "Strength 3: every combination of three settings, for more thorough testing.".into()));
            }
            c.push(("orthogonal_array", json!({"levels": 2}), "An orthogonal array also balances the pairs, so that effects can be estimated as well.".into()));
        }
        "variance" => {
            if f.random > 0 {
                c.push(("variance_components", json!({"structure": "nested", "replicates": 2}), "Random factors in a hierarchy (e.g. batches, samples, tests): a balanced nested design.".into()));
                if f.random >= 2 {
                    c.push(("variance_components", json!({"structure": "crossed", "replicates": 2}), "Random factors that combine freely (e.g. parts and operators): a crossed design.".into()));
                }
            }
        }
        _ => {}
    }
    c
}

/// Recommended designs for a goal, within `budget` runs when given.
pub fn recommend(p: &Project, goal: &str, budget: Option<usize>) -> Result<(Vec<Recommendation>, Vec<String>), String> {
    if !GOALS.iter().any(|g| g.0 == goal) {
        return Err(format!("unknown goal '{goal}'; goals are {}", GOALS.iter().map(|g| g.0).collect::<Vec<_>>().join(", ")));
    }
    let f = facts(p);
    let mut notes = Vec::new();
    if goal == "variance" && f.random == 0 {
        notes.push("Add the random factors first: categorical factors with the role Whole plot (or Block), outermost first.".into());
    }
    if goal == "mixture" && f.mixture < 2 {
        notes.push("Add mixture components (type Mixture) first.".into());
    }
    if goal == "robustness" && !f.noise {
        notes.push("Factors that vary in production but can be set in the experiment are noise factors (role Noise).".into());
    }
    let specs = methods(p);
    let mut out: Vec<Recommendation> = Vec::new();
    for (method, opts, reason) in candidates(goal, &f, budget) {
        let Some(spec) = specs.iter().find(|m| m.id == method) else { continue };
        if !spec.available {
            continue;
        }
        let Json::Object(mut o) = opts else { continue };
        // The budget sets the run count of designs that take one.
        if let Some(b) = budget {
            if method == "optimal" && !o.contains_key("runs") {
                o.insert("runs".into(), json!(b));
            }
        }
        if o.get("potential").is_some_and(|v| v.as_str() == Some("")) {
            o.insert("potential".into(), json!(potential_interactions(p)));
        }
        let g: Generated = match generate(p, method, &o) {
            Ok(g) => g,
            Err(_) => continue,
        };
        let runs = g.runs.len();
        // Same method and run count as a better candidate: left out.
        if out.iter().any(|r| r.method == method && r.runs == runs && r.options == Json::Object(o.clone())) {
            continue;
        }
        out.push(Recommendation {
            method: method.into(),
            name: spec.name.to_string(),
            options: Json::Object(o),
            runs,
            reason,
            within_budget: budget.is_none_or(|b| runs <= b),
        });
    }
    // Within the budget first, otherwise in the order of preference.
    out.sort_by_key(|r| !r.within_budget);
    if let Some(b) = budget {
        if !out.iter().any(|r| r.within_budget) && !out.is_empty() {
            notes.push(format!("No design fits {b} runs; the smallest ones are listed."));
        }
    }
    Ok((out, notes))
}

/// The two-factor interactions of the designed factors, as a formula.
fn potential_interactions(p: &Project) -> String {
    let fs = designed_non_mixture(p);
    let mut terms = Vec::new();
    for i in 0..fs.len() {
        for j in (i + 1)..fs.len() {
            terms.push(format!("{}*{}", p.factors[fs[i]].symbol, p.factors[fs[j]].symbol));
        }
    }
    terms.join(" + ")
}

pub fn goals() -> Json {
    json!(GOALS.iter().map(|(k, l)| json!({"key": k, "label": l})).collect::<Vec<_>>())
}
