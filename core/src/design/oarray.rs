//! Orthogonal arrays of strength 2 for any mix of level counts: every pair
//! of columns holds each combination of levels equally often.
//!
//! A factor with s = p1^e1 · p2^e2 · … levels takes, for each prime p, a
//! p^e-level part from an array over a field of p^E elements; the arrays of
//! the different primes are combined by their Kronecker product (every row
//! of one with every row of the other), which keeps strength 2. For each
//! prime the array is the Rao–Hamming array OA(q^m, (q^m − 1)/(q − 1), q, 2)
//! over GF(q), q = p^E with E the largest exponent: a p^e-level factor takes
//! e base-p digits of a column (digits of one column are independent, and
//! different columns are independent), and a spare column gives
//! (q − 1)/(p − 1) p-level columns (its nonzero GF(p)-linear functionals).
//! For two levels only, a Hadamard (Plackett–Burman) array is used when it
//! is smaller.

use super::screening::pb_matrix;
use super::{GenRun, Generated, Opts, designed_non_mixture, level_grid};
use crate::model::terms::{Preset, preset_terms};
use crate::project::{FactorKind, Project};

/// Prime factorisation as (prime, exponent) pairs.
fn factorise(mut n: usize) -> Vec<(usize, u32)> {
    let mut out = Vec::new();
    let mut d = 2;
    while d * d <= n {
        let mut e = 0;
        while n % d == 0 {
            n /= d;
            e += 1;
        }
        if e > 0 {
            out.push((d, e));
        }
        d += 1;
    }
    if n > 1 {
        out.push((n, 1));
    }
    out
}

/// The field GF(p^e): elements are numbers whose base-p digits are the
/// coefficients of a polynomial, reduced by an irreducible polynomial.
struct Field {
    p: usize,
    e: usize,
    /// Coefficients of the monic irreducible polynomial (low degree first,
    /// without the leading 1).
    modulus: Vec<usize>,
}

impl Field {
    fn new(p: usize, e: usize) -> Field {
        if e == 1 {
            return Field { p, e, modulus: vec![0] };
        }
        // The first monic polynomial of degree e without a monic factor of
        // degree 1 to e / 2.
        let q = p.pow(e as u32);
        let digits = |v: usize, n: usize| -> Vec<usize> { (0..n).map(|k| (v / p.pow(k as u32)) % p).collect() };
        for c in 0..q {
            let poly: Vec<usize> = digits(c, e).into_iter().chain(std::iter::once(1)).collect();
            let reducible = (1..=e / 2).any(|d| {
                (0..p.pow(d as u32)).any(|f| {
                    let fac: Vec<usize> = digits(f, d).into_iter().chain(std::iter::once(1)).collect();
                    poly_rem(&poly, &fac, p).iter().all(|&x| x == 0)
                })
            });
            if !reducible {
                return Field { p, e, modulus: poly[..e].to_vec() };
            }
        }
        unreachable!("an irreducible polynomial exists")
    }
    fn add(&self, a: usize, b: usize) -> usize {
        let (mut r, mut f, mut a, mut b) = (0, 1, a, b);
        for _ in 0..self.e {
            r += ((a % self.p + b % self.p) % self.p) * f;
            a /= self.p;
            b /= self.p;
            f *= self.p;
        }
        r
    }
    fn mul(&self, a: usize, b: usize) -> usize {
        let p = self.p;
        let da: Vec<usize> = (0..self.e).map(|k| (a / p.pow(k as u32)) % p).collect();
        let db: Vec<usize> = (0..self.e).map(|k| (b / p.pow(k as u32)) % p).collect();
        let mut prod = vec![0usize; 2 * self.e];
        for i in 0..self.e {
            for j in 0..self.e {
                prod[i + j] = (prod[i + j] + da[i] * db[j]) % p;
            }
        }
        // x^e = -(modulus) reduces the high powers.
        for k in (self.e..2 * self.e).rev() {
            let c = prod[k];
            if c == 0 {
                continue;
            }
            prod[k] = 0;
            for (j, &m) in self.modulus.iter().enumerate() {
                prod[k - self.e + j] = (prod[k - self.e + j] + (p - m % p) * c) % p;
            }
        }
        (0..self.e).rev().fold(0, |acc, k| acc * p + prod[k])
    }
}

