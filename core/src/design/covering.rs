//! Covering arrays for configuration and software testing: every
//! combination of levels of every t factors (strength t) appears in at least
//! one run, with far fewer runs than all combinations. Built by the IPOG
//! strategy (Lei, Kacker, Kuhn, Okun and Lawrence, 2007): all combinations of
//! the first t factors, then each further factor added by choosing its level
//! in the existing runs to cover as many new combinations as possible
//! (horizontal growth), and new runs for the combinations still missing
//! (vertical growth).

use super::{GenRun, Generated, Opts, designed_non_mixture, level_grid};
use crate::rng::Rng;
use crate::model::terms::{Preset, preset_terms};
use crate::project::{FactorKind, Project};
use std::collections::HashSet;

/// Combinations of `t` of the indices 0..n.
fn combinations(n: usize, t: usize) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    let mut c: Vec<usize> = (0..t).collect();
    if t > n {
        return out;
    }
    loop {
        out.push(c.clone());
        let mut i = t;
        while i > 0 && c[i - 1] == n - t + i - 1 {
            i -= 1;
        }
        if i == 0 {
            return out;
        }
        c[i - 1] += 1;
        for j in i..t {
            c[j] = c[j - 1] + 1;
        }
    }
}

/// A covering array of strength t for factors with the given level counts:
/// rows of levels (0-based). The construction runs `tries` times with
/// random tie-breaking (seeded, so the result is reproducible), drops runs
/// whose combinations other runs cover, and keeps the smallest array.
pub fn covering_array(levels: &[usize], t: usize) -> Vec<Vec<usize>> {
    let tries = if levels.len() <= 30 { 25 } else { 5 };
    let mut rng = Rng::new(20_070_601);
    let mut best: Option<Vec<Vec<usize>>> = None;
    for i in 0..tries {
        let rows = prune(construct(levels, t, if i == 0 { None } else { Some(&mut rng) }), levels, t);
        if best.as_ref().is_none_or(|b| rows.len() < b.len()) {
            best = Some(rows);
        }
    }
    best.unwrap_or_default()
}

/// Drops runs, last first, whose t-way combinations all appear in other
/// runs.
fn prune(mut rows: Vec<Vec<usize>>, levels: &[usize], t: usize) -> Vec<Vec<usize>> {
    let combos = combinations(levels.len(), t.min(levels.len()));
    let mut count: std::collections::HashMap<(usize, Vec<usize>), usize> = std::collections::HashMap::new();
    for r in &rows {
        for (ci, c) in combos.iter().enumerate() {
            *count.entry((ci, c.iter().map(|&g| r[g]).collect())).or_default() += 1;
        }
    }
    let mut i = rows.len();
    while i > 0 {
        i -= 1;
        let keys: Vec<(usize, Vec<usize>)> = combos.iter().enumerate().map(|(ci, c)| (ci, c.iter().map(|&g| rows[i][g]).collect())).collect();
        if keys.iter().all(|k| count[k] > 1) {
            for k in &keys {
                *count.get_mut(k).unwrap() -= 1;
            }
            rows.remove(i);
        }
    }
    rows
}

/// One IPOG construction; with `rng`, ties are broken at random.
fn construct(levels: &[usize], t: usize, mut rng: Option<&mut Rng>) -> Vec<Vec<usize>> {
    let k = levels.len();
    let t = t.clamp(1, k.max(1));
    // Factors in decreasing level count; the result is mapped back.
    let mut order: Vec<usize> = (0..k).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(levels[i]));
    let lv: Vec<usize> = order.iter().map(|&i| levels[i]).collect();
    // All combinations of the first t factors.
    let mut rows: Vec<Vec<Option<usize>>> = vec![vec![]];
    for &l in lv.iter().take(t) {
        let mut next = Vec::new();
        for r in &rows {
            for v in 0..l {
                let mut r2 = r.clone();
                r2.push(Some(v));
                next.push(r2);
            }
        }
        rows = next;
    }
    for r in rows.iter_mut() {
        r.resize(k, None);
    }
    for f in t..k {
        // The t-way combinations that involve factor f: t - 1 earlier
        // factors, their levels and a level of f.
        let combos = combinations(f, t - 1);
        let mut missing: HashSet<(usize, Vec<usize>)> = HashSet::new();
        for (ci, c) in combos.iter().enumerate() {
            let mut vals: Vec<Vec<usize>> = vec![vec![]];
            for &g in c.iter().chain(std::iter::once(&f)) {
                let mut next = Vec::new();
                for v in &vals {
                    for x in 0..lv[g] {
                        let mut v2 = v.clone();
                        v2.push(x);
                        next.push(v2);
                    }
                }
                vals = next;
            }
            for v in vals {
                missing.insert((ci, v));
            }
        }
        // The combinations a row would cover with level x of f.
        let covered = |row: &[Option<usize>], x: usize| -> Vec<(usize, Vec<usize>)> {
            combos
                .iter()
                .enumerate()
                .filter_map(|(ci, c)| {
                    let mut v: Vec<usize> = Vec::with_capacity(t);
                    for &g in c {
                        v.push(row[g]?);
                    }
                    v.push(x);
                    Some((ci, v))
                })
                .collect()
        };
        // Horizontal growth.
        for r in rows.iter_mut() {
            let gains: Vec<usize> = (0..lv[f]).map(|x| covered(r, x).iter().filter(|c| missing.contains(*c)).count()).collect();
            let top = *gains.iter().max().unwrap();
            let ties: Vec<usize> = (0..lv[f]).filter(|&x| gains[x] == top).collect();
            let best = match rng.as_deref_mut() {
                Some(g) => ties[g.below(ties.len())],
                None => ties[0],
            };
            for c in covered(r, best) {
                missing.remove(&c);
            }
            r[f] = Some(best);
        }
        // Vertical growth: each missing combination goes into a run whose
        // cells for its factors are free or equal, or into a new run.
        let mut todo: Vec<(usize, Vec<usize>)> = missing.into_iter().collect();
        todo.sort();
        if let Some(g) = rng.as_deref_mut() {
            g.shuffle(&mut todo);
        }
        let mut added: Vec<Vec<Option<usize>>> = Vec::new();
        for (ci, v) in todo {
            let cols: Vec<usize> = combos[ci].iter().copied().chain(std::iter::once(f)).collect();
            let already = rows.iter().chain(added.iter()).any(|r| cols.iter().zip(&v).all(|(&g, &x)| r[g] == Some(x)));
            if already {
                continue;
            }
            // Free cells of earlier runs first (don't-care cells), then the
            // new runs.
            match rows.iter_mut().chain(added.iter_mut()).find(|r| cols.iter().zip(&v).all(|(&g, &x)| r[g].is_none_or(|y| y == x))) {
                Some(r) => {
                    for (&g, &x) in cols.iter().zip(&v) {
                        r[g] = Some(x);
                    }
                }
                None => {
                    let mut r = vec![None; k];
                    for (&g, &x) in cols.iter().zip(&v) {
                        r[g] = Some(x);
                    }
                    added.push(r);
                }
            }
        }
        rows.extend(added);
    }
    // Free cells: level 0 (any level keeps the coverage).
    let mut out = vec![vec![0usize; k]; rows.len()];
    for (r, row) in rows.iter().enumerate() {
        for (j, &i) in order.iter().enumerate() {
            out[r][i] = row[j].unwrap_or(0);
        }
    }
    out
}

