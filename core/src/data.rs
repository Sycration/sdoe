//! Data tools of the Runs sheet: columns named by keys, sorting by any
//! column, recoding values and the runs that a condition selects.
//!
//! Column keys: `factor:<id>`, `response:<id>`, `run`, `std`, `type`,
//! `status`.

use crate::expr::{Col, V, value};
use crate::format;
use crate::project::{FactorKind, Project, RunStatus, Value};
use std::cmp::Ordering;

pub fn parse_key(p: &Project, key: &str) -> Result<Col, String> {
    let bad = || format!("unknown column '{key}'");
    let id = |s: &str| s.parse::<u64>().map_err(|_| bad());
    let c = match key {
        "run" => Col::Run,
        "std" => Col::Std,
        "type" => Col::Type,
        "status" => Col::Status,
        k if k.starts_with("factor:") => Col::Factor(id(&k[7..])?),
        k if k.starts_with("response:") => Col::Response(id(&k[9..])?),
        _ => return Err(bad()),
    };
    match &c {
        Col::Factor(i) if p.factor_index(*i).is_none() => Err(bad()),
        Col::Response(i) if !p.responses.iter().any(|r| r.id == *i) => Err(bad()),
        _ => Ok(c),
    }
}

pub fn key(c: &Col) -> String {
    match c {
        Col::Factor(id) => format!("factor:{id}"),
        Col::Response(id) => format!("response:{id}"),
        Col::Run => "run".into(),
        Col::Std => "std".into(),
        Col::Type => "type".into(),
        Col::Status => "status".into(),
    }
}

/// Display name of a column (with units).
pub fn name(p: &Project, c: &Col) -> String {
    match c {
        Col::Factor(id) => {
            let f = &p.factors[p.factor_index(*id).unwrap_or(0)];
            if f.units.is_empty() { f.name.clone() } else { format!("{} [{}]", f.name, f.units) }
        }
        Col::Response(id) => {
            let r = p.responses.iter().find(|r| r.id == *id);
            r.map(|r| if r.units.is_empty() { r.name.clone() } else { format!("{} [{}]", r.name, r.units) }).unwrap_or_default()
        }
        Col::Run => "Run".into(),
        Col::Std => "Std".into(),
        Col::Type => "Type".into(),
        Col::Status => "Status".into(),
    }
}

/// Levels of a categorical column, in their order.
pub fn levels(p: &Project, c: &Col) -> Option<Vec<String>> {
    match c {
        Col::Factor(id) => match &p.factors[p.factor_index(*id)?].kind {
            FactorKind::Categorical { levels } => Some(levels.clone()),
            _ => None,
        },
        Col::Status => Some(RunStatus::ALL.iter().map(|s| s.label().to_string()).collect()),
        Col::Type => {
            let mut v: Vec<String> = Vec::new();
            for r in &p.runs {
                if !v.contains(&r.point_type) {
                    v.push(r.point_type.clone());
                }
            }
            Some(v)
        }
        _ => None,
    }
}

/// Sort position of a value: numbers by value, levels by their order,
/// other text alphabetically; missing values last.
fn rank(levels: &Option<Vec<String>>, v: &V) -> (u8, f64, String) {
    match v {
        V::Missing => (2, 0.0, String::new()),
        V::Num(x) => (0, *x, String::new()),
        V::Text(t) => match levels.as_ref().and_then(|l| l.iter().position(|x| x == t)) {
            Some(i) => (0, i as f64, String::new()),
            None => match format::parse_num(t) {
                Some(x) => (0, x, String::new()),
                None => (1, 0.0, t.to_lowercase()),
            },
        },
    }
}

/// Sorts the runs by the columns in turn (stable), each ascending or
/// descending; missing values go last either way.
pub fn sort(p: &mut Project, by: &[(Col, bool)]) {
    let keys: Vec<Vec<(u8, f64, String)>> = p
        .runs
        .iter()
        .map(|r| {
            by.iter()
                .map(|(c, _)| {
                    let lv = levels(p, c);
                    rank(&lv, &value(p, r, c))
                })
                .collect()
        })
        .collect();
    let mut idx: Vec<usize> = (0..p.runs.len()).collect();
    idx.sort_by(|&a, &b| {
        for (k, (_, desc)) in by.iter().enumerate() {
            let (x, y) = (&keys[a][k], &keys[b][k]);
            let o = x.0.cmp(&y.0).then_with(|| {
                let o = x.1.partial_cmp(&y.1).unwrap_or(Ordering::Equal).then_with(|| x.2.cmp(&y.2));
                if *desc { o.reverse() } else { o }
            });
            if o != Ordering::Equal {
                return o;
            }
        }
        Ordering::Equal
    });
    let old = std::mem::take(&mut p.runs);
    let mut slots: Vec<Option<_>> = old.into_iter().map(Some).collect();
    p.runs = idx.into_iter().map(|i| slots[i].take().unwrap()).collect();
}

