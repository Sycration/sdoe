//! Constraints on the experimental region: linear inequalities on numeric
//! factors (`2*A + B <= 10`, in actual units) and excluded combinations of
//! factor values (`not (M = Air and N = 3)`).
//!
//! A point is feasible when it satisfies every linear constraint and is not
//! an excluded combination. Optimal and extreme-vertices designs, the
//! next-run search and the optimiser keep their points feasible; the other
//! design types leave out the runs that are not; design evaluation
//! integrates over the feasible region.

use crate::condition::{self, CodedCond, Condition};
use crate::format;
use crate::project::{Coded, FactorKind, Project, Value};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum LinOp {
    #[serde(rename = "<=")]
    Le,
    #[serde(rename = ">=")]
    Ge,
}

impl LinOp {
    pub fn text(self) -> &'static str {
        match self {
            LinOp::Le => "<=",
            LinOp::Ge => ">=",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Constraint {
    /// Sum of `coefficient × value` (factor id, coefficient; actual units)
    /// `op` `rhs`.
    Linear { terms: Vec<(u64, f64)>, op: LinOp, rhs: f64 },
    /// Points where every clause holds are excluded.
    Exclude { clauses: Vec<Condition> },
}

impl Constraint {
    pub fn kind_label(&self) -> &'static str {
        match self {
            Constraint::Linear { .. } => "Linear",
            Constraint::Exclude { .. } => "Excluded combination",
        }
    }

    /// Ids of the factors the constraint refers to.
    pub fn factor_ids(&self) -> Vec<u64> {
        match self {
            Constraint::Linear { terms, .. } => terms.iter().map(|t| t.0).collect(),
            Constraint::Exclude { clauses } => clauses.iter().map(|c| c.factor).collect(),
        }
    }
}

fn symbol(p: &Project, id: u64) -> String {
    p.factor_index(id).map(|i| p.factors[i].symbol.clone()).unwrap_or_else(|| "?".into())
}

/// Display text, e.g. `2*A + B <= 10` or `not (M = Air and N = 3)`.
pub fn format(p: &Project, c: &Constraint) -> String {
    match c {
        Constraint::Linear { terms, op, rhs } => {
            let mut s = String::new();
            for (i, &(id, a)) in terms.iter().enumerate() {
                let mag = a.abs();
                let body = if (mag - 1.0).abs() < 1e-15 { symbol(p, id) } else { format!("{}*{}", format::num(mag, 10), symbol(p, id)) };
                if i == 0 {
                    s.push_str(if a < 0.0 { "-" } else { "" });
                } else {
                    s.push_str(if a < 0.0 { " - " } else { " + " });
                }
                s.push_str(&body);
            }
            format!("{s} {} {}", op.text(), format::num(*rhs, 10))
        }
        Constraint::Exclude { clauses } => {
            let parts: Vec<String> = clauses.iter().map(|cl| condition::format(p, cl)).collect();
            format!("not ({})", parts.join(" and "))
        }
    }
}

/// Factor lookup by symbol (exact, then any case) or name (any case),
/// limited to factors a design sets.
fn lookup(p: &Project, name: &str) -> Result<usize, String> {
    let fs = &p.factors;
    let fi = fs
        .iter()
        .position(|f| f.symbol == name)
        .or_else(|| fs.iter().position(|f| f.symbol.eq_ignore_ascii_case(name)))
        .or_else(|| fs.iter().position(|f| f.name.eq_ignore_ascii_case(name)))
        .ok_or_else(|| format!("unknown factor '{name}'"))?;
    if !fs[fi].role.is_designed() {
        return Err(format!("{} is {}; constraints apply to controlled and noise factors", fs[fi].name, fs[fi].role.label().to_lowercase()));
    }
    Ok(fi)
}

/// Parses constraint text: an excluded combination starts with `not`, and
/// anything else is a linear inequality.
pub fn parse(p: &Project, text: &str) -> Result<Constraint, String> {
    let t = text.replace('\u{2212}', "-");
    let t = t.trim();
    let lower = t.to_lowercase();
    let c = if lower.starts_with("not ") || lower.starts_with("not(") {
        parse_exclude(p, &t[3..])?
    } else {
        parse_linear(p, t)?
    };
    check(p, &c)?;
    check_extent(p, &c)?;
    Ok(c)
}

fn parse_exclude(p: &Project, text: &str) -> Result<Constraint, String> {
    let mut t = text.trim();
    if t.starts_with('(') && t.ends_with(')') {
        t = t[1..t.len() - 1].trim();
    }
    if t.is_empty() {
        return Err("write the combination to exclude, such as not (M = Air and T > 50)".into());
    }
    // Clauses are joined by `and` or `&`.
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    let words: Vec<&str> = t.split_inclusive(char::is_whitespace).collect();
    for w in words {
        if w.trim().eq_ignore_ascii_case("and") {
            parts.push(std::mem::take(&mut cur));
        } else {
            cur.push_str(w);
        }
    }
    parts.push(cur);
    let parts: Vec<String> = parts.iter().flat_map(|s| s.split('&').map(|x| x.trim().to_string()).collect::<Vec<_>>()).filter(|s| !s.is_empty()).collect();
    let mut clauses = Vec::new();
    for part in &parts {
        let c = condition::parse_clause(p, part).map_err(|e| format!("{part}: {e}"))?;
        clauses.push(c);
    }
    Ok(Constraint::Exclude { clauses })
}

#[derive(Debug, PartialEq)]
enum Tok {
    Num(f64),
    Name(String),
    Plus,
    Minus,
    Times,
}

fn tokens(text: &str) -> Result<Vec<Tok>, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '+' {
            out.push(Tok::Plus);
            i += 1;
        } else if c == '-' {
            out.push(Tok::Minus);
            i += 1;
        } else if c == '*' || c == '·' || c == '×' {
            out.push(Tok::Times);
            i += 1;
        } else if c.is_ascii_digit() || c == '.' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            // Exponent: e or E followed by digits (with a sign).
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let mut j = i + 1;
                if j < chars.len() && (chars[j] == '+' || chars[j] == '-') {
                    j += 1;
                }
                if j < chars.len() && chars[j].is_ascii_digit() {
                    i = j;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            let s: String = chars[start..i].iter().collect();
            out.push(Tok::Num(s.parse().map_err(|_| format!("'{s}' is not a number"))?));
        } else if c == '`' || c == '"' || c == '[' {
            let close = if c == '[' { ']' } else { c };
            let end = chars[i + 1..].iter().position(|&x| x == close).ok_or_else(|| format!("missing closing {close}"))?;
            out.push(Tok::Name(chars[i + 1..i + 1 + end].iter().collect()));
            i += end + 2;
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push(Tok::Name(chars[start..i].iter().collect()));
        } else {
            return Err(format!("unexpected '{c}'"));
        }
    }
    Ok(out)
}

