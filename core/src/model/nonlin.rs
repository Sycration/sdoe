//! User-defined nonlinear models, e.g. `a * (1 - exp(-k * Time)) + c`:
//! factor names are variables (in actual units), other names are parameters
//! with starting values and optional bounds. The model is fitted by
//! least squares with a bounded Levenberg-Marquardt method; the derivatives
//! with respect to the parameters are exact (forward-mode dual numbers).
//! Parameters get standard errors from (J'J)^-1 s², Wald intervals and
//! profile-likelihood intervals (where the residual sum of squares, with the
//! parameter held and the others refitted, reaches S (1 + t² / (n - p))).

use crate::linalg::{Mat, inverse_spd};
use crate::project::{FactorKind, Project};
use crate::stats;
use serde::{Deserialize, Serialize};

/// A parameter of a nonlinear model as stored in the project.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ParamSpec {
    pub name: String,
    pub start: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lower: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upper: Option<f64>,
}

/// A nonlinear model as stored in the project.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct NonlinearSpec {
    pub formula: String,
    pub parameters: Vec<ParamSpec>,
}

#[derive(Clone, Debug)]
enum Node {
    Num(f64),
    /// Factor index.
    Var(usize),
    /// Parameter index.
    Par(usize),
    Neg(Box<Node>),
    Bin(char, Box<Node>, Box<Node>),
    Call(Func, Box<Node>),
}

#[derive(Clone, Copy, Debug)]
enum Func {
    Exp,
    Ln,
    Log10,
    Sqrt,
    Abs,
    Sin,
    Cos,
    Tan,
    Atan,
    Tanh,
}

const FUNCS: [(&str, Func); 11] = [
    ("exp", Func::Exp),
    ("ln", Func::Ln),
    ("log", Func::Ln),
    ("log10", Func::Log10),
    ("sqrt", Func::Sqrt),
    ("abs", Func::Abs),
    ("sin", Func::Sin),
    ("cos", Func::Cos),
    ("tan", Func::Tan),
    ("atan", Func::Atan),
    ("tanh", Func::Tanh),
];

/// A parsed nonlinear model.
#[derive(Clone, Debug)]
pub struct Model {
    root: Node,
    /// Parameter names, in order of first appearance.
    pub params: Vec<String>,
    /// Factor indices used, in order of first appearance.
    pub factors: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Name(String),
    /// A quoted factor name.
    Quoted(String),
    Op(char),
}

fn tokenize(s: &str) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch.is_ascii_digit() || (ch == '.' && c.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let st = i;
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.') {
                i += 1;
            }
            if i < c.len() && (c[i] == 'e' || c[i] == 'E') && c.get(i + 1).is_some_and(|d| d.is_ascii_digit() || *d == '-' || *d == '+') {
                i += 2;
                while i < c.len() && c[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let t: String = c[st..i].iter().collect();
            out.push(Tok::Num(t.parse().map_err(|_| format!("bad number '{t}'"))?));
        } else if ch.is_alphabetic() || ch == '_' {
            let st = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_' || c[i] == '.') {
                i += 1;
            }
            out.push(Tok::Name(c[st..i].iter().collect()));
        } else if ch == '"' || ch == '`' || ch == '[' {
            let close = if ch == '[' { ']' } else { ch };
            let st = i + 1;
            i += 1;
            while i < c.len() && c[i] != close {
                i += 1;
            }
            if i >= c.len() {
                return Err(format!("missing closing {close}"));
            }
            out.push(Tok::Quoted(c[st..i].iter().collect()));
            i += 1;
        } else if "+-*/^()".contains(ch) {
            out.push(Tok::Op(ch));
            i += 1;
        } else {
            return Err(format!("unexpected character '{ch}'"));
        }
    }
    Ok(out)
}

