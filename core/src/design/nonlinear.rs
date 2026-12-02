//! Locally D-optimal designs for a nonlinear model at guessed parameter
//! values: the runs maximise log det(Σ g g'), g the gradient of the model
//! with respect to the parameters at the guesses (the information matrix of
//! the linearised model; Chernoff 1953). Coordinate exchange over a grid of
//! each factor of the formula, from several random starts, then a
//! golden-section refinement of the continuous factors. Factors outside the
//! formula stay at the centre point.

use super::{GenRun, Generated, Opts, designed, level_grid};
use crate::linalg::{Mat, chol_logdet, cholesky};
use crate::model::nonlin::{Model, coding_of};
use crate::project::{Coded, FactorKind, Project};
use crate::rng::Rng;

/// Parameter values from text such as `a = 10, k = 0.3`.
pub fn parse_guesses(model: &Model, text: &str) -> Result<Vec<f64>, String> {
    let mut vals: Vec<Option<f64>> = vec![None; model.params.len()];
    for part in text.split([',', ';', '\n']).map(str::trim).filter(|s| !s.is_empty()) {
        let (name, v) = part.split_once('=').ok_or_else(|| format!("'{part}' is not name = value"))?;
        let name = name.trim();
        let k = model.params.iter().position(|q| q == name).ok_or_else(|| format!("'{name}' is not a parameter of the formula"))?;
        vals[k] = Some(v.trim().parse().map_err(|_| format!("the value of {name} is not a number"))?);
    }
    vals.iter().zip(&model.params).map(|(v, n)| v.ok_or_else(|| format!("give a guess for {n}"))).collect()
}

struct Space<'a> {
    model: &'a Model,
    theta: Vec<f64>,
    /// Factors of the formula: (factor index, a, b, continuous, grid).
    factors: Vec<(usize, f64, f64, bool, Vec<f64>)>,
    nf: usize,
}

impl Space<'_> {
    fn grad(&self, point: &[f64]) -> Vec<f64> {
        let mut x = vec![0.0; self.nf];
        for (k, &(fi, a, b, _, _)) in self.factors.iter().enumerate() {
            x[fi] = a + b * point[k];
        }
        self.model.eval(&x, &self.theta).1
    }

    fn logdet(&self, g: &[Vec<f64>]) -> f64 {
        let k = self.theta.len();
        let mut m = Mat::zeros(k, k);
        for gi in g {
            for a in 0..k {
                for b in 0..k {
                    m[(a, b)] += gi[a] * gi[b];
                }
            }
        }
        // A tiny ridge keeps nearly singular starts comparable.
        let scale = (0..k).map(|a| m[(a, a)]).fold(0.0, f64::max).max(1e-300);
        for a in 0..k {
            m[(a, a)] += 1e-12 * scale;
        }
        match cholesky(&m) {
            Some(l) if g.iter().all(|v| v.iter().all(|x| x.is_finite())) => chol_logdet(&l),
            _ => f64::NEG_INFINITY,
        }
    }
}