/// A linear expression: coefficients by factor index and a constant.
fn parse_expr(p: &Project, text: &str) -> Result<(Vec<(usize, f64)>, f64), String> {
    let toks = tokens(text)?;
    if toks.is_empty() {
        return Err("a side of the inequality is empty".into());
    }
    let mut terms: Vec<(usize, f64)> = Vec::new();
    let mut constant = 0.0;
    let mut i = 0;
    while i < toks.len() {
        let mut sign = 1.0;
        while i < toks.len() && (toks[i] == Tok::Plus || toks[i] == Tok::Minus) {
            if toks[i] == Tok::Minus {
                sign = -sign;
            }
            i += 1;
        }
        // A term: numbers and at most one factor, multiplied.
        let mut coef = sign;
        let mut factor: Option<usize> = None;
        let mut first = true;
        while i < toks.len() {
            match &toks[i] {
                Tok::Num(x) => coef *= x,
                Tok::Name(n) => {
                    if factor.is_some() {
                        return Err(format!("a term multiplies two factors ({n}); constraints are linear"));
                    }
                    let fi = lookup(p, n)?;
                    factor = Some(fi);
                }
                Tok::Times if !first => {
                    i += 1;
                    continue;
                }
                _ => return Err("write terms such as 2*A or 3 joined by + and -".into()),
            }
            first = false;
            i += 1;
            // Implicit product (2A, 2 A) or an explicit '*'.
            if i < toks.len() && matches!(toks[i], Tok::Plus | Tok::Minus) {
                break;
            }
        }
        if first {
            return Err("a term is missing after + or -".into());
        }
        match factor {
            Some(fi) => match terms.iter_mut().find(|t| t.0 == fi) {
                Some(t) => t.1 += coef,
                None => terms.push((fi, coef)),
            },
            None => constant += coef,
        }
    }
    Ok((terms, constant))
}