/// Remainder of polynomial division over GF(p) (low degree first; the
/// divisor is monic).
fn poly_rem(a: &[usize], b: &[usize], p: usize) -> Vec<usize> {
    let mut r = a.to_vec();
    let db = b.len() - 1;
    while r.len() > db {
        let c = *r.last().unwrap() % p;
        let shift = r.len() - 1 - db;
        for (j, &bj) in b.iter().enumerate() {
            r[shift + j] = (r[shift + j] + (p - (bj * c) % p)) % p;
        }
        r.pop();
    }
    r
}

/// Columns of one prime.
struct PrimePart {
    p: usize,
    rows: Vec<Vec<usize>>,
}

/// The rows (one level per need, need = exponent of p in a factor's level
/// count): the smaller of the array over GF(p^E) and the array from
/// disjoint subspaces of GF(p)^m.
fn prime_part(p: usize, needs: &[u32]) -> PrimePart {
    let a = field_part(p, needs);
    match subspace_part(p, needs, a.rows.len()) {
        Some(b) if b.rows.len() < a.rows.len() => b,
        _ => a,
    }
}

/// Array of p^m rows (m as small as possible, p^m below `limit`): a factor
/// with p^e levels takes an e-dimensional subspace of GF(p)^m, and the
/// subspaces of different factors meet only in 0; the levels of a row x are
/// the digits x·b over a basis b of the subspace. Two factors then take a
/// linear map of full rank, so every pair of levels appears equally often.
/// The subspaces are found greedily, largest first, with a bounded search.
fn subspace_part(p: usize, needs: &[u32], limit: usize) -> Option<PrimePart> {
    let k = needs.len();
    let mut order: Vec<usize> = (0..k).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(needs[i]));
    let total_dims: u32 = needs.iter().sum();
    let m_min = (*needs.iter().max()?).max(1);
    for m in m_min..=total_dims.max(m_min) {
        let size = p.checked_pow(m)?;
        if size >= limit {
            return None;
        }
        let m = m as usize;
        // Vectors as numbers in base p; normalised: first nonzero digit 1.
        let digits = |v: usize| -> Vec<usize> { (0..m).map(|j| (v / p.pow(j as u32)) % p).collect() };
        let num = |d: &[usize]| -> usize { d.iter().rev().fold(0, |acc, &x| acc * p + x) };
        let lin = |a: usize, ca: usize, b: usize| -> usize {
            let (da, db) = (digits(a), digits(b));
            num(&da.iter().zip(&db).map(|(x, y)| (x * ca + y) % p).collect::<Vec<_>>())
        };
        let mut used = vec![false; size];
        used[0] = true;
        let mut bases: Vec<Vec<usize>> = vec![Vec::new(); k];
        let mut ok = true;
        for &i in &order {
            let e = needs[i] as usize;
            // Depth-first search for e basis vectors whose span holds only
            // unused vectors.
            let mut budget = 20_000usize;
            fn search(p: usize, size: usize, e: usize, basis: &mut Vec<usize>, span: &mut Vec<usize>, used: &[bool], budget: &mut usize, lin: &dyn Fn(usize, usize, usize) -> usize) -> bool {
                if basis.len() == e {
                    return true;
                }
                let start = basis.last().map_or(1, |&b| b + 1);
                for v in start..size {
                    if *budget == 0 {
                        return false;
                    }
                    *budget -= 1;
                    if used[v] || span.contains(&v) {
                        continue;
                    }
                    // New vectors: w + c v for w in the span, c = 1..p-1.
                    let mut add = Vec::with_capacity(span.len() * (p - 1) + p - 1);
                    let mut clash = false;
                    'outer: for c in 1..p {
                        for &w in std::iter::once(&0).chain(span.iter()) {
                            let x = lin(v, c, w);
                            if used[x] {
                                clash = true;
                                break 'outer;
                            }
                            add.push(x);
                        }
                    }
                    if clash {
                        continue;
                    }
                    let before = span.len();
                    span.extend(add);
                    basis.push(v);
                    if search(p, size, e, basis, span, used, budget, lin) {
                        return true;
                    }
                    basis.pop();
                    span.truncate(before);
                }
                false
            }
            let (mut basis, mut span) = (Vec::new(), Vec::new());
            if !search(p, size, e, &mut basis, &mut span, &used, &mut budget, &lin) {
                ok = false;
                break;
            }
            for x in span {
                used[x] = true;
            }
            bases[i] = basis;
        }
        if !ok {
            continue;
        }
        let rows = (0..size)
            .map(|x| {
                let dx = digits(x);
                bases.iter().map(|b| b.iter().rev().fold(0, |acc, &v| acc * p + digits(v).iter().zip(&dx).map(|(a, c)| a * c).sum::<usize>() % p)).collect()
            })
            .collect();
        return Some(PrimePart { p, rows });
    }
    None
}

