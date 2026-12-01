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
    let verts = vertices(&lo, &hi, &eq, &ineq, MAX_SYSTEMS)
        .ok_or("the region has too many factors and constraints to list its vertices; use an optimal design")?;
    if verts.is_empty() {
        return Err("the bounds and linear constraints leave no feasible region".into());
    }
    let dim = d - eq.len();
    let mut blends: Vec<(Vec<f64>, &'static str)> = verts.iter().map(|v| (v.0.clone(), "vertex")).collect();
    let nv = blends.len();
    let edges = o.bool("edges", true);
    let mut ne = 0;
    if edges {
        let mids = edge_midpoints(&verts, dim);
        ne = mids.len();
        blends.extend(mids.into_iter().map(|m| (m, "edge")));
    }
    let nc = o.int("centroid", 1).max(0) as usize;
    let centroid: Vec<f64> = (0..d).map(|i| verts.iter().map(|v| v.0[i]).sum::<f64>() / nv as f64).collect();
    for _ in 0..nc {
        blends.push((centroid.clone(), "centroid"));
    }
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
        check_runs(Some(combos.len().saturating_mul(blends.len())), "this extreme vertices design")?;
    }
    check_runs(Some(combos.len().saturating_mul(blends.len())), "this extreme vertices design")?;
    let nf = p.factors.len();
    let mut runs = Vec::new();
    for combo in &combos {
        for (z, kind) in &blends {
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
    let mut notes = vec![format!(
        "Extreme vertices: {nv} vertices{}{} of the region of {}{}.",
        if edges { format!(", {ne} edge midpoints") } else { String::new() },
        if nc > 0 { format!(", the centroid{}", if nc > 1 { format!(" ({nc} times)") } else { String::new() }) } else { String::new() },
        joint.iter().map(|&f| p.factors[f].name.as_str()).collect::<Vec<_>>().join(", "),
        if combos.len() > 1 { format!(", for each of {} level combinations of the other factors", combos.len()) } else { String::new() }
    )];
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
