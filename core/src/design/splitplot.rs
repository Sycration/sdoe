//! Optimal split-plot designs: runs in whole plots of equal size, with the
//! hard-to-change factors constant within each whole plot, chosen by
//! coordinate exchange for the D or I criterion of the generalised least
//! squares information X' V^-1 X with V = I + eta Z Z' (eta: the ratio of the
//! whole-plot variance to the residual variance).

use super::optimal::{Criterion, Region, model_from_opts};
use super::{GenRun, Generated, Opts, designed};
use crate::linalg::{Mat, chol_logdet, cholesky, inverse_spd};
use crate::model::terms::ModelLayout;
use crate::project::{Coded, Project, Role};
use crate::rng::Rng;

/// Contribution of one whole plot to X' V^-1 X: X_w'X_w - c s s', with s the
/// sum of its rows and c = eta / (1 + m eta).
fn plot_info(rows: &[Vec<f64>], c: f64) -> Mat {
    let p = rows.first().map(|r| r.len()).unwrap_or(0);
    let mut g = Mat::zeros(p, p);
    let mut s = vec![0.0; p];
    for r in rows {
        for a in 0..p {
            s[a] += r[a];
            for b in 0..p {
                g[(a, b)] += r[a] * r[b];
            }
        }
    }
    for a in 0..p {
        for b in 0..p {
            g[(a, b)] -= c * s[a] * s[b];
        }
    }
    g
}

fn add(a: &Mat, b: &Mat, sign: f64) -> Mat {
    let mut m = a.clone();
    for (x, y) in m.data.iter_mut().zip(&b.data) {
        *x += sign * y;
    }
    m
}

/// Criterion to minimise: -log det M (D) or trace(W M^-1) (I); infinite
/// when M is singular.
fn criterion(m: &Mat, crit: Criterion, w: Option<&Mat>) -> f64 {
    let p = m.rows;
    let mut r = m.clone();
    for i in 0..p {
        r[(i, i)] += 1e-9;
    }
    match crit {
        Criterion::D => cholesky(&r).map(|l| -chol_logdet(&l)).unwrap_or(f64::INFINITY),
        _ => match (inverse_spd(&r), w) {
            (Some(mi), Some(w)) => w.matmul(&mi).trace(),
            (Some(mi), None) => mi.trace(),
            _ => f64::INFINITY,
        },
    }
}