/// The rows of the smallest Rao–Hamming array over GF(p^E) for the needs.
fn field_part(p: usize, needs: &[u32]) -> PrimePart {
    let e_max = *needs.iter().max().unwrap() as usize;
    let k = needs.len();
    // Hadamard arrays for two levels only.
    if p == 2 && e_max == 1 {
        let rh = (1..).find(|&m: &u32| (1usize << m) - 1 >= k).unwrap();
        let pb_n = (1..).map(|i| 4 * i).find(|&n| n > k && pb_matrix(n).is_some()).unwrap_or(usize::MAX);
        if pb_n < (1usize << rh) {
            let m = pb_matrix(pb_n).unwrap();
            let rows = m.iter().map(|r| r[..k].iter().map(|&v| if v > 0 { 1 } else { 0 }).collect()).collect();
            return PrimePart { p, rows };
        }
    }
    let field = Field::new(p, e_max);
    let q = p.pow(e_max as u32);
    // Factors in decreasing exponent, packed first-fit into the digits of
    // the columns; p-level factors left over take the functionals of
    // untouched columns.
    let mut order: Vec<usize> = (0..k).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(needs[i]));
    let functionals = (q - 1) / (p - 1);
    let fits = |ncols: usize| -> Option<Vec<(usize, Place)>> {
        let mut free = vec![e_max; ncols];
        let mut out = Vec::new();
        let mut spare_small: Vec<(usize, usize)> = Vec::new();
        for &i in &order {
            let e = needs[i] as usize;
            if e == 1 {
                // A whole untouched column offers several p-level columns.
                if let Some(slot) = spare_small.iter_mut().find(|s| s.1 < functionals) {
                    out.push((i, Place::Functional(slot.0, slot.1)));
                    slot.1 += 1;
                    continue;
                }
                if let Some(c) = (0..ncols).find(|&c| free[c] == e_max) {
                    free[c] = 0;
                    spare_small.push((c, 1));
                    out.push((i, Place::Functional(c, 0)));
                    continue;
                }
            }
            let c = (0..ncols).find(|&c| free[c] >= e && !spare_small.iter().any(|s| s.0 == c))?;
            out.push((i, Place::Digits(c, e_max - free[c], e)));
            free[c] -= e;
        }
        Some(out)
    };
    let (m, places) = (2u32..)
        .find_map(|m| {
            let ncols = (q.pow(m) - 1) / (q - 1);
            fits(ncols).map(|pl| (m, pl))
        })
        .unwrap();
    let total = q.pow(m);
    let base: Vec<Vec<usize>> = (0..total)
        .map(|i| {
            let mut v = vec![0; m as usize];
            let mut r = i;
            for kk in (0..m as usize).rev() {
                v[kk] = r % q;
                r /= q;
            }
            v
        })
        .collect();
    let ncols = (q.pow(m) - 1) / (q - 1);
    let cols: Vec<Vec<usize>> = base.iter().filter(|c| c.iter().find(|&&x| x != 0) == Some(&1)).take(ncols).cloned().collect();
    // GF(p)-linear functionals of a column value: nonzero digit vectors
    // with first nonzero digit 1.
    let digit_vecs: Vec<Vec<usize>> = (1..q)
        .map(|v| (0..e_max).map(|kk| (v / p.pow(kk as u32)) % p).collect::<Vec<_>>())
        .filter(|d| d.iter().find(|&&x| x != 0) == Some(&1))
        .collect();
    let mut rows = vec![vec![0usize; k]; total];
    for (r, u) in base.iter().enumerate() {
        let value = |c: usize| cols[c].iter().zip(u).fold(0, |acc, (&a, &x)| field.add(acc, field.mul(a, x)));
        for (i, place) in &places {
            rows[r][*i] = match *place {
                Place::Digits(c, from, e) => {
                    let v = value(c);
                    (from..from + e).rev().fold(0, |acc, kk| acc * p + (v / p.pow(kk as u32)) % p)
                }
                Place::Functional(c, f) => {
                    let v = value(c);
                    digit_vecs[f].iter().enumerate().map(|(kk, &w)| w * ((v / p.pow(kk as u32)) % p)).sum::<usize>() % p
                }
            };
        }
    }
    PrimePart { p, rows }
}