struct Parser<'a> {
    toks: Vec<Tok>,
    pos: usize,
    p: &'a Project,
    params: Vec<String>,
    factors: Vec<usize>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn eat(&mut self, op: char) -> bool {
        if self.peek() == Some(&Tok::Op(op)) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn expr(&mut self) -> Result<Node, String> {
        let mut a = self.term()?;
        loop {
            if self.eat('+') {
                a = Node::Bin('+', Box::new(a), Box::new(self.term()?));
            } else if self.eat('-') {
                a = Node::Bin('-', Box::new(a), Box::new(self.term()?));
            } else {
                return Ok(a);
            }
        }
    }
    fn term(&mut self) -> Result<Node, String> {
        let mut a = self.unary()?;
        loop {
            if self.eat('*') {
                a = Node::Bin('*', Box::new(a), Box::new(self.unary()?));
            } else if self.eat('/') {
                a = Node::Bin('/', Box::new(a), Box::new(self.unary()?));
            } else {
                return Ok(a);
            }
        }
    }
    fn unary(&mut self) -> Result<Node, String> {
        if self.eat('-') {
            return Ok(Node::Neg(Box::new(self.unary()?)));
        }
        if self.eat('+') {
            return self.unary();
        }
        self.power()
    }
    fn power(&mut self) -> Result<Node, String> {
        let base = self.atom()?;
        if self.eat('^') {
            // Right-associative; the exponent may carry a sign.
            let e = self.unary()?;
            return Ok(Node::Bin('^', Box::new(base), Box::new(e)));
        }
        Ok(base)
    }
    fn var(&mut self, fi: usize) -> Result<Node, String> {
        let f = &self.p.factors[fi];
        if matches!(f.kind, FactorKind::Categorical { .. }) {
            return Err(format!("the categorical factor {} cannot enter a nonlinear model", f.name));
        }
        if !self.factors.contains(&fi) {
            self.factors.push(fi);
        }
        Ok(Node::Var(fi))
    }
    fn atom(&mut self) -> Result<Node, String> {
        match self.toks.get(self.pos).cloned() {
            Some(Tok::Num(v)) => {
                self.pos += 1;
                Ok(Node::Num(v))
            }
            Some(Tok::Op('(')) => {
                self.pos += 1;
                let e = self.expr()?;
                if !self.eat(')') {
                    return Err("missing )".into());
                }
                Ok(e)
            }
            Some(Tok::Quoted(name)) => {
                self.pos += 1;
                let fi = self.p.factors.iter().position(|f| f.name.eq_ignore_ascii_case(name.trim()) || f.symbol.eq_ignore_ascii_case(name.trim())).ok_or_else(|| format!("no factor named '{name}'"))?;
                self.var(fi)
            }
            Some(Tok::Name(name)) => {
                self.pos += 1;
                if self.peek() == Some(&Tok::Op('(')) {
                    let f = FUNCS.iter().find(|(n, _)| n.eq_ignore_ascii_case(&name)).ok_or_else(|| format!("unknown function '{name}'"))?.1;
                    self.pos += 1;
                    let e = self.expr()?;
                    if !self.eat(')') {
                        return Err("missing )".into());
                    }
                    return Ok(Node::Call(f, Box::new(e)));
                }
                if name.eq_ignore_ascii_case("pi") {
                    return Ok(Node::Num(std::f64::consts::PI));
                }
                if let Some(fi) = self.p.factors.iter().position(|f| f.symbol == name || f.name == name) {
                    return self.var(fi);
                }
                if let Some(k) = self.params.iter().position(|q| *q == name) {
                    return Ok(Node::Par(k));
                }
                self.params.push(name);
                Ok(Node::Par(self.params.len() - 1))
            }
            Some(t) => Err(format!("unexpected {t:?}")),
            None => Err("the formula ends early".into()),
        }
    }
}

/// Value and gradient with respect to the parameters.
#[derive(Clone, Debug)]
struct Dual {
    v: f64,
    d: Vec<f64>,
}

impl Dual {
    fn constant(v: f64, n: usize) -> Dual {
        Dual { v, d: vec![0.0; n] }
    }
    /// f(v) with derivative f'(v).
    fn chain(self, v: f64, dv: f64) -> Dual {
        Dual { v, d: self.d.into_iter().map(|x| x * dv).collect() }
    }
}

