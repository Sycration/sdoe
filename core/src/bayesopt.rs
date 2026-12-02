//! Bayesian optimisation of one response: a Gaussian-process surrogate (the
//! response's stored Gaussian-process model, or one with Matérn 5/2
//! correlation over the factors of its model) and the expected improvement
//! over the best run so far, maximised over the decision space of the
//! Optimize page. Several runs at once are chosen one after another, each
//! added to the surrogate at its predicted mean ("kriging believer", with
//! the estimated parameters held).

use crate::analysis::{display_value, fit_response, model_for};
use crate::format::num;
use crate::linalg::Mat;
use crate::model::gp::{GpInfo, GpSpec, Kernel};
use crate::optimize::{Problem, RespModel, expected_improvement, spec_for};
use crate::project::{Coded, EnvSetting, FactorKind, Goal, Project, Role};
use crate::table::Table;
use serde_json::{Map, Value as Json, json};

pub fn propose(p: &Project, rid: u64, runs: usize, env_now: &[Option<Coded>], xi: f64) -> Result<Json, String> {
    let ri = p.response_index(rid).ok_or("unknown response")?;
    let r = &p.responses[ri];
    let maximize = match r.goal {
        Goal::Maximize => true,
        Goal::Minimize => false,
        _ => return Err(format!("set the goal of {} to Maximize or Minimize on the Responses sheet", r.name)),
    };
    // The surrogate.
    let stored = p.models.get(&rid).is_some_and(|m| m.gp.is_some());
    let mut with_nugget = false;
    let fit = if stored {
        fit_response(p, rid)?
    } else {
        let (terms, _) = model_for(p, rid);
        let mut factors: Vec<usize> = Vec::new();
        for t in &terms {
            for &(f, _) in &t.0 {
                if !factors.contains(&f) && p.factors[f].role.is_designed() && !matches!(p.factors[f].kind, FactorKind::Categorical { .. }) {
                    factors.push(f);
                }
            }
        }
        // Without a nugget first (the process interpolates the runs); with
        // one when the runs hold replicates or the fit fails.
        match crate::model::special::fit_gp(p, rid, &GpSpec { kernel: Kernel::Matern52, nugget: false }, &factors) {
            Ok(f) => f,
            Err(_) => {
                with_nugget = true;
                crate::model::special::fit_gp(p, rid, &GpSpec { kernel: Kernel::Matern52, nugget: true }, &factors)?
            }
        }
    };
    let g0 = fit.gp.as_ref().ok_or("the surrogate is not a Gaussian process")?.as_ref().clone();
    let y = fit.input.y_raw.clone();
    let observed_best = if maximize { y.iter().cloned().fold(f64::NEG_INFINITY, f64::max) } else { y.iter().cloned().fold(f64::INFINITY, f64::min) };
    // The decision space: the Optimize page settings, environmental
    // factors at their current values.
    let mut settings = p.optimize.clone();
    for (fi, f) in p.factors.iter().enumerate() {
        if f.role == Role::Environmental {
            if let Some(c) = env_now[fi] {
                settings.env.insert(f.id, EnvSetting { mode: "fixed".into(), value: Some(p.decode(fi, c)), mean: None, sd: None });
            }
        }
    }
    let spec = spec_for(p, ri, &fit);
    let prob = Problem::new(p, &settings, vec![RespModel { index: ri, fit, spec }])?;
    let coords = |g: &GpInfo, pt: &[Option<Coded>]| -> Option<Vec<f64>> { g.cols.iter().map(|&(_, fi)| pt[fi].map(|c| c.num())).collect() };
    let mut g = g0.clone();
    let mut best = observed_best;
    let mut chosen: Vec<(Vec<Option<Coded>>, f64, f64, f64)> = Vec::new();
    let mut stopped = false;
    // Expected improvements below this are rounding: the surrogate expects
    // no better run anywhere.
    let span = y.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - y.iter().cloned().fold(f64::INFINITY, f64::min);
    let negligible = 1e-6 * span.max(1e-300);
    let mut explore_from: Option<usize> = None;
    for k in 0..runs {
        // A point within 2 % of the correlation range (and 1e-3 coded) of a
        // run or an earlier proposal adds almost nothing, and the process
        // cannot resolve it: the correlation matrix becomes nearly singular
        // and rounding shows spurious improvement or uncertainty.
        let near = |g: &GpInfo, x: &[f64]| {
            (0..g.x.rows).any(|i| g.x.row(i).iter().zip(x).zip(&g.theta).all(|((a, b), t)| (a - b).abs() < (0.02 * t).max(1e-3)))
        };
        let f = |pt: &[Option<Coded>]| -> f64 {
            match coords(&g, pt) {
                Some(x) if near(&g, &x) => 0.0,
                Some(x) => {
                    let (mu, sd) = g.predict(&x);
                    expected_improvement(mu, sd, best, maximize, xi)
                }
                None => f64::NAN,
            }
        };
        let res = prob.maximize(&f, 2000, 8, 7 + k as u64);
        let (mut pt, mut ei) = res.into_iter().next().ok_or("no point of the region could be evaluated")?;
        if ei < negligible && k > 0 {
            // No improvement expected: the run goes where the surrogate is
            // least certain.
            let unc = |q: &[Option<Coded>]| -> f64 {
                match coords(&g, q) {
                    Some(x) if near(&g, &x) => 0.0,
                    Some(x) => g.predict(&x).1,
                    None => f64::NAN,
                }
            };
            if let Some((q, _)) = prob.maximize(&unc, 2000, 8, 7 + k as u64).into_iter().next() {
                let x = coords(&g, &q).ok_or("missing factor values")?;
                let (mu, sd) = g.predict(&x);
                pt = q;
                ei = expected_improvement(mu, sd, best, maximize, xi);
                explore_from.get_or_insert(k);
            }
        }
        let x = coords(&g, &pt).ok_or("missing factor values")?;
        let (mu, sd) = g.predict(&x);
        chosen.push((pt, mu, sd, ei));
        // Kriging believer: the run joins the data at its predicted mean,
        // which also counts as reached.
        best = if maximize { best.max(mu) } else { best.min(mu) };
        let n = g.x.rows;
        let mut xa = Mat::zeros(n + 1, g.x.cols);
        for i in 0..n {
            xa.row_mut(i).copy_from_slice(g.x.row(i));
        }
        xa.row_mut(n).copy_from_slice(&x);
        let mut ya: Vec<f64> = g.y.clone();
        ya.push(mu);
        // A proposal very close to a run makes the correlation matrix of an
        // interpolating process singular; the smallest nugget then keeps
        // the matrix invertible without changing the predictions visibly.
        let next = GpInfo::with_params(g.kernel, g.nugget, &xa, &ya, &g.theta, g.alpha, g.cols.clone(), g.lower.clone(), g.upper.clone())
            .or_else(|_| GpInfo::with_params(g.kernel, true, &xa, &ya, &g.theta, g.alpha.min(1.0 - 1e-8), g.cols.clone(), g.lower.clone(), g.upper.clone()));
        match next {
            Ok(next) => g = next,
            Err(_) => {
                stopped = true;
                break;
            }
        }
    }
    // Table of the proposed runs.
    let shown: Vec<usize> = (0..p.factors.len()).filter(|&fi| !matches!(p.factors[fi].role, Role::Block | Role::WholePlot)).collect();
    let mut cols: Vec<String> = vec!["#".into()];
    cols.extend(shown.iter().map(|&fi| format!("{}: {}", p.factors[fi].symbol, p.factors[fi].name)));
    cols.extend([format!("Predicted {}", r.name), "SD".into(), "Expected improvement".into()]);
    let cref: Vec<&str> = cols.iter().map(|s| s.as_str()).collect();
    let numeric: Vec<bool> = cref.iter().enumerate().map(|(i, _)| i == 0 || i > shown.len()).collect();
    let mut t = Table::new(&cref, &numeric);
    let conds = crate::condition::coded_conditions(p);
    let mut values = Vec::new();
    for (k, (pt, mu, sd, ei)) in chosen.iter().enumerate() {
        let mut pt = pt.clone();
        for (fi, f) in p.factors.iter().enumerate() {
            if f.role == Role::Environmental {
                pt[fi] = env_now[fi];
            }
        }
        crate::condition::blank_inactive(&conds, &mut pt);
        let mut row = vec![(k + 1).to_string()];
        let mut map = Map::new();
        for &fi in &shown {
            let txt = display_value(p, fi, pt[fi]);
            row.push(txt.clone());
            map.insert(p.factors[fi].id.to_string(), json!(txt));
        }
        row.extend([num(*mu, 5), num(*sd, 4), num(*ei, 4)]);
        t.push(row, &k.to_string(), "");
        values.push(Json::Object(map));
    }
    let mut notes = vec![format!(
        "Surrogate: {} ({} correlation) of {} runs; best {} so far {}{}.",
        if stored { "the stored Gaussian-process model" } else { "a Gaussian process fitted for the proposal" },
        g0.kernel.label(),
        y.len(),
        if maximize { "(largest)" } else { "(smallest)" },
        num(observed_best, 6),
        if xi > 0.0 { format!(", margin {}", num(xi, 4)) } else { String::new() }
    )];
    if let Some(k) = explore_from {
        notes.push(format!(
            "From run {} on, the expected improvement is negligible everywhere; those runs go where the surrogate is least certain.",
            k + 1
        ));
    }
    if with_nugget {
        notes.push("The runs repeat factor settings (or the process without a nugget could not be fitted), so the surrogate has a nugget.".into());
    }
    if stopped && chosen.len() < runs {
        notes.push(format!("Only {} of {} runs could be proposed: the next proposal coincides with an earlier run or proposal.", chosen.len(), runs));
    }
    if runs > 1 {
        notes.push("Each proposed run joins the surrogate at its predicted mean before the next is chosen, so that the runs spread out.".into());
    }
    if chosen.first().is_some_and(|c| c.3 < 1e-6 * (y.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - y.iter().cloned().fold(f64::INFINITY, f64::min)).max(1e-300)) {
        notes.push("The expected improvement is nearly 0 everywhere: the surrogate expects no better run in the region.".into());
    }
    Ok(json!({ "table": t, "values": values, "notes": notes }))
}