/// Number of t-way level combinations that the rows miss.
pub fn uncovered(rows: &[Vec<usize>], levels: &[usize], t: usize) -> usize {
    let mut miss = 0;
    for c in combinations(levels.len(), t) {
        let total: usize = c.iter().map(|&g| levels[g]).product();
        let seen: HashSet<Vec<usize>> = rows.iter().map(|r| c.iter().map(|&g| r[g]).collect()).collect();
        miss += total - seen.len();
    }
    miss
}

pub fn generate(p: &Project, o: &Opts) -> Result<Generated, String> {
    let fs = designed_non_mixture(p);
    if fs.len() < 2 {
        return Err("a covering array needs at least 2 factors".into());
    }
    let t = o.int("strength", 2).clamp(2, 6) as usize;
    if t > fs.len() {
        return Err(format!("strength {t} needs at least {t} factors"));
    }
    let cont = o.int("levels", 2).clamp(2, 10) as usize;
    let grids: Vec<_> = fs.iter().map(|&f| level_grid(p, f, cont)).collect();
    let levels: Vec<usize> = grids.iter().map(Vec::len).collect();
    let combos: f64 = combinations(levels.len(), t).iter().map(|c| c.iter().map(|&g| levels[g] as f64).product::<f64>()).sum();
    if combos > 2e6 {
        return Err(format!("{} combinations of strength {t} are too many; lower the strength or the number of levels", combos as u64));
    }
    let rows = covering_array(&levels, t);
    debug_assert_eq!(uncovered(&rows, &levels, t), 0);
    let mut runs = Vec::with_capacity(rows.len());
    for r in &rows {
        let mut g = GenRun::new(p.factors.len(), "covering");
        for (k, &f) in fs.iter().enumerate() {
            g.coded[f] = Some(grids[k][r[k]]);
        }
        runs.push(g);
    }
    let all: f64 = levels.iter().map(|&l| l as f64).product();
    let mut notes = vec![format!(
        "Covering array of strength {t}: each of the {} level combinations of {t} factors appears in at least one of the {} runs; the full factorial has {} runs.",
        combos as u64,
        rows.len(),
        crate::format::num(all, 6)
    )];
    if fs.iter().any(|&f| matches!(p.factors[f].kind, FactorKind::Continuous { .. })) {
        notes.push(format!("Continuous factors take {cont} equally spaced levels."));
    }
    notes.push("A covering array is for finding combinations that fail (configuration and software testing), not for estimating effects: it is not balanced.".into());
    if !p.constraints.is_empty() {
        notes.push("Runs that break the constraints are left out afterwards, and the combinations only they covered stay untested.".into());
    }
    Ok(Generated { runs, notes, blocks: 1, model: preset_terms(p, Preset::Linear, false), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage() {
        for (levels, t) in [(vec![2; 10], 2), (vec![3; 4], 2), (vec![4, 3, 3, 2, 2, 2], 2), (vec![2; 8], 3), (vec![3, 3, 3, 3, 2], 3), (vec![2; 6], 4)] {
            let rows = covering_array(&levels, t);
            assert_eq!(uncovered(&rows, &levels, t), 0, "{levels:?} t={t}");
            let all: usize = levels.iter().product();
            assert!(rows.len() < all, "{levels:?} t={t}: {} runs", rows.len());
        }
        // Ten binary factors pairwise in a handful of runs (6 is optimal).
        assert!(covering_array(&[2; 10], 2).len() <= 9);
        // Four ternary factors pairwise: 9 runs (an orthogonal array).
        assert!(covering_array(&[3; 4], 2).len() <= 11);
        assert_eq!(combinations(4, 2).len(), 6);
    }
}