impl Model {
    pub fn parse(p: &Project, text: &str) -> Result<Model, String> {
        let toks = tokenize(text)?;
        if toks.is_empty() {
            return Err("the formula is empty".into());
        }
        let mut ps = Parser { toks, pos: 0, p, params: Vec::new(), factors: Vec::new() };
        let root = ps.expr()?;
        if ps.pos < ps.toks.len() {
            return Err(format!("unexpected {:?}", ps.toks[ps.pos]));
        }
        if ps.params.is_empty() {
            return Err("the formula has no parameters (names that are not factors)".into());
        }
        Ok(Model { root, params: ps.params, factors: ps.factors })
    }

    /// Value and gradient at the factor values `x` (actual units, by factor
    /// index) and parameters `theta`.
    pub fn eval(&self, x: &[f64], theta: &[f64]) -> (f64, Vec<f64>) {
        let d = eval_node(&self.root, x, theta);
        (d.v, d.d)
    }

    pub fn value(&self, x: &[f64], theta: &[f64]) -> f64 {
        self.eval(x, theta).0
    }
}

fn eval_node(n: &Node, x: &[f64], th: &[f64]) -> Dual {
    let k = th.len();
    match n {
        Node::Num(v) => Dual::constant(*v, k),
        Node::Var(f) => Dual::constant(x[*f], k),
        Node::Par(i) => {
            let mut d = Dual::constant(th[*i], k);
            d.d[*i] = 1.0;
            d
        }
        Node::Neg(a) => {
            let a = eval_node(a, x, th);
            Dual { v: -a.v, d: a.d.iter().map(|v| -v).collect() }
        }
        Node::Bin(op, a, b) => {
            let a = eval_node(a, x, th);
            let b = eval_node(b, x, th);
            match op {
                '+' => Dual { v: a.v + b.v, d: a.d.iter().zip(&b.d).map(|(p, q)| p + q).collect() },
                '-' => Dual { v: a.v - b.v, d: a.d.iter().zip(&b.d).map(|(p, q)| p - q).collect() },
                '*' => Dual { v: a.v * b.v, d: a.d.iter().zip(&b.d).map(|(p, q)| p * b.v + a.v * q).collect() },
                '/' => Dual { v: a.v / b.v, d: a.d.iter().zip(&b.d).map(|(p, q)| (p * b.v - a.v * q) / (b.v * b.v)).collect() },
                _ => {
                    // a^b: with a constant exponent, b a^(b-1) da; otherwise
                    // a^b (b' ln a + b a'/a).
                    let v = a.v.powf(b.v);
                    let const_b = b.d.iter().all(|q| *q == 0.0);
                    let d = if const_b {
                        let f = if b.v == 0.0 { 0.0 } else { b.v * a.v.powf(b.v - 1.0) };
                        a.d.iter().map(|p| f * p).collect()
                    } else {
                        let la = a.v.ln();
                        a.d.iter().zip(&b.d).map(|(p, q)| v * (q * la + b.v * p / a.v)).collect()
                    };
                    Dual { v, d }
                }
            }
        }
        Node::Call(f, a) => {
            let a = eval_node(a, x, th);
            let u = a.v;
            match f {
                Func::Exp => {
                    let e = u.exp();
                    a.chain(e, e)
                }
                Func::Ln => a.chain(u.ln(), 1.0 / u),
                Func::Log10 => a.chain(u.log10(), 1.0 / (u * std::f64::consts::LN_10)),
                Func::Sqrt => {
                    let s = u.sqrt();
                    a.chain(s, 0.5 / s)
                }
                Func::Abs => a.chain(u.abs(), if u < 0.0 { -1.0 } else { 1.0 }),
                Func::Sin => a.chain(u.sin(), u.cos()),
                Func::Cos => a.chain(u.cos(), -u.sin()),
                Func::Tan => {
                    let t = u.tan();
                    a.chain(t, 1.0 + t * t)
                }
                Func::Atan => a.chain(u.atan(), 1.0 / (1.0 + u * u)),
                Func::Tanh => {
                    let t = u.tanh();
                    a.chain(t, 1.0 - t * t)
                }
            }
        }
    }
}

/// Least-squares problem: rows of factor values and responses.
pub struct Problem<'a> {
    pub model: &'a Model,
    pub x: &'a [Vec<f64>],
    pub y: &'a [f64],
    pub lower: Vec<f64>,
    pub upper: Vec<f64>,
}

