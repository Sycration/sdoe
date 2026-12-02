//! The experiment report as a list of blocks (headings, text, tables and
//! plots) for one of three templates, and its HTML rendering with inline
//! SVG plots. `report_pdf` and `report_docx` render the same blocks as PDF
//! and Word documents.

use crate::analysis::model_for;
use crate::format::num;
use crate::model::equation::{Syntax, equations};
use crate::plot::Plot;
use crate::project::{FactorKind, Project, RunStatus, Transform};
use crate::results;
use crate::table::Table;

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Renders a plot as SVG.
pub fn svg(p: &Plot, w: f64, h: f64) -> String {
    crate::canvas::svg(p, w, h)
}

#[derive(Clone, Debug)]
pub enum Block {
    Title(String),
    Heading(String),
    Subheading(String),
    Para(String),
    Warn(String),
    Pre(String),
    Pairs(Vec<(String, String)>),
    Table(Table),
    /// Plots side by side, two per row.
    Plots(Vec<Plot>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Template {
    /// Every section: factors, design, runs, and per response the model,
    /// statistics, tables, equations and diagnostic plots, and the optimum.
    Full,
    /// One table of the models, their equations and the optimum.
    Summary,
    /// Factors, responses and the runs, for a lab notebook.
    Data,
}

impl Template {
    pub fn parse(s: &str) -> Result<Template, String> {
        match s {
            "" | "full" => Ok(Template::Full),
            "summary" => Ok(Template::Summary),
            "data" => Ok(Template::Data),
            _ => Err(format!("unknown template '{s}'; use full, summary or data")),
        }
    }
}

pub const TEMPLATES: [(&str, &str); 3] = [("full", "Full report"), ("summary", "Summary"), ("data", "Data sheet")];

pub fn title(p: &Project) -> String {
    if p.title.is_empty() { "Experiment report".to_string() } else { p.title.clone() }
}

fn factor_table(p: &Project) -> Table {
    let has_cond = p.factors.iter().any(|f| f.condition.is_some());
    let mut heads = vec!["Symbol", "Name", "Units", "Type", "Role", "Range / levels"];
    if has_cond {
        heads.push("Applies when");
    }
    let mut t = Table::new(&heads, &vec![false; heads.len()]);
    for (fi, f) in p.factors.iter().enumerate() {
        let r = match &f.kind {
            FactorKind::Continuous { low, high } | FactorKind::Mixture { low, high } => format!("{} … {}", num(*low, 6), num(*high, 6)),
            FactorKind::Discrete { levels } => levels.iter().map(|v| num(*v, 6)).collect::<Vec<_>>().join(", "),
            FactorKind::Categorical { levels } => levels.join(", "),
        };
        let kind = match f.kind {
            FactorKind::Continuous { .. } => "Continuous",
            FactorKind::Discrete { .. } => "Discrete",
            FactorKind::Categorical { .. } => "Categorical",
            FactorKind::Mixture { .. } => "Mixture",
        };
        let mut row = vec![f.symbol.clone(), f.name.clone(), f.units.clone(), kind.into(), f.role.label().into(), r];
        if has_cond {
            row.push(crate::condition::describe(p, fi));
        }
        t.push(row, "", "");
    }
    t
}

fn response_table(p: &Project) -> Table {
    let mut t = Table::new(&["Name", "Units", "Goal", "Lower", "Target", "Upper", "Formula"], &[false, false, false, true, true, true, false]);
    let o = |v: Option<f64>| v.map(|x| num(x, 6)).unwrap_or_default();
    for r in &p.responses {
        t.push(vec![r.name.clone(), r.units.clone(), r.goal.label().into(), o(r.lower), o(r.target), o(r.upper), r.formula.clone()], "", "");
    }
    t
}

/// The Runs sheet without its empty row.
fn runs_table(p: &Project) -> Table {
    let s = crate::sheet::get(p, "runs").unwrap_or_default();
    let cols: Vec<&str> = s.columns.iter().map(|c| c.title.as_str()).filter(|t| *t != "Type").collect();
    let keep: Vec<usize> = s.columns.iter().enumerate().filter(|(_, c)| c.title != "Type").map(|(i, _)| i).collect();
    let numeric: Vec<bool> = keep.iter().map(|&i| s.columns[i].numeric).collect();
    let mut t = Table::new(&cols, &numeric);
    let n = if s.placeholder { s.rows.len().saturating_sub(1) } else { s.rows.len() };
    for (ri, row) in s.rows.iter().take(n).enumerate() {
        let em = if p.runs[ri].status == RunStatus::Excluded { "muted" } else { "" };
        t.push(keep.iter().map(|&i| row[i].text.clone()).collect(), "", em);
    }
    t
}

fn equation_text(p: &Project, f: &crate::model::fit::Fit, name: &str) -> String {
    let mut s = String::new();
    for e in equations(p, f, name, true, Syntax::Plain, 6) {
        if !e.condition.is_empty() {
            s.push_str(&e.condition);
            s.push_str(":\n");
        }
        s.push_str(&e.text);
        s.push('\n');
        if let Some(x) = e.explicit {
            s.push_str(&x);
            s.push('\n');
        }
    }
    s.trim_end().to_string()
}

fn model_text(p: &Project, rid: u64) -> String {
    let (terms, tr) = model_for(p, rid);
    let mut s = crate::model::terms::format_formula(p, &terms);
    if tr != Transform::None {
        s.push_str(&format!(" (transform {})", tr.label()));
    }
    s
}

fn done_count(p: &Project) -> usize {
    p.runs.iter().filter(|r| r.status == RunStatus::Done || r.status.is_held_out()).count()
}

/// The first rows of the optimiser's solutions table.
fn optimum_blocks(b: &mut Vec<Block>, p: &Project, opt: Option<&Table>) {
    let Some(t) = opt else { return };
    b.push(Block::Heading("Optimisation".into()));
    let crit = match p.optimize.criterion {
        crate::project::SearchCriterion::Probability => "probability of meeting every goal",
        _ => "overall desirability",
    };
    b.push(Block::Para(format!("Best settings found by maximising the {crit}, with the goals of the responses.")));
    let mut top = t.clone();
    let n = top.rows.len().min(3);
    top.rows.truncate(n);
    top.tags.truncate(n);
    top.emphasis.truncate(n);
    b.push(Block::Table(top));
}

/// The blocks of the report. `opt` is the optimiser's solutions table, when
/// the responses have goals.
pub fn blocks(p: &Project, template: Template, opt: Option<&Table>) -> Vec<Block> {
    let mut b = vec![Block::Title(title(p))];
    if !p.notes.is_empty() && template != Template::Data {
        b.push(Block::Para(p.notes.clone()));
    }
    b.push(Block::Heading("Factors".into()));
    b.push(Block::Table(factor_table(p)));
    if template == Template::Data {
        if !p.responses.is_empty() {
            b.push(Block::Heading("Responses".into()));
            b.push(Block::Table(response_table(p)));
        }
        b.push(Block::Heading(format!("Runs ({} of {} done)", done_count(p), p.runs.len())));
        b.push(Block::Table(runs_table(p)));
        return b;
    }
    if template == Template::Full {
        if !p.constraints.is_empty() {
            b.push(Block::Heading("Constraints".into()));
            let cc = crate::constraint::CodedConstraints::new(p);
            let mut t = Table::new(&["Constraint", "Type", "Runs breaking it"], &[false, false, true]);
            for (ci, c) in p.constraints.iter().enumerate() {
                let n = crate::constraint::breaking_runs(p, &cc, ci).len();
                t.push(vec![crate::constraint::format(p, c), c.kind_label().into(), n.to_string()], "", "");
            }
            b.push(Block::Table(t));
        }
        if let Some(d) = &p.design {
            b.push(Block::Heading(format!("Design: {}", d.method)));
            b.push(Block::Pre(d.notes.join("\n")));
        }
        b.push(Block::Heading("Runs".into()));
        b.push(Block::Para(format!("{} runs, {} completed.", p.runs.len(), done_count(p))));
        if !p.runs.is_empty() {
            b.push(Block::Table(runs_table(p)));
        }
    } else {
        b.push(Block::Para(format!("{} runs, {} completed.", p.runs.len(), done_count(p))));
    }
    if template == Template::Summary {
        let keys = ["Runs used", "R²", "Adjusted R²", "Predicted R²", "Std. deviation"];
        let mut cols = vec!["Response", "Model"];
        cols.extend(keys);
        let mut num = vec![false, false];
        num.extend([true; 5]);
        let mut t = Table::new(&cols, &num);
        let mut eqs = String::new();
        for r in &p.responses {
            match results::fit_for(p, r.id) {
                Ok(f) => {
                    let stats = results::stats_pairs(&f);
                    let mut row = vec![r.name.clone(), model_text(p, r.id)];
                    row.extend(keys.iter().map(|k| stats.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone()).unwrap_or_default()));
                    t.push(row, "", "");
                    eqs.push_str(&equation_text(p, &f, &r.name));
                    eqs.push_str("\n\n");
                }
                Err(e) => t.push(vec![r.name.clone(), e, String::new(), String::new(), String::new(), String::new(), String::new()], "", "muted"),
            }
        }
        if !p.responses.is_empty() {
            b.push(Block::Heading("Models".into()));
            b.push(Block::Table(t));
            if !eqs.trim().is_empty() {
                b.push(Block::Subheading("Equations in actual units".into()));
                b.push(Block::Pre(eqs.trim_end().to_string()));
            }
        }
        optimum_blocks(&mut b, p, opt);
        return b;
    }
    for r in &p.responses {
        b.push(Block::Heading(format!("Response: {}", r.name)));
        let (terms, tr) = model_for(p, r.id);
        let f = match results::fit_for(p, r.id) {
            Ok(f) => f,
            Err(e) => {
                b.push(Block::Warn(e));
                continue;
            }
        };
        if !r.formula.is_empty() {
            b.push(Block::Para(format!("Computed as {}.", r.formula)));
        }
        if f.nonlinear.is_some() || f.gp.is_some() {
            let kind = if f.gp.is_some() { format!("Gaussian process ({} correlation)", f.gp.as_ref().unwrap().kernel.label()) } else { "nonlinear".to_string() };
            b.push(Block::Para(format!("Model ({kind}): {}", results::special_formula(p, &f))));
            match results::special_tables(p, r.id, &f) {
                Ok((stats, table, warnings)) => {
                    for w in warnings {
                        b.push(Block::Warn(w));
                    }
                    b.push(Block::Pairs(stats));
                    b.push(Block::Subheading("Parameters".into()));
                    b.push(Block::Table(table));
                }
                Err(e) => b.push(Block::Warn(e)),
            }
            if let Some(nl) = &f.nonlinear {
                b.push(Block::Subheading("Equation in actual units".into()));
                let mut text = format!("{} = {}", r.name, nl.spec.formula);
                for (k, name) in nl.model.params.iter().enumerate() {
                    text.push_str(&format!("\n{name} = {}", crate::format::num(nl.theta[k], 10)));
                }
                b.push(Block::Pre(text));
            }
            b.push(Block::Plots(vec![results::plot_pred_actual(p, &f, r.id), results::plot_resid_normal(p, &f), results::plot_resid_fitted(p, &f)]));
            continue;
        }
        b.push(Block::Para(format!("Model: {}", model_text(p, r.id))));
        for w in results::warnings(p, &f) {
            b.push(Block::Warn(w));
        }
        let mut stats = results::stats_pairs(&f);
        stats.extend(crate::model::validate::report(p, r.id, &terms, tr, &f).pairs());
        b.push(Block::Pairs(stats));
        b.push(Block::Subheading(
            if f.glm.is_some() {
                "Analysis of deviance"
            } else if f.mixed.is_some() {
                "F tests (Satterthwaite denominator df)"
            } else if f.dispersion.is_some() {
                "Wald tests of the mean model"
            } else {
                "Analysis of variance"
            }
            .into(),
        ));
        b.push(Block::Table(results::anova_table(&f)));
        b.push(Block::Subheading("Coefficients (coded units)".into()));
        b.push(Block::Table(results::coefficient_table(&f)));
        if let Some(dm) = &f.dispersion {
            b.push(Block::Subheading("Variance model (log σ², coded units)".into()));
            b.push(Block::Table(results::dispersion_coefficient_table(dm)));
        }
        b.push(Block::Subheading("Equation in actual units".into()));
        b.push(Block::Pre(equation_text(p, &f, &r.name)));
        for line in results::canonical(p, &f) {
            b.push(Block::Para(line));
        }
        b.push(Block::Plots(vec![
            results::plot_pred_actual(p, &f, r.id),
            results::plot_resid_normal(p, &f),
            results::plot_pareto(&f),
            results::plot_resid_fitted(p, &f),
        ]));
    }
    optimum_blocks(&mut b, p, opt);
    b
}

fn kv(pairs: &[(String, String)]) -> String {
    let mut s = String::from("<table class=\"kv\">");
    for (k, v) in pairs {
        s.push_str(&format!("<tr><th>{}</th><td>{}</td></tr>", esc(k), esc(v)));
    }
    s.push_str("</table>");
    s
}

/// Every character of the text of the blocks (plots included).
fn characters(blocks: &[Block]) -> (std::collections::BTreeSet<char>, std::collections::BTreeSet<char>) {
    let mut sans = std::collections::BTreeSet::new();
    let mut mono = std::collections::BTreeSet::new();
    let add = |set: &mut std::collections::BTreeSet<char>, t: &str| set.extend(t.chars());
    for b in blocks {
        match b {
            Block::Title(t) | Block::Heading(t) | Block::Subheading(t) | Block::Para(t) | Block::Warn(t) => add(&mut sans, t),
            Block::Pre(t) => add(&mut mono, t),
            Block::Pairs(p) => p.iter().for_each(|(k, v)| {
                add(&mut sans, k);
                add(&mut sans, v)
            }),
            Block::Table(t) => {
                t.columns.iter().for_each(|c| add(&mut sans, c));
                t.rows.iter().flatten().for_each(|c| add(&mut sans, c));
            }
            Block::Plots(ps) => {
                for p in ps {
                    for t in [&p.title, &p.x_label, &p.y_label] {
                        add(&mut sans, t);
                    }
                    p.x.ticks.iter().chain(&p.y.ticks).for_each(|t| add(&mut sans, &t.label));
                    p.series.iter().for_each(|se| {
                        add(&mut sans, &se.name);
                        se.labels.iter().for_each(|l| add(&mut sans, l))
                    });
                }
            }
        }
    }
    (sans, mono)
}

/// CSS @font-face rules with the bundled fonts, cut down to the characters
/// of the report, as data URLs.
fn font_faces(blocks: &[Block]) -> String {
    use crate::font::{Face, font};
    let (sans, mono) = characters(blocks);
    let mut css = String::new();
    for (face, chars, weight) in [(Face::Regular, &sans, "normal"), (Face::Bold, &sans, "bold"), (Face::Mono, &mono, "normal")] {
        let f = font(face);
        let keep: std::collections::BTreeSet<u16> = chars.iter().map(|&c| f.glyph(c)).collect();
        css.push_str(&format!(
            "@font-face{{font-family:'{}';font-weight:{weight};src:url(data:font/ttf;base64,{}) format('truetype')}}",
            face.family(),
            crate::xlsx::base64_encode(&f.subset(&keep))
        ));
    }
    css
}

/// The report as a self-contained HTML page.
pub fn html(blocks: &[Block]) -> String {
    let title = blocks.iter().find_map(|b| if let Block::Title(t) = b { Some(t.clone()) } else { None }).unwrap_or_default();
    let mut s = format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>{}</title><style>{}\
body{{font-family:'Liberation Sans',sans-serif;max-width:1000px;margin:24px auto;padding:0 16px;color:#222}}\
table{{border-collapse:collapse;margin:8px 0 16px}}th,td{{border-bottom:1px solid #ddd;padding:3px 8px;text-align:left}}\
td.n,th.n{{text-align:right;font-variant-numeric:tabular-nums}}tr.good td{{font-weight:600}}tr.muted td{{color:#888}}tr.strong td{{font-weight:600}}tr.bad td{{color:#b03030}}\
pre{{background:#f5f5f5;padding:8px;overflow-x:auto;font-family:'Liberation Mono',monospace}}.warn{{color:#a04000}}h2{{border-bottom:2px solid #ccc;padding-bottom:4px;margin-top:32px}}\
.plots svg{{margin:4px}}</style></head><body>",
        esc(&title),
        font_faces(blocks)
    );
    let mut plot_id = 0;
    for b in blocks {
        match b {
            Block::Title(t) => s.push_str(&format!("<h1>{}</h1>", esc(t))),
            Block::Heading(t) => s.push_str(&format!("<h2>{}</h2>", esc(t))),
            Block::Subheading(t) => s.push_str(&format!("<h3>{}</h3>", esc(t))),
            Block::Para(t) => s.push_str(&format!("<p>{}</p>", esc(t))),
            Block::Warn(t) => s.push_str(&format!("<p class=\"warn\">{}</p>", esc(t))),
            Block::Pre(t) => s.push_str(&format!("<pre>{}</pre>", esc(t))),
            Block::Pairs(p) => s.push_str(&kv(p)),
            Block::Table(t) => s.push_str(&t.to_html()),
            Block::Plots(ps) => {
                s.push_str("<div class=\"plots\">");
                for p in ps {
                    plot_id += 1;
                    s.push_str(&crate::canvas::svg_with_id(p, 420.0, 340.0, &format!("p{plot_id}"), false));
                }
                s.push_str("</div>");
            }
        }
    }
    s.push_str("</body></html>");
    s
}