#[derive(Clone, Copy, Debug)]
enum Place {
    /// Column, first digit, number of digits.
    Digits(usize, usize, usize),
    /// Column, functional.
    Functional(usize, usize),
}

/// Is p a prime?
fn is_prime(p: usize) -> bool {
    p >= 2 && (2..p).take_while(|d| d * d <= p).all(|d| p % d != 0)
}

/// An orthogonal array of strength 2 for factors with the given level
/// counts: rows of levels (0-based), one column per factor.
pub fn array(levels: &[usize]) -> Result<Vec<Vec<usize>>, String> {
    best_array(levels, 0)
}

/// The smaller of the product construction and the difference-scheme
/// construction; `depth` limits the recursion of the latter.
fn best_array(levels: &[usize], depth: usize) -> Result<Vec<Vec<usize>>, String> {
    let product = product_array(levels);
    let block = if depth < 2 { scheme_array(levels, depth) } else { None };
    match (product, block) {
        (Ok(a), Some(b)) if b.len() < a.len() => Ok(b),
        (Err(_), Some(b)) => Ok(b),
        (a, _) => a,
    }
}

/// Difference scheme D(6, 6, 3) over Z3 (rows): the differences of any two
/// columns hold 0, 1 and 2 twice each. Found by search and checked by the
/// tests.
const D6: [[u8; 6]; 6] = [[0, 0, 0, 0, 0, 0], [0, 2, 1, 1, 2, 0], [0, 1, 2, 1, 0, 2], [0, 2, 2, 0, 1, 1], [0, 1, 0, 2, 2, 1], [0, 0, 1, 2, 1, 2]];

/// Difference scheme D(12, 12, 3) over Z3 (rows), as D6.
const D12: [[u8; 12]; 12] = [
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 2, 2, 1, 1, 2, 0, 0, 1, 2, 0],
    [0, 0, 2, 0, 2, 2, 1, 0, 2, 1, 1, 1],
    [0, 1, 1, 1, 2, 2, 0, 1, 2, 0, 2, 0],
    [0, 2, 0, 1, 1, 2, 1, 2, 0, 2, 1, 0],
    [0, 0, 2, 1, 0, 1, 0, 2, 1, 2, 2, 1],
    [0, 2, 2, 0, 1, 0, 1, 1, 1, 0, 2, 2],
    [0, 0, 1, 2, 2, 1, 1, 1, 0, 2, 0, 2],
    [0, 1, 1, 0, 1, 0, 2, 2, 2, 2, 0, 1],
    [0, 1, 0, 2, 2, 0, 0, 2, 1, 1, 1, 2],
    [0, 2, 1, 1, 0, 2, 2, 0, 1, 1, 0, 2],
    [0, 2, 0, 2, 0, 1, 2, 1, 2, 0, 1, 1],
];

