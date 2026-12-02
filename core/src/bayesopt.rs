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
        crate::model::special::fit_gp(p, rid, &GpSpec { kernel: Kernel::Matern52, nugget: false }, &factors)?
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
    for k in 0..runs {
        let f = |pt: &[Option<Coded>]| -> f64 {
            match coords(&g, pt) {
                Some(x) => {
                    let (mu, sd) = g.predict(&x);
                    expected_improvement(mu, sd, best, maximize, xi)
                }
                None => f64::NAN,
            }
        };
        let res = prob.maximize(&f, 2000, 8, 7 + k as u64);
        let (pt, ei) = res.into_iter().next().ok_or("no point of the region could be evaluated")?;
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
        match GpInfo::with_params(g.kernel, g.nugget, &xa, &ya, &g.theta, g.alpha, g.cols.clone(), g.lower.clone(), g.upper.clone()) {
            Ok(next) => g = next,
            Err(_) => break,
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
    if runs > 1 {
        notes.push("Each proposed run joins the surrogate at its predicted mean before the next is chosen, so that the runs spread out.".into());
    }
    if chosen.first().is_some_and(|c| c.3 < 1e-6 * (y.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - y.iter().cloned().fold(f64::INFINITY, f64::min)).max(1e-300)) {
        notes.push("The expected improvement is nearly 0 everywhere: the surrogate expects no better run in the region.".into());
    }
    Ok(json!({ "table": t, "values": values, "notes": notes }))
}