/// Recodes the values of a column: each pair maps a value to a new one. For
/// a categorical factor the new value may be a new level name (a renaming)
/// or another level (a merge). For a numeric column an empty new value
/// clears the cells. Returns the number of cells changed.
pub fn recode(p: &mut Project, c: &Col, map: &[(String, String)]) -> Result<usize, String> {
    if map.is_empty() {
        return Err("no values to recode".into());
    }
    match c {
        Col::Factor(id) => {
            let fi = p.factor_index(*id).ok_or("unknown factor")?;
            if let FactorKind::Categorical { levels } = &p.factors[fi].kind {
                let old = levels.clone();
                let mut new = old.clone();
                for (from, to) in map {
                    let to = to.trim();
                    let i = old.iter().position(|l| l == from.trim()).ok_or_else(|| format!("'{from}' is not a level of {}", p.factors[fi].name))?;
                    if to.is_empty() {
                        return Err("a level cannot be recoded to an empty value".into());
                    }
                    new[i] = to.to_string();
                }
                let mut merged: Vec<String> = Vec::new();
                for l in &new {
                    if !merged.contains(l) {
                        merged.push(l.clone());
                    }
                }
                if merged.len() < 2 {
                    return Err("a categorical factor needs at least two levels".into());
                }
                let mut n = 0;
                for r in p.runs.iter_mut() {
                    if let Some(Value::Text(t)) = r.settings.get_mut(id) {
                        if let Some(i) = old.iter().position(|l| l == t) {
                            if new[i] != *t {
                                *t = new[i].clone();
                                n += 1;
                            }
                        }
                    }
                }
                p.factors[fi].kind = FactorKind::Categorical { levels: merged };
                crate::condition::rename_levels(p, *id, &old, &new);
                crate::constraint::rename_levels(p, *id, &old, &new);
                crate::condition::prune(p);
                crate::constraint::prune(p);
                return Ok(n);
            }
            let pairs = numeric_map(map)?;
            let mut n = 0;
            for ri in 0..p.runs.len() {
                let Some(Value::Num(x)) = p.runs[ri].settings.get(id).cloned() else { continue };
                if let Some((_, to)) = pairs.iter().find(|(f, _)| *f == x) {
                    match to {
                        Some(y) => {
                            let v = crate::sheet::entered_value(p, fi, &format::num(*y, 15))?;
                            p.runs[ri].settings.insert(*id, v);
                        }
                        None => {
                            p.runs[ri].settings.remove(id);
                        }
                    }
                    n += 1;
                }
            }
            Ok(n)
        }
        Col::Response(id) => {
            let r = p.responses.iter().find(|r| r.id == *id).ok_or("unknown response")?;
            if !r.formula.is_empty() {
                return Err(format!("{} is computed from its formula", r.name));
            }
            let pairs = numeric_map(map)?;
            let mut n = 0;
            for run in p.runs.iter_mut() {
                let Some(x) = run.responses.get(id).copied() else { continue };
                if let Some((_, to)) = pairs.iter().find(|(f, _)| *f == x) {
                    match to {
                        Some(y) => run.responses.insert(*id, *y),
                        None => run.responses.remove(id),
                    };
                    n += 1;
                }
            }
            Ok(n)
        }
        _ => Err("only factor and response columns can be recoded".into()),
    }
}

fn numeric_map(map: &[(String, String)]) -> Result<Vec<(f64, Option<f64>)>, String> {
    map.iter()
        .map(|(f, t)| {
            let from = format::parse_num(f).ok_or_else(|| format!("'{f}' is not a number"))?;
            let to = if t.trim().is_empty() { None } else { Some(format::parse_num(t).ok_or_else(|| format!("'{t}' is not a number"))?) };
            Ok((from, to))
        })
        .collect()
}

/// The distinct values of a column with their counts (for the recode
/// dialog), in sort order.
pub fn distinct(p: &Project, c: &Col) -> Vec<(String, usize)> {
    let lv = levels(p, c);
    let mut out: Vec<(V, usize)> = Vec::new();
    for r in &p.runs {
        let v = value(p, r, c);
        if v == V::Missing {
            continue;
        }
        match out.iter_mut().find(|(x, _)| *x == v) {
            Some(e) => e.1 += 1,
            None => out.push((v, 1)),
        }
    }
    out.sort_by(|a, b| {
        let (x, y) = (rank(&lv, &a.0), rank(&lv, &b.0));
        x.0.cmp(&y.0).then(x.1.partial_cmp(&y.1).unwrap_or(Ordering::Equal)).then(x.2.cmp(&y.2))
    });
    // Levels without runs are listed too, so that they can be merged.
    let mut res: Vec<(String, usize)> = out
        .into_iter()
        .map(|(v, n)| {
            (
                match v {
                    V::Num(x) => format::num(x, 10),
                    V::Text(t) => t,
                    V::Missing => String::new(),
                },
                n,
            )
        })
        .collect();
    if let (Col::Factor(_), Some(l)) = (c, &lv) {
        for (i, name) in l.iter().enumerate() {
            if !res.iter().any(|(t, _)| t == name) {
                res.insert(i.min(res.len()), (name.clone(), 0));
            }
        }
    }
    res
}