/// Difference schemes D(r, r, 3) for r up to 108: D(3, 3, 3) (the
/// multiplication table of GF(3)), D6, D12 and their Kronecker sums
/// (entry D1[a][c] + D2[b][d] at row (a, b), column (c, d)), which are
/// difference schemes as well.
pub(crate) fn schemes() -> Vec<Vec<Vec<usize>>> {
    let d3: Vec<Vec<usize>> = (0..3).map(|a| (0..3).map(|b| a * b % 3).collect()).collect();
    let mut out: Vec<Vec<Vec<usize>>> = vec![d3.clone(), D6.iter().map(|r| r.iter().map(|&v| v as usize).collect()).collect(), D12.iter().map(|r| r.iter().map(|&v| v as usize).collect()).collect()];
    let kron = |x: &Vec<Vec<usize>>, y: &Vec<Vec<usize>>| -> Vec<Vec<usize>> {
        let (n, m) = (x.len(), y.len());
        (0..n * m).map(|i| (0..n * m).map(|j| (x[i / m][j / m] + y[i % m][j % m]) % 3).collect()).collect()
    };
    let mut k = 0;
    while k < out.len() {
        let next = kron(&out[k], &d3);
        if next.len() <= 108 && !out.iter().any(|d| d.len() == next.len()) {
            out.push(next);
        }
        k += 1;
    }
    out.sort_by_key(|d| d.len());
    out
}

/// Arrays of 3r runs from a difference scheme D(r, r, 3): each row of D
/// gives 3 runs (the row plus 0, 1 and 2), and its columns hold up to r
/// three-level factors. The other factors (and three-level factors beyond
/// r) take an array of r runs, or of a divisor of r repeated, whose run i
/// sets the block of row i. A three-level column then holds each level once
/// in every block, so it is balanced against every block column. This gives
/// L18 (2·3^7), both L36 (2^11 3^12, 2^3 3^13) and L54 (2·3^25).
fn scheme_array(levels: &[usize], depth: usize) -> Option<Vec<Vec<usize>>> {
    let threes: Vec<usize> = (0..levels.len()).filter(|&f| levels[f] == 3).collect();
    if threes.is_empty() {
        return None;
    }
    let mut best: Option<Vec<Vec<usize>>> = None;
    for d in schemes() {
        let r = d.len();
        if best.as_ref().is_some_and(|b| b.len() <= 3 * r) {
            break;
        }
        let in_d: Vec<usize> = threes.iter().copied().take(r).collect();
        let rest: Vec<usize> = (0..levels.len()).filter(|f| !in_d.contains(f)).collect();
        let block: Vec<Vec<usize>> = if rest.is_empty() {
            vec![Vec::new(); r]
        } else {
            let rest_levels: Vec<usize> = rest.iter().map(|&f| levels[f]).collect();
            let Ok(b) = best_array(&rest_levels, depth + 1) else { continue };
            if r % b.len() != 0 {
                continue;
            }
            (0..r).map(|i| b[i % b.len()].clone()).collect()
        };
        let mut rows = Vec::with_capacity(3 * r);
        for i in 0..r {
            for g in 0..3 {
                let mut row = vec![0usize; levels.len()];
                for (j, &f) in in_d.iter().enumerate() {
                    row[f] = (d[i][j] + g) % 3;
                }
                for (j, &f) in rest.iter().enumerate() {
                    row[f] = block[i][j];
                }
                rows.push(row);
            }
        }
        best = Some(rows);
    }
    best
}

