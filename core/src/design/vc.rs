//! Variance-component designs: balanced layouts of random factors (the
//! categorical factors with the role Whole plot or Block), nested (each
//! factor's groups lie within one group of the factor before it, e.g.
//! batches, samples per batch, tests per sample) or crossed (every
//! combination, e.g. parts by operators in a gauge study), with replicate
//! measurements in each cell. The groups of a nested factor get labels of
//! their own (1, 2, … across the whole design), so that the mixed model of
//! the Analysis page, whose random effects are crossed, describes the
//! nesting.

use super::{GenRun, Generated, Opts, designed};
use crate::project::{FactorKind, Project, Role, Value};

/// The random factors of a project, in the order of the factor list.
pub fn random_factors(p: &Project) -> Vec<usize> {
    p.factors.iter().enumerate().filter(|(_, f)| matches!(f.role, Role::WholePlot | Role::Block) && matches!(f.kind, FactorKind::Categorical { .. })).map(|(i, _)| i).collect()
}

pub fn generate(p: &Project, o: &Opts) -> Result<Generated, String> {
    let rf = random_factors(p);
    if rf.is_empty() {
        return Err("a variance-component design needs random factors: categorical factors with the role Whole plot or Block".into());
    }
    let nested = o.str("structure", "nested") != "crossed";
    let reps = o.int("replicates", 2).clamp(1, 100) as usize;
    let counts: Vec<usize> = rf.iter().map(|&f| o.int(&format!("levels_{}", p.factors[f].id), p.factors[f].level_count().max(2) as i64).clamp(1, 1000) as usize).collect();
    let cells: usize = counts.iter().product();
    if cells * reps > 20_000 {
        return Err(format!("the design would have {} runs", cells * reps));
    }
    let nf = p.factors.len();
    // Designed factors stay at the centre point.
    let centre = crate::analysis::center_point(p);
    let fixed: Vec<usize> = designed(p);
    let mut runs = Vec::with_capacity(cells * reps);
    for cell in 0..cells {
        // Index of each stage, outermost first.
        let mut idx = vec![0usize; rf.len()];
        let mut r = cell;
        for k in (0..rf.len()).rev() {
            idx[k] = r % counts[k];
            r /= counts[k];
        }
        for _ in 0..reps {
            let mut g = GenRun::new(nf, "random");
            for &f in &fixed {
                g.coded[f] = centre[f];
            }
            for (k, &f) in rf.iter().enumerate() {
                // Nested: the group number among all groups of stage k.
                let label = if nested {
                    let mut num = 0;
                    for j in 0..=k {
                        num = num * counts[j] + idx[j];
                    }
                    num + 1
                } else {
                    idx[k] + 1
                };
                g.env[f] = Some(Value::Text(label.to_string()));
            }
            runs.push(g);
        }
    }
    let mut levels = Vec::new();
    let mut groups = Vec::new();
    for (k, &f) in rf.iter().enumerate() {
        let n_groups = if nested { counts[..=k].iter().product() } else { counts[k] };
        groups.push(n_groups);
        levels.push((f, (1..=n_groups).map(|i| i.to_string()).collect::<Vec<_>>()));
    }
    let names: Vec<String> = rf.iter().map(|&f| p.factors[f].name.clone()).collect();
    let n = runs.len();
    let mut notes = Vec::new();
    if nested {
        // Innermost first: "3 Vial in each of 6 Batch".
        let chain: Vec<String> = rf.iter().zip(&counts).rev().map(|(&f, c)| format!("{c} {}", p.factors[f].name)).collect();
        notes.push(format!("Nested variance-component design: {}, {} replicate(s) each; {n} runs.", chain.join(" in each of "), reps));
        let mut prev = 1;
        let mut dfs = Vec::new();
        for (k, &g) in groups.iter().enumerate() {
            dfs.push(format!("{} {}", names[k], g - prev));
            prev = g;
        }
        dfs.push(format!("residual {}", n - prev));
        notes.push(format!("Degrees of freedom of the variance components: {}.", dfs.join(", ")));
    } else {
        let chain: Vec<String> = rf.iter().zip(&counts).map(|(&f, c)| format!("{c} {}", p.factors[f].name)).collect();
        notes.push(format!("Crossed variance-component design: {} in every combination, {} replicate(s) each; {n} runs.", chain.join(" × "), reps));
        let main: Vec<String> = names.iter().zip(&counts).map(|(nm, c)| format!("{nm} {}", c - 1)).collect();
        notes.push(format!("Degrees of freedom of the main components: {}; residual {} (with the interactions).", main.join(", "), n - 1 - counts.iter().map(|c| c - 1).sum::<usize>()));
    }
    if rf.iter().any(|&f| p.factors[f].role == Role::Block) {
        notes.push("Block factors are random only with Random blocks on the Analysis page.".into());
    }
    if !fixed.is_empty() {
        notes.push("The controlled factors stay at the centre point.".into());
    }
    notes.push("Apply with Replace runs: the group labels start at 1.".into());
    Ok(Generated { runs, notes, blocks: 1, model: Vec::new(), levels, ..Default::default() })
}