fn parse_linear(p: &Project, text: &str) -> Result<Constraint, String> {
    const OPS: [(&str, LinOp, bool); 6] =
        [("<=", LinOp::Le, false), (">=", LinOp::Ge, false), ("≤", LinOp::Le, false), ("≥", LinOp::Ge, false), ("<", LinOp::Le, true), (">", LinOp::Ge, true)];
    let at = text.char_indices().find(|(_, c)| "<>=≤≥!".contains(*c));
    let Some((pos, _)) = at else {
        return Err("write a linear constraint such as 2*A + B <= 10, or an excluded combination such as not (M = Air and T > 50)".into());
    };
    let rest = &text[pos..];
    let (tok, op, _) = OPS.iter().find(|(t, _, _)| rest.starts_with(t)).ok_or("use <= or >= (an equality needs two constraints; an excluded combination starts with not)")?;
    let right = &rest[tok.len()..];
    if right.contains(|c: char| "<>=≤≥".contains(c)) {
        return Err("write one inequality, not a chain such as 0 <= A + B <= 1 (enter two constraints)".into());
    }
    let (lt, lc) = parse_expr(p, &text[..pos])?;
    let (rt, rc) = parse_expr(p, right)?;
    let mut terms = lt;
    for (fi, a) in rt {
        match terms.iter_mut().find(|t| t.0 == fi) {
            Some(t) => t.1 -= a,
            None => terms.push((fi, -a)),
        }
    }
    terms.retain(|t| t.1 != 0.0);
    if terms.is_empty() {
        return Err("the constraint contains no factor".into());
    }
    let rhs = rc - lc;
    if !rhs.is_finite() || terms.iter().any(|t| !t.1.is_finite()) {
        return Err("the numbers of the constraint must be finite".into());
    }
    Ok(Constraint::Linear { terms: terms.into_iter().map(|(fi, a)| (p.factors[fi].id, a)).collect(), op: *op, rhs })
}

/// Structural checks: the factors exist, are controlled or noise factors,
/// and suit the kind of constraint.
pub fn check(p: &Project, c: &Constraint) -> Result<(), String> {
    for id in c.factor_ids() {
        let fi = p.factor_index(id).ok_or("the constraint refers to a deleted factor")?;
        let f = &p.factors[fi];
        if !f.role.is_designed() {
            return Err(format!("{} is {}; constraints apply to controlled and noise factors", f.name, f.role.label().to_lowercase()));
        }
    }
    match c {
        Constraint::Linear { terms, rhs, .. } => {
            if terms.is_empty() {
                return Err("the constraint contains no factor".into());
            }
            if !rhs.is_finite() {
                return Err("the right side is not a finite number".into());
            }
            for &(id, a) in terms {
                let fi = p.factor_index(id).ok_or("unknown factor")?;
                if p.factors[fi].is_categorical() {
                    return Err(format!("{} is categorical; use an excluded combination (not (...)) for its levels", p.factors[fi].symbol));
                }
                if !a.is_finite() || a == 0.0 {
                    return Err("every coefficient must be a finite number other than 0".into());
                }
            }
            let mut ids: Vec<u64> = terms.iter().map(|t| t.0).collect();
            ids.sort_unstable();
            ids.dedup();
            if ids.len() != terms.len() {
                return Err("a factor appears twice in the constraint".into());
            }
        }
        Constraint::Exclude { clauses } => {
            if clauses.is_empty() {
                return Err("the excluded combination has no clause".into());
            }
            for cl in clauses {
                condition::check_values(p, cl)?;
            }
        }
    }
    Ok(())
}