/// Product construction: one array per prime, combined by the Kronecker
/// product.
fn product_array(levels: &[usize]) -> Result<Vec<Vec<usize>>, String> {
    if levels.iter().any(|&s| s < 2) {
        return Err("every factor needs at least 2 levels".into());
    }
    let facs: Vec<Vec<(usize, u32)>> = levels.iter().map(|&s| factorise(s)).collect();
    let mut primes: Vec<usize> = facs.iter().flatten().map(|&(p, _)| p).collect();
    primes.sort_unstable();
    primes.dedup();
    if primes.iter().any(|&p| !is_prime(p) || p > 13) {
        return Err("level counts must be products of the primes 2 to 13".into());
    }
    // One array per prime; each factor takes one column of each array of a
    // prime dividing its level count.
    let mut parts: Vec<(PrimePart, Vec<(usize, u32)>)> = Vec::new();
    for &p in &primes {
        let needs: Vec<(usize, u32)> = facs.iter().enumerate().filter_map(|(f, fs)| fs.iter().find(|x| x.0 == p).map(|x| (f, x.1))).collect();
        let exps: Vec<u32> = needs.iter().map(|x| x.1).collect();
        parts.push((prime_part(p, &exps), needs));
    }
    let n: usize = parts.iter().map(|(pp, _)| pp.rows.len()).product();
    if n > 100_000 {
        return Err(format!("the orthogonal array would have {n} runs; use fewer levels or an optimal design"));
    }
    let mut out = vec![vec![0usize; levels.len()]; n];
    let mut stride = 1;
    for (pp, needs) in &parts {
        let len = pp.rows.len();
        for (r, row) in out.iter_mut().enumerate() {
            let src = &pp.rows[(r / stride) % len];
            for (k, &(f, e)) in needs.iter().enumerate() {
                // Mixed radix: the level of factor f combines its prime parts.
                row[f] = row[f] * pp.p.pow(e) + src[k];
            }
        }
        stride *= len;
    }
    Ok(out)
}

/// True when every pair of columns holds each level combination equally
/// often (strength 2).
pub fn is_strength_2(rows: &[Vec<usize>], levels: &[usize]) -> bool {
    let n = rows.len();
    for a in 0..levels.len() {
        for b in (a + 1)..levels.len() {
            let cells = levels[a] * levels[b];
            if n % cells != 0 {
                return false;
            }
            let mut count = vec![0usize; cells];
            for r in rows {
                count[r[a] * levels[b] + r[b]] += 1;
            }
            if count.iter().any(|&c| c != n / cells) {
                return false;
            }
        }
    }
    true
}

