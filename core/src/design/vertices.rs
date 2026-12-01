//! Extreme-vertices designs: the vertices of the constrained region of the
//! mixture components and continuous factors (with the midpoints of its
//! edges and its centroid), crossed with the levels of the discrete and
//! categorical factors.

use super::{GenRun, Generated, Opts, check_runs, designed_non_mixture, designed, level_grid};
use crate::constraint::{CodedConstraints, edge_midpoints, vertices};
use crate::model::terms::{Preset, preset_terms};
use crate::project::{Coded, FactorKind, Project};

/// Largest number of linear systems solved for the vertices.
const MAX_SYSTEMS: usize = 300_000;

pub fn extreme_vertices(p: &Project, o: &Opts) -> Result<Generated, String> {
    let mix: Vec<usize> = designed(p).into_iter().filter(|&f| p.factors[f].is_mixture()).collect();
    if mix.len() == 1 {
        return Err("a mixture needs at least 2 components".into());
    }
    if !mix.is_empty() {
        super::mixture::check_bounds(p)?;
    }
    let cont: Vec<usize> = designed_non_mixture(p).into_iter().filter(|&f| matches!(p.factors[f].kind, FactorKind::Continuous { .. })).collect();
    let others: Vec<usize> = designed_non_mixture(p).into_iter().filter(|f| !cont.contains(f)).collect();
    let joint: Vec<usize> = mix.iter().chain(&cont).copied().collect();
    if joint.is_empty() {
        return Err("extreme vertices need mixture components or continuous factors".into());
    }
    let cc = CodedConstraints::new(p);
    let span = p.mixture_coding().span();
    let d = joint.len();
    let lo: Vec<f64> = joint.iter().map(|&f| if p.factors[f].is_mixture() { 0.0 } else { -1.0 }).collect();
    let hi: Vec<f64> = joint
        .iter()
        .map(|&f| match p.factors[f].kind {
            FactorKind::Mixture { low, high } => ((high - low) / span).clamp(0.0, 1.0),
            _ => 1.0,
        })
        .collect();
    let eq = if mix.is_empty() { vec![] } else { vec![(joint.iter().map(|&f| if p.factors[f].is_mixture() { 1.0 } else { 0.0 }).collect::<Vec<f64>>(), 1.0)] };
    let mut ineq = Vec::new();
    let mut partial = 0;
    for l in &cc.linear {
        if l.coefs.iter().all(|(f, _)| joint.contains(f)) {
            let mut a = vec![0.0; d];
            for &(f, c) in &l.coefs {
                a[joint.iter().position(|&g| g == f).unwrap()] += c;
            }
            ineq.push((a, l.rhs));
        } else {
            partial += 1;
        }
    }
    let dim = d - eq.len();
    let edges = o.bool("edges", true);
    let nc = o.int("centroid", 1).max(0) as usize;
    // Level combinations of the other factors.
    let mut combos: Vec<Vec<(usize, Coded)>> = vec![vec![]];
    for &f in &others {
        let g = level_grid(p, f, 0);
        combos = combos
            .into_iter()
            .flat_map(|c| {
                g.iter().map(move |&v| {
                    let mut w = c.clone();
                    w.push((f, v));
                    w
                })
            })
            .collect();
        check_runs(combos.len().checked_mul(2), "this extreme vertices design")?;
    }
    // Points of the region of one combination: its vertices, edge
    // midpoints and centroid. Excluded combinations that hold for the
    // combination and leave one comparison on a continuous factor of the
    // region bound that factor there, e.g. not (C = Ni and A < 150) gives
    // A >= 150 for C = Ni.
    let points_of = |extra: &[(Vec<f64>, f64)]| -> Result<Vec<(Vec<f64>, &'static str)>, String> {
        let mut rows = ineq.clone();
        rows.extend(extra.iter().cloned());
        let verts = vertices(&lo, &hi, &eq, &rows, MAX_SYSTEMS)
            .ok_or("the region has too many factors and constraints to list its vertices; use an optimal design")?;
        let mut pts: Vec<(Vec<f64>, &'static str)> = verts.iter().map(|v| (v.0.clone(), "vertex")).collect();
        if verts.is_empty() {
            return Ok(pts);
        }
        if edges {
            pts.extend(edge_midpoints(&verts, dim).into_iter().map(|m| (m, "edge")));
        }
        let k = verts.len() as f64;
        let centroid: Vec<f64> = (0..d).map(|i| verts.iter().map(|v| v.0[i]).sum::<f64>() / k).collect();
        for _ in 0..nc {
            pts.push((centroid.clone(), "centroid"));
        }
        Ok(pts)
    };
    let mut bounded = 0;
    let nf = p.factors.len();
    let mut runs = Vec::new();
    let (mut nv, mut ne) = (0, 0);
    let base = points_of(&[])?;
    for combo in &combos {
        let mut pt: Vec<Option<Coded>> = vec![None; nf];
        for &(f, v) in combo {
            pt[f] = Some(v);
        }
        let extra = exclusion_bounds(p, &joint, &pt);
        let pts = if extra.is_empty() {
            base.clone()
        } else {
            bounded += 1;
            points_of(&extra)?
        };
        check_runs(runs.len().checked_add(pts.len()), "this extreme vertices design")?;
        for (z, kind) in &pts {
            match *kind {
                "vertex" => nv += 1,
                "edge" => ne += 1,
                _ => {}
            }
            let mut r = GenRun::new(nf, kind);
            for (k, &f) in joint.iter().enumerate() {
                r.coded[f] = Some(Coded::Num(z[k]));
            }
            for &(f, v) in combo {
                r.coded[f] = Some(v);
            }
            runs.push(r);
        }
    }
    if runs.is_empty() {
        return Err("the bounds and linear constraints leave no feasible region".into());
    }
    let mut notes = vec![format!(
        "Extreme vertices: {nv} vertices{}{} of the region of {}{}.",
        if edges { format!(", {ne} edge midpoints") } else { String::new() },
        if nc > 0 { format!(", the centroid{}", if nc > 1 { format!(" ({nc} times)") } else { String::new() }) } else { String::new() },
        joint.iter().map(|&f| p.factors[f].name.as_str()).collect::<Vec<_>>().join(", "),
        if combos.len() > 1 { format!(", over {} level combinations of the other factors", combos.len()) } else { String::new() }
    )];
    if bounded > 0 {
        notes.push(format!(
            "In {bounded} of the combinations, excluded combinations bound the region further, so their vertices differ."
        ));
    }
    if !ineq.is_empty() {
        notes.push(format!("The region is bounded by the factor ranges and {} linear constraint{}.", ineq.len(), if ineq.len() == 1 { "" } else { "s" }));
    }
    if partial > 0 {
        notes.push(format!(
            "{partial} linear constraint{} with discrete factors {} not part of the vertices; runs that break {} are left out.",
            if partial == 1 { "" } else { "s" },
            if partial == 1 { "is" } else { "are" },
            if partial == 1 { "it" } else { "them" }
        ));
    }
    notes.push("An optimal design chooses a smaller subset of such points for a given model and run count.".into());
    let preset = if edges { Preset::Quadratic } else { Preset::Linear };
    Ok(Generated { runs, notes, blocks: 1, model: preset_terms(p, preset, false), ..Default::default() })
}

/// Linear bounds (coded, over the joint factors) from excluded combinations
/// whose clauses on other factors hold at `pt` and that leave a single
/// comparison on a continuous factor of the region.
fn exclusion_bounds(p: &Project, joint: &[usize], pt: &[Option<Coded>]) -> Vec<(Vec<f64>, f64)> {
    use crate::condition::CondOp;
    use crate::constraint::Constraint;
    let mut out = Vec::new();
    for c in &p.constraints {
        let Constraint::Exclude { clauses } = c else { continue };
        let mut numeric = Vec::new();
        let mut holds = true;
        for cl in clauses {
            let Some(fi) = p.factor_index(cl.factor) else {
                holds = false;
                break;
            };
            if joint.contains(&fi) && matches!(cl.op, CondOp::Lt | CondOp::Le | CondOp::Gt | CondOp::Ge) {
                numeric.push((fi, cl));
                continue;
            }
            match (crate::condition::code_clause(p, cl), pt[fi]) {
                (Some(cc), Some(v)) if cc.holds(v) => {}
                _ => {
                    holds = false;
                    break;
                }
            }
        }
        if !holds || numeric.len() != 1 {
            continue;
        }
        let (fi, cl) = numeric[0];
        let Some(t) = cl.values.first().and_then(|v| v.as_num()).and_then(|t| p.code(fi, &crate::project::Value::Num(t))) else { continue };
        let k = joint.iter().position(|&g| g == fi).unwrap();
        let mut a = vec![0.0; joint.len()];
        // Excluded below the threshold: x >= t, i.e. -x <= -t; above: x <= t.
        match cl.op {
            CondOp::Lt | CondOp::Le => {
                a[k] = -1.0;
                out.push((a, -t.num()));
            }
            _ => {
                a[k] = 1.0;
                out.push((a, t.num()));
            }
        }
    }
    out
}
