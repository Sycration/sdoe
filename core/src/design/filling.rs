//! Space-filling designs beyond the maximin Latin hypercube (`space`):
//! Sobol and Halton sequences, uniform designs (Latin hypercubes with the
//! smallest centred L2 discrepancy) and fast flexible filling designs
//! (cluster centres of a large sample of the region, which may be
//! constrained and hold categorical factors and mixture components).

use super::optimal::Region;
use super::{GenRun, Generated, Opts, designed, designed_non_mixture, level_grid};
use crate::model::terms::{Preset, preset_terms};
use crate::project::{Coded, FactorKind, Project};
use crate::rng::Rng;

const SOBOL_BITS: u32 = 32;

/// Direction numbers v_{d,j} (scaled to 32 bits) of the first `dims`
/// dimensions.
fn sobol_directions(dims: usize) -> Vec<[u64; SOBOL_BITS as usize]> {
    use super::sobol_table::{POLY, VINIT};
    let mut out = Vec::with_capacity(dims);
    for d in 0..dims {
        let mut m = [0u64; SOBOL_BITS as usize];
        if d == 0 {
            m.iter_mut().for_each(|x| *x = 1);
        } else {
            let poly = POLY[d] as u64;
            let s = (64 - poly.leading_zeros() - 1) as usize;
            for j in 0..s {
                m[j] = VINIT[d][j] as u64;
            }
            for j in s..SOBOL_BITS as usize {
                let mut v = m[j - s] ^ (m[j - s] << s);
                // The coefficient of x^(s - k) (the polynomial's bits hold
                // every coefficient, the leading and constant 1 included).
                for k in 1..s {
                    if (poly >> (s - k)) & 1 == 1 {
                        v ^= m[j - k] << k;
                    }
                }
                m[j] = v;
            }
        }
        let mut v = [0u64; SOBOL_BITS as usize];
        for j in 0..SOBOL_BITS as usize {
            v[j] = m[j] << (SOBOL_BITS as usize - 1 - j);
        }
        out.push(v);
    }
    out
}

/// The first `n` points (after `skip`) of the Sobol sequence in `dims`
/// dimensions (at most 40), in Gray-code order starting at 0, as scipy's
/// unscrambled `qmc.Sobol`.
pub fn sobol(n: usize, dims: usize, skip: usize) -> Result<Vec<Vec<f64>>, String> {
    if dims > super::sobol_table::POLY.len() {
        return Err(format!("the Sobol sequence takes at most {} factors", super::sobol_table::POLY.len()));
    }
    let v = sobol_directions(dims);
    let scale = (1u64 << SOBOL_BITS) as f64;
    let mut x = vec![0u64; dims];
    let mut out = Vec::with_capacity(n);
    for i in 0..(skip + n) {
        if i > 0 {
            // The rightmost zero bit of i - 1.
            let c = (!(i - 1)).trailing_zeros() as usize;
            for d in 0..dims {
                x[d] ^= v[d][c];
            }
        }
        if i >= skip {
            out.push(x.iter().map(|&b| b as f64 / scale).collect());
        }
    }
    Ok(out)
}

fn primes(k: usize) -> Vec<u64> {
    let mut out = Vec::new();
    let mut c = 2u64;
    while out.len() < k {
        if (2..c).take_while(|d| d * d <= c).all(|d| c % d != 0) {
            out.push(c);
        }
        c += 1;
    }
    out
}

/// Radical inverse of `i` in base `b`.
fn radical_inverse(mut i: u64, b: u64) -> f64 {
    let mut f = 1.0 / b as f64;
    let mut r = 0.0;
    while i > 0 {
        r += f * (i % b) as f64;
        i /= b;
        f /= b as f64;
    }
    r
}

/// The first `n` points (after `skip`) of the Halton sequence (bases 2, 3,
/// 5, …), starting at 0, as scipy's unscrambled `qmc.Halton`.
pub fn halton(n: usize, dims: usize, skip: usize) -> Vec<Vec<f64>> {
    let bases = primes(dims);
    (skip..skip + n).map(|i| bases.iter().map(|&b| radical_inverse(i as u64, b)).collect()).collect()
}