pub fn generate(p: &Project, o: &Opts) -> Result<Generated, String> {
    let fs = designed_non_mixture(p);
    if fs.len() < 2 {
        return Err("an orthogonal array needs at least 2 factors".into());
    }
    let cont = o.int("levels", 2).clamp(2, 13) as usize;
    let grids: Vec<_> = fs.iter().map(|&f| level_grid(p, f, cont)).collect();
    let levels: Vec<usize> = grids.iter().map(Vec::len).collect();
    let rows = array(&levels)?;
    debug_assert!(is_strength_2(&rows, &levels));
    let reps = o.int("replicates", 1).clamp(1, 20) as usize;
    let mut runs = Vec::with_capacity(rows.len() * reps);
    for _ in 0..reps {
        for r in &rows {
            let mut g = GenRun::new(p.factors.len(), "array");
            for (k, &f) in fs.iter().enumerate() {
                g.coded[f] = Some(grids[k][r[k]]);
            }
            runs.push(g);
        }
    }
    let mut counts: Vec<(usize, usize)> = Vec::new();
    for &s in &levels {
        match counts.iter_mut().find(|c| c.0 == s) {
            Some(c) => c.1 += 1,
            None => counts.push((s, 1)),
        }
    }
    counts.sort_by_key(|c| std::cmp::Reverse(c.0));
    let sig = counts.iter().map(|(s, k)| format!("{s}^{k}")).collect::<Vec<_>>().join(" ");
    let mut notes = vec![format!(
        "Orthogonal array OA({}, {sig}, 2): every pair of factors holds each combination of their levels equally often{}.",
        rows.len(),
        if reps > 1 { format!(", in {reps} replicates") } else { String::new() }
    )];
    if fs.iter().any(|&f| matches!(p.factors[f].kind, FactorKind::Continuous { .. })) {
        notes.push(format!("Continuous factors take {cont} equally spaced levels."));
    }
    notes.push("Main effects are estimable and mutually orthogonal; interactions are partly aliased with main effects.".into());
    Ok(Generated { runs, notes, blocks: 1, model: preset_terms(p, Preset::Linear, false), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrays_have_strength_two() {
        for levels in [
            vec![2, 2, 2],
            vec![2; 11],
            vec![3; 4],
            vec![3; 13],
            vec![4, 2, 2, 2],
            vec![4, 4, 4, 4, 4],
            vec![8, 2, 2, 2, 2],
            vec![9, 3, 3, 3],
            vec![2, 3],
            vec![2, 2, 3, 3, 3],
            vec![6, 2, 3],
            vec![5, 5, 5, 5, 5, 5],
            vec![7, 7, 2],
            vec![4, 3, 2],
            vec![4, 2, 2, 2, 2],
            vec![4, 4, 2, 2, 2],
            vec![8, 4, 2, 2],
            vec![9, 3, 3, 3, 3],
            vec![4, 3, 3, 2, 2],
        ] {
            let rows = array(&levels).unwrap();
            assert!(is_strength_2(&rows, &levels), "{levels:?}: {} runs", rows.len());
        }
        // Sizes: 11 two-level factors in 12 runs (Hadamard), 13 three-level
        // in 27, 5 four-level in 16.
        assert_eq!(array(&[2; 11]).unwrap().len(), 12);
        assert_eq!(array(&[3; 13]).unwrap().len(), 27);
        assert_eq!(array(&[4; 5]).unwrap().len(), 16);
        assert_eq!(array(&[2, 2, 3, 3, 3]).unwrap().len(), 36);
        // Subspaces of GF(2)^m: a four-level factor with four two-level ones
        // in 8 runs (the GF(4) array has 16), and 4·3²·2² in 72.
        assert_eq!(array(&[4, 2, 2, 2, 2]).unwrap().len(), 8);
        assert_eq!(array(&[4, 3, 3, 2, 2]).unwrap().len(), 72);
        assert_eq!(array(&[8, 2, 2, 2, 2]).unwrap().len(), 16);
        // Difference schemes: L18, both L36 and L54, and 3^5 2^2 in 36.
        let mut l = vec![2];
        l.extend([3; 7]);
        assert_eq!(array(&l).unwrap().len(), 18);
        let mut l = vec![2; 11];
        l.extend([3; 12]);
        assert_eq!(array(&l).unwrap().len(), 36);
        let mut l = vec![2; 3];
        l.extend([3; 13]);
        assert_eq!(array(&l).unwrap().len(), 36);
        let mut l = vec![2];
        l.extend([3; 25]);
        assert_eq!(array(&l).unwrap().len(), 54);
        assert_eq!(array(&[3, 3, 3, 3, 3, 2, 2]).unwrap().len(), 36);
        for levels in [l, vec![3, 3, 3, 3, 3, 2, 2], vec![6, 3, 3, 3, 3, 3, 3], vec![4, 3, 3, 3, 3, 3, 3, 3]] {
            let rows = array(&levels).unwrap();
            assert!(is_strength_2(&rows, &levels), "{levels:?}: {} runs", rows.len());
        }
    }

    #[test]
    fn schemes_are_difference_schemes() {
        for d in schemes() {
            let r = d.len();
            for a in 0..r {
                for b in (a + 1)..r {
                    let mut count = [0usize; 3];
                    for row in &d {
                        count[(row[a] + 3 - row[b]) % 3] += 1;
                    }
                    assert_eq!(count, [r / 3; 3], "D({r}, {r}, 3), columns {a} and {b}");
                }
            }
        }
        assert_eq!(schemes().iter().map(|d| d.len()).collect::<Vec<_>>(), vec![3, 6, 9, 12, 18, 27, 36, 54, 81, 108]);
    }
}
