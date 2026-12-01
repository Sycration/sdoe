//! Expressions over the columns of a run: formulas of derived responses
//! (e.g. `Yield * Purity / 100` or `ln("Tablet weight")`) and conditions
//! that select runs (e.g. `T > 50 and M = Freeze`).
//!
//! A column is named by a factor symbol, a factor or response name, or the
//! run fields `Run`, `Std`, `Type` and `Status`. Names with spaces or
//! operator characters go in double quotes, backquotes or square brackets.
//! Text values go in single quotes; a bare word that names no column is also
//! text, so `M = Freeze` compares with the level Freeze. Arithmetic with a
//! missing value is missing, and a comparison with a missing value is false.

use crate::format;
use crate::project::{Project, Run, Value};

#[derive(Clone, Debug, PartialEq)]
pub enum Col {
    Factor(u64),
    Response(u64),
    Run,
    Std,
    Type,
    Status,
}

#[derive(Clone, Debug)]
enum Node {
    Num(f64),
    Text(String),
    Col(Col),
    Neg(Box<Node>),
    Not(Box<Node>),
    Bin(char, Box<Node>, Box<Node>),
    Cmp(&'static str, Box<Node>, Box<Node>),
    And(Box<Node>, Box<Node>),
    Or(Box<Node>, Box<Node>),
    Call(String, Vec<Node>),
}

/// A parsed expression.
#[derive(Clone, Debug)]
pub struct Expr {
    root: Node,
}

#[derive(Clone, Debug, PartialEq)]
pub enum V {
    Num(f64),
    Text(String),
    Missing,
}

impl V {
    fn num(&self) -> Option<f64> {
        match self {
            V::Num(x) => Some(*x),
            V::Text(t) => format::parse_num(t),
            V::Missing => None,
        }
    }
    fn truth(&self) -> bool {
        matches!(self.num(), Some(x) if x != 0.0)
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    /// A bare word.
    Word(String),
    /// A quoted column name.
    Name(String),
    /// A single-quoted text.
    Text(String),
    Op(&'static str),
}

const FUNCTIONS: [&str; 14] = ["ln", "log", "log10", "log2", "exp", "sqrt", "abs", "round", "min", "max", "mean", "sum", "pow", "if"];

fn tokens(text: &str) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch.is_ascii_digit() || (ch == '.' && c.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let start = i;
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.') {
                i += 1;
            }
            if i < c.len() && (c[i] == 'e' || c[i] == 'E') {
                let mut j = i + 1;
                if j < c.len() && (c[j] == '+' || c[j] == '-') {
                    j += 1;
                }
                if j < c.len() && c[j].is_ascii_digit() {
                    i = j;
                    while i < c.len() && c[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            let s: String = c[start..i].iter().collect();
            out.push(Tok::Num(s.parse().map_err(|_| format!("'{s}' is not a number"))?));
        } else if ch == '"' || ch == '`' || ch == '[' || ch == '\'' {
            let close = match ch {
                '[' => ']',
                x => x,
            };
            let end = c[i + 1..].iter().position(|&x| x == close).ok_or_else(|| format!("missing closing {close}"))?;
            let s: String = c[i + 1..i + 1 + end].iter().collect();
            out.push(if ch == '\'' { Tok::Text(s) } else { Tok::Name(s) });
            i += end + 2;
        } else if ch.is_alphabetic() || ch == '_' {
            let start = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_' || c[i] == '.') {
                i += 1;
            }
            out.push(Tok::Word(c[start..i].iter().collect()));
        } else {
            let two: String = c[i..(i + 2).min(c.len())].iter().collect();
            let op = match two.as_str() {
                "<=" => Some("<="),
                ">=" => Some(">="),
                "!=" | "<>" => Some("!="),
                "==" => Some("="),
                "&&" => Some("and"),
                "||" => Some("or"),
                _ => None,
            };
            if let Some(op) = op {
                out.push(Tok::Op(op));
                i += 2;
                continue;
            }
            let op = match ch {
                '+' => "+",
                '-' => "-",
                '*' => "*",
                '/' => "/",
                '^' => "^",
                '(' => "(",
                ')' => ")",
                ',' => ",",
                '<' => "<",
                '>' => ">",
                '=' => "=",
                '!' => "not",
                _ => return Err(format!("unexpected character '{ch}'")),
            };
            out.push(Tok::Op(op));
            i += 1;
        }
    }
    Ok(out)
}

/// The column with this name, if any: a factor symbol or name, a response
/// name, or a run field (case-insensitive).
pub fn column(p: &Project, name: &str) -> Option<Col> {
    let n = name.trim();
    if let Some(f) = p.factors.iter().find(|f| f.symbol == n) {
        return Some(Col::Factor(f.id));
    }
    if let Some(r) = p.responses.iter().find(|r| r.name == n) {
        return Some(Col::Response(r.id));
    }
    if let Some(f) = p.factors.iter().find(|f| f.name == n) {
        return Some(Col::Factor(f.id));
    }
    if let Some(f) = p.factors.iter().find(|f| f.symbol.eq_ignore_ascii_case(n) || f.name.eq_ignore_ascii_case(n)) {
        return Some(Col::Factor(f.id));
    }
    if let Some(r) = p.responses.iter().find(|r| r.name.eq_ignore_ascii_case(n)) {
        return Some(Col::Response(r.id));
    }
    match n.to_ascii_lowercase().as_str() {
        "run" => Some(Col::Run),
        "std" => Some(Col::Std),
        "type" => Some(Col::Type),
        "status" => Some(Col::Status),
        _ => None,
    }
}

struct Parser<'a> {
    p: &'a Project,
    t: Vec<Tok>,
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn is_op(&self, op: &str) -> bool {
        matches!(self.peek(), Some(Tok::Op(o)) if *o == op)
    }
    fn is_word(&self, w: &str) -> bool {
        matches!(self.peek(), Some(Tok::Word(x)) if x.eq_ignore_ascii_case(w))
    }
    fn expect(&mut self, op: &str) -> Result<(), String> {
        if self.is_op(op) {
            self.i += 1;
            Ok(())
        } else {
            Err(format!("expected '{op}'"))
        }
    }
    fn or(&mut self) -> Result<Node, String> {
        let mut l = self.and()?;
        while self.is_op("or") || self.is_word("or") {
            self.i += 1;
            l = Node::Or(Box::new(l), Box::new(self.and()?));
        }
        Ok(l)
    }
    fn and(&mut self) -> Result<Node, String> {
        let mut l = self.not()?;
        while self.is_op("and") || self.is_word("and") {
            self.i += 1;
            l = Node::And(Box::new(l), Box::new(self.not()?));
        }
        Ok(l)
    }
    fn not(&mut self) -> Result<Node, String> {
        if self.is_op("not") || self.is_word("not") {
            self.i += 1;
            return Ok(Node::Not(Box::new(self.not()?)));
        }
        self.cmp()
    }
    fn cmp(&mut self) -> Result<Node, String> {
        let l = self.add()?;
        for op in ["<=", ">=", "!=", "<", ">", "="] {
            if self.is_op(op) {
                self.i += 1;
                let r = self.add()?;
                return Ok(Node::Cmp(op, Box::new(l), Box::new(r)));
            }
        }
        Ok(l)
    }
    fn add(&mut self) -> Result<Node, String> {
        let mut l = self.mul()?;
        loop {
            let op = if self.is_op("+") {
                '+'
            } else if self.is_op("-") {
                '-'
            } else {
                return Ok(l);
            };
            self.i += 1;
            l = Node::Bin(op, Box::new(l), Box::new(self.mul()?));
        }
    }
    fn mul(&mut self) -> Result<Node, String> {
        let mut l = self.unary()?;
        loop {
            let op = if self.is_op("*") {
                '*'
            } else if self.is_op("/") {
                '/'
            } else {
                return Ok(l);
            };
            self.i += 1;
            l = Node::Bin(op, Box::new(l), Box::new(self.unary()?));
        }
    }
    fn unary(&mut self) -> Result<Node, String> {
        if self.is_op("-") {
            self.i += 1;
            return Ok(Node::Neg(Box::new(self.unary()?)));
        }
        if self.is_op("+") {
            self.i += 1;
            return self.unary();
        }
        let base = self.atom()?;
        if self.is_op("^") {
            self.i += 1;
            return Ok(Node::Bin('^', Box::new(base), Box::new(self.unary()?)));
        }
        Ok(base)
    }
    fn atom(&mut self) -> Result<Node, String> {
        let tok = self.peek().cloned().ok_or("the expression ends too early")?;
        self.i += 1;
        match tok {
            Tok::Num(x) => Ok(Node::Num(x)),
            Tok::Text(s) => Ok(Node::Text(s)),
            Tok::Name(s) => column(self.p, &s).map(Node::Col).ok_or_else(|| format!("no column is named '{s}'")),
            Tok::Op("(") => {
                let e = self.or()?;
                self.expect(")")?;
                Ok(e)
            }
            Tok::Op(o) => Err(format!("unexpected '{o}'")),
            Tok::Word(w) => {
                let lw = w.to_ascii_lowercase();
                if self.is_op("(") && FUNCTIONS.contains(&lw.as_str()) {
                    self.i += 1;
                    let mut args = Vec::new();
                    if !self.is_op(")") {
                        loop {
                            args.push(self.or()?);
                            if self.is_op(",") {
                                self.i += 1;
                            } else {
                                break;
                            }
                        }
                    }
                    self.expect(")")?;
                    let ok = match lw.as_str() {
                        "round" => (1..=2).contains(&args.len()),
                        "pow" => args.len() == 2,
                        "if" => args.len() == 3,
                        "min" | "max" | "mean" | "sum" => !args.is_empty(),
                        _ => args.len() == 1,
                    };
                    if !ok {
                        return Err(format!("wrong number of arguments for {lw}()"));
                    }
                    return Ok(Node::Call(lw, args));
                }
                Ok(match column(self.p, &w) {
                    Some(c) => Node::Col(c),
                    None => Node::Text(w),
                })
            }
        }
    }
}

/// The column of every column reference of a node.
fn refs(n: &Node, out: &mut Vec<Col>) {
    match n {
        Node::Col(c) => {
            if !out.contains(c) {
                out.push(c.clone())
            }
        }
        Node::Neg(a) | Node::Not(a) => refs(a, out),
        Node::Bin(_, a, b) | Node::Cmp(_, a, b) | Node::And(a, b) | Node::Or(a, b) => {
            refs(a, out);
            refs(b, out);
        }
        Node::Call(_, args) => args.iter().for_each(|a| refs(a, out)),
        Node::Num(_) | Node::Text(_) => {}
    }
}

pub fn parse(p: &Project, text: &str) -> Result<Expr, String> {
    let t = tokens(text)?;
    if t.is_empty() {
        return Err("the expression is empty".into());
    }
    let mut ps = Parser { p, t, i: 0 };
    let root = ps.or()?;
    if ps.i < ps.t.len() {
        return Err("unexpected text after the end of the expression".into());
    }
    Ok(Expr { root })
}

/// Value of a column in a run.
pub fn value(p: &Project, run: &Run, c: &Col) -> V {
    match c {
        Col::Factor(id) => match run.settings.get(id) {
            Some(Value::Num(x)) => V::Num(*x),
            Some(Value::Text(t)) => V::Text(t.clone()),
            None => V::Missing,
        },
        Col::Response(id) => run.responses.get(id).map_or(V::Missing, |x| V::Num(*x)),
        Col::Run => V::Num(run.run_order as f64),
        Col::Std => V::Num(run.std_order as f64),
        Col::Type => V::Text(run.point_type.clone()),
        Col::Status => {
            let _ = p;
            V::Text(run.status.label().to_string())
        }
    }
}

fn compare(op: &str, a: &V, b: &V) -> bool {
    if matches!(a, V::Missing) || matches!(b, V::Missing) {
        return false;
    }
    let ord = match (a.num(), b.num()) {
        (Some(x), Some(y)) => x.partial_cmp(&y),
        _ => {
            let (sa, sb) = (text(a), text(b));
            if op == "=" || op == "!=" {
                Some(sa.to_lowercase().cmp(&sb.to_lowercase()))
            } else {
                Some(sa.cmp(&sb))
            }
        }
    };
    let Some(o) = ord else { return false };
    match op {
        "<" => o.is_lt(),
        "<=" => o.is_le(),
        ">" => o.is_gt(),
        ">=" => o.is_ge(),
        "=" => o.is_eq(),
        _ => o.is_ne(),
    }
}

fn text(v: &V) -> String {
    match v {
        V::Num(x) => format::num(*x, 10),
        V::Text(t) => t.clone(),
        V::Missing => String::new(),
    }
}

fn bool_v(b: bool) -> V {
    V::Num(if b { 1.0 } else { 0.0 })
}

fn num_v(x: f64) -> V {
    if x.is_finite() { V::Num(x) } else { V::Missing }
}

fn eval(p: &Project, run: &Run, n: &Node) -> V {
    match n {
        Node::Num(x) => V::Num(*x),
        Node::Text(t) => V::Text(t.clone()),
        Node::Col(c) => value(p, run, c),
        Node::Neg(a) => eval(p, run, a).num().map_or(V::Missing, |x| V::Num(-x)),
        Node::Not(a) => match eval(p, run, a) {
            V::Missing => V::Missing,
            v => bool_v(!v.truth()),
        },
        Node::And(a, b) => bool_v(eval(p, run, a).truth() && eval(p, run, b).truth()),
        Node::Or(a, b) => bool_v(eval(p, run, a).truth() || eval(p, run, b).truth()),
        Node::Cmp(op, a, b) => bool_v(compare(op, &eval(p, run, a), &eval(p, run, b))),
        Node::Bin(op, a, b) => {
            let (Some(x), Some(y)) = (eval(p, run, a).num(), eval(p, run, b).num()) else { return V::Missing };
            num_v(match op {
                '+' => x + y,
                '-' => x - y,
                '*' => x * y,
                '/' => x / y,
                _ => x.powf(y),
            })
        }
        Node::Call(f, args) => {
            if f == "if" {
                return match eval(p, run, &args[0]) {
                    V::Missing => V::Missing,
                    c => eval(p, run, if c.truth() { &args[1] } else { &args[2] }),
                };
            }
            let mut xs = Vec::with_capacity(args.len());
            for a in args {
                match eval(p, run, a).num() {
                    Some(x) => xs.push(x),
                    None => return V::Missing,
                }
            }
            let x = xs[0];
            num_v(match f.as_str() {
                "ln" | "log" => x.ln(),
                "log10" => x.log10(),
                "log2" => x.log2(),
                "exp" => x.exp(),
                "sqrt" => x.sqrt(),
                "abs" => x.abs(),
                "round" => {
                    let d = 10f64.powi(xs.get(1).copied().unwrap_or(0.0).round() as i32);
                    (x * d).round() / d
                }
                "pow" => x.powf(xs[1]),
                "min" => xs.iter().cloned().fold(f64::INFINITY, f64::min),
                "max" => xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
                "sum" => xs.iter().sum(),
                _ => xs.iter().sum::<f64>() / xs.len() as f64,
            })
        }
    }
}

impl Expr {
    pub fn eval(&self, p: &Project, run: &Run) -> V {
        eval(p, run, &self.root)
    }
    pub fn holds(&self, p: &Project, run: &Run) -> bool {
        self.eval(p, run).truth()
    }
    pub fn columns(&self) -> Vec<Col> {
        let mut out = Vec::new();
        refs(&self.root, &mut out);
        out
    }
}

/// Indices of the runs that satisfy a condition.
pub fn select(p: &Project, text: &str) -> Result<Vec<usize>, String> {
    let e = parse(p, text)?;
    Ok(p.runs.iter().enumerate().filter(|(_, r)| e.holds(p, r)).map(|(i, _)| i).collect())
}

/// Order of the responses with formulas such that each comes after the
/// formula responses it uses; an error names a response whose formula uses
/// itself through others.
fn formula_order(p: &Project) -> Result<Vec<(usize, Expr)>, String> {
    let mut pending: Vec<(usize, Expr, Vec<u64>)> = Vec::new();
    for (i, r) in p.responses.iter().enumerate() {
        if r.formula.trim().is_empty() {
            continue;
        }
        let e = parse(p, &r.formula).map_err(|e| format!("formula of {}: {e}", r.name))?;
        let deps = e
            .columns()
            .into_iter()
            .filter_map(|c| match c {
                Col::Response(id) if p.responses.iter().any(|x| x.id == id && !x.formula.trim().is_empty()) => Some(id),
                _ => None,
            })
            .collect();
        pending.push((i, e, deps));
    }
    let mut done: Vec<u64> = Vec::new();
    let mut out = Vec::new();
    while !pending.is_empty() {
        let Some(k) = pending.iter().position(|(_, _, d)| d.iter().all(|id| done.contains(id))) else {
            return Err(format!("the formula of {} uses its own values", p.responses[pending[0].0].name));
        };
        let (i, e, _) = pending.remove(k);
        done.push(p.responses[i].id);
        out.push((i, e));
    }
    Ok(out)
}

/// Checks the formula of response `ri` (set to `text`).
pub fn check_formula(p: &Project, ri: usize, text: &str) -> Result<(), String> {
    let mut q = p.clone();
    q.responses[ri].formula = text.trim().to_string();
    formula_order(&q).map(|_| ())
}

/// Recomputes the values of the responses with formulas. A formula that no
/// longer parses (e.g. after a column was deleted) leaves its values empty.
pub fn refresh(p: &mut Project) {
    if p.responses.iter().all(|r| r.formula.trim().is_empty()) {
        return;
    }
    let order = match formula_order(p) {
        Ok(o) => o,
        Err(_) => {
            // Each formula on its own; the ones that fail clear their values.
            let ids: Vec<(u64, Option<Expr>)> =
                p.responses.iter().filter(|r| !r.formula.trim().is_empty()).map(|r| (r.id, parse(p, &r.formula).ok())).collect();
            for (id, e) in ids {
                for k in 0..p.runs.len() {
                    let v = e.as_ref().and_then(|e| e.eval(p, &p.runs[k]).num()).filter(|x| x.is_finite());
                    set_value(p, k, id, v);
                }
            }
            return;
        }
    };
    for (ri, e) in order {
        let id = p.responses[ri].id;
        for k in 0..p.runs.len() {
            let v = e.eval(p, &p.runs[k]).num().filter(|x| x.is_finite());
            set_value(p, k, id, v);
        }
    }
}

fn set_value(p: &mut Project, k: usize, id: u64, v: Option<f64>) {
    match v {
        Some(x) => {
            p.runs[k].responses.insert(id, x);
        }
        None => {
            p.runs[k].responses.remove(&id);
        }
    }
}