/// The smallest and largest value of the left side over the factor ranges.
fn left_range(p: &Project, terms: &[(u64, f64)]) -> (f64, f64) {
    let (mut lo, mut hi) = (0.0, 0.0);
    for &(id, a) in terms {
        if let Some(fi) = p.factor_index(id) {
            let (l, h) = p.factors[fi].range();
            lo += (a * l).min(a * h);
            hi += (a * l).max(a * h);
        }
    }
    (lo, hi)
}

/// Rejects a linear constraint that no point of the factor ranges satisfies
/// or that every point does.
fn check_extent(p: &Project, c: &Constraint) -> Result<(), String> {
    if let Constraint::Linear { terms, op, rhs } = c {
        let (lo, hi) = left_range(p, terms);
        let scale = 1e-9 * (rhs.abs() + lo.abs() + hi.abs()).max(1.0);
        let (never, always) = match op {
            LinOp::Le => (lo > rhs + scale, hi <= rhs + scale),
            LinOp::Ge => (hi < rhs - scale, lo >= rhs - scale),
        };
        let range = format!("{} to {}", format::num(lo, 6), format::num(hi, 6));
        if never {
            return Err(format!("no setting within the factor ranges satisfies the constraint (the left side ranges from {range})"));
        }
        if always {
            return Err(format!("every setting within the factor ranges satisfies the constraint (the left side ranges from {range}), so it does not restrict the region"));
        }
    }
    Ok(())
}

/// Removes constraints that no longer pass the structural checks (after a
/// factor is deleted or its type, levels or role change).
pub fn prune(p: &mut Project) {
    let keep: Vec<bool> = p.constraints.iter().map(|c| check(p, c).is_ok()).collect();
    let mut it = keep.into_iter();
    p.constraints.retain(|_| it.next().unwrap_or(false));
}