/// Squared centred L2 discrepancy of points in the unit cube (Hickernell),
/// as scipy's `qmc.discrepancy(method="CD")`.
pub fn centred_l2(x: &[Vec<f64>]) -> f64 {
    let n = x.len() as f64;
    let d = x.first().map_or(0, |r| r.len());
    let a: f64 = x.iter().map(|r| r.iter().map(|&u| 1.0 + 0.5 * (u - 0.5).abs() - 0.5 * (u - 0.5).powi(2)).product::<f64>()).sum();
    let mut b = 0.0;
    for ri in x {
        for rj in x {
            b += ri.iter().zip(rj).map(|(&u, &v)| 1.0 + 0.5 * (u - 0.5).abs() + 0.5 * (v - 0.5).abs() - 0.5 * (u - v).abs()).product::<f64>();
        }
    }
    (13.0f64 / 12.0).powi(d as i32) - 2.0 / n * a + b / (n * n)
}

/// Smallest distance between two points (Euclidean, in the unit cube).
pub fn min_distance(x: &[Vec<f64>]) -> f64 {
    let mut m = f64::INFINITY;
    for i in 0..x.len() {
        for j in 0..i {
            let d: f64 = x[i].iter().zip(&x[j]).map(|(a, b)| (a - b).powi(2)).sum();
            m = m.min(d);
        }
    }
    m.sqrt()
}

/// A Latin hypercube of n runs in `dims` columns (levels (j + 0.5) / n)
/// with a small centred L2 discrepancy: random column swaps, kept when they
/// lower the discrepancy, with threshold acceptance (a threshold that falls
/// to 0) to leave local minima.
pub fn uniform_lhs(n: usize, dims: usize, iterations: usize, rng: &mut Rng) -> Vec<Vec<f64>> {
    let mut x: Vec<Vec<f64>> = vec![vec![0.0; dims]; n];
    for k in 0..dims {
        let mut perm: Vec<usize> = (0..n).collect();
        rng.shuffle(&mut perm);
        for i in 0..n {
            x[i][k] = (perm[i] as f64 + 0.5) / n as f64;
        }
    }
    if n < 2 || dims == 0 {
        return x;
    }
    let f1 = |u: f64| 1.0 + 0.5 * (u - 0.5).abs() - 0.5 * (u - 0.5).powi(2);
    let g = |u: f64, v: f64| 1.0 + 0.5 * (u - 0.5).abs() + 0.5 * (v - 0.5).abs() - 0.5 * (u - v).abs();
    // a_i = prod_k f1(x_ik); G_ij = prod_k g(x_ik, x_jk); CD² = c - 2/n Σ a_i + 1/n² Σ G_ij.
    let mut a: Vec<f64> = x.iter().map(|r| r.iter().map(|&u| f1(u)).product()).collect();
    let mut gm = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..n {
            gm[i][j] = x[i].iter().zip(&x[j]).map(|(&u, &v)| g(u, v)).product();
        }
    }
    let nn = n as f64;
    let score = |a: &[f64], gm: &[Vec<f64>]| -> f64 { -2.0 / nn * a.iter().sum::<f64>() + gm.iter().flatten().sum::<f64>() / (nn * nn) };
    let mut cur = score(&a, &gm);
    let mut best = (cur, x.clone());
    let start_t = 0.002 * cur.abs().max(1e-6);
    for it in 0..iterations {
        let t = start_t * (1.0 - it as f64 / iterations as f64);
        let k = rng.below(dims);
        let p = rng.below(n);
        let mut q = rng.below(n - 1);
        if q >= p {
            q += 1;
        }
        let (xp, xq) = (x[p][k], x[q][k]);
        // Change of the score when x_pk and x_qk swap.
        let (ap, aq) = (a[p] / f1(xp) * f1(xq), a[q] / f1(xq) * f1(xp));
        let mut d = -2.0 / nn * (ap + aq - a[p] - a[q]);
        let mut newp = vec![0.0; n];
        let mut newq = vec![0.0; n];
        for j in 0..n {
            let xj = x[j][k];
            if j == p || j == q {
                continue;
            }
            newp[j] = gm[p][j] / g(xp, xj) * g(xq, xj);
            newq[j] = gm[q][j] / g(xq, xj) * g(xp, xj);
            d += 2.0 * (newp[j] - gm[p][j] + newq[j] - gm[q][j]) / (nn * nn);
        }
        let npp = gm[p][p] / g(xp, xp) * g(xq, xq);
        let nqq = gm[q][q] / g(xq, xq) * g(xp, xp);
        let npq = gm[p][q] / g(xp, xq) * g(xq, xp);
        d += (npp - gm[p][p] + nqq - gm[q][q] + 2.0 * (npq - gm[p][q])) / (nn * nn);
        if d < t {
            x[p][k] = xq;
            x[q][k] = xp;
            a[p] = ap;
            a[q] = aq;
            for j in 0..n {
                if j != p && j != q {
                    gm[p][j] = newp[j];
                    gm[j][p] = newp[j];
                    gm[q][j] = newq[j];
                    gm[j][q] = newq[j];
                }
            }
            gm[p][p] = npp;
            gm[q][q] = nqq;
            gm[p][q] = npq;
            gm[q][p] = npq;
            cur += d;
            if cur < best.0 {
                best = (cur, x.clone());
            }
        }
    }
    best.1
}