/// Result of a fit.
#[derive(Clone, Debug)]
pub struct Estimate {
    pub theta: Vec<f64>,
    pub sse: f64,
    pub iterations: usize,
    pub converged: bool,
}

impl Problem<'_> {
    fn residuals(&self, th: &[f64]) -> (Vec<f64>, Mat) {
        let n = self.y.len();
        let k = th.len();
        let mut r = vec![0.0; n];
        let mut j = Mat::zeros(n, k);
        for i in 0..n {
            let (v, g) = self.model.eval(&self.x[i], th);
            r[i] = self.y[i] - v;
            j.row_mut(i).copy_from_slice(&g);
        }
        (r, j)
    }

    pub fn sse(&self, th: &[f64]) -> f64 {
        (0..self.y.len()).map(|i| (self.y[i] - self.model.value(&self.x[i], th)).powi(2)).sum()
    }

    fn clamp(&self, th: &mut [f64]) {
        for (k, v) in th.iter_mut().enumerate() {
            *v = v.max(self.lower[k]).min(self.upper[k]);
        }
    }

    /// Levenberg-Marquardt from `start`; `fixed` parameters stay at their
    /// start values. Steps are projected into the bounds.
    pub fn fit(&self, start: &[f64], fixed: &[bool]) -> Result<Estimate, String> {
        let k = start.len();
        let free: Vec<usize> = (0..k).filter(|&i| !fixed[i]).collect();
        let mut th = start.to_vec();
        self.clamp(&mut th);
        let (mut r, mut j) = self.residuals(&th);
        let mut s: f64 = r.iter().map(|v| v * v).sum();
        if !s.is_finite() {
            return Err("the model cannot be evaluated at the starting values".into());
        }
        let mut lambda = 1e-3;
        let mut converged = false;
        let mut it = 0;
        while it < 1000 {
            it += 1;
            if crate::cancel::cancelled() {
                return Err(crate::cancel::CANCELLED.into());
            }
            // Active set: a parameter at a bound whose descent direction
            // (J'r) points out of the bounds stays there for this step.
            let grad_of = |fp: usize| -> f64 { (0..r.len()).map(|i| j[(i, fp)] * r[i]).sum() };
            let moving: Vec<usize> = free
                .iter()
                .copied()
                .filter(|&fp| {
                    let gp = grad_of(fp);
                    !((th[fp] <= self.lower[fp] && gp <= 0.0) || (th[fp] >= self.upper[fp] && gp >= 0.0))
                })
                .collect();
            let m = moving.len();
            if m == 0 {
                converged = true;
                break;
            }
            // Normal equations over the moving parameters.
            let mut a = Mat::zeros(m, m);
            let mut g = vec![0.0; m];
            for i in 0..r.len() {
                let row = j.row(i);
                for (p, &fp) in moving.iter().enumerate() {
                    g[p] += row[fp] * r[i];
                    for (q, &fq) in moving.iter().enumerate() {
                        a[(p, q)] += row[fp] * row[fq];
                    }
                }
            }
            let gnorm = g.iter().map(|v| v.abs()).fold(0.0, f64::max);
            if gnorm <= 1e-14 * s.max(1e-300).sqrt() {
                converged = true;
                break;
            }
            let mut accepted = false;
            for _ in 0..60 {
                let mut b = a.clone();
                for p in 0..m {
                    b[(p, p)] += lambda * a[(p, p)].max(1e-12);
                }
                let Some(step) = crate::linalg::solve(&b, &g) else {
                    lambda *= 10.0;
                    continue;
                };
                let mut trial = th.clone();
                for (p, &fp) in moving.iter().enumerate() {
                    trial[fp] += step[p];
                }
                self.clamp(&mut trial);
                let st = self.sse(&trial);
                if st.is_finite() && st <= s {
                    let moved: f64 = moving.iter().map(|&fp| ((trial[fp] - th[fp]) / (th[fp].abs() + 1e-8)).abs()).fold(0.0, f64::max);
                    let drop = (s - st) / s.max(1e-300);
                    th = trial;
                    (r, j) = self.residuals(&th);
                    s = st;
                    lambda = (lambda / 3.0).max(1e-12);
                    accepted = true;
                    if drop < 1e-14 || moved < 1e-12 {
                        converged = true;
                    }
                    break;
                }
                lambda *= 4.0;
                if lambda > 1e16 {
                    break;
                }
            }
            if !accepted {
                // No decrease in any direction tried: a minimum to rounding
                // (or a corner of the bounds).
                converged = true;
                break;
            }
            if converged {
                break;
            }
        }
        Ok(Estimate { theta: th, sse: s, iterations: it, converged })
    }

    /// Jacobian at `theta` (one row per run).
    pub fn jacobian(&self, th: &[f64]) -> Mat {
        self.residuals(th).1
    }

    /// Profile interval of parameter `k`: the values where the residual sum
    /// of squares with parameter k held (the others refitted) reaches
    /// `target`, searched outward from the estimate in steps of `se`. An end
    /// beyond a bound, beyond 10⁴ (|estimate| + se) from the estimate, or not
    /// found (a refit that fails or does not converge), is None.
    pub fn profile_interval(&self, est: &Estimate, k: usize, se: f64, target: f64) -> (Option<f64>, Option<f64>) {
        let mut fixed = vec![false; est.theta.len()];
        fixed[k] = true;
        // SSE of the refit with θ_k = b from the warm start; None when the
        // refit fails or stops without converging.
        let prof = |b: f64, warm: &[f64]| -> Option<(f64, Vec<f64>)> {
            let mut start = warm.to_vec();
            start[k] = b;
            match self.fit(&start, &fixed) {
                Ok(e) if e.converged && e.sse.is_finite() => Some((e.sse, e.theta)),
                _ => None,
            }
        };
        let step0 = if se.is_finite() && se > 0.0 { se } else { est.theta[k].abs().max(1.0) * 0.1 };
        let reach = 1e4 * (est.theta[k].abs() + step0);
        let side = |dir: f64| -> Option<f64> {
            // The refit at `inner` (below the target) is the warm start of
            // the next step and of the bisection.
            let mut warm_inner = est.theta.clone();
            let mut inner = est.theta[k];
            let mut step = step0;
            let bound = if dir > 0.0 { self.upper[k] } else { self.lower[k] };
            for _ in 0..60 {
                let mut b = inner + dir * step;
                let at_bound = (dir > 0.0 && b >= bound) || (dir < 0.0 && b <= bound);
                if at_bound {
                    b = bound;
                }
                if (b - est.theta[k]).abs() > reach {
                    return None;
                }
                let (s, w) = prof(b, &warm_inner)?;
                if s >= target {
                    // Bisection between inner (below) and b (above), each
                    // refit starting from the last point below the target.
                    let (mut lo, mut hi) = (inner, b);
                    let mut w_lo = warm_inner.clone();
                    for _ in 0..80 {
                        let mid = 0.5 * (lo + hi);
                        let (sm, wm) = prof(mid, &w_lo)?;
                        if sm >= target {
                            hi = mid;
                        } else {
                            lo = mid;
                            w_lo = wm;
                        }
                        if (hi - lo).abs() <= 1e-12 * (lo.abs() + hi.abs()).max(1e-300) {
                            break;
                        }
                    }
                    return Some(0.5 * (lo + hi));
                }
                if at_bound {
                    return None;
                }
                inner = b;
                warm_inner = w;
                step *= 1.6;
            }
            None
        };
        (side(-1.0), side(1.0))
    }
}