/// Renames categorical levels of factor `id` inside excluded combinations.
pub fn rename_levels(p: &mut Project, id: u64, old: &[String], new: &[String]) {
    for c in p.constraints.iter_mut() {
        if let Constraint::Exclude { clauses } = c {
            for cl in clauses.iter_mut().filter(|cl| cl.factor == id) {
                for v in cl.values.iter_mut() {
                    if let Value::Text(t) = v
                        && let Some(n) = old.iter().position(|o| o == t).and_then(|i| new.get(i))
                    {
                        *t = n.clone();
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Coded form
// ---------------------------------------------------------------------------

/// A linear constraint in coded units: sum of `coef × x` <= `rhs`.
#[derive(Clone, Debug)]
pub struct CodedLinear {
    pub coefs: Vec<(usize, f64)>,
    pub rhs: f64,
    tol: f64,
}

impl CodedLinear {
    /// Left side minus right side; None when a value is missing.
    pub fn excess(&self, pt: &[Option<Coded>]) -> Option<f64> {
        let mut s = 0.0;
        for &(f, a) in &self.coefs {
            s += a * pt.get(f).copied().flatten()?.num();
        }
        Some(s - self.rhs)
    }
}

/// The constraints of a project in coded units.
#[derive(Clone, Debug, Default)]
pub struct CodedConstraints {
    pub linear: Vec<CodedLinear>,
    pub exclude: Vec<Vec<CodedCond>>,
    /// Index into the project's constraints of each linear and excluded
    /// constraint.
    linear_src: Vec<usize>,
    exclude_src: Vec<usize>,
}

impl CodedConstraints {
    pub fn new(p: &Project) -> CodedConstraints {
        let mut out = CodedConstraints::default();
        let span = p.mixture_coding().span();
        for (ci, c) in p.constraints.iter().enumerate() {
            if check(p, c).is_err() {
                continue;
            }
            match c {
                Constraint::Linear { terms, op, rhs } => {
                    // actual = offset + scale × coded
                    let sign = if *op == LinOp::Le { 1.0 } else { -1.0 };
                    let mut coefs = Vec::new();
                    let mut b = sign * rhs;
                    for &(id, a) in terms {
                        let Some(fi) = p.factor_index(id) else { continue };
                        let f = &p.factors[fi];
                        let (offset, scale) = match f.kind {
                            FactorKind::Mixture { low, .. } => (low, span),
                            _ => f.center_half(),
                        };
                        coefs.push((fi, sign * a * scale));
                        b -= sign * a * offset;
                    }
                    let tol = 1e-9 * (b.abs() + coefs.iter().map(|c| c.1.abs()).sum::<f64>()).max(1.0);
                    out.linear.push(CodedLinear { coefs, rhs: b, tol });
                    out.linear_src.push(ci);
                }
                Constraint::Exclude { clauses } => {
                    let coded: Option<Vec<CodedCond>> = clauses.iter().map(|cl| condition::code_clause(p, cl)).collect();
                    if let Some(coded) = coded {
                        out.exclude.push(coded);
                        out.exclude_src.push(ci);
                    }
                }
            }
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.linear.is_empty() && self.exclude.is_empty()
    }

    fn excluded(clauses: &[CodedCond], pt: &[Option<Coded>]) -> bool {
        clauses.iter().all(|c| pt.get(c.parent).copied().flatten().is_some_and(|v| c.holds(v)))
    }

    /// True when the point satisfies every constraint. Constraints with a
    /// missing value of the point count as satisfied.
    pub fn feasible(&self, pt: &[Option<Coded>]) -> bool {
        self.linear.iter().all(|l| l.excess(pt).is_none_or(|e| e <= l.tol)) && !self.exclude.iter().any(|c| Self::excluded(c, pt))
    }

    /// Size of the violation: the summed excess of the linear constraints
    /// (coded units) plus 1 for each excluded combination the point hits.
    pub fn violation(&self, pt: &[Option<Coded>]) -> f64 {
        let lin: f64 = self.linear.iter().filter_map(|l| l.excess(pt)).filter(|&e| e > 0.0).sum();
        lin + self.exclude.iter().filter(|c| Self::excluded(c, pt)).count() as f64
    }

    /// Indices (into the project's constraints) of the constraints the
    /// point breaks.
    pub fn broken(&self, pt: &[Option<Coded>]) -> Vec<usize> {
        let mut out: Vec<usize> = self.linear.iter().zip(&self.linear_src).filter(|(l, _)| l.excess(pt).is_some_and(|e| e > l.tol)).map(|(_, &i)| i).collect();
        out.extend(self.exclude.iter().zip(&self.exclude_src).filter(|(c, _)| Self::excluded(c, pt)).map(|(_, &i)| i));
        out.sort_unstable();
        out
    }

    /// Factor indices that appear in linear constraints.
    pub fn linear_factors(&self) -> Vec<usize> {
        let mut v: Vec<usize> = self.linear.iter().flat_map(|l| l.coefs.iter().map(|c| c.0)).collect();
        v.sort_unstable();
        v.dedup();
        v
    }
}

/// Indices of the runs (not excluded) that break constraint `ci`.
pub fn breaking_runs(p: &Project, cc: &CodedConstraints, ci: usize) -> Vec<usize> {
    p.runs
        .iter()
        .enumerate()
        .filter(|(_, r)| r.status != crate::project::RunStatus::Excluded)
        .filter(|(_, r)| cc.broken(&p.coded_run(r)).contains(&ci))
        .map(|(i, _)| i)
        .collect()
}

// ---------------------------------------------------------------------------
// Vertices of a polytope
// ---------------------------------------------------------------------------

/// A vertex with the indices of the inequality rows that are tight there.
pub type Vertex = (Vec<f64>, Vec<usize>);

/// Vertices of {x : lo <= x <= hi, eq rows hold, ineq rows a·x <= b} in d
/// dimensions, by solving every square system of the equalities and
/// d - |eq| tight inequalities (the bounds count as inequalities, low bound
/// i as row 2i and high bound i as row 2i + 1, then the rows of `ineq`).
/// None when there would be more than `max_systems` systems.
pub fn vertices(lo: &[f64], hi: &[f64], eq: &[(Vec<f64>, f64)], ineq: &[(Vec<f64>, f64)], max_systems: usize) -> Option<Vec<Vertex>> {
    let d = lo.len();
    let mut rows: Vec<(Vec<f64>, f64)> = Vec::new();
    for i in 0..d {
        let mut a = vec![0.0; d];
        a[i] = -1.0;
        rows.push((a.clone(), -lo[i]));
        a[i] = 1.0;
        rows.push((a, hi[i]));
    }
    rows.extend(ineq.iter().cloned());
    let m = rows.len();
    let k = d.checked_sub(eq.len())?;
    let count = binom(m, k);
    if count > max_systems as f64 {
        return None;
    }
    let tight = |x: &[f64], r: &(Vec<f64>, f64)| {
        let v: f64 = r.0.iter().zip(x).map(|(a, b)| a * b).sum();
        (v - r.1).abs() <= 1e-9 * (r.1.abs() + 1.0)
    };
    let ok = |x: &[f64]| {
        rows.iter().all(|r| r.0.iter().zip(x).map(|(a, b)| a * b).sum::<f64>() <= r.1 + 1e-9 * (r.1.abs() + 1.0))
            && eq.iter().all(|r| (r.0.iter().zip(x).map(|(a, b)| a * b).sum::<f64>() - r.1).abs() <= 1e-9 * (r.1.abs() + 1.0))
    };
    let mut out: Vec<Vertex> = Vec::new();
    let mut idx: Vec<usize> = (0..k).collect();
    loop {
        // Both bounds of one variable are tight together only when they are
        // equal; such systems are singular otherwise.
        let clash = idx.windows(2).any(|w| w[0] / 2 == w[1] / 2 && w[0] < 2 * d && w[1] < 2 * d);
        if !clash {
            let mut a: Vec<Vec<f64>> = eq.iter().map(|r| r.0.clone()).collect();
            let mut b: Vec<f64> = eq.iter().map(|r| r.1).collect();
            for &i in &idx {
                a.push(rows[i].0.clone());
                b.push(rows[i].1);
            }
            if let Some(x) = solve(a, b)
                && ok(&x)
                && !out.iter().any(|(v, _)| v.iter().zip(&x).all(|(p, q)| (p - q).abs() <= 1e-9))
            {
                let active: Vec<usize> = (0..m).filter(|&i| tight(&x, &rows[i])).collect();
                out.push((x, active));
            }
        }
        // Next combination.
        let mut i = k;
        loop {
            if i == 0 {
                return Some(out);
            }
            i -= 1;
            if idx[i] < m - k + i {
                idx[i] += 1;
                for j in i + 1..k {
                    idx[j] = idx[j - 1] + 1;
                }
                break;
            }
        }
        if k == 0 {
            return Some(out);
        }
    }
}

fn binom(n: usize, k: usize) -> f64 {
    if k > n {
        return 0.0;
    }
    (0..k).fold(1.0, |acc, i| acc * (n - i) as f64 / (i + 1) as f64)
}

/// Solves a square system by Gaussian elimination with partial pivoting;
/// None when it is singular.
fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for c in 0..n {
        let piv = (c..n).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[piv][c].abs() < 1e-10 {
            return None;
        }
        a.swap(c, piv);
        b.swap(c, piv);
        for r in c + 1..n {
            let f = a[r][c] / a[c][c];
            if f != 0.0 {
                for k in c..n {
                    a[r][k] -= f * a[c][k];
                }
                b[r] -= f * b[c];
            }
        }
    }
    let mut x = vec![0.0; n];
    for c in (0..n).rev() {
        let s: f64 = (c + 1..n).map(|k| a[c][k] * x[k]).sum();
        x[c] = (b[c] - s) / a[c][c];
    }
    Some(x)
}

/// Edge midpoints of a vertex list: two vertices span an edge when they
/// share at least `dim - 1` tight inequalities, with `dim` the dimension of
/// the polytope (variables minus equalities).
pub fn edge_midpoints(verts: &[Vertex], dim: usize) -> Vec<Vec<f64>> {
    let mut out = Vec::new();
    for a in 0..verts.len() {
        for b in a + 1..verts.len() {
            let shared = verts[a].1.iter().filter(|i| verts[b].1.contains(i)).count();
            if dim >= 1 && shared + 1 >= dim {
                out.push(verts[a].0.iter().zip(&verts[b].0).map(|(x, y)| 0.5 * (x + y)).collect());
            }
        }
    }
    out
}