pub fn generate(p: &Project, o: &Opts) -> Result<Generated, String> {
    let formula = o.str("formula", "");
    if formula.trim().is_empty() {
        return Err("enter the nonlinear model formula, e.g. a * exp(-k * Time)".into());
    }
    let model = Model::parse(p, &formula)?;
    let theta = parse_guesses(&model, &o.str("guesses", ""))?;
    let k = theta.len();
    let n = match o.int("runs", 0) {
        0 => 2 * k,
        r => r.clamp(1, 1000) as usize,
    };
    if n < k {
        return Err(format!("{n} runs cannot estimate {k} parameters"));
    }
    let starts = o.int("starts", 20).clamp(1, 500) as usize;
    let mut rng = Rng::new(o.int("seed", 1).max(0) as u64);
    let mut factors = Vec::new();
    for &fi in &model.factors {
        let f = &p.factors[fi];
        if !f.role.is_designed() {
            return Err(format!("{} is not a controlled or noise factor", f.name));
        }
        let (a, b) = coding_of(p, fi);
        let cont = matches!(f.kind, FactorKind::Continuous { .. });
        let grid: Vec<f64> = level_grid(p, fi, 21).into_iter().filter_map(|c| if let Coded::Num(v) = c { Some(v) } else { None }).collect();
        factors.push((fi, a, b, cont, grid));
    }
    if factors.is_empty() {
        return Err("the formula has no factors".into());
    }
    let sp = Space { model: &model, theta: theta.clone(), factors, nf: p.factors.len() };
    let d = sp.factors.len();
    let mut best: Option<(Vec<Vec<f64>>, f64)> = None;
    for _ in 0..starts {
        if crate::cancel::cancelled() {
            return Err(crate::cancel::CANCELLED.into());
        }
        let mut pts: Vec<Vec<f64>> = (0..n).map(|_| sp.factors.iter().map(|f| f.4[rng.below(f.4.len())]).collect()).collect();
        let mut g: Vec<Vec<f64>> = pts.iter().map(|q| sp.grad(q)).collect();
        let mut cur = sp.logdet(&g);
        // Coordinate exchange on the grid, then golden-section refinement of
        // continuous coordinates, until a pass changes nothing.
        for pass in 0..60 {
            let mut improved = false;
            for i in 0..n {
                for j in 0..d {
                    let old = pts[i][j];
                    let mut best_v = old;
                    for &v in &sp.factors[j].4 {
                        if v == old {
                            continue;
                        }
                        pts[i][j] = v;
                        g[i] = sp.grad(&pts[i]);
                        let ld = sp.logdet(&g);
                        if ld > cur + 1e-12 * cur.abs().max(1.0) {
                            cur = ld;
                            best_v = v;
                        }
                    }
                    pts[i][j] = best_v;
                    g[i] = sp.grad(&pts[i]);
                    if sp.factors[j].3 && pass > 0 {
                        // Golden section on [-1, 1] around the grid optimum.
                        let f = |v: f64, pts: &mut Vec<Vec<f64>>, g: &mut Vec<Vec<f64>>| -> f64 {
                            pts[i][j] = v;
                            g[i] = sp.grad(&pts[i]);
                            sp.logdet(g)
                        };
                        let (mut lo, mut hi) = ((best_v - 0.1).max(-1.0), (best_v + 0.1).min(1.0));
                        let r = (5f64.sqrt() - 1.0) / 2.0;
                        let (mut c1, mut c2) = (hi - r * (hi - lo), lo + r * (hi - lo));
                        let (mut f1, mut f2) = (f(c1, &mut pts, &mut g), f(c2, &mut pts, &mut g));
                        for _ in 0..60 {
                            if f1 > f2 {
                                hi = c2;
                                c2 = c1;
                                f2 = f1;
                                c1 = hi - r * (hi - lo);
                                f1 = f(c1, &mut pts, &mut g);
                            } else {
                                lo = c1;
                                c1 = c2;
                                f1 = f2;
                                c2 = lo + r * (hi - lo);
                                f2 = f(c2, &mut pts, &mut g);
                            }
                            if hi - lo < 1e-10 {
                                break;
                            }
                        }
                        let (v, fv) = if f1 > f2 { (c1, f1) } else { (c2, f2) };
                        if fv > cur + 1e-12 * cur.abs().max(1.0) {
                            cur = fv;
                            best_v = v;
                        }
                        pts[i][j] = best_v;
                        g[i] = sp.grad(&pts[i]);
                    }
                    if best_v != old {
                        improved = true;
                    }
                }
            }
            if !improved && pass > 0 {
                break;
            }
        }
        if cur.is_finite() && best.as_ref().is_none_or(|b| cur > b.1 + 1e-10 * b.1.abs().max(1.0)) {
            best = Some((pts, cur));
        }
    }
    let (mut pts, _) = best.ok_or("no design with a nonsingular information matrix was found; check the guesses and the factor ranges")?;
    // Coordinates that the refinement left a rounding error apart become
    // one value (their mean).
    for j in 0..d {
        let mut vals: Vec<f64> = pts.iter().map(|q| q[j]).collect();
        vals.sort_by(f64::total_cmp);
        let mut groups: Vec<Vec<f64>> = Vec::new();
        for v in vals {
            match groups.last_mut() {
                Some(g) if v - g[0] < 1e-4 => g.push(v),
                _ => groups.push(vec![v]),
            }
        }
        for q in pts.iter_mut() {
            let g = groups.iter().find(|g| q[j] >= g[0] - 1e-12 && q[j] <= g[g.len() - 1] + 1e-12).unwrap();
            q[j] = g.iter().sum::<f64>() / g.len() as f64;
        }
    }
    let ld = sp.logdet(&pts.iter().map(|q| sp.grad(q)).collect::<Vec<_>>());
    let nf = p.factors.len();
    let centre = crate::analysis::center_point(p);
    let mut runs = Vec::with_capacity(n);
    for q in &pts {
        let mut r = GenRun::new(nf, "optimal");
        for &f in &designed(p) {
            r.coded[f] = centre[f];
        }
        for (j, &(fi, ..)) in sp.factors.iter().enumerate() {
            r.coded[fi] = Some(Coded::Num(q[j]));
        }
        runs.push(r);
    }
    // Distinct support points.
    let mut support: Vec<Vec<f64>> = Vec::new();
    for q in &pts {
        if !support.iter().any(|s| s.iter().zip(q).all(|(a, b)| (a - b).abs() < 1e-6)) {
            support.push(q.clone());
        }
    }
    let guesses: Vec<String> = model.params.iter().zip(&theta).map(|(nm, v)| format!("{nm} = {}", crate::format::num(*v, 6))).collect();
    let mut notes = vec![
        format!("Locally D-optimal design for {formula} at {}: {n} runs at {} distinct points; log det(J'J) = {}.", guesses.join(", "), support.len(), crate::format::fixed(ld, 4)),
        "The design is optimal for these guesses only: with other parameter values, other settings are best. Set the model on the Analysis page (Model, Nonlinear model) to fit the data.".into(),
    ];
    if designed(p).len() > sp.factors.len() {
        notes.push("Factors outside the formula stay at the centre point.".into());
    }
    Ok(Generated { runs, notes, blocks: 1, model: Vec::new(), ..Default::default() })
}