/// Coded value of factor `f` for a unit coordinate u: continuous factors
/// -1 + 2u, discrete and categorical factors the level floor(u L).
fn coded_of(p: &Project, f: usize, u: f64) -> Coded {
    match &p.factors[f].kind {
        FactorKind::Continuous { .. } => Coded::Num(-1.0 + 2.0 * u),
        _ => {
            let g = level_grid(p, f, 2);
            g[((u * g.len() as f64) as usize).min(g.len() - 1)]
        }
    }
}

fn runs_from_unit(p: &Project, fs: &[usize], pts: &[Vec<f64>], kind: &str) -> Vec<GenRun> {
    pts.iter()
        .map(|u| {
            let mut r = GenRun::new(p.factors.len(), kind);
            for (k, &f) in fs.iter().enumerate() {
                r.coded[f] = Some(coded_of(p, f, u[k]));
            }
            r
        })
        .collect()
}

fn quality_note(pts: &[Vec<f64>]) -> String {
    format!(
        "Centred L2 discrepancy (squared) {}, smallest distance between runs {} (unit cube).",
        crate::format::num(centred_l2(pts), 5),
        crate::format::num(min_distance(pts), 4)
    )
}

/// Sobol or Halton sequence design.
pub fn sequence(p: &Project, o: &Opts) -> Result<Generated, String> {
    let fs = designed_non_mixture(p);
    if fs.is_empty() {
        return Err("no controlled or noise factors".into());
    }
    let k = fs.len();
    let n = o.int("runs", 16).clamp(2, 100_000) as usize;
    let skip = o.int("skip", 0).clamp(0, 1_000_000) as usize;
    let kind = o.str("sequence", "sobol");
    let pts = match kind.as_str() {
        "halton" => halton(n, k, skip),
        _ => sobol(n, k, skip)?,
    };
    let name = if kind == "halton" { "Halton" } else { "Sobol" };
    let mut notes = vec![format!("{name} sequence: points {} to {} in {k} dimensions, unscrambled.", skip + 1, skip + n), quality_note(&pts)];
    if kind != "halton" && skip == 0 && !n.is_power_of_two() {
        notes.push("A Sobol sequence is best balanced for a power of 2 runs starting at the first point.".into());
    }
    if fs.iter().any(|&f| !matches!(p.factors[f].kind, FactorKind::Continuous { .. })) {
        notes.push("Discrete and categorical factors take the level of their interval of the unit coordinate.".into());
    }
    Ok(Generated { runs: runs_from_unit(p, &fs, &pts, "sequence"), notes, blocks: 1, model: preset_terms(p, Preset::Linear, false), ..Default::default() })
}