/// A fitted nonlinear model for a response.
#[derive(Clone, Debug)]
pub struct NlInfo {
    pub model: Model,
    pub spec: NonlinearSpec,
    pub theta: Vec<f64>,
    /// Covariance of the estimates, s² (J'J)^-1 (NaN when singular).
    pub cov: Mat,
    pub se: Vec<f64>,
    pub t: Vec<f64>,
    pub p: Vec<f64>,
    pub wald: Vec<(f64, f64)>,
    pub profile: Vec<(Option<f64>, Option<f64>)>,
    /// Parameters at a bound.
    pub at_bound: Vec<bool>,
    pub converged: bool,
    pub iterations: usize,
    /// Model-row columns of the factors: (column, factor index, a, b) with
    /// actual = a + b coded.
    pub cols: Vec<(usize, usize, f64, f64)>,
}

/// Coding of factor `fi`: actual = a + b coded.
pub fn coding_of(p: &Project, fi: usize) -> (f64, f64) {
    let f = &p.factors[fi];
    match f.kind {
        FactorKind::Mixture { low, .. } => (low, p.mixture_coding().span()),
        _ => f.center_half(),
    }
}

impl NlInfo {
    /// Factor values (actual units, by factor index) of a model row.
    pub fn x_of_row(&self, n_factors: usize, row: &[f64]) -> Vec<f64> {
        let mut x = vec![f64::NAN; n_factors];
        for &(c, fi, a, b) in &self.cols {
            x[fi] = a + b * row[c];
        }
        x
    }

