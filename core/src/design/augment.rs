//! Classical augmentation of the existing runs: fold-over, a complementary
//! fraction that raises the resolution, axial and centre points that turn a
//! two-level factorial into a central composite design, and replicates.
//! The generated runs are added to the existing ones; with the `block`
//! option they form new blocks after the existing blocks.

use super::factorial::{Fraction, alias_chains, roman};
use super::{GenRun, Generated, Opts, center_runs, designed_non_mixture, snap_discrete};
use crate::model::terms::{Preset, Term, preset_terms};
use crate::project::{Coded, FactorKind, Project, Role, RunStatus};

/// Largest number of generators searched for a complementary fraction
/// (2^p alternatives, each with 2^p defining words).
const MAX_SEARCH_GENS: usize = 12;
/// Largest number of factors in a regular fraction (bit masks of u64).
const MAX_FRACTION_FACTORS: usize = 40;

/// Coded points of the runs that are not excluded.
pub fn existing_points(p: &Project) -> Vec<Vec<Option<Coded>>> {
    p.runs.iter().filter(|r| r.status != RunStatus::Excluded).map(|r| p.coded_run(r)).collect()
}

/// Sign (+1 or -1) of a coded value at the low or high end of a two-level
/// factor, or None for other values.
fn sign_of(p: &Project, f: usize, c: Option<Coded>) -> Option<i8> {
    match (&p.factors[f].kind, c?) {
        (FactorKind::Categorical { levels }, Coded::Level(l)) if levels.len() == 2 => Some(if l == 1 { 1 } else { -1 }),
        (FactorKind::Continuous { .. } | FactorKind::Discrete { .. }, Coded::Num(x)) => {
            if (x - 1.0).abs() < 1e-9 {
                Some(1)
            } else if (x + 1.0).abs() < 1e-9 {
                Some(-1)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Coded value of a factor at sign `s`.
fn at_sign(p: &Project, f: usize, s: i8) -> Coded {
    match p.factors[f].kind {
        FactorKind::Categorical { .. } => Coded::Level(if s > 0 { 1 } else { 0 }),
        _ => Coded::Num(s as f64),
    }
}

/// A regular two-level fraction found in a set of runs: the fraction, the
/// project factor of each of its columns (base factors first), and the
/// indices of the runs that are points of the fraction.
pub struct Found {
    pub frac: Fraction,
    pub factors: Vec<usize>,
    pub rows: Vec<usize>,
}

/// Finds the regular two-level fraction formed by the runs where every
/// factor of `fs` is at its low or high end. None when such runs do not form
/// a regular fraction (for example a Plackett-Burman design of 12 runs), or
/// with more than [`MAX_FRACTION_FACTORS`] factors or fewer than 2.
pub fn find_fraction(p: &Project, points: &[Vec<Option<Coded>>], fs: &[usize]) -> Option<Found> {
    let k = fs.len();
    if !(2..=MAX_FRACTION_FACTORS).contains(&k) {
        return None;
    }
    let mut rows = Vec::new();
    let mut distinct: Vec<Vec<i8>> = Vec::new();
    for (i, pt) in points.iter().enumerate() {
        let s: Option<Vec<i8>> = fs.iter().map(|&f| sign_of(p, f, pt[f])).collect();
        if let Some(s) = s {
            rows.push(i);
            if !distinct.contains(&s) {
                distinct.push(s);
            }
        }
    }
    let n = distinct.len();
    if n < 2 || !n.is_power_of_two() {
        return None;
    }
    let m = n.trailing_zeros() as usize;
    // Base factors: columns whose projection is a full factorial.
    let mut base: Vec<usize> = Vec::new();
    for j in 0..k {
        if base.len() == m {
            break;
        }
        let mut cols = base.clone();
        cols.push(j);
        let mut seen = std::collections::HashSet::new();
        for s in &distinct {
            seen.insert(cols.iter().map(|&c| s[c]).collect::<Vec<i8>>());
        }
        if seen.len() == 1 << cols.len() {
            base = cols;
        }
    }
    if base.len() != m {
        return None;
    }
    // Every other column is +/- a product of base columns.
    let others: Vec<usize> = (0..k).filter(|j| !base.contains(j)).collect();
    let mut gens = Vec::new();
    for &g in &others {
        let mut found = None;
        'mask: for mask in 1u64..(1u64 << m) {
            let mut sign = 0i8;
            for s in &distinct {
                let prod: i8 = (0..m).filter(|b| (mask >> b) & 1 == 1).map(|b| s[base[b]]).product();
                let r = prod * s[g];
                if sign == 0 {
                    sign = r;
                } else if r != sign {
                    continue 'mask;
                }
            }
            found = Some((mask, sign < 0));
            break;
        }
        gens.push(found?);
    }
    let mut factors: Vec<usize> = base.iter().map(|&j| fs[j]).collect();
    factors.extend(others.iter().map(|&j| fs[j]));
    Some(Found { frac: Fraction::new(k, gens), factors, rows })
}

/// Defining words (mask over fraction columns, sign) of a fraction with
/// generators `gens`, all 2^p - 1 of them.
fn all_words(base: usize, gens: &[(u64, bool)]) -> Vec<(u64, bool, u64)> {
    let g: Vec<(u64, bool)> = gens.iter().enumerate().map(|(j, &(m, s))| (m | (1u64 << (base + j)), s)).collect();
    (1u64..(1u64 << g.len()))
        .map(|sel| {
            let mut w = 0u64;
            let mut neg = false;
            for (j, &(m, s)) in g.iter().enumerate() {
                if (sel >> j) & 1 == 1 {
                    w ^= m;
                    neg ^= s;
                }
            }
            (w, neg, sel)
        })
        .collect()
}

/// Word-length pattern (counts by length) of the words with even overlap
/// with `flip`: the defining relation of the union of a fraction and the
/// fraction with the signs of the generators in `flip` changed.
fn union_pattern(words: &[(u64, bool, u64)], k: usize, flip: u64) -> Vec<usize> {
    let mut wlp = vec![0usize; k + 1];
    for &(w, _, sel) in words {
        if (sel & flip).count_ones().is_multiple_of(2) {
            wlp[w.count_ones() as usize] += 1;
        }
    }
    wlp
}

fn resolution_of(wlp: &[usize]) -> usize {
    wlp.iter().position(|&c| c > 0).unwrap_or(usize::MAX)
}

/// Generator flips of the classical fold-overs: all factors (the generators
/// of odd word length change sign) or one factor (the generators whose word
/// contains it).
fn fold_flip(found: &Found, column: Option<usize>) -> u64 {
    let base = found.frac.base;
    let mut flip = 0u64;
    for (j, &(m, _)) in found.frac.gens.iter().enumerate() {
        let word = m | (1u64 << (base + j));
        let change = match column {
            None => word.count_ones() % 2 == 1,
            Some(c) => (word >> c) & 1 == 1,
        };
        if change {
            flip |= 1 << j;
        }
    }
    flip
}

/// Notes on the combined design (existing and new runs) when it is a
/// regular fraction: resolution and alias structure.
fn combined_notes(p: &Project, existing: &[Vec<Option<Coded>>], new: &[GenRun], notes: &mut Vec<String>) {
    let fs = designed_non_mixture(p);
    let mut all = existing.to_vec();
    all.extend(new.iter().map(|r| r.coded.clone()));
    match find_fraction(p, &all, &fs) {
        Some(f) if f.frac.gens.is_empty() => notes.push(format!("Together with the existing runs: full 2^{} factorial.", f.frac.k)),
        Some(f) => {
            notes.push(format!(
                "Together with the existing runs: 2^({}-{}) fraction, {} runs, resolution {}.",
                f.frac.k,
                f.frac.gens.len(),
                f.frac.runs(),
                roman(f.frac.resolution)
            ));
            let syms: Vec<String> = f.factors.iter().map(|&i| p.factors[i].symbol.clone()).collect();
            let chains = alias_chains(&f.frac, &syms);
            if !chains.is_empty() {
                notes.push("Alias structure (up to three-factor interactions):".into());
                notes.extend(chains.iter().take(60).map(|c| format!("  {c}")));
            }
        }
        None => {}
    }
}

/// Block value of the existing runs: the number of levels of the block
/// factor, or 1 without one.
fn existing_blocks(p: &Project) -> usize {
    p.factors.iter().find(|f| f.role == Role::Block).map(|f| f.level_count().max(1)).unwrap_or(1)
}

/// Sets the blocks of the new runs: one new block (`block`), or none, where a
/// block factor puts the runs into its last level.
fn finish(p: &Project, mut runs: Vec<GenRun>, mut notes: Vec<String>, block: bool, model: Vec<Term>) -> Generated {
    let model = without_blocks(p, model);
    if block {
        let b = existing_blocks(p) + 1;
        notes.push(format!(
            "The new runs form block {b}{}.",
            if p.factors.iter().any(|f| f.role == Role::Block) { "" } else { "; the existing runs become block 1" }
        ));
        for r in &mut runs {
            r.block = 0;
        }
    } else if let Some(bf) = p.factors.iter().position(|f| f.role == Role::Block) {
        let last = p.factors[bf].level_count().saturating_sub(1);
        for r in &mut runs {
            r.coded[bf] = Some(Coded::Level(last));
        }
        notes.push(format!("The new runs are in the last existing block ({}).", p.factors[bf].cat_levels().get(last).cloned().unwrap_or_default()));
    }
    Generated { runs, notes, blocks: 1, model, keeps_existing: true, new_blocks: usize::from(block), ..Default::default() }
}

/// The model without terms with a block factor: the new block is not yet a
/// level of the block factor, so the preview cannot be evaluated with it.
fn without_blocks(p: &Project, mut model: Vec<Term>) -> Vec<Term> {
    model.retain(|t| !t.factors().any(|f| p.factors[f].role == Role::Block));
    model
}

fn no_runs() -> String {
    "there are no runs to augment; apply a design or add runs first".into()
}

/// Fold-over: the mirror image of the existing runs, for all two-level
/// factors (`factor` = `all`) or for one factor (its id).
pub fn foldover(p: &Project, o: &Opts) -> Result<Generated, String> {
    let existing = existing_points(p);
    if existing.is_empty() {
        return Err(no_runs());
    }
    let fs = designed_non_mixture(p);
    let which = o.str("factor", "all");
    let folded: Vec<usize> = if which == "all" {
        fs.iter().cloned().filter(|&f| !matches!(&p.factors[f].kind, FactorKind::Categorical { levels } if levels.len() != 2)).collect()
    } else {
        let id: u64 = which.trim().parse().map_err(|_| format!("unknown factor '{which}'"))?;
        let f = p.factor_index(id).filter(|f| fs.contains(f)).ok_or_else(|| format!("factor {which} is not a controlled or noise factor of the design"))?;
        if matches!(&p.factors[f].kind, FactorKind::Categorical { levels } if levels.len() != 2) {
            return Err(format!("{} has more than 2 levels and cannot be folded over", p.factors[f].name));
        }
        vec![f]
    };
    if folded.is_empty() {
        return Err("no factor can be folded over: fold-over needs numeric or two-level categorical factors".into());
    }
    let nf = p.factors.len();
    let mut runs = Vec::new();
    let mut own_mirror = 0;
    let mut repeated = 0;
    for pt in &existing {
        let mut r = GenRun::new(nf, "foldover");
        for &f in &fs {
            r.coded[f] = pt[f];
        }
        for &f in &folded {
            r.coded[f] = match (r.coded[f], &p.factors[f].kind) {
                (Some(Coded::Level(l)), FactorKind::Categorical { .. }) => Some(Coded::Level(1 - l.min(1))),
                (Some(Coded::Num(x)), _) => Some(Coded::Num(-x)),
                (c, _) => c,
            };
        }
        let mut one = [r];
        snap_discrete(p, &mut one);
        let [r] = one;
        if fs.iter().all(|&f| r.coded[f] == pt[f]) {
            own_mirror += 1;
            continue;
        }
        if existing.iter().any(|e| fs.iter().all(|&f| e[f] == r.coded[f])) {
            repeated += 1;
        }
        runs.push(r);
    }
    if runs.is_empty() || repeated == runs.len() {
        return Err(if which == "all" {
            "the mirror image repeats the existing runs (as for a resolution IV fraction or a full factorial) and adds no information; fold over a single factor or add a complementary fraction".into()
        } else {
            "the mirror image repeats the existing runs and adds no information".into()
        });
    }
    let what = if which == "all" { "all factors".to_string() } else { p.factors[folded[0]].name.clone() };
    let mut notes = vec![format!("Fold-over on {what}: the mirror image of the {} existing runs.", existing.len())];
    if own_mirror > 0 {
        notes.push(format!("{own_mirror} runs (center points) are their own mirror image and are not repeated."));
    }
    if repeated > 0 {
        notes.push(format!("{repeated} of the new runs repeat existing runs."));
    }
    let skipped: Vec<&str> = fs.iter().filter(|f| !folded.contains(f)).map(|&f| p.factors[f].name.as_str()).collect();
    if which == "all" && !skipped.is_empty() {
        notes.push(format!("Factors with more than 2 levels keep their settings: {}.", skipped.join(", ")));
    }
    let cp = o.int("center_points", 0).max(0) as usize;
    runs.extend(center_runs(p, &fs, cp, nf));
    combined_notes(p, &existing, &runs, &mut notes);
    let model = preset_terms(p, Preset::Linear, false);
    Ok(finish(p, runs, notes, o.bool("block", true), model))
}

/// Complementary fraction: a fraction of the same size as the existing
/// regular fraction, with generator signs chosen so that the combined
/// design reaches the target resolution with minimum aberration.
pub fn complementary_fraction(p: &Project, o: &Opts) -> Result<Generated, String> {
    let existing = existing_points(p);
    if existing.is_empty() {
        return Err(no_runs());
    }
    let fs = designed_non_mixture(p);
    if let Some(&f) = fs.iter().find(|&&f| matches!(&p.factors[f].kind, FactorKind::Categorical { levels } if levels.len() != 2)) {
        return Err(format!("{} has more than 2 levels; a complementary fraction needs two-level factors", p.factors[f].name));
    }
    let found = find_fraction(p, &existing, &fs).ok_or("the existing runs are not a regular two-level fraction (as from the fractional factorial design)")?;
    let frac = &found.frac;
    let pg = frac.gens.len();
    if pg == 0 {
        return Err("the existing runs are a full factorial; there is no aliasing to resolve".into());
    }
    if pg > MAX_SEARCH_GENS {
        return Err(format!("the fraction has {pg} generators; complementary fractions are searched for up to {MAX_SEARCH_GENS}"));
    }
    let target: usize = match o.str("resolution", "best").as_str() {
        "best" => 0,
        t => t.parse().map_err(|_| format!("invalid resolution '{t}'"))?,
    };
    let words = all_words(frac.base, &frac.gens);
    let k = frac.k;
    let mut best: Option<(u64, Vec<usize>)> = None;
    for flip in 1u64..(1u64 << pg) {
        let wlp = union_pattern(&words, k, flip);
        // Higher resolution, then fewer short words (minimum aberration).
        let key = |w: &Vec<usize>| (std::cmp::Reverse(resolution_of(w)), w.clone());
        if best.as_ref().is_none_or(|(_, b)| key(&wlp) < key(b)) {
            best = Some((flip, wlp));
        }
    }
    let (flip, wlp) = best.expect("at least one generator");
    let res = resolution_of(&wlp);
    if target > 0 && res < target {
        return Err(format!(
            "one more fraction of {} runs reaches resolution {} at most, below {}; use an optimal design with Augment existing runs",
            frac.runs(),
            roman(res),
            roman(target)
        ));
    }
    let nf = p.factors.len();
    let m = frac.matrix()?;
    let mut runs = Vec::new();
    for row in &m {
        let mut r = GenRun::new(nf, "fraction");
        for (col, &f) in found.factors.iter().enumerate() {
            let mut s = row[col];
            if col >= frac.base && (flip >> (col - frac.base)) & 1 == 1 {
                s = -s;
            }
            r.coded[f] = Some(at_sign(p, f, s));
        }
        runs.push(r);
    }
    let syms: Vec<String> = found.factors.iter().map(|&i| p.factors[i].symbol.clone()).collect();
    let changed: Vec<String> = (0..pg).filter(|j| (flip >> j) & 1 == 1).map(|j| syms[frac.base + j].clone()).collect();
    let mut notes = vec![
        format!(
            "Existing runs: 2^({k}-{pg}) fraction, {} runs, resolution {}.",
            frac.runs(),
            roman(frac.resolution)
        ),
        format!("The new fraction changes the sign of the generators of {}.", changed.join(", ")),
    ];
    let cp = o.int("center_points", 0).max(0) as usize;
    runs.extend(center_runs(p, &fs, cp, nf));
    combined_notes(p, &existing, &runs, &mut notes);
    let model = preset_terms(p, if res >= 5 { Preset::Interactions } else { Preset::Linear }, false);
    Ok(finish(p, runs, notes, o.bool("block", true), model))
}

/// Axial and centre points that complete a two-level factorial in the
/// numeric factors into a central composite design.
pub fn axial(p: &Project, o: &Opts) -> Result<Generated, String> {
    let existing = existing_points(p);
    if existing.is_empty() {
        return Err(no_runs());
    }
    let fs = designed_non_mixture(p);
    let num: Vec<usize> = fs.iter().cloned().filter(|&f| p.factors[f].is_numeric()).collect();
    let cats: Vec<usize> = fs.iter().cloned().filter(|&f| p.factors[f].is_categorical()).collect();
    let k = num.len();
    if k < 2 {
        return Err("axial points need at least 2 numeric factors".into());
    }
    // Factorial points (every numeric factor at -1 or +1) and centre points of
    // the existing runs, and the categorical combinations of the factorial
    // points.
    let is_fact = |pt: &Vec<Option<Coded>>| num.iter().all(|&f| sign_of(p, f, pt[f]).is_some());
    let is_center = |pt: &Vec<Option<Coded>>| num.iter().all(|&f| matches!(pt[f], Some(Coded::Num(x)) if x.abs() < 1e-9));
    let n_fact = existing.iter().filter(|pt| is_fact(pt)).count();
    if n_fact == 0 {
        return Err("the existing runs have no factorial points (every numeric factor at its low or high end)".into());
    }
    let mut combos: Vec<Vec<Option<Coded>>> = Vec::new();
    for pt in existing.iter().filter(|pt| is_fact(pt)) {
        let c: Vec<Option<Coded>> = cats.iter().map(|&f| pt[f]).collect();
        if !combos.contains(&c) {
            combos.push(c);
        }
    }
    let nfact = n_fact as f64 / combos.len() as f64;
    let c_fact = existing.iter().filter(|pt| is_center(pt)).count() as f64 / combos.len() as f64;
    let n0 = o.int("center_points", 2).max(0) as usize;
    let block = o.bool("block", true);
    let kf = k as f64;
    let alpha_blocked = (nfact * (2.0 * kf + n0 as f64) / (2.0 * (nfact + c_fact))).sqrt();
    let alpha = match o.str("alpha", "rotatable").as_str() {
        "rotatable" => nfact.powf(0.25),
        "orthogonal" if block => alpha_blocked,
        "orthogonal" => {
            let t = 2.0 * kf + n0 as f64 + c_fact;
            (((nfact + t).sqrt() - nfact.sqrt()).powi(2) * nfact / 4.0).powf(0.25)
        }
        "face" => 1.0,
        "spherical" => kf.sqrt(),
        "practical" => kf.powf(0.25),
        other => return Err(format!("invalid axial distance '{other}'")),
    };
    let nf = p.factors.len();
    let mut runs = Vec::new();
    for combo in &combos {
        let set_cats = |r: &mut GenRun| {
            for (i, &f) in cats.iter().enumerate() {
                r.coded[f] = combo[i];
            }
        };
        for j in 0..k {
            for s in [-1.0, 1.0] {
                let mut r = GenRun::new(nf, "axial");
                for (jj, &f) in num.iter().enumerate() {
                    r.coded[f] = Some(Coded::Num(if jj == j { s * alpha } else { 0.0 }));
                }
                set_cats(&mut r);
                runs.push(r);
            }
        }
        for _ in 0..n0 {
            let mut r = GenRun::new(nf, "center");
            for &f in &num {
                r.coded[f] = Some(Coded::Num(0.0));
            }
            set_cats(&mut r);
            runs.push(r);
        }
    }
    // With constraints, an axial point outside the region moves inward
    // along its axis to the boundary (the largest feasible distance, by
    // bisection from the centre).
    let cc = crate::constraint::CodedConstraints::new(p);
    let mut moved = 0;
    if !cc.is_empty() {
        for r in runs.iter_mut().filter(|r| r.point_type == "axial") {
            if cc.feasible(&r.coded) {
                continue;
            }
            let Some(&f) = num.iter().find(|&&f| matches!(r.coded[f], Some(Coded::Num(x)) if x.abs() > 1e-12)) else { continue };
            let full = r.coded[f].map(|c| c.num()).unwrap_or(0.0);
            let at = |t: f64, r: &mut GenRun| r.coded[f] = Some(Coded::Num(t * full));
            at(0.0, r);
            if !cc.feasible(&r.coded) {
                at(1.0, r);
                continue;
            }
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..60 {
                let mid = 0.5 * (lo + hi);
                at(mid, r);
                if cc.feasible(&r.coded) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            at(lo, r);
            moved += 1;
        }
    }
    if snap_discrete(p, &mut runs)
        && runs.iter().any(|r| r.point_type == "axial" && existing.iter().any(|e| num.iter().all(|&f| e[f] == r.coded[f])))
    {
        return Err("with the discrete levels of this project, axial points coincide with factorial points; give the discrete factors at least 3 levels or use an optimal design with Augment existing runs".into());
    }
    let mut notes = vec![
        format!(
            "Axial and center points for a central composite design: {} axial and {n0} center points{}, added to {n_fact} factorial points.",
            2 * k,
            if combos.len() > 1 { format!(" per categorical combination ({} combinations)", combos.len()) } else { String::new() }
        ),
        format!("Axial distance α = {} (coded units).", crate::format::num(alpha, 4)),
    ];
    if alpha > 1.0 + 1e-9 {
        let outside: Vec<String> = num
            .iter()
            .filter(|&&f| matches!(p.factors[f].kind, FactorKind::Continuous { .. }))
            .map(|&f| {
                let (c, h) = p.factors[f].center_half();
                format!("{} {}…{}", p.factors[f].name, crate::format::num(c - alpha * h, 5), crate::format::num(c + alpha * h, 5))
            })
            .collect();
        if !outside.is_empty() {
            notes.push(format!("Axial points extend beyond the factor ranges: {}.", outside.join(", ")));
        }
    }
    if block && (alpha - alpha_blocked).abs() > 1e-9 {
        notes.push(format!(
            "The new block is not orthogonal to the quadratic terms with this axial distance; α = {} (Orthogonal) would make it orthogonal.",
            crate::format::num(alpha_blocked, 4)
        ));
    }
    if c_fact == 0.0 {
        notes.push("The existing runs have no center points: a block effect and curvature cannot be told apart from the existing runs alone.".into());
    }
    if moved > 0 {
        notes.push(format!("{moved} axial points lay outside the constraints and were moved inward along their axis to the boundary of the region."));
    }
    Ok(finish(p, runs, notes, block, preset_terms(p, Preset::Quadratic, false)))
}

/// Copies of the existing runs, optionally each as a new block.
pub fn replicate(p: &Project, o: &Opts) -> Result<Generated, String> {
    let existing = existing_points(p);
    if existing.is_empty() {
        return Err(no_runs());
    }
    let fs = designed_non_mixture(p);
    let mix: Vec<usize> = super::designed(p).into_iter().filter(|&f| p.factors[f].is_mixture()).collect();
    let block_f = p.factors.iter().position(|f| f.role == Role::Block);
    let copies = o.int("copies", 1).max(1) as usize;
    let block = o.bool("block", false);
    let nf = p.factors.len();
    let mut runs = Vec::new();
    for c in 0..copies {
        for pt in &existing {
            let mut r = GenRun::new(nf, "replicate");
            for &f in fs.iter().chain(&mix) {
                r.coded[f] = pt[f];
            }
            if block {
                r.block = c;
            } else if let Some(bf) = block_f {
                r.coded[bf] = pt[bf];
            }
            runs.push(r);
        }
    }
    super::check_runs(Some(runs.len()), "these replicates")?;
    let mut notes = vec![format!("{copies} cop{} of the {} existing runs.", if copies == 1 { "y" } else { "ies" }, existing.len())];
    let model = p.design.as_ref().map(|d| crate::model::terms::from_specs(p, &d.model)).filter(|m| !m.is_empty()).unwrap_or_else(|| preset_terms(p, Preset::Linear, false));
    if block {
        let b0 = existing_blocks(p) + 1;
        notes.push(if copies == 1 {
            format!("The copy forms block {b0}.")
        } else {
            format!("Each copy forms a block: blocks {b0} to {}.", b0 + copies - 1)
        });
        if block_f.is_none() {
            notes.push("The existing runs become block 1.".into());
        }
    } else if block_f.is_some() {
        notes.push("The copies keep the blocks of the runs they copy.".into());
    }
    let model = if block { without_blocks(p, model) } else { model };
    Ok(Generated { runs, notes, blocks: if block { copies } else { 1 }, model, keeps_existing: true, new_blocks: if block { copies } else { 0 }, ..Default::default() })
}

/// A fold-over that separates significant effects from their aliases.
#[derive(Clone, Debug)]
pub struct FoldSuggestion {
    pub text: String,
    /// `foldover` options: `factor` is `all` or a factor id.
    pub factor: String,
}

/// Suggests the fold-over (of all factors or of one factor) that separates
/// the `significant` main effects and two-factor interactions (masks over
/// project factor indices) from the main effects and two-factor interactions
/// they are aliased with in the regular fraction of `points`. None when the
/// runs are not a fraction or no significant effect has such aliases.
pub fn suggest_foldover(p: &Project, points: &[Vec<Option<Coded>>], significant: &[Vec<usize>]) -> Option<FoldSuggestion> {
    let fs = designed_non_mixture(p);
    let found = find_fraction(p, points, &fs)?;
    let frac = &found.frac;
    if frac.gens.is_empty() || frac.gens.len() > MAX_SEARCH_GENS {
        return None;
    }
    let col_of = |f: usize| found.factors.iter().position(|&x| x == f);
    let words = all_words(frac.base, &frac.gens);
    let syms: Vec<String> = found.factors.iter().map(|&i| p.factors[i].symbol.clone()).collect();
    let name = |w: u64| -> String { (0..frac.k).filter(|b| (w >> b) & 1 == 1).map(|b| syms[b].clone()).collect::<Vec<_>>().join("*") };
    // Pairs to separate: (effect, alias, generator selection of the word).
    let mut links: Vec<(u64, u64, u64)> = Vec::new();
    for eff in significant {
        let Some(mask) = eff.iter().map(|&f| col_of(f).map(|c| 1u64 << c)).try_fold(0u64, |a, b| b.map(|b| a | b)) else { continue };
        if mask == 0 || mask.count_ones() > 2 {
            continue;
        }
        for &(w, _, sel) in &words {
            let a = mask ^ w;
            if a.count_ones() <= 2 {
                links.push((mask, a, sel));
            }
        }
    }
    if links.is_empty() {
        return None;
    }
    // Candidates: all factors, then each factor; the one separating the most
    // pairs, then with the highest resolution of the combined design.
    let mut cands: Vec<(String, u64)> = vec![("all".into(), fold_flip(&found, None))];
    for c in 0..frac.k {
        cands.push((p.factors[found.factors[c]].id.to_string(), fold_flip(&found, Some(c))));
    }
    let score = |flip: u64| {
        let sep = links.iter().filter(|l| (l.2 & flip).count_ones() % 2 == 1).count();
        let wlp = union_pattern(&words, frac.k, flip);
        (sep, resolution_of(&wlp))
    };
    let mut best: Option<((usize, usize), String, u64)> = None;
    for (factor, flip) in cands {
        let sc = score(flip);
        if best.as_ref().is_none_or(|b| sc > b.0) {
            best = Some((sc, factor, flip));
        }
    }
    let ((sep, _), factor, _) = best?;
    if sep == 0 {
        return None;
    }
    let mut pairs: Vec<String> = Vec::new();
    for (e, a, _) in &links {
        let s = format!("{} = {}", name(*e), name(*a));
        if !pairs.contains(&s) {
            pairs.push(s);
        }
    }
    let what = if factor == "all" {
        "all factors".to_string()
    } else {
        let f = found.factors.iter().find(|&&f| p.factors[f].id.to_string() == factor).copied().unwrap_or(0);
        p.factors[f].name.clone()
    };
    let rest = links.len() - sep;
    let text = format!(
        "Significant effects are aliased in this fraction ({}). A fold-over on {what} separates {}.",
        pairs.join(", "),
        if rest == 0 { "them".to_string() } else { format!("{sep} of the {} aliases", links.len()) }
    );
    Some(FoldSuggestion { text, factor })
}
