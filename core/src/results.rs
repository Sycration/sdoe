//! Analysis outputs: fit summaries, tables, canonical analysis and plots.

use crate::analysis::{center_point, display_value, model_for};
use crate::format::{self, num, pval};
use crate::model::effects;
use crate::model::fit::{Fit, fit, gather};
use crate::model::terms::{ColPart, Term, format_formula};
use crate::plot::*;
use crate::project::{Coded, FactorKind, Project, Role, RunStatus, Transform};
use crate::stats;
use crate::table::Table;
use serde_json::{Value as Json, json};

/// Limit of |externally studentized residual| for the outlier warning and
/// the dashed lines of the residual plots.
pub const OUTLIER_LIMIT: f64 = 3.5;

pub fn fit_for(p: &Project, rid: u64) -> Result<Fit, String> {
    crate::analysis::fit_response(p, rid)
}

pub fn coefficient_table(fit: &Fit) -> Table {
    if let Some(mx) = &fit.mixed {
        return mixed_coefficient_table(fit, mx);
    }
    // A GLM with a fixed dispersion, and a model with a variance model,
    // have z statistics and normal intervals.
    let z = fit.glm.as_ref().is_some_and(|g| !g.estimated) || fit.dispersion.is_some();
    let mut t = Table::new(
        &["Term", "Coefficient", "Std. error", if z { "z" } else { "t" }, "p", "95% CI low", "95% CI high", "VIF"],
        &[false, true, true, true, true, true, true, true],
    );
    let tq = if z {
        stats::normal_quantile(0.975)
    } else if fit.df_resid > 0.0 {
        stats::t_quantile(0.975, fit.df_resid)
    } else {
        f64::NAN
    };
    let layout = fit.layout();
    let mut seen_terms = std::collections::HashSet::new();
    for (ci, col) in layout.columns.iter().enumerate() {
        let tag = match col.term {
            Some(ti) if seen_terms.insert(ti) => layout.term_labels[ti].clone(),
            _ => String::new(),
        };
        if fit.aliased[ci] {
            t.push(vec![col.label.clone(), "aliased".into(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new()], &tag, "muted");
            continue;
        }
        let c = fit.coef[ci];
        let se = fit.se[ci];
        let p = fit.p[ci];
        let em = if col.term.is_none() {
            ""
        } else if p < 0.05 {
            "good"
        } else if p > 0.10 {
            "muted"
        } else {
            ""
        };
        t.push(
            vec![
                col.label.clone(),
                num(c, 6),
                num(se, 4),
                format::fixed(fit.t[ci], 3),
                pval(p),
                num(c - tq * se, 5),
                num(c + tq * se, 5),
                if col.term.is_some() { format::fixed(fit.vif[ci], 2) } else { String::new() },
            ],
            &tag,
            em,
        );
    }
    t
}

/// Wald chi-square tests: the model row, then the terms of `layout`.
fn wald_table(model_row: &crate::model::fit::AnovaRow, rows: &[crate::model::fit::AnovaRow], layout: &crate::model::terms::ModelLayout) -> Table {
    let mut t = Table::new(&["Source", "df", "Chi-square", "p"], &[false, true, true, true]);
    let row = |r: &crate::model::fit::AnovaRow| vec![r.source.clone(), num(r.df, 4), if r.f.is_nan() { String::new() } else { format::fixed(r.f, 3) }, pval(r.p)];
    t.push(row(model_row), "", "strong");
    for r in rows {
        let em = if r.p < 0.05 { "good" } else if r.p > 0.10 { "muted" } else { "" };
        let tag = r.term.map(|ti| layout.term_labels[ti].clone()).unwrap_or_default();
        t.push(row(r), &tag, em);
    }
    t
}

/// Coefficients of the variance model log σ² (z tests, normal intervals).
pub fn dispersion_coefficient_table(dm: &crate::model::fit::DispersionInfo) -> Table {
    let mut t = Table::new(&["Term", "Coefficient", "Std. error", "z", "p", "95% CI low", "95% CI high"], &[false, true, true, true, true, true, true]);
    let z = stats::normal_quantile(0.975);
    for (ci, col) in dm.layout.columns.iter().enumerate() {
        if dm.coef[ci].is_nan() {
            t.push(vec![col.label.clone(), "aliased".into(), String::new(), String::new(), String::new(), String::new(), String::new()], "", "muted");
            continue;
        }
        let em = if col.term.is_none() { "" } else if dm.p[ci] < 0.05 { "good" } else if dm.p[ci] > 0.10 { "muted" } else { "" };
        let (c, se) = (dm.coef[ci], dm.se[ci]);
        t.push(vec![col.label.clone(), num(c, 6), num(se, 4), format::fixed(dm.z[ci], 3), pval(dm.p[ci]), num(c - z * se, 5), num(c + z * se, 5)], "", em);
    }
    t
}

pub fn anova_table(fit: &Fit) -> Table {
    if fit.dispersion.is_some() {
        return wald_table(&fit.model_row, &fit.anova, fit.layout());
    }
    if fit.mixed.is_some() {
        return mixed_anova_table(fit);
    }
    if let Some(g) = &fit.glm {
        return deviance_table(fit, g);
    }
    let mut t = Table::new(&["Source", "Sum of squares", "df", "Mean square", "F", "p"], &[false, true, true, true, true, true]);
    let row = |r: &crate::model::fit::AnovaRow| {
        vec![
            r.source.clone(),
            // With no degrees of freedom the sum of squares is rounding noise.
            if r.df == 0.0 { "0".into() } else { num(r.ss, 6) },
            num(r.df, 4),
            num(r.ms, 6),
            // F is infinite when the denominator mean square is exactly 0.
            if r.f.is_nan() { String::new() } else { format::fixed(r.f, 3) },
            pval(r.p),
        ]
    };
    let m = &fit.model_row;
    t.push(row(m), "", "strong");
    let layout = fit.layout();
    for r in &fit.anova {
        let em = if r.p < 0.05 { "good" } else if r.p > 0.10 { "muted" } else { "" };
        let tag = r.term.map(|ti| layout.term_labels[ti].clone()).unwrap_or_default();
        t.push(row(r), &tag, em);
    }
    t.push(row(&fit.resid_row), "", "");
    if let Some((lof, pe)) = &fit.lack_of_fit {
        let em = if lof.p < 0.05 { "bad" } else { "" };
        t.push(row(lof), "", em);
        t.push(row(pe), "", "");
    }
    t.push(
        vec!["Total (corrected)".into(), num(fit.sst, 6), num(fit.n as f64 - 1.0, 4), String::new(), String::new(), String::new()],
        "",
        "strong",
    );
    t
}

/// Coefficients of a mixed model with the Satterthwaite df of each one.
fn mixed_coefficient_table(fit: &Fit, mx: &crate::model::fit::MixedInfo) -> Table {
    let mut t = Table::new(
        &["Term", "Coefficient", "Std. error", "df", "t", "p", "95% CI low", "95% CI high", "VIF"],
        &[false, true, true, true, true, true, true, true, true],
    );
    let layout = fit.layout();
    let mut seen_terms = std::collections::HashSet::new();
    for (ci, col) in layout.columns.iter().enumerate() {
        let tag = match col.term {
            Some(ti) if seen_terms.insert(ti) => layout.term_labels[ti].clone(),
            _ => String::new(),
        };
        if fit.aliased[ci] {
            let mut row = vec![col.label.clone(), "aliased".into()];
            row.extend((0..7).map(|_| String::new()));
            t.push(row, &tag, "muted");
            continue;
        }
        let (c, se, df, p) = (fit.coef[ci], fit.se[ci], mx.coef_df[ci], fit.p[ci]);
        let tq = if df > 0.0 { stats::t_quantile(0.975, df) } else { f64::NAN };
        let em = if col.term.is_none() {
            ""
        } else if p < 0.05 {
            "good"
        } else if p > 0.10 {
            "muted"
        } else {
            ""
        };
        t.push(
            vec![
                col.label.clone(),
                num(c, 6),
                num(se, 4),
                num(df, 4),
                format::fixed(fit.t[ci], 3),
                pval(p),
                num(c - tq * se, 5),
                num(c + tq * se, 5),
                if col.term.is_some() { format::fixed(fit.vif[ci], 2) } else { String::new() },
            ],
            &tag,
            em,
        );
    }
    t
}

/// F tests of a mixed model: the model and each term (partial), with the
/// Satterthwaite denominator df.
fn mixed_anova_table(fit: &Fit) -> Table {
    let mut t = Table::new(&["Source", "Num df", "Den df", "F", "p"], &[false, true, true, true, true]);
    let row = |r: &crate::model::fit::AnovaRow| {
        vec![r.source.clone(), num(r.df, 4), num(r.den_df, 4), if r.f.is_nan() { String::new() } else { format::fixed(r.f, 3) }, pval(r.p)]
    };
    t.push(row(&fit.model_row), "", "strong");
    let layout = fit.layout();
    for r in &fit.anova {
        let em = if r.p < 0.05 { "good" } else if r.p > 0.10 { "muted" } else { "" };
        let tag = r.term.map(|ti| layout.term_labels[ti].clone()).unwrap_or_default();
        t.push(row(r), &tag, em);
    }
    t
}

/// Analysis of deviance of a GLM: the model against the null model, each
/// term against the model without it (likelihood ratio chi-square, or F
/// with an estimated dispersion), the residual and the null deviance.
fn deviance_table(fit: &Fit, g: &crate::model::fit::GlmInfo) -> Table {
    let stat = if g.estimated { "F" } else { "Chi-square" };
    let mut t = Table::new(&["Source", "Deviance", "df", stat, "p"], &[false, true, true, true, true]);
    let row = |r: &crate::model::fit::AnovaRow| {
        vec![
            r.source.clone(),
            if r.df == 0.0 { "0".into() } else { num(r.ss, 6) },
            num(r.df, 4),
            if r.f.is_nan() { String::new() } else { format::fixed(r.f, 3) },
            pval(r.p),
        ]
    };
    t.push(row(&fit.model_row), "", "strong");
    let layout = fit.layout();
    for r in &fit.anova {
        let em = if r.p < 0.05 { "good" } else if r.p > 0.10 { "muted" } else { "" };
        let tag = r.term.map(|ti| layout.term_labels[ti].clone()).unwrap_or_default();
        t.push(row(r), &tag, em);
    }
    t.push(row(&fit.resid_row), "", "");
    t.push(vec!["Null".into(), num(g.null_deviance, 6), num(fit.n as f64 - 1.0, 4), String::new(), String::new()], "", "strong");
    t
}

/// Fit statistics. With a transform, all but the last pair are on the
/// transformed scale; the last pair is the predicted R² on the original
/// scale, as in the automatic model search.
pub fn stats_pairs(fit: &Fit) -> Vec<(String, String)> {
    if let Some(dm) = &fit.dispersion {
        let sds: Vec<f64> = dm.phi.iter().map(|v| v.sqrt()).collect();
        let (lo, hi) = (sds.iter().cloned().fold(f64::INFINITY, f64::min), sds.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
        return vec![
            ("Runs used".into(), fit.n.to_string()),
            ("Mean".into(), num(fit.mean_y, 5)),
            ("Std. deviation (runs)".into(), format!("{} to {}", num(lo, 4), num(hi, 4))),
            ("REML criterion".into(), format::fixed(dm.reml, 3)),
            ("AICc".into(), format::fixed(fit.aicc, 2)),
            ("BIC".into(), format::fixed(fit.bic, 2)),
        ];
    }
    if let Some(mx) = &fit.mixed {
        let s2 = mx.fit.sigma2;
        let mut v = vec![("Runs used".into(), fit.n.to_string())];
        for ((name, ng), gam) in mx.factors.iter().zip(&mx.fit.gammas) {
            v.push((format!("{name} groups"), ng.to_string()));
            v.push((format!("{name} variance"), num(gam * s2, 5)));
        }
        v.push(("Residual variance".into(), num(s2, 5)));
        v.push(("Std. deviation".into(), num(s2.sqrt(), 5)));
        v.push(("Mean".into(), num(fit.mean_y, 5)));
        v.push(("REML criterion".into(), format::fixed(mx.fit.reml, 3)));
        v.push(("AICc".into(), format::fixed(fit.aicc, 2)));
        v.push(("BIC".into(), format::fixed(fit.bic, 2)));
        return v;
    }
    if let Some(g) = &fit.glm {
        let mut v = vec![
            ("Runs used".into(), fit.n.to_string()),
            ("Distribution".into(), format!("{}, {} link{}", g.family.distribution.label(), g.family.link().label().to_lowercase(), if g.family.firth { ", Firth" } else if g.family.quasi { ", quasi-likelihood" } else { "" })),
            ("Mean".into(), num(fit.mean_y, 5)),
            ("Deviance".into(), num(fit.sse, 6)),
            ("Null deviance".into(), num(g.null_deviance, 6)),
            ("Dispersion".into(), num(fit.mse, 5)),
            ("Deviance R²".into(), format::fixed(fit.r2, 4)),
            ("Adjusted deviance R²".into(), format::fixed(fit.adj_r2, 4)),
            ("Pearson chi-square".into(), num(g.pearson_chi2, 6)),
            ("AICc".into(), format::fixed(fit.aicc, 2)),
            ("BIC".into(), format::fixed(fit.bic, 2)),
        ];
        if g.family.distribution == crate::project::Distribution::NegativeBinomial {
            v.insert(6, ("Theta".into(), num(g.theta, 5)));
        }
        return v;
    }
    let mut v = vec![
        ("Runs used".into(), fit.n.to_string()),
        ("Std. deviation".into(), num(fit.rmse(), 5)),
        ("Mean".into(), num(fit.mean_y, 5)),
        ("C.V. %".into(), format::fixed(fit.cv, 2)),
        ("R²".into(), format::fixed(fit.r2, 4)),
        ("Adjusted R²".into(), format::fixed(fit.adj_r2, 4)),
        ("Predicted R²".into(), format::fixed(fit.pred_r2, 4)),
        ("Adeq. precision".into(), format::fixed(fit.adeq_precision, 3)),
        ("PRESS".into(), num(fit.press, 5)),
        ("AICc".into(), format::fixed(fit.aicc, 2)),
        ("BIC".into(), format::fixed(fit.bic, 2)),
    ];
    if fit.input.transform != crate::project::Transform::None {
        v.push(("Predicted R² (original scale)".into(), format::fixed(fit.pred_r2_original(), 4)));
    }
    v
}

/// Tests whether interactions between the environmental factors in the
/// model and the designed main effects would add significant information;
/// returns a hint naming the environmental factors when they do.
pub fn env_interaction_hint(p: &Project, fit: &Fit) -> Option<String> {
    let layout = fit.layout();
    let mains: Vec<usize> = layout.terms.iter().filter(|t| t.0.len() == 1 && t.0[0].1 == 1).map(|t| t.0[0].0).collect();
    let env: Vec<usize> = mains.iter().cloned().filter(|&f| p.factors[f].role == Role::Environmental).collect();
    let designed: Vec<usize> = mains.iter().cloned().filter(|&f| p.factors[f].role.is_designed() && !p.factors[f].is_mixture()).collect();
    if env.is_empty() || designed.is_empty() {
        return None;
    }
    let mut extra = Vec::new();
    for &e in &env {
        for &d in &designed {
            let t = Term::single(e, 1).mul(&Term::single(d, 1));
            if !layout.terms.contains(&t) {
                extra.push(t);
            }
        }
    }
    if extra.is_empty() {
        return None;
    }
    let mut terms = layout.terms.clone();
    terms.extend(extra);
    crate::model::terms::sort_terms(&mut terms);
    let big = fit_terms(p, fit, &terms)?;
    let df1 = big.rank as f64 - fit.rank as f64;
    if df1 <= 0.0 || big.df_resid <= 0.0 {
        return None;
    }
    let f = ((fit.sse - big.sse).max(0.0) / df1) / big.mse;
    let pv = stats::f_sf(f, df1, big.df_resid);
    if pv >= 0.05 {
        return None;
    }
    let names: Vec<String> = env.iter().map(|&e| p.factors[e].name.clone()).collect();
    Some(format!(
        "Environment × factor interactions are significant (p = {}): the best settings depend on {}. Add them with Model ▸ Include environment × factor interactions, then choose a preset or run stepwise selection.",
        pval(pv).trim_start_matches("< "),
        names.join(", ")
    ))
}

fn fit_terms(p: &Project, base: &Fit, terms: &[Term]) -> Option<Fit> {
    fit(gather(p, base.input.response_id, terms, base.input.transform)).ok()
}

pub fn warnings(p: &Project, fit: &Fit) -> Vec<String> {
    let mut w = Vec::new();
    let inp = &fit.input;
    if inp.excluded > 0 {
        w.push(format!("{} excluded runs are left out.", inp.excluded));
    }
    if inp.skipped_missing_response > 0 {
        w.push(format!("{} runs without a value for this response are left out.", inp.skipped_missing_response));
    }
    if inp.skipped_missing_factor > 0 {
        let env_missing = p.factors.iter().any(|f| {
            f.role == Role::Environmental
                && inp.layout.factors_used().contains(&p.factor_index(f.id).unwrap_or(usize::MAX))
                && p.runs.iter().any(|r| r.status != RunStatus::Excluded && !r.settings.contains_key(&f.id))
        });
        w.push(format!(
            "{} runs lack values for model factors and are left out{}.",
            inp.skipped_missing_factor,
            if env_missing { " (enter the measured environmental values)" } else { "" }
        ));
    }
    if inp.skipped_transform > 0 {
        w.push(format!("{} runs have values the transform cannot handle (e.g. ln of 0).", inp.skipped_transform));
    }
    if inp.skipped_family > 0 {
        w.push(format!(
            "{} runs have values the {} distribution cannot take ({}) and are left out.",
            inp.skipped_family,
            inp.family.distribution.label().to_lowercase(),
            match inp.family.distribution {
                crate::project::Distribution::Binomial if inp.family.trials.is_some() => "successes from 0 to the trials, trials above 0",
                crate::project::Distribution::Binomial => "values from 0 to 1, or set the trials",
                crate::project::Distribution::Gamma => "values above 0",
                _ => "counts of 0 or more",
            }
        ));
    }
    if !inp.dropped_random.is_empty() {
        w.push(format!(
            "{} does not group the runs (one group, or one run in each group) and is left out of the random effects.",
            inp.dropped_random.join(", ")
        ));
    }
    if let Some(mx) = &fit.mixed {
        for ((name, ng), gam) in mx.factors.iter().zip(&mx.fit.gammas) {
            if *gam > 0.0 && *ng < 5 {
                w.push(format!("Only {ng} groups of {name}: its variance, and the tests of terms that depend on it, are poorly determined."));
            }
            if *gam == 0.0 {
                w.push(format!("The {name} variance is estimated as 0: the runs show no variation between its groups beyond the residual variation."));
            }
        }
        if mx.fit.a_cov.is_none() {
            w.push("The Satterthwaite degrees of freedom could not be computed (the variance components are poorly determined).".into());
        }
    }
    if let Some(g) = &fit.glm {
        if g.separated {
            w.push("Some fitted probabilities are 0 or 1 (complete or quasi-complete separation): coefficients and standard errors grow without bound and their tests are not valid; use the Firth correction or remove terms.".into());
        } else if !g.converged {
            w.push(format!("The fit did not converge in {} iterations; the estimates may be inaccurate.", g.iterations));
        }
        if !g.estimated && fit.df_resid > 0.0 && g.pearson_chi2 / fit.df_resid > 2.0 && !g.family.firth {
            w.push(format!(
                "Overdispersion: the Pearson chi-square is {} times its residual df; the tests assume less variation. Consider an estimated dispersion{}.",
                format::fixed(g.pearson_chi2 / fit.df_resid, 2),
                if g.family.distribution == crate::project::Distribution::Poisson { " or the negative binomial distribution" } else { "" }
            ));
        }
    }
    let aliased: Vec<String> = fit
        .layout()
        .columns
        .iter()
        .zip(&fit.aliased)
        .filter(|(_, a)| **a)
        .map(|(c, _)| c.label.clone())
        .collect();
    if !aliased.is_empty() {
        w.push(format!("Aliased (not estimable with these runs): {}.", aliased.join(", ")));
    }
    if fit.df_resid <= 0.0 {
        w.push("No residual degrees of freedom: p-values need replicates or fewer terms (see the half-normal plot).".into());
    }
    if fit.glm.is_none() && fit.mixed.is_none() && fit.dispersion.is_none() && fit.df_resid > 0.0 && fit.press.is_nan() {
        let full: Vec<String> = fit
            .leverage
            .iter()
            .enumerate()
            .filter(|(_, h)| **h >= 1.0 - 1e-10)
            .map(|(i, _)| p.runs[inp.rows[i]].run_order.to_string())
            .collect();
        if !full.is_empty() {
            w.push(format!(
                "PRESS and predicted R² are not available: run {} has leverage 1, so the model alone determines its fitted value (for example a single run at a point that a term needs) and it cannot be predicted by leaving it out.",
                full.join(", ")
            ));
        } else {
            w.push("PRESS and predicted R² are not available: the fit is exact (the residuals are rounding noise).".into());
        }
    }
    if fit.adj_r2.is_finite() && fit.pred_r2.is_finite() && fit.adj_r2 - fit.pred_r2 > 0.2 {
        w.push("Predicted R² is much lower than adjusted R²: consider removing insignificant terms or a transform.".into());
    }
    if let Some((lof, _)) = &fit.lack_of_fit {
        if lof.p < 0.05 {
            w.push("Significant lack of fit: the model misses curvature or interactions, or there are outliers.".into());
        }
    }
    if fit.adeq_precision.is_finite() && fit.adeq_precision < 4.0 && fit.df_resid > 0.0 {
        w.push("Adequate precision below 4: the signal is weak relative to noise.".into());
    }
    for (ci, col) in fit.layout().columns.iter().enumerate() {
        if col.term.is_some() && fit.vif[ci] > 10.0 {
            w.push(format!("{} has VIF {:.1}: its estimate is correlated with other terms.", col.label, fit.vif[ci]));
        }
    }
    let ext = fit.ext_studentized();
    let outliers: Vec<String> = ext
        .iter()
        .enumerate()
        .filter(|(_, r)| r.abs() > OUTLIER_LIMIT)
        .map(|(i, _)| p.runs[inp.rows[i]].run_order.to_string())
        .collect();
    if let Some(h) = env_interaction_hint(p, fit) {
        w.push(h);
    }
    if !outliers.is_empty() {
        let kind = if fit.glm.is_some() { "likelihood residual" } else { "externally studentized residual" };
        w.push(format!("Possible outliers (|{kind}| > {OUTLIER_LIMIT}) at run {}.", outliers.join(", ")));
    }
    w
}

/// Stationary point and eigen analysis of the quadratic part in the
/// numeric factors (other factors at their center / first level).
pub fn canonical(p: &Project, fit: &Fit) -> Vec<String> {
    let layout = fit.layout();
    let numeric: Vec<usize> = layout
        .factors_used()
        .into_iter()
        .filter(|&f| matches!(p.factors[f].kind, FactorKind::Continuous { .. } | FactorKind::Discrete { .. }))
        .collect();
    let has_sq = |f: usize| layout.terms.iter().any(|t| t.0 == vec![(f, 2)]);
    let qf: Vec<usize> = numeric.into_iter().filter(|&f| has_sq(f)).collect();
    if qf.is_empty() {
        return vec![];
    }
    let k = qf.len();
    let mut b = vec![0.0; k];
    let mut bm = crate::linalg::Mat::zeros(k, k);
    for (ci, col) in layout.columns.iter().enumerate() {
        if fit.aliased[ci] || col.term.is_none() {
            continue;
        }
        let c = fit.coef[ci];
        let parts: Vec<(usize, u32)> = col
            .parts
            .iter()
            .filter_map(|p| match p {
                ColPart::Num { factor, power } => Some((*factor, *power)),
                _ => None,
            })
            .collect();
        if parts.len() != col.parts.len() || !parts.iter().all(|(f, _)| qf.contains(f)) {
            continue;
        }
        let idx = |f: usize| qf.iter().position(|&g| g == f).unwrap();
        match parts.as_slice() {
            [(f, 1)] => b[idx(*f)] += c,
            [(f, 2)] => bm[(idx(*f), idx(*f))] += c,
            [(f, 1), (g, 1)] => {
                bm[(idx(*f), idx(*g))] += c / 2.0;
                bm[(idx(*g), idx(*f))] += c / 2.0;
            }
            _ => {}
        }
    }
    let Some(binv) = crate::linalg::inverse(&bm) else {
        return vec!["The quadratic part is singular: the surface has a ridge.".into()];
    };
    let xs: Vec<f64> = binv.mul_vec(&b).iter().map(|v| -0.5 * v).collect();
    let (vals, _) = crate::linalg::sym_eigen(&bm);
    let kind = if vals.iter().all(|v| *v < 0.0) {
        "maximum"
    } else if vals.iter().all(|v| *v > 0.0) {
        "minimum"
    } else {
        "saddle point"
    };
    let inside = xs.iter().all(|x| x.abs() <= 1.0 + 1e-9);
    let mut pt = center_point(p);
    for (i, &f) in qf.iter().enumerate() {
        pt[f] = Some(Coded::Num(xs[i]));
    }
    let loc: Vec<String> = qf
        .iter()
        .enumerate()
        .map(|(i, &f)| format!("{} = {}", p.factors[f].name, display_value(p, f, Some(Coded::Num(xs[i])))))
        .collect();
    let mut out = vec![format!(
        "Stationary point ({kind}{}): {}",
        if inside { ", inside the factor ranges" } else { ", outside the factor ranges" },
        loc.join(", ")
    )];
    if let Some(pr) = fit.predict_point(&pt, 0.05) {
        out.push(format!("Predicted response there: {}", num(pr.y, 5)));
    }
    out.push(format!("Eigenvalues: {}", vals.iter().map(|v| num(*v, 4)).collect::<Vec<_>>().join(", ")));
    out
}

pub fn fit_summary(p: &Project, rid: u64) -> Result<Json, String> {
    let ri = p.response_index(rid).ok_or("unknown response")?;
    if let Some(r) = crate::model::special::fit_special(p, rid) {
        return special_summary(p, rid, &r?);
    }
    let (terms, tr) = model_for(p, rid);
    let f = fit(gather(p, rid, &terms, tr))?;
    let screen = effects::screen(&f, 0.05);
    // Significant main effects and two-factor interactions of first-order
    // terms, for the fold-over suggestion.
    let layout = f.layout();
    let significant: Vec<Vec<usize>> = screen
        .effects
        .iter()
        .filter(|e| e.t.abs() > screen.t_crit)
        .filter_map(|e| {
            let t = &layout.terms[layout.columns[e.column].term?];
            (t.0.len() <= 2 && t.0.iter().all(|&(_, pw)| pw == 1)).then(|| t.factors().collect())
        })
        .collect();
    let points: Vec<_> = f.input.rows.iter().map(|&r| p.coded_run(&p.runs[r])).collect();
    let suggestion = crate::design::augment::suggest_foldover(p, &points, &significant)
        .map(|s| json!({ "text": s.text, "method": "foldover", "options": { "factor": s.factor } }));
    Ok(json!({
        "response": p.responses[ri].name,
        "formula": format_formula(p, &terms),
        "transform": tr.label(),
        "stats": stats_pairs(&f).into_iter().chain(crate::model::validate::report(p, rid, &terms, tr, &f).pairs()).collect::<Vec<_>>(),
        "dispersion": f.dispersion.as_ref().map(|dm| json!({
            "formula": format_formula(p, &dm.layout.terms),
            "coefficients": dispersion_coefficient_table(dm),
            "tests": wald_table(&dm.model_row, &dm.anova, &dm.layout),
        })),
        "anova": anova_table(&f),
        "coefficients": coefficient_table(&f),
        "kind": "linear",
        "warnings": warnings(p, &f),
        "canonical": canonical(p, &f),
        "lenth": { "pse": screen.pse, "me": screen.me, "sme": screen.sme, "used": screen.uses_lenth },
        "df_resid": f.df_resid,
        "suggestion": suggestion,
    }))
}

/// Formula text of a special model: the nonlinear formula, or the factors
/// of the Gaussian process.
pub fn special_formula(p: &Project, f: &Fit) -> String {
    if let Some(nl) = &f.nonlinear {
        return nl.spec.formula.clone();
    }
    if let Some(g) = &f.gp {
        let names: Vec<String> = g.cols.iter().map(|&(_, fi)| p.factors[fi].symbol.clone()).collect();
        return format!("GP({})", names.join(", "));
    }
    String::new()
}

/// Fit summary of a nonlinear or Gaussian-process model, with the fields
/// of `fit_summary` (an empty ANOVA table, a table of the parameters as
/// `coefficients`).
fn special_summary(p: &Project, rid: u64, f: &Fit) -> Result<Json, String> {
    let ri = p.response_index(rid).ok_or("unknown response")?;
    let (stats, coefficients, warnings) = special_tables(p, rid, f)?;
    let anova = Table::new(&["Source", "Sum of squares", "df", "Mean square", "F", "p"], &[false, true, true, true, true, true]);
    Ok(json!({
        "response": p.responses[ri].name,
        "formula": special_formula(p, f),
        "kind": if f.nonlinear.is_some() { "nonlinear" } else { "gp" },
        "transform": Transform::None.label(),
        "stats": stats,
        "dispersion": Json::Null,
        "anova": anova,
        "coefficients": coefficients,
        "warnings": warnings,
        "canonical": Vec::<String>::new(),
        "lenth": { "pse": f64::NAN, "me": f64::NAN, "sme": f64::NAN, "used": false },
        "df_resid": f.df_resid,
        "suggestion": Json::Null,
    }))
}

/// Statistics (with the validation and test scores), the table of the
/// parameters and the warnings of a nonlinear or Gaussian-process fit.
pub fn special_tables(p: &Project, rid: u64, f: &Fit) -> Result<(Vec<(String, String)>, Table, Vec<String>), String> {
    let (terms, tr) = model_for(p, rid);
    let rep = crate::model::validate::Report {
        validation: crate::model::validate::held_out(p, rid, &terms, tr, f, RunStatus::Validation),
        test: crate::model::validate::held_out(p, rid, &terms, tr, f, RunStatus::Test),
        ..Default::default()
    };
    let mut stats: Vec<(String, String)> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let coefficients;
    if let Some(nl) = &f.nonlinear {
        stats.push(("Runs used".into(), f.n.to_string()));
        stats.push(("Parameters".into(), nl.theta.len().to_string()));
        stats.push(("Std. deviation".into(), num(f.mse.sqrt(), 5)));
        stats.push(("Residual df".into(), num(f.df_resid, 4)));
        stats.push(("Residual SS".into(), num(f.sse, 6)));
        stats.push(("R²".into(), format::fixed(f.r2, 4)));
        stats.push(("Adjusted R²".into(), format::fixed(f.adj_r2, 4)));
        stats.push(("Predicted R²".into(), format::fixed(f.pred_r2, 4)));
        stats.push(("PRESS".into(), num(f.press, 5)));
        stats.push(("RMSE (leave-one-out)".into(), num((f.press / f.n as f64).sqrt(), 5)));
        stats.push(("AICc".into(), format::fixed(f.aicc, 2)));
        stats.push(("BIC".into(), format::fixed(f.bic, 2)));
        stats.push(("Iterations".into(), nl.iterations.to_string()));
        let mut t = Table::new(
            &["Parameter", "Estimate", "Std. error", "t", "p", "95% CI low", "95% CI high", "Profile low", "Profile high"],
            &[false, true, true, true, true, true, true, true, true],
        );
        let end = |v: Option<f64>| v.map_or("—".to_string(), |x| num(x, 6));
        for (k, name) in nl.model.params.iter().enumerate() {
            let em = if nl.at_bound[k] { "muted" } else if nl.p[k] < 0.05 { "good" } else if nl.p[k] > 0.10 { "muted" } else { "" };
            t.push(
                vec![name.clone(), num(nl.theta[k], 6), num(nl.se[k], 4), format::fixed(nl.t[k], 3), pval(nl.p[k]), num(nl.wald[k].0, 6), num(nl.wald[k].1, 6), end(nl.profile[k].0), end(nl.profile[k].1)],
                name,
                em,
            );
            if nl.at_bound[k] {
                warnings.push(format!("{name} is at a bound ({}); its standard error and intervals are not reliable.", num(nl.theta[k], 6)));
            }
        }
        if !nl.converged {
            warnings.push(format!("The fit stopped after {} iterations without converging; try other starting values.", nl.iterations));
        }
        if nl.se.iter().any(|v| !v.is_finite()) {
            warnings.push("The parameters are not all identifiable (singular J'J): the model has redundant parameters (such as a * b where one coefficient would do), or the runs cannot separate them. No standard errors.".into());
        }
        if nl.profile.iter().any(|e| e.0.is_none() || e.1.is_none()) {
            warnings.push("A profile interval without an end (—) is unbounded within the parameter bounds: the data do not limit the parameter on that side.".into());
        }
        // Poorly determined parameters: large relative standard errors and
        // nearly collinear pairs.
        let names = &nl.model.params;
        let k = names.len();
        let loose: Vec<&str> = (0..k).filter(|&i| !nl.at_bound[i] && nl.se[i].is_finite() && nl.se[i] > nl.theta[i].abs()).map(|i| names[i].as_str()).collect();
        if !loose.is_empty() {
            warnings.push(format!(
                "The standard error of {} exceeds the estimate: the runs determine {} poorly.",
                loose.join(", "),
                if loose.len() == 1 { "it" } else { "them" }
            ));
        }
        let mut pairs = Vec::new();
        for i in 0..k {
            for j in (i + 1)..k {
                let r = nl.cov[(i, j)] / (nl.se[i] * nl.se[j]);
                if r.is_finite() && r.abs() > 0.99 {
                    pairs.push(format!("{} and {} ({})", names[i], names[j], format::fixed(r, 4)));
                }
            }
        }
        if !pairs.is_empty() {
            warnings.push(format!(
                "Correlation of the estimates above 0.99 in absolute value: {}. The runs cannot separate these parameters; changes of one are offset by the other.",
                pairs.join(", ")
            ));
        }
        if !loose.is_empty() || !pairs.is_empty() || nl.se.iter().any(|v| !v.is_finite()) {
            warnings.push("Runs over a wider factor range, placed where the parameters act (the design method Optimal (nonlinear model)), separate the parameters.".into());
        }
        coefficients = t;
    } else if let Some(g) = &f.gp {
        stats.push(("Runs used".into(), f.n.to_string()));
        stats.push(("Correlation".into(), g.kernel.label().into()));
        stats.push(("Mean".into(), num(g.beta, 6)));
        stats.push(("Process SD".into(), num(g.sigma2.sqrt(), 5)));
        if g.nugget {
            stats.push(("Nugget SD".into(), num(g.tau2.sqrt(), 5)));
        }
        stats.push(("Log-likelihood".into(), format::fixed(g.loglik, 3)));
        stats.push(("Predicted R²".into(), format::fixed(f.pred_r2, 4)));
        stats.push(("RMSE (leave-one-out)".into(), num((f.press / f.n as f64).sqrt(), 5)));
        stats.push(("AICc".into(), format::fixed(f.aicc, 2)));
        stats.push(("BIC".into(), format::fixed(f.bic, 2)));
        let mut t = Table::new(&["Parameter", "Estimate", "Lower bound", "Upper bound"], &[false, true, true, true]);
        t.push(vec!["Mean".into(), num(g.beta, 6), String::new(), String::new()], "", "");
        t.push(vec!["Process variance".into(), num(g.sigma2, 6), String::new(), String::new()], "", "");
        if g.nugget {
            t.push(vec!["Nugget variance".into(), num(g.tau2, 6), String::new(), String::new()], "", "");
        }
        for (k, &(_, fi)) in g.cols.iter().enumerate() {
            let at = g.theta[k] <= g.lower[k] * (1.0 + 1e-6) || g.theta[k] >= g.upper[k] * (1.0 - 1e-6);
            t.push(vec![format!("Range {} (coded)", p.factors[fi].symbol), num(g.theta[k], 5), num(g.lower[k], 4), num(g.upper[k], 4)], &p.factors[fi].symbol, if at { "muted" } else { "" });
            if at {
                warnings.push(if g.theta[k] >= g.upper[k] * (1.0 - 1e-6) {
                    format!("The range of {} is at its upper bound: the response is smooth along this factor, close to a low-order polynomial.", p.factors[fi].name)
                } else {
                    format!("The range of {} is at its lower bound: neighbouring runs along this factor are not correlated; add a nugget or more runs.", p.factors[fi].name)
                });
            }
        }
        warnings.push("Predicted vs actual and the residual plots show leave-one-out predictions.".into());
        coefficients = t;
    } else {
        return Err("not a nonlinear or Gaussian-process model".into());
    }
    stats.extend(rep.pairs());
    Ok((stats, coefficients, warnings))
}

// ---------------------------------------------------------------------------
// Plots
// ---------------------------------------------------------------------------

fn run_ids(p: &Project, fit: &Fit) -> Vec<i64> {
    fit.input.rows.iter().map(|&r| p.runs[r].run_order as i64).collect()
}

pub fn resp_label(p: &Project, rid: u64) -> String {
    p.response_index(rid).map(|i| {
        let r = &p.responses[i];
        // A binomial model describes the proportion of successes.
        if p.models.get(&rid).is_some_and(|m| m.family.distribution == crate::project::Distribution::Binomial) {
            return format!("{} (proportion)", r.name);
        }
        if r.units.is_empty() { r.name.clone() } else { format!("{} [{}]", r.name, r.units) }
    }).unwrap_or_default()
}

fn factor_label(p: &Project, fi: usize) -> String {
    let f = &p.factors[fi];
    if f.units.is_empty() { format!("{}: {}", f.symbol, f.name) } else { format!("{}: {} [{}]", f.symbol, f.name, f.units) }
}

/// Predicted against actual values of the fitted runs, and of the
/// validation and test runs (predicted by the fit).
pub fn plot_pred_actual(p: &Project, fit: &Fit, rid: u64) -> Plot {
    let pred: Vec<f64> = fit.fitted.iter().map(|v| fit.response(*v)).collect();
    let act = fit.input.y_raw.clone();
    let mut all = pred.clone();
    all.extend(&act);
    let mut held = Vec::new();
    let (terms, tr) = model_for(p, rid);
    for (name, status, color) in [("Validation", RunStatus::Validation, 1), ("Test", RunStatus::Test, 3)] {
        let (rows, obs) = crate::model::validate::held_out_runs(p, rid, &terms, tr, status);
        if rows.is_empty() {
            continue;
        }
        let pr: Vec<f64> = rows.iter().map(|&ri| crate::model::validate::predict_run(p, fit, ri)).collect();
        all.extend(obs.iter().chain(&pr).filter(|v| v.is_finite()));
        let mut s = Series::new(name, "points", obs, pr, color);
        s.ids = rows.iter().map(|&ri| p.runs[ri].run_order as i64).collect();
        held.push(s);
    }
    let ax = data_axis(&all, 6);
    let mut pts = Series::new(if held.is_empty() { "Runs" } else { "Fitted" }, "points", act.clone(), pred, 0);
    pts.ids = run_ids(p, fit);
    Plot {
        title: "Predicted vs actual".into(),
        x_label: format!("Actual {}", resp_label(p, rid)),
        y_label: "Predicted".into(),
        x: ax.clone(),
        y: ax.clone(),
        series: [Series::new("", "line", vec![ax.min, ax.max], vec![ax.min, ax.max], -2), pts].into_iter().chain(held).collect(),
        kind: "xy",
        ..Default::default()
    }
}

/// Axis label of the residual plots: R's likelihood residuals for a GLM.
fn resid_label(fit: &Fit) -> String {
    if fit.glm.is_some() {
        "Likelihood residual".into()
    } else if fit.mixed.is_some() {
        "Scaled residual".into()
    } else {
        "Ext. studentized residual".into()
    }
}

pub fn plot_resid_fitted(p: &Project, fit: &Fit) -> Plot {
    let r = fit.ext_studentized();
    let xs = fit.fitted.clone();
    let lim = r.iter().cloned().filter(|v| v.is_finite()).fold(OUTLIER_LIMIT + 0.5, |a, b| a.max(b.abs() + 0.3));
    let mut pts = Series::new("Runs", "points", xs.clone(), r, 0);
    pts.ids = run_ids(p, fit);
    let mut s = vec![Series::new("", "hline", vec![], vec![0.0], -1)];
    let mut h = Series::new("", "hline", vec![], vec![-OUTLIER_LIMIT, OUTLIER_LIMIT], -3);
    h.dashed = true;
    s.push(h);
    s.push(pts);
    Plot {
        title: "Residuals vs predicted".into(),
        x_label: if fit.glm.is_some() {
            "Linear predictor".into()
        } else if fit.input.transform == crate::project::Transform::None {
            "Predicted".into()
        } else {
            "Predicted (transformed)".into()
        },
        y_label: resid_label(fit),
        x: data_axis(&xs, 6),
        y: nice_axis(-lim, lim, 7, true),
        series: s,
        kind: "xy",
        ..Default::default()
    }
}

pub fn plot_resid_normal(p: &Project, fit: &Fit) -> Plot {
    let r = fit.ext_studentized();
    let ids = run_ids(p, fit);
    let mut idx: Vec<usize> = (0..r.len()).filter(|&i| r[i].is_finite()).collect();
    idx.sort_by(|&a, &b| r[a].partial_cmp(&r[b]).unwrap());
    let q = effects::normal_quantiles(idx.len());
    let xs: Vec<f64> = idx.iter().map(|&i| r[i]).collect();
    let mut pts = Series::new("Runs", "points", xs.clone(), q.clone(), 0);
    pts.ids = idx.iter().map(|&i| ids[i]).collect();
    let ax = data_axis(&xs, 6);
    let line = Series::new("", "line", vec![ax.min, ax.max], vec![ax.min, ax.max], -2);
    Plot {
        title: "Normal plot of residuals".into(),
        x_label: resid_label(fit),
        y_label: "Normal quantile".into(),
        x: ax,
        y: data_axis(&q, 6),
        series: vec![line, pts],
        kind: "xy",
        ..Default::default()
    }
}

pub fn plot_resid_order(p: &Project, fit: &Fit) -> Plot {
    let r = fit.ext_studentized();
    let ids = run_ids(p, fit);
    let xs: Vec<f64> = ids.iter().map(|&i| i as f64).collect();
    let mut order: Vec<usize> = (0..xs.len()).collect();
    order.sort_by(|&a, &b| xs[a].partial_cmp(&xs[b]).unwrap());
    let ox: Vec<f64> = order.iter().map(|&i| xs[i]).collect();
    let oy: Vec<f64> = order.iter().map(|&i| r[i]).collect();
    let lim = oy.iter().cloned().filter(|v| v.is_finite()).fold(OUTLIER_LIMIT + 0.5, |a, b| a.max(b.abs() + 0.3));
    let mut pts = Series::new("Runs", "points", ox.clone(), oy.clone(), 0);
    pts.ids = order.iter().map(|&i| ids[i]).collect();
    let mut h = Series::new("", "hline", vec![], vec![-OUTLIER_LIMIT, OUTLIER_LIMIT], -3);
    h.dashed = true;
    Plot {
        title: "Residuals vs run order".into(),
        x_label: "Run".into(),
        y_label: resid_label(fit),
        x: data_axis(&ox, 8),
        y: nice_axis(-lim, lim, 7, true),
        series: vec![Series::new("", "line", ox, oy, -1), Series::new("", "hline", vec![], vec![0.0], -1), h, pts],
        kind: "xy",
        ..Default::default()
    }
}

pub fn plot_cooks(p: &Project, fit: &Fit) -> Plot {
    if let Some(mx) = &fit.mixed {
        return plot_resid_by_group(p, fit, mx);
    }
    let c = fit.cooks_distance();
    let ids = run_ids(p, fit);
    let xs: Vec<f64> = ids.iter().map(|&i| i as f64).collect();
    let mut bars = Series::new("Cook's distance", "bars", xs.clone(), c.clone(), 0);
    bars.ids = ids;
    let mut lim = Series::new("", "hline", vec![], vec![4.0 / fit.n as f64], -3);
    lim.dashed = true;
    let mut ys = c.clone();
    ys.push(0.0);
    ys.push(4.0 / fit.n as f64);
    Plot {
        title: "Cook's distance".into(),
        x_label: "Run".into(),
        y_label: "Cook's distance".into(),
        x: data_axis(&xs, 8),
        y: data_axis(&ys, 6),
        series: vec![bars, lim],
        kind: "xy",
        ..Default::default()
    }
}

/// Conditional residuals by group of the first random factor,
/// in place of Cook's distance for a mixed model.
fn plot_resid_by_group(p: &Project, fit: &Fit, mx: &crate::model::fit::MixedInfo) -> Plot {
    let r = fit.ext_studentized();
    let g = &fit.input.groups[0];
    // Groups in the order of their labels (numerically when they are
    // numbers).
    let labels = &mx.labels[0];
    let mut order: Vec<usize> = (0..labels.len()).collect();
    order.sort_by(|&a, &b| match (labels[a].trim().parse::<f64>(), labels[b].trim().parse::<f64>()) {
        (Ok(x), Ok(y)) => x.total_cmp(&y),
        _ => labels[a].cmp(&labels[b]),
    });
    let mut pos = vec![0usize; labels.len()];
    for (k, &grp) in order.iter().enumerate() {
        pos[grp] = k;
    }
    let sorted: Vec<String> = order.iter().map(|&k| labels[k].clone()).collect();
    let xs: Vec<f64> = g.iter().map(|&k| pos[k] as f64).collect();
    let mut pts = Series::new("Runs", "points", xs.clone(), r.clone(), 0);
    pts.ids = run_ids(p, fit);
    let lim = r.iter().cloned().filter(|v| v.is_finite()).fold(OUTLIER_LIMIT + 0.5, |a, b| a.max(b.abs() + 0.3));
    let name = &mx.factors[0].0;
    Plot {
        title: format!("Residuals by {}", name.to_lowercase()),
        x_label: name.clone(),
        y_label: "Scaled residual".into(),
        x: crate::plot::category_axis(&sorted),
        y: nice_axis(-lim, lim, 7, true),
        series: vec![Series::new("", "hline", vec![], vec![0.0], -1), pts],
        kind: "xy",
        ..Default::default()
    }
}

/// Normal plot of the predicted random effects (whole-plot effects) of
/// the first random factor, in place of the Box-Cox plot for a mixed model.
fn plot_random_effects(mx: &crate::model::fit::MixedInfo) -> Plot {
    let u = &mx.fit.blups[0];
    let mut idx: Vec<usize> = (0..u.len()).collect();
    idx.sort_by(|&a, &b| u[a].total_cmp(&u[b]));
    let q = effects::normal_quantiles(idx.len());
    let xs: Vec<f64> = idx.iter().map(|&i| u[i]).collect();
    let mut pts = Series::new("Groups", "points", xs.clone(), q.clone(), 0);
    pts.labels = idx.iter().map(|&i| mx.labels[0].get(i).cloned().unwrap_or_default()).collect();
    let ax = data_axis(&xs, 6);
    let sd = (mx.fit.gammas[0] * mx.fit.sigma2).sqrt();
    let line = Series::new("", "line", vec![ax.min, ax.max], vec![ax.min / sd.max(1e-300), ax.max / sd.max(1e-300)], -2);
    Plot {
        title: format!("{} effects (normal plot)", mx.factors[0].0),
        x_label: "Predicted effect".into(),
        y_label: "Normal quantile".into(),
        x: ax,
        y: data_axis(&q, 6),
        series: if sd > 0.0 { vec![line, pts] } else { vec![pts] },
        kind: "xy",
        ..Default::default()
    }
}

/// Check of a variance model: |e| sqrt(pi / 2) of each run against its
/// predicted standard deviation. For normal errors |e| sqrt(pi / 2) has the
/// mean σ, so the points scatter around the diagonal.
fn plot_variance_check(fit: &Fit, dm: &crate::model::fit::DispersionInfo) -> Plot {
    let k = (std::f64::consts::PI / 2.0).sqrt();
    let xs: Vec<f64> = dm.phi.iter().map(|v| v.sqrt()).collect();
    let ys: Vec<f64> = fit.resid.iter().map(|e| e.abs() * k).collect();
    let top = xs.iter().chain(&ys).cloned().filter(|v| v.is_finite()).fold(0.0, f64::max);
    let ax = nice_axis(0.0, top.max(1e-12), 5, true);
    let pts = Series::new("Runs", "points", xs, ys, 0);
    Plot {
        title: "Residual size vs predicted SD".into(),
        x_label: "Predicted SD".into(),
        y_label: "|Residual| · √(π/2)".into(),
        x: ax.clone(),
        y: ax.clone(),
        series: vec![Series::new("", "line", vec![ax.min, ax.max], vec![ax.min, ax.max], -2), pts],
        kind: "xy",
        ..Default::default()
    }
}

pub fn plot_boxcox(fit: &Fit) -> Result<Plot, String> {
    if let Some(mx) = &fit.mixed {
        return Ok(plot_random_effects(mx));
    }
    if let Some(dm) = &fit.dispersion {
        return Ok(plot_variance_check(fit, dm));
    }
    if fit.glm.is_some() {
        return Err("the Box-Cox plot applies to responses with the normal distribution".into());
    }
    let bc = effects::box_cox(fit, 0.05)?;
    let mut s = vec![Series::new("ln(SSE)", "line", bc.lambdas.clone(), bc.ln_sse.clone(), 0)];
    let mut thr = Series::new("", "hline", vec![], vec![bc.threshold], -2);
    thr.dashed = true;
    s.push(thr);
    if bc.ci.0.is_finite() {
        let mut v = Series::new("95% CI", "vline", vec![bc.ci.0, bc.ci.1], vec![], -2);
        v.dashed = true;
        s.push(v);
    }
    let current = match fit.input.transform {
        crate::project::Transform::None => 1.0,
        crate::project::Transform::Ln => 0.0,
        crate::project::Transform::Sqrt => 0.5,
        crate::project::Transform::Inverse => -1.0,
        crate::project::Transform::Power(l) => l,
        crate::project::Transform::Log10 => 0.0,
    };
    s.push(Series::new("Current", "vline", vec![current], vec![], 1));
    s.push(Series::new("Best", "vline", vec![bc.best], vec![], -3));
    Ok(Plot {
        title: "Box-Cox".into(),
        x_label: "λ".into(),
        y_label: "ln(residual SS)".into(),
        x: nice_axis(-3.0, 3.0, 7, true),
        y: data_axis(&bc.ln_sse, 6),
        series: s,
        kind: "xy",
        legend: true,
        note: format!(
            "Best λ = {}, 95% CI {} to {}. Recommended: {}.",
            num(bc.best, 3),
            num(bc.ci.0, 3),
            num(bc.ci.1, 3),
            crate::model::effects::lambda_transform(bc.recommended).label()
        ),
        ..Default::default()
    })
}

pub fn plot_pareto(fit: &Fit) -> Plot {
    let sc = effects::screen(fit, 0.05);
    let mut e = sc.effects.clone();
    e.sort_by(|a, b| b.t.abs().partial_cmp(&a.t.abs()).unwrap_or(std::cmp::Ordering::Equal));
    let n = e.len();
    let ys: Vec<f64> = (0..n).map(|i| i as f64).collect();
    let xs: Vec<f64> = e.iter().map(|x| x.t.abs()).collect();
    let labels: Vec<String> = e.iter().map(|x| x.label.clone()).collect();
    let mut bars = Series::new("|t|", "hbars", xs.clone(), ys, 0);
    bars.labels = labels.clone();
    bars.values = e.iter().map(|x| if x.effect >= 0.0 { 1.0 } else { -1.0 }).collect();
    let mut lim = Series::new(if sc.uses_lenth { "Lenth ME" } else { "t (α = 0.05)" }, "vline", vec![sc.t_crit], vec![], -3);
    lim.dashed = true;
    let mut xr = xs.clone();
    xr.push(0.0);
    xr.push(sc.t_crit);
    let mut ax = data_axis(&xr, 6);
    ax.min = 0.0;
    let mut yax = category_axis(&labels);
    yax.ticks.reverse();
    Plot {
        title: "Pareto of standardized effects".into(),
        x_label: if sc.uses_lenth { "|effect| / PSE".into() } else { "|t|".into() },
        y_label: String::new(),
        x: ax,
        y: Axis { min: n as f64 - 0.5, max: -0.5, ticks: yax.ticks, hidden: false },
        series: vec![bars, lim],
        kind: "xy",
        legend: true,
        ..Default::default()
    }
}

pub fn plot_half_normal(fit: &Fit) -> Plot {
    let sc = effects::screen(fit, 0.05);
    let mut e = sc.effects.clone();
    e.sort_by(|a, b| a.effect.abs().partial_cmp(&b.effect.abs()).unwrap_or(std::cmp::Ordering::Equal));
    let q = effects::half_normal_quantiles(e.len());
    let xs: Vec<f64> = e.iter().map(|x| x.effect.abs()).collect();
    let mut pts = Series::new("Effects", "points", xs.clone(), q.clone(), 0);
    let mut lab = Series::new("", "labels", vec![], vec![], 0);
    for (i, x) in e.iter().enumerate() {
        if x.effect.abs() > sc.me || i + 3 >= e.len() {
            lab.x.push(xs[i]);
            lab.y.push(q[i]);
            lab.labels.push(x.label.clone());
        }
    }
    pts.labels = e.iter().map(|x| x.label.clone()).collect();
    let slope_x = if sc.pse > 0.0 { sc.pse } else { 1.0 };
    let maxq = q.last().cloned().unwrap_or(1.0);
    let line = Series::new("", "line", vec![0.0, slope_x * maxq * 1.2], vec![0.0, maxq * 1.2], -2);
    let mut me = Series::new("ME", "vline", vec![sc.me], vec![], -3);
    me.dashed = true;
    let mut xr = xs.clone();
    xr.push(0.0);
    xr.push(sc.me);
    let mut ax = data_axis(&xr, 6);
    ax.min = 0.0;
    Plot {
        title: "Half-normal plot of effects".into(),
        x_label: "|Effect|".into(),
        y_label: "Half-normal quantile".into(),
        x: ax,
        y: data_axis(&q, 6),
        series: vec![line, me, pts, lab],
        kind: "xy",
        ..Default::default()
    }
}

/// Coded positions along a factor for curves.
fn factor_sweep(p: &Project, fi: usize, n: usize) -> Vec<Coded> {
    match &p.factors[fi].kind {
        FactorKind::Categorical { levels } => (0..levels.len()).map(Coded::Level).collect(),
        FactorKind::Mixture { low, high } => {
            // pseudo-component coding of the component's own upper bound
            let top = ((high - low) / p.mixture_coding().span()).clamp(0.0, 1.0);
            (0..n).map(|i| Coded::Num(top * i as f64 / (n - 1) as f64)).collect()
        }
        FactorKind::Discrete { .. } => crate::design::level_grid(p, fi, 0),
        _ => (0..n).map(|i| Coded::Num(-1.0 + 2.0 * i as f64 / (n - 1) as f64)).collect(),
    }
}

fn is_discrete(p: &Project, fi: usize) -> bool {
    matches!(p.factors[fi].kind, FactorKind::Discrete { .. })
}

/// Sets a mixture component and rescales the others proportionally (Cox direction).
fn set_component(p: &Project, pt: &mut [Option<Coded>], fi: usize, z: f64) {
    let mix: Vec<usize> = (0..p.factors.len()).filter(|&i| p.factors[i].is_mixture()).collect();
    let others: f64 = mix.iter().filter(|&&i| i != fi).map(|&i| pt[i].map(|c| c.num()).unwrap_or(0.0)).sum();
    for &i in &mix {
        if i == fi {
            pt[i] = Some(Coded::Num(z));
        } else {
            let v = pt[i].map(|c| c.num()).unwrap_or(0.0);
            let nv = if others > 1e-12 { v / others * (1.0 - z) } else { (1.0 - z) / (mix.len() - 1).max(1) as f64 };
            pt[i] = Some(Coded::Num(nv));
        }
    }
}

/// Sets factors `a` and `b` of `pt` to `ca` and `cb`. Mixture components
/// keep the blend on the simplex: with one mixture axis the other components
/// are rescaled proportionally (as in [`set_component`]); with two, the
/// remaining components share 1 - za - zb in their current proportions.
/// Returns false when the pair is not a feasible blend (za + zb > 1, or two
/// components that must sum to 1 and do not).
fn set_pair(p: &Project, pt: &mut [Option<Coded>], a: usize, ca: Coded, b: usize, cb: Coded) -> bool {
    match (p.factors[a].is_mixture(), p.factors[b].is_mixture()) {
        (true, true) => {
            let (za, zb) = (ca.num(), cb.num());
            if za + zb > 1.0 + 1e-9 {
                return false;
            }
            let mix: Vec<usize> = (0..p.factors.len()).filter(|&k| p.factors[k].is_mixture() && k != a && k != b).collect();
            if mix.is_empty() && (za + zb - 1.0).abs() > 1e-9 {
                return false;
            }
            let rest: f64 = mix.iter().map(|&k| pt[k].map(|c| c.num()).unwrap_or(0.0)).sum();
            for &k in &mix {
                let v = pt[k].map(|c| c.num()).unwrap_or(0.0);
                let nv = if rest > 1e-12 { v / rest * (1.0 - za - zb) } else { (1.0 - za - zb) / mix.len() as f64 };
                pt[k] = Some(Coded::Num(nv));
            }
            pt[a] = Some(ca);
            pt[b] = Some(cb);
        }
        (true, false) => {
            set_component(p, pt, a, ca.num());
            pt[b] = Some(cb);
        }
        (false, true) => {
            pt[a] = Some(ca);
            set_component(p, pt, b, cb.num());
        }
        (false, false) => {
            pt[a] = Some(ca);
            pt[b] = Some(cb);
        }
    }
    true
}

fn actual_x(p: &Project, fi: usize, c: Coded) -> f64 {
    match p.decode(fi, c) {
        crate::project::Value::Num(x) if !p.factors[fi].is_categorical() => {
            if let FactorKind::Discrete { .. } = p.factors[fi].kind {
                let (ce, h) = p.factors[fi].center_half();
                ce + c.num() * h
            } else {
                x
            }
        }
        _ => c.num(),
    }
}

fn x_axis_for(p: &Project, fi: usize) -> Axis {
    let f = &p.factors[fi];
    match &f.kind {
        FactorKind::Categorical { levels } => category_axis(levels),
        _ => {
            let (lo, hi) = f.range();
            nice_axis(lo, hi, 5, false)
        }
    }
}

/// Interval drawn around the curves of a profiler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Band {
    None,
    /// 95% confidence interval of the mean.
    Confidence,
    /// 95% prediction interval of a new run.
    Prediction,
}

impl Band {
    pub fn parse(s: &str) -> Result<Band, String> {
        match s {
            "none" => Ok(Band::None),
            "ci" => Ok(Band::Confidence),
            "pi" => Ok(Band::Prediction),
            _ => Err(format!("unknown band '{s}' (ci, pi or none)")),
        }
    }

    /// The ends of the band of a prediction (NaN without one).
    pub fn ends(self, pr: &crate::model::fit::Prediction) -> (f64, f64) {
        match self {
            Band::None => (f64::NAN, f64::NAN),
            Band::Confidence => pr.ci,
            Band::Prediction => pr.pi,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Band::None => "",
            Band::Confidence => "95% CI",
            Band::Prediction => "95% PI",
        }
    }
}

/// Band series of a profiler curve; None without finite ends (no band, or a
/// prediction interval of a GLM).
pub fn band_series(band: Band, xs: &[f64], lo: Vec<f64>, hi: Vec<f64>, bars: bool, color: i32) -> Option<Series> {
    if band == Band::None || !lo.iter().chain(&hi).any(|v| v.is_finite()) {
        return None;
    }
    let mut s = Series::new(band.name(), if bars { "errorbars" } else { "band" }, xs.to_vec(), lo, color);
    s.y2 = hi;
    Some(s)
}

/// Profiler: one plot per model factor with prediction and a band, other
/// factors at `current`. All plots share a y range.
/// With `average`, the curves are the model average of these models and
/// weights (`model::validate::averaging_set`), over the factors of any of
/// them.
pub fn profiler(p: &Project, fit: &Fit, rid: u64, current: &[Option<Coded>], band: Band, average: Option<&[(Fit, f64, Vec<crate::model::terms::Term>)]>) -> (Vec<Plot>, Json) {
    let predict = |pt: &[Option<Coded>]| match average {
        Some(set) => crate::model::validate::average_point(set, pt, 0.05),
        None => fit.predict_point(pt, 0.05),
    };
    let mut factors = fit.layout().factors_used();
    for (f, _, _) in average.unwrap_or(&[]) {
        for fi in f.layout().factors_used() {
            if !factors.contains(&fi) {
                factors.push(fi);
            }
        }
    }
    factors.sort_unstable();
    let mut plots = Vec::new();
    let mut all_y = Vec::new();
    for &fi in &factors {
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        let mut lo = Vec::new();
        let mut hi = Vec::new();
        for c in factor_sweep(p, fi, 41) {
            let mut pt = current.to_vec();
            if p.factors[fi].is_mixture() {
                set_component(p, &mut pt, fi, c.num());
            } else {
                pt[fi] = Some(c);
            }
            if let Some(pr) = predict(&pt) {
                xs.push(actual_x(p, fi, c));
                ys.push(pr.y);
                let (a, b) = band.ends(&pr);
                lo.push(a);
                hi.push(b);
            }
        }
        all_y.extend(ys.iter().cloned());
        all_y.extend(lo.iter().cloned().filter(|v| v.is_finite()));
        all_y.extend(hi.iter().cloned().filter(|v| v.is_finite()));
        let cat = p.factors[fi].is_categorical();
        let disc = is_discrete(p, fi);
        let band_s = band_series(band, &xs, lo, hi, cat || disc, 0);
        let line = Series::new("Prediction", if cat { "points" } else if disc { "linepoints" } else { "line" }, xs.clone(), ys, 0);
        let cur_x = current[fi].map(|c| actual_x(p, fi, c)).unwrap_or(f64::NAN);
        let mut v = Series::new("Current", "vline", vec![cur_x], vec![], -3);
        v.dashed = true;
        plots.push(Plot {
            title: String::new(),
            x_label: factor_label(p, fi),
            y_label: resp_label(p, rid),
            x: x_axis_for(p, fi),
            y: Axis::default(),
            series: band_s.into_iter().chain([line, v]).collect(),
            kind: "xy",
            note: p.factors[fi].id.to_string(),
            ..Default::default()
        });
    }
    let yax = data_axis(&all_y, 5);
    for pl in plots.iter_mut() {
        pl.y = yax.clone();
    }
    // With a variance model: the predicted SD of single runs along the
    // factors of the variance model (a confidence band from log σ²).
    if let (Some(dm), None) = (&fit.dispersion, average) {
        let z = stats::normal_quantile(0.975);
        let mut sd_plots = Vec::new();
        let mut all = Vec::new();
        for fi in dm.layout.factors_used() {
            let (mut xs, mut ys, mut lo, mut hi) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            for c in factor_sweep(p, fi, 41) {
                let mut pt = current.to_vec();
                if p.factors[fi].is_mixture() {
                    set_component(p, &mut pt, fi, c.num());
                } else {
                    pt[fi] = Some(c);
                }
                if let Some((lv, se)) = dm.log_var(&pt) {
                    xs.push(actual_x(p, fi, c));
                    ys.push((lv / 2.0).exp());
                    let (a, b) = if band == Band::None { (f64::NAN, f64::NAN) } else { (((lv - z * se) / 2.0).exp(), ((lv + z * se) / 2.0).exp()) };
                    lo.push(a);
                    hi.push(b);
                }
            }
            all.extend(ys.iter().chain(&lo).chain(&hi).cloned().filter(|v| v.is_finite()));
            let cat = p.factors[fi].is_categorical();
            let disc = is_discrete(p, fi);
            // A confidence band: the prediction band does not apply to an SD.
            let bs = band_series(if band == Band::None { Band::None } else { Band::Confidence }, &xs, lo, hi, cat || disc, 1);
            let line = Series::new("Run SD", if cat { "points" } else if disc { "linepoints" } else { "line" }, xs.clone(), ys, 1);
            let cur_x = current[fi].map(|c| actual_x(p, fi, c)).unwrap_or(f64::NAN);
            let mut v = Series::new("Current", "vline", vec![cur_x], vec![], -3);
            v.dashed = true;
            sd_plots.push(Plot {
                title: String::new(),
                x_label: factor_label(p, fi),
                y_label: format!("Run SD of {}", p.response_index(rid).map(|i| p.responses[i].name.clone()).unwrap_or_default()),
                x: x_axis_for(p, fi),
                y: Axis::default(),
                series: bs.into_iter().chain([line, v]).collect(),
                kind: "xy",
                note: p.factors[fi].id.to_string(),
                ..Default::default()
            });
        }
        all.push(0.0);
        let sax = data_axis(&all, 5);
        for mut pl in sd_plots {
            pl.y = sax.clone();
            plots.push(pl);
        }
    }
    let pred = predict(current);
    let mut info = match pred {
        Some(pr) => json!({
            "y": num(pr.y, 6),
            "ci": [num(pr.ci.0, 5), num(pr.ci.1, 5)],
            "pi": [num(pr.pi.0, 5), num(pr.pi.1, 5)],
            "se": num(pr.se_fit, 4),
        }),
        None => json!(null),
    };
    if let (Some(dm), Some(obj)) = (&fit.dispersion, info.as_object_mut()) {
        if let Some((lv, _)) = dm.log_var(current) {
            obj.insert("sd".into(), json!(num((lv / 2.0).exp(), 5)));
        }
    }
    if let (Some(set), Some(obj)) = (average, info.as_object_mut()) {
        let mut ws: Vec<(String, f64)> = set.iter().map(|(_, w, t)| (format_formula(p, t), *w)).collect();
        ws.sort_by(|a, b| b.1.total_cmp(&a.1));
        obj.insert("average".into(), json!({ "models": set.len(), "weights": ws.iter().map(|(f, w)| json!([f, w])).collect::<Vec<_>>() }));
    }
    (plots, info)
}

pub fn interaction(p: &Project, fit: &Fit, rid: u64, a: usize, b: usize, current: &[Option<Coded>]) -> Plot {
    let traces: Vec<Coded> = match &p.factors[b].kind {
        FactorKind::Categorical { levels } => (0..levels.len()).map(Coded::Level).collect(),
        FactorKind::Mixture { .. } => vec![Coded::Num(0.0), Coded::Num(1.0)],
        _ => vec![Coded::Num(-1.0), Coded::Num(1.0)],
    };
    let mut series = Vec::new();
    let mut all = Vec::new();
    for (k, &tb) in traces.iter().enumerate() {
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        for c in factor_sweep(p, a, 25) {
            let mut pt = current.to_vec();
            if !set_pair(p, &mut pt, a, c, b, tb) {
                continue;
            }
            if let Some(pr) = fit.predict_point(&pt, 0.05) {
                xs.push(actual_x(p, a, c));
                ys.push(pr.y);
            }
        }
        all.extend(ys.iter().cloned());
        let name = format!("{} = {}", p.factors[b].name, display_value(p, b, Some(tb)));
        let kind = if p.factors[a].is_categorical() || is_discrete(p, a) { "linepoints" } else { "line" };
        series.push(Series::new(&name, kind, xs, ys, k as i32));
    }
    Plot {
        title: format!("Interaction {} × {}", p.factors[a].symbol, p.factors[b].symbol),
        x_label: factor_label(p, a),
        y_label: resp_label(p, rid),
        x: x_axis_for(p, a),
        y: data_axis(&all, 6),
        series,
        kind: "xy",
        legend: true,
        ..Default::default()
    }
}

fn grid_values(p: &Project, fit: &Fit, a: usize, b: usize, current: &[Option<Coded>], n: usize) -> (Vec<f64>, Vec<f64>, Vec<Vec<f64>>) {
    let sa = factor_sweep(p, a, n);
    let sb = factor_sweep(p, b, n);
    let xs: Vec<f64> = sa.iter().map(|&c| actual_x(p, a, c)).collect();
    let ys: Vec<f64> = sb.iter().map(|&c| actual_x(p, b, c)).collect();
    let mut grid = vec![vec![f64::NAN; sa.len()]; sb.len()];
    for (j, &cb) in sb.iter().enumerate() {
        for (i, &ca) in sa.iter().enumerate() {
            let mut pt = current.to_vec();
            if !set_pair(p, &mut pt, a, ca, b, cb) {
                continue;
            }
            if let Some(pr) = fit.predict_point(&pt, 0.05) {
                grid[j][i] = pr.y;
            }
        }
    }
    (xs, ys, grid)
}

pub fn contour(p: &Project, fit: &Fit, rid: u64, a: usize, b: usize, current: &[Option<Coded>]) -> Result<Plot, String> {
    if p.factors[a].is_categorical() || p.factors[b].is_categorical() {
        return Err("contour plots need two numeric factors".into());
    }
    let (xs, ys, grid) = grid_values(p, fit, a, b, current, 61);
    let flat: Vec<f64> = grid.iter().flatten().cloned().filter(|v| v.is_finite()).collect();
    let (vmin, vmax) = crate::plot::finite_range(&flat);
    let levels = contour_levels(vmin, vmax, 9);
    let (mut series, labels) = contours(&xs, &ys, &grid, &levels);
    series.push(labels);
    // Design points in the plane (other factors ignored).
    let (ida, idb) = (p.factors[a].id, p.factors[b].id);
    let mut px = Vec::new();
    let mut py = Vec::new();
    let mut ids = Vec::new();
    for r in &p.runs {
        if r.status == RunStatus::Excluded {
            continue;
        }
        if let (Some(va), Some(vb)) = (r.settings.get(&ida).and_then(|v| v.as_num()), r.settings.get(&idb).and_then(|v| v.as_num())) {
            px.push(va);
            py.push(vb);
            ids.push(r.run_order as i64);
        }
    }
    let mut pts = Series::new("Runs", "points", px, py, -1);
    pts.ids = ids;
    series.push(pts);
    let mut values = Vec::new();
    for row in &grid {
        values.extend(row.iter().cloned());
    }
    let (xlo, xhi) = p.factors[a].range();
    let (ylo, yhi) = p.factors[b].range();
    Ok(Plot {
        title: format!("{} contours", p.responses[p.response_index(rid).ok_or("unknown response")?].name),
        x_label: factor_label(p, a),
        y_label: factor_label(p, b),
        x: nice_axis(xlo, xhi, 6, false),
        y: nice_axis(ylo, yhi, 6, false),
        series,
        heatmap: Some(Heatmap {
            nx: xs.len(),
            ny: ys.len(),
            x0: xs[0],
            x1: xs[xs.len() - 1],
            y0: ys[0],
            y1: ys[ys.len() - 1],
            values,
            vmin,
            vmax,
            diverging: false,
            ..Default::default()
        }),
        kind: "xy",
        value_range: Some((vmin, vmax)),
        ..Default::default()
    })
}

pub fn surface(p: &Project, fit: &Fit, rid: u64, a: usize, b: usize, current: &[Option<Coded>], az: f64, el: f64) -> Result<Plot, String> {
    if p.factors[a].is_categorical() || p.factors[b].is_categorical() {
        return Err("surface plots need two numeric factors".into());
    }
    let (xs, ys, grid) = grid_values(p, fit, a, b, current, 31);
    let rname = p.responses[p.response_index(rid).ok_or("unknown response")?].name.clone();
    let mut pl = surface_3d(&xs, &ys, &grid, az, el, (&p.factors[a].name, &p.factors[b].name, &rname));
    pl.title = format!("{rname} surface");
    Ok(pl)
}

/// Raw data: response against one factor.
pub fn data_scatter(p: &Project, rid: u64, fi: usize) -> Result<Plot, String> {
    let rname = &p.responses[p.response_index(rid).ok_or("unknown response")?].name;
    let fid = p.factors[fi].id;
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    let mut ids = Vec::new();
    let conds = crate::condition::coded_conditions(p);
    let conditional = conds[fi].is_some();
    for (ri, r) in p.runs.iter().enumerate() {
        if r.status == RunStatus::Excluded {
            continue;
        }
        if conditional && crate::condition::run_activity(p, &conds, ri)[fi] == Some(false) {
            continue;
        }
        if let (Some(v), Some(y)) = (r.settings.get(&fid), r.responses.get(&rid)) {
            if let Some(c) = p.code(fi, v) {
                xs.push(actual_x(p, fi, c));
                ys.push(*y);
                ids.push(r.run_order as i64);
            }
        }
    }
    let mut s = Series::new("Runs", "points", xs.clone(), ys.clone(), 0);
    s.ids = ids;
    let mut series = vec![s];
    // Least-squares line for numeric factors.
    if !p.factors[fi].is_categorical() && xs.len() >= 2 {
        let mx = stats::mean(&xs);
        let my = stats::mean(&ys);
        let sxx: f64 = xs.iter().map(|x| (x - mx).powi(2)).sum();
        if sxx > 0.0 {
            let b = xs.iter().zip(&ys).map(|(x, y)| (x - mx) * (y - my)).sum::<f64>() / sxx;
            let (lo, hi) = p.factors[fi].range();
            let lo = lo.min(xs.iter().cloned().fold(f64::INFINITY, f64::min));
            let hi = hi.max(xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
            let mut l = Series::new(&format!("r = {}", num(stats::correlation(&xs, &ys), 3)), "line", vec![lo, hi], vec![my + b * (lo - mx), my + b * (hi - mx)], -2);
            l.dashed = true;
            series.push(l);
        }
    }
    let x = if p.factors[fi].is_categorical() {
        x_axis_for(p, fi)
    } else {
        let (lo, hi) = p.factors[fi].range();
        let mut v = xs.clone();
        v.push(lo);
        v.push(hi);
        data_axis(&v, 6)
    };
    Ok(Plot {
        title: format!("{} vs {}", rname, p.factors[fi].name),
        x_label: factor_label(p, fi),
        y_label: resp_label(p, rid),
        x,
        y: data_axis(&ys, 6),
        series,
        kind: "xy",
        legend: true,
        ..Default::default()
    })
}

/// Signal-to-noise (Taguchi) analysis grouped by controlled-factor settings.
/// Key part of a conditional factor that does not apply in a run.
const INACTIVE: &str = "—";

pub fn robustness(p: &Project, rid: u64, sn: &str) -> Result<Json, String> {
    let control: Vec<usize> = (0..p.factors.len()).filter(|&i| p.factors[i].role == Role::Controlled).collect();
    if control.is_empty() {
        return Err("no controlled factors".into());
    }
    let conds = crate::condition::coded_conditions(p);
    let mut groups: Vec<(Vec<String>, Vec<f64>)> = Vec::new();
    for (ri, r) in p.runs.iter().enumerate() {
        if r.status == RunStatus::Excluded {
            continue;
        }
        let Some(&y) = r.responses.get(&rid) else { continue };
        let active = crate::condition::run_activity(p, &conds, ri);
        // A conditional factor that does not apply in the run is a key part
        // of its own ("—"), so the run stays in the analysis.
        let key: Option<Vec<String>> = control
            .iter()
            .map(|&f| {
                if active[f] == Some(false) {
                    return Some(INACTIVE.to_string());
                }
                r.settings.get(&p.factors[f].id).map(|v| match v {
                    crate::project::Value::Num(x) => num(*x, 8),
                    crate::project::Value::Text(t) => t.clone(),
                })
            })
            .collect();
        let Some(key) = key else { continue };
        match groups.iter_mut().find(|g| g.0 == key) {
            Some(g) => g.1.push(y),
            None => groups.push((key, vec![y])),
        }
    }
    let sn_of = |v: &[f64]| -> f64 {
        match sn {
            "larger" => -10.0 * (v.iter().map(|y| 1.0 / (y * y)).sum::<f64>() / v.len() as f64).log10(),
            "smaller" => -10.0 * (v.iter().map(|y| y * y).sum::<f64>() / v.len() as f64).log10(),
            _ => {
                let m = stats::mean(v);
                let s2 = stats::variance(v);
                10.0 * (m * m / s2).log10()
            }
        }
    };
    let enough: Vec<&(Vec<String>, Vec<f64>)> = groups.iter().filter(|g| g.1.len() >= if sn == "nominal" { 2 } else { 1 }).collect();
    // Groups without a finite S/N (a zero response under "larger", zero
    // variance under "nominal", infinite values) are left out and counted.
    let usable: Vec<&(Vec<String>, Vec<f64>)> = enough.iter().cloned().filter(|g| sn_of(&g.1).is_finite()).collect();
    let excluded = enough.len() - usable.len();
    if usable.len() < 2 {
        return Err("signal-to-noise analysis needs repeated observations at the same controlled settings (crossed noise conditions or replicates)".into());
    }
    let mut cols: Vec<&str> = control.iter().map(|&f| p.factors[f].symbol.as_str()).collect();
    cols.extend(["n", "Mean", "Std. dev.", "S/N"]);
    let mut numeric = vec![false; control.len()];
    numeric.extend([true, true, true, true]);
    let mut table = Table::new(&cols, &numeric);
    let mut sns = Vec::new();
    for g in &usable {
        let s = sn_of(&g.1);
        sns.push(s);
        let mut row = g.0.clone();
        row.extend([g.1.len().to_string(), num(stats::mean(&g.1), 5), num(stats::std_dev(&g.1), 4), format::fixed(s, 3)]);
        table.push(row, "", "");
    }
    // Main effects of S/N and mean per factor level.
    let mut plots = Vec::new();
    let mut best = Vec::new();
    for (k, &f) in control.iter().enumerate() {
        // Groups where the factor does not apply have no level of it.
        let mut levels: Vec<String> = usable.iter().map(|g| g.0[k].clone()).filter(|l| l != INACTIVE).collect();
        levels.sort_by(|a, b| match (format::parse_num(a), format::parse_num(b)) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            _ => a.cmp(b),
        });
        levels.dedup();
        if levels.len() < 2 || levels.len() > 9 {
            continue;
        }
        let mut msn = Vec::new();
        let mut mmean = Vec::new();
        for l in &levels {
            let idx: Vec<usize> = (0..usable.len()).filter(|&i| usable[i].0[k] == *l).collect();
            msn.push(idx.iter().map(|&i| sns[i]).sum::<f64>() / idx.len() as f64);
            mmean.push(idx.iter().map(|&i| stats::mean(&usable[i].1)).sum::<f64>() / idx.len() as f64);
        }
        // levels whose mean S/N is not finite are never picked as best
        let key = |i: usize| if msn[i].is_finite() { msn[i] } else { f64::NEG_INFINITY };
        let bi = (0..levels.len()).max_by(|&a, &b| key(a).total_cmp(&key(b))).unwrap();
        if msn[bi].is_finite() {
            best.push(format!("{} = {}", p.factors[f].name, levels[bi]));
        }
        let xs: Vec<f64> = (0..levels.len()).map(|i| i as f64).collect();
        plots.push(Plot {
            title: String::new(),
            x_label: factor_label(p, f),
            y_label: "Mean S/N (dB)".into(),
            x: category_axis(&levels),
            y: data_axis(&msn, 5),
            series: vec![Series::new("S/N", "linepoints", xs.clone(), msn, 0)],
            kind: "xy",
            ..Default::default()
        });
        plots.push(Plot {
            title: String::new(),
            x_label: factor_label(p, f),
            y_label: "Mean response".into(),
            x: category_axis(&levels),
            y: data_axis(&mmean, 5),
            series: vec![Series::new("Mean", "linepoints", xs, mmean, 1)],
            kind: "xy",
            ..Default::default()
        });
    }
    // Shared y scale across the S/N plots.
    let all_sn: Vec<f64> = plots.iter().step_by(2).flat_map(|pl| pl.series[0].y.clone()).collect();
    let ax = data_axis(&all_sn, 5);
    for pl in plots.iter_mut().step_by(2) {
        pl.y = ax.clone();
    }
    let note = if excluded > 0 {
        format!("{excluded} setting group{} left out: the S/N ratio is not finite (a zero response for larger-is-better, or no variance for nominal-is-best).", if excluded == 1 { "" } else { "s" })
    } else {
        String::new()
    };
    Ok(json!({
        "table": table,
        "plots": plots,
        "best": best,
        "excluded": excluded,
        "note": note,
    }))
}

/// Terms in the model that a contour or interaction plot can use.
pub fn model_factor_ids(p: &Project, terms: &[Term]) -> Vec<u64> {
    let mut v: Vec<usize> = terms.iter().flat_map(|t| t.factors().collect::<Vec<_>>()).collect();
    v.sort_unstable();
    v.dedup();
    v.into_iter().map(|f| p.factors[f].id).collect()
}