    /// Prediction and its standard error (delta method) at factor values `x`.
    pub fn predict(&self, x: &[f64]) -> (f64, f64) {
        let (v, g) = self.model.eval(x, &self.theta);
        let var = self.cov.quad_form(&g);
        (v, var.max(0.0).sqrt())
    }
}

/// Fits `spec` to rows `x` (actual factor values by factor index) and `y`.
pub fn fit_rows(p: &Project, spec: &NonlinearSpec, x: &[Vec<f64>], y: &[f64]) -> Result<(Model, Estimate, Mat, Vec<f64>, Vec<f64>), String> {
    let model = Model::parse(p, &spec.formula)?;
    let k = model.params.len();
    let mut start = vec![1.0; k];
    let mut lower = vec![f64::NEG_INFINITY; k];
    let mut upper = vec![f64::INFINITY; k];
    for (i, name) in model.params.iter().enumerate() {
        if let Some(ps) = spec.parameters.iter().find(|q| q.name == *name) {
            start[i] = ps.start;
            lower[i] = ps.lower.unwrap_or(f64::NEG_INFINITY);
            upper[i] = ps.upper.unwrap_or(f64::INFINITY);
            if lower[i] > upper[i] {
                return Err(format!("the bounds of {name} are reversed"));
            }
        }
    }
    let n = y.len();
    if n <= k {
        return Err(format!("{n} runs for {k} parameters; at least {} are needed", k + 1));
    }
    let prob = Problem { model: &model, x, y, lower: lower.clone(), upper: upper.clone() };
    let est = prob.fit(&start, &vec![false; k])?;
    let j = prob.jacobian(&est.theta);
    Ok((model, est, j, lower, upper))
}

/// The full fit of a response: estimates, standard errors, Wald and
/// profile intervals.
pub fn fit_info(p: &Project, spec: &NonlinearSpec, x: &[Vec<f64>], y: &[f64], cols: Vec<(usize, usize, f64, f64)>) -> Result<(NlInfo, Vec<f64>, f64), String> {
    let (model, est, j, lower, upper) = fit_rows(p, spec, x, y)?;
    let n = y.len();
    let k = est.theta.len();
    let df = (n - k) as f64;
    let s2 = est.sse / df;
    let jtj = j.gram();
    let inv = inverse_spd(&jtj);
    let cov = match &inv {
        Some(m) => {
            let mut c = m.clone();
            c.data.iter_mut().for_each(|v| *v *= s2);
            c
        }
        None => Mat { rows: k, cols: k, data: vec![f64::NAN; k * k] },
    };
    let se: Vec<f64> = (0..k).map(|i| cov[(i, i)].sqrt()).collect();
    let tq = stats::t_quantile(0.975, df);
    let t: Vec<f64> = (0..k).map(|i| est.theta[i] / se[i]).collect();
    let pv: Vec<f64> = t.iter().map(|&tv| stats::t_two_sided_p(tv, df)).collect();
    let wald = (0..k).map(|i| (est.theta[i] - tq * se[i], est.theta[i] + tq * se[i])).collect();
    let prob = Problem { model: &model, x, y, lower: lower.clone(), upper: upper.clone() };
    let target = est.sse * (1.0 + tq * tq / df);
    // Without standard errors (singular J'J) the profile follows a ridge of
    // equal fit, and its ends are not meaningful.
    let profile = (0..k).map(|i| if se[i].is_finite() { prob.profile_interval(&est, i, se[i], target) } else { (None, None) }).collect();
    let at_bound = (0..k).map(|i| est.theta[i] <= lower[i] || est.theta[i] >= upper[i]).collect();
    let fitted: Vec<f64> = x.iter().map(|xi| model.value(xi, &est.theta)).collect();
    let info = NlInfo {
        model,
        spec: spec.clone(),
        theta: est.theta.clone(),
        cov,
        se,
        t,
        p: pv,
        wald,
        profile,
        at_bound,
        converged: est.converged,
        iterations: est.iterations,
        cols,
    };
    Ok((info, fitted, est.sse))
}