pub fn generate(p: &Project, o: &Opts) -> Result<Generated, String> {
    let fs = designed(p);
    if fs.iter().any(|&f| p.factors[f].is_mixture()) {
        return Err("split-plot designs do not support mixture components; use an optimal design".into());
    }
    let hard: Vec<usize> = fs.iter().copied().filter(|&f| p.factors[f].hard_to_change).collect();
    let easy: Vec<usize> = fs.iter().copied().filter(|&f| !p.factors[f].hard_to_change).collect();
    if hard.is_empty() {
        return Err("no factor is hard to change: set Changes to Hard on the Setup page".into());
    }
    let crit = Criterion::parse(&o.str("criterion", "D"));
    let mut terms = model_from_opts(p, o)?;
    // Environmental, block and whole-plot factors are not set by the design.
    terms.retain(|t| !t.factors().any(|f| !p.factors[f].role.is_designed() || p.factors[f].role == Role::WholePlot));
    if terms.is_empty() {
        return Err("the model has no terms in controlled or noise factors".into());
    }
    let layout = ModelLayout::new(p, &terms);
    let pc = layout.ncols();
    let m = o.int("runs_per_plot", 4).max(1) as usize;
    let eta = o.float("ratio", 1.0);
    if !(eta >= 0.0 && eta.is_finite()) {
        return Err("the variance ratio must be 0 or more".into());
    }
    // Whole-plot columns: those of terms in hard-to-change factors only.
    let wp_cols = 1 + (0..layout.terms.len())
        .filter(|&ti| layout.terms[ti].factors().all(|f| hard.contains(&f)))
        .map(|ti| layout.term_columns(ti).len())
        .sum::<usize>();
    let mut nw = o.int("whole_plots", 0).max(0) as usize;
    if nw == 0 {
        nw = (wp_cols + 2).max((pc + 4).div_ceil(m));
    }
    let n = nw * m;
    super::check_runs(Some(n), "this split-plot design")?;
    if nw <= wp_cols - 1 || n < pc {
        return Err(format!(
            "{nw} whole plots of {m} runs cannot estimate the model: it needs more than {} whole plots (whole-plot coefficients) and at least {pc} runs",
            wp_cols - 1
        ));
    }
    let region = Region::new(p, &fs, 11);
    let c = eta / (1.0 + m as f64 * eta);
    let w = (crit != Criterion::D).then(|| match crit {
        Criterion::A => Mat::identity(pc),
        _ => region.exact_moment_matrix(&layout, &[]).unwrap_or_else(|| region.moment_matrix(&layout, &[], 4000, 0x5B17)),
    });
    let starts = o.int("starts", 10).clamp(1, 500) as usize;
    let mut rng = Rng::new(o.int("seed", 1).max(0) as u64);
    let nf = p.factors.len();
    let grid = |f: usize| &region.grid[f];
    let mut best: Option<(f64, Vec<Vec<Option<Coded>>>)> = None;
    for _ in 0..starts {
        if crate::cancel::cancelled() {
            return Err(crate::cancel::CANCELLED.into());
        }
        // A feasible random start: hard settings per whole plot, easy
        // settings per run.
        let mut pts: Vec<Vec<Option<Coded>>> = vec![vec![None; nf]; n];
        let mut ok = true;
        for wpi in 0..nw {
            let mut placed = false;
            for _ in 0..200 {
                let hv: Vec<Coded> = hard.iter().map(|&f| grid(f)[rng.below(grid(f).len())]).collect();
                let mut all = true;
                for i in wpi * m..(wpi + 1) * m {
                    let mut found = false;
                    for _ in 0..100 {
                        let mut pt = vec![None; nf];
                        for (k, &f) in hard.iter().enumerate() {
                            pt[f] = Some(hv[k]);
                        }
                        for &f in &easy {
                            pt[f] = Some(grid(f)[rng.below(grid(f).len())]);
                        }
                        if region.feasible(&pt) && layout.row(&pt).is_some() {
                            pts[i] = pt;
                            found = true;
                            break;
                        }
                    }
                    if !found {
                        all = false;
                        break;
                    }
                }
                if all {
                    placed = true;
                    break;
                }
            }
            if !placed {
                ok = false;
                break;
            }
        }
        if !ok {
            continue;
        }
        let row = |pt: &[Option<Coded>]| layout.row(pt).unwrap_or_else(|| vec![0.0; pc]);
        let mut rows: Vec<Vec<f64>> = pts.iter().map(|pt| row(pt)).collect();
        let mut blocks: Vec<Mat> = (0..nw).map(|wpi| plot_info(&rows[wpi * m..(wpi + 1) * m], c)).collect();
        let mut info = blocks.iter().fold(Mat::zeros(pc, pc), |acc, b| add(&acc, b, 1.0));
        let mut cur = criterion(&info, crit, w.as_ref());
        for _pass in 0..50 {
            let mut improved = false;
            // Hard-to-change factors move a whole plot at a time.
            for wpi in 0..nw {
                if crate::cancel::cancelled() {
                    return Err(crate::cancel::CANCELLED.into());
                }
                let range = wpi * m..(wpi + 1) * m;
                for &f in &hard {
                    let orig = pts[range.start][f];
                    let mut best_move: Option<(Coded, f64, Mat, Vec<Vec<f64>>)> = None;
                    for &cv in grid(f) {
                        if Some(cv) == orig {
                            continue;
                        }
                        let mut trial: Vec<Vec<Option<Coded>>> = pts[range.clone()].to_vec();
                        for pt in trial.iter_mut() {
                            pt[f] = Some(cv);
                        }
                        if !trial.iter().all(|pt| region.feasible(pt) && layout.row(pt).is_some()) {
                            continue;
                        }
                        let new_rows: Vec<Vec<f64>> = trial.iter().map(|pt| row(pt)).collect();
                        let nb = plot_info(&new_rows, c);
                        let ni = add(&add(&info, &blocks[wpi], -1.0), &nb, 1.0);
                        let v = criterion(&ni, crit, w.as_ref());
                        if v < cur - 1e-10 * cur.abs().max(1.0) && best_move.as_ref().is_none_or(|b| v < b.1) {
                            best_move = Some((cv, v, nb, new_rows));
                        }
                    }
                    if let Some((cv, v, nb, new_rows)) = best_move {
                        for (k, i) in range.clone().enumerate() {
                            pts[i][f] = Some(cv);
                            rows[i] = new_rows[k].clone();
                        }
                        info = add(&add(&info, &blocks[wpi], -1.0), &nb, 1.0);
                        blocks[wpi] = nb;
                        cur = v;
                        improved = true;
                    }
                }
            }
            // Easy factors move run by run.
            for i in 0..n {
                let wpi = i / m;
                let range = wpi * m..(wpi + 1) * m;
                for &f in &easy {
                    let orig = pts[i][f];
                    let mut best_move: Option<(Coded, f64, Mat, Vec<f64>)> = None;
                    for &cv in grid(f) {
                        if Some(cv) == orig {
                            continue;
                        }
                        pts[i][f] = Some(cv);
                        if !(region.feasible(&pts[i]) && layout.row(&pts[i]).is_some()) {
                            continue;
                        }
                        let nr = row(&pts[i]);
                        let mut plot_rows = rows[range.clone()].to_vec();
                        plot_rows[i - range.start] = nr.clone();
                        let nb = plot_info(&plot_rows, c);
                        let ni = add(&add(&info, &blocks[wpi], -1.0), &nb, 1.0);
                        let v = criterion(&ni, crit, w.as_ref());
                        if v < cur - 1e-10 * cur.abs().max(1.0) && best_move.as_ref().is_none_or(|b| v < b.1) {
                            best_move = Some((cv, v, nb, nr));
                        }
                    }
                    pts[i][f] = orig;
                    if let Some((cv, v, nb, nr)) = best_move {
                        pts[i][f] = Some(cv);
                        rows[i] = nr;
                        info = add(&add(&info, &blocks[wpi], -1.0), &nb, 1.0);
                        blocks[wpi] = nb;
                        cur = v;
                        improved = true;
                    }
                }
            }
            if !improved {
                break;
            }
        }
        if cur.is_finite() && best.as_ref().is_none_or(|b| cur < b.0) {
            best = Some((cur, pts));
        }
    }
    let (value, pts) = best.ok_or("no non-singular split-plot design was found; add whole plots or runs, or simplify the model")?;
    let mut runs = Vec::new();
    for (i, pt) in pts.into_iter().enumerate() {
        let mut r = GenRun::new(nf, "split-plot");
        for &f in &fs {
            r.coded[f] = pt[f];
        }
        r.whole_plot = Some(i / m);
        runs.push(r);
    }
    let names = |v: &[usize]| v.iter().map(|&f| p.factors[f].name.clone()).collect::<Vec<_>>().join(", ");
    let mut notes = vec![
        format!(
            "{}-optimal split-plot design: {nw} whole plots of {m} runs ({n} runs) for a model with {pc} coefficients, {} of them at the whole-plot level.",
            match crit {
                Criterion::D => "D",
                Criterion::I => "I",
                Criterion::A => "A",
            },
            wp_cols
        ),
        format!("Hard to change (constant within each whole plot): {}.", names(&hard)),
        format!("Variance ratio (whole plot / residual) assumed: {}.", crate::format::num(eta, 4)),
    ];
    if !easy.is_empty() {
        notes.push(format!("Easy to change (set run by run): {}.", names(&easy)));
    }
    if crit == Criterion::D {
        notes.push(format!("log det(X' V^-1 X) = {}.", crate::format::num(-value, 6)));
    }
    notes.push("Run the whole plots in random order and the runs of each whole plot in random order; the Whole plot factor records the grouping for the analysis.".into());
    Ok(Generated { runs, notes, blocks: 1, model: terms, ..Default::default() })
}