/// Uniform design: a Latin hypercube with a small centred L2 discrepancy.
pub fn uniform(p: &Project, o: &Opts) -> Result<Generated, String> {
    let fs = designed_non_mixture(p);
    if fs.is_empty() {
        return Err("no controlled or noise factors".into());
    }
    let k = fs.len();
    let n = o.int("runs", (10 * k) as i64).clamp(2, 2000) as usize;
    let iters = o.int("iterations", 20_000).clamp(0, 2_000_000) as usize;
    let mut rng = Rng::new(o.int("seed", 1).max(0) as u64);
    let pts = uniform_lhs(n, k, iters, &mut rng);
    let notes = vec![format!("Uniform design: Latin hypercube of {n} runs with a small centred L2 discrepancy ({iters} exchange steps)."), quality_note(&pts)];
    Ok(Generated { runs: runs_from_unit(p, &fs, &pts, "uniform"), notes, blocks: 1, model: preset_terms(p, Preset::Linear, false), ..Default::default() })
}

/// Fast flexible filling: the candidates of a large uniform sample of the
/// (possibly constrained) region are grouped into n clusters by k-means
/// (categorical factors count 1 per differing level; continuous and mixture
/// coordinates in coded units), and each cluster contributes its candidate
/// nearest to the cluster mean, so that every run lies in the region.
pub fn fast_flexible(p: &Project, o: &Opts) -> Result<Generated, String> {
    let fs = designed(p);
    if fs.is_empty() {
        return Err("no controlled or noise factors".into());
    }
    if fs.iter().any(|&f| p.factors[f].is_mixture()) {
        super::mixture::check_bounds(p)?;
    }
    let k = fs.len();
    let n = o.int("runs", (10 * k) as i64).clamp(2, 2000) as usize;
    let mut rng = Rng::new(o.int("seed", 1).max(0) as u64);
    let region = Region::new(p, &fs, 11);
    let m = (n * 100).clamp(5000, 40_000);
    let mut cands: Vec<Vec<Option<Coded>>> = Vec::with_capacity(m);
    let mut tries = 0;
    while cands.len() < m && tries < 20 * m {
        tries += 1;
        let pt = region.sample_point(&mut rng, &[]);
        if region.feasible(&pt) {
            cands.push(pt);
        }
    }
    if cands.len() < n {
        return Err("too few points of the region satisfy the constraints; relax the constraints".into());
    }
    // Coordinates: numeric factors as coded numbers, categorical ones as
    // level indices (distance 1 when they differ).
    let cat: Vec<bool> = fs.iter().map(|&f| p.factors[f].is_categorical()).collect();
    let coord = |pt: &Vec<Option<Coded>>| -> Vec<f64> {
        fs.iter()
            .map(|&f| match pt[f] {
                Some(Coded::Num(x)) => x,
                Some(Coded::Level(l)) => l as f64,
                None => 0.0,
            })
            .collect()
    };
    let xs: Vec<Vec<f64>> = cands.iter().map(coord).collect();
    let dist = |a: &[f64], b: &[f64]| -> f64 {
        a.iter().zip(b).enumerate().map(|(j, (u, v))| if cat[j] { if u == v { 0.0 } else { 1.0 } } else { (u - v).powi(2) }).sum()
    };
    // k-means++ start.
    let mut centres: Vec<Vec<f64>> = vec![xs[rng.below(xs.len())].clone()];
    let mut d2: Vec<f64> = xs.iter().map(|x| dist(x, &centres[0])).collect();
    while centres.len() < n {
        let total: f64 = d2.iter().sum();
        let mut r = rng.uniform() * total;
        let mut pick = xs.len() - 1;
        for (i, d) in d2.iter().enumerate() {
            r -= d;
            if r <= 0.0 {
                pick = i;
                break;
            }
        }
        centres.push(xs[pick].clone());
        for (i, x) in xs.iter().enumerate() {
            d2[i] = d2[i].min(dist(x, &centres[centres.len() - 1]));
        }
    }
    let mut assign = vec![0usize; xs.len()];
    for _ in 0..50 {
        if crate::cancel::cancelled() {
            return Err(crate::cancel::CANCELLED.into());
        }
        let mut moved = false;
        for (i, x) in xs.iter().enumerate() {
            let c = (0..n).min_by(|&a, &b| dist(x, &centres[a]).partial_cmp(&dist(x, &centres[b])).unwrap()).unwrap();
            if c != assign[i] {
                assign[i] = c;
                moved = true;
            }
        }
        // Means (modes for categorical coordinates).
        for (c, centre) in centres.iter_mut().enumerate() {
            let members: Vec<&Vec<f64>> = xs.iter().zip(&assign).filter(|(_, a)| **a == c).map(|(x, _)| x).collect();
            if members.is_empty() {
                continue;
            }
            for j in 0..k {
                centre[j] = if cat[j] {
                    let mut counts: Vec<(f64, usize)> = Vec::new();
                    for x in &members {
                        match counts.iter_mut().find(|(v, _)| *v == x[j]) {
                            Some(e) => e.1 += 1,
                            None => counts.push((x[j], 1)),
                        }
                    }
                    counts.iter().max_by_key(|e| e.1).unwrap().0
                } else {
                    members.iter().map(|x| x[j]).sum::<f64>() / members.len() as f64
                };
            }
        }
        if !moved {
            break;
        }
    }
    let mut runs = Vec::with_capacity(n);
    for (c, centre) in centres.iter().enumerate() {
        let best = (0..xs.len()).filter(|&i| assign[i] == c).min_by(|&a, &b| dist(&xs[a], centre).partial_cmp(&dist(&xs[b], centre)).unwrap());
        let Some(i) = best else { continue };
        let mut r = GenRun::new(p.factors.len(), "filling");
        for &f in &fs {
            r.coded[f] = cands[i][f];
        }
        runs.push(r);
    }
    let unit: Vec<Vec<f64>> = runs
        .iter()
        .map(|r| {
            fs.iter()
                .enumerate()
                .map(|(j, &f)| match r.coded[f] {
                    Some(Coded::Num(x)) if !cat[j] => (x + 1.0) / 2.0,
                    Some(Coded::Level(l)) => (l as f64 + 0.5) / p.factors[f].level_count().max(1) as f64,
                    Some(Coded::Num(x)) => (x + 1.0) / 2.0,
                    None => 0.5,
                })
                .collect()
        })
        .collect();
    let notes = vec![
        format!("Fast flexible filling design: {} clusters of {} points of the region (k-means); each run is the point nearest its cluster mean.", runs.len(), cands.len()),
        format!("Smallest distance between runs {} (unit cube).", crate::format::num(min_distance(&unit), 4)),
    ];
    Ok(Generated { runs, notes, blocks: 1, model: preset_terms(p, Preset::Linear, false), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequences() {
        let s = sobol(8, 3, 0).unwrap();
        assert_eq!(s[0], vec![0.0, 0.0, 0.0]);
        assert_eq!(s[1], vec![0.5, 0.5, 0.5]);
        assert_eq!(s[2], vec![0.75, 0.25, 0.25]);
        let h = halton(4, 2, 0);
        assert_eq!(h[3], vec![0.75, 1.0 / 9.0]);
        assert_eq!(primes(5), vec![2, 3, 5, 7, 11]);
    }

    #[test]
    fn uniform_design_lowers_the_discrepancy() {
        let mut rng = Rng::new(3);
        let start = uniform_lhs(20, 3, 0, &mut rng);
        let mut rng = Rng::new(3);
        let opt = uniform_lhs(20, 3, 20_000, &mut rng);
        assert!(centred_l2(&opt) < centred_l2(&start));
        // Still a Latin hypercube.
        for k in 0..3 {
            let mut v: Vec<f64> = opt.iter().map(|r| r[k]).collect();
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            for (i, x) in v.iter().enumerate() {
                assert!((x - (i as f64 + 0.5) / 20.0).abs() < 1e-12);
            }
        }
    }
}