/// Parameters of a formula with defaults for new ones (start 1, no bounds),
/// keeping the settings of parameters already in `old`.
pub fn parameters_for(p: &Project, formula: &str, old: &[ParamSpec]) -> Result<Vec<ParamSpec>, String> {
    let m = Model::parse(p, formula)?;
    Ok(m.params.iter().map(|n| old.iter().find(|q| q.name == *n).cloned().unwrap_or(ParamSpec { name: n.clone(), start: 1.0, lower: None, upper: None })).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Project {
        let mut e = crate::Engine::new();
        let _ = e.call("sheet.set", r#"{"sheet":"factors","row":0,"col":1,"text":"Time"}"#);
        let _ = e.call("sheet.set", r#"{"sheet":"factors","row":0,"col":6,"text":"10"}"#);
        let _ = e.call("sheet.set", r#"{"sheet":"factors","row":0,"col":5,"text":"0"}"#);
        e.project.clone()
    }

    #[test]
    fn gradients_are_exact() {
        let p = project();
        let m = Model::parse(&p, "a * (1 - exp(-k * Time)) + c / (1 + Time^2) + sqrt(abs(a)) * log10(k + 2) ^ 2").unwrap();
        assert_eq!(m.params, vec!["a", "k", "c"]);
        let th = [3.0, 0.4, -1.5];
        let x = [2.5];
        let (v, g) = m.eval(&x, &th);
        let f = |a: f64, k: f64, c: f64| a * (1.0 - (-k * 2.5f64).exp()) + c / (1.0 + 6.25) + a.abs().sqrt() * (k + 2.0).log10().powi(2);
        assert!((v - f(3.0, 0.4, -1.5)).abs() < 1e-12);
        let h = 1e-6;
        let num = [(f(3.0 + h, 0.4, -1.5) - f(3.0 - h, 0.4, -1.5)) / (2.0 * h), (f(3.0, 0.4 + h, -1.5) - f(3.0, 0.4 - h, -1.5)) / (2.0 * h), (f(3.0, 0.4, -1.5 + h) - f(3.0, 0.4, -1.5 - h)) / (2.0 * h)];
        for i in 0..3 {
            assert!((g[i] - num[i]).abs() < 1e-7, "{i}: {} vs {}", g[i], num[i]);
        }
    }

    #[test]
    fn fits_an_exponential_rise() {
        let p = project();
        let spec = NonlinearSpec { formula: "a * (1 - exp(-k * Time))".into(), parameters: vec![ParamSpec { name: "a".into(), start: 5.0, lower: None, upper: None }, ParamSpec { name: "k".into(), start: 1.0, lower: Some(0.0), upper: None }] };
        let xs: Vec<Vec<f64>> = (0..8).map(|i| vec![i as f64 * 1.25]).collect();
        let ys: Vec<f64> = xs.iter().enumerate().map(|(i, x)| 9.0 * (1.0 - (-0.35 * x[0]).exp()) + [0.1, -0.2, 0.15, 0.05, -0.1, 0.2, -0.05, -0.1][i]).collect();
        let (info, _, sse) = fit_info(&p, &spec, &xs, &ys, vec![]).unwrap();
        assert!(info.converged);
        assert!((info.theta[0] - 9.0).abs() < 0.5 && (info.theta[1] - 0.35).abs() < 0.05, "{:?}", info.theta);
        assert!(sse < 0.2);
        let (lo, hi) = info.profile[1];
        assert!(lo.unwrap() < info.theta[1] && hi.unwrap() > info.theta[1]);
    }
}
