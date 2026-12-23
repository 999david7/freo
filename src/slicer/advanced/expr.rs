//! A small, sandboxed math expression language for custom infill equations (C12).
//!
//! Expressions are parsed into a tree once and evaluated as pure functions of a fixed set of
//! variables. There is no way to reach host code, files, loops or recursion: the grammar only
//! has numbers, variables, the operators `+ - * / ^`, parentheses and a fixed list of
//! functions. Size is bounded: at most [`MAX_LEN`] characters and [`MAX_NODES`] nodes, and the
//! tree depth is limited to [`MAX_DEPTH`], so one evaluation costs at most a few hundred
//! floating point operations. Non-finite results evaluate to NaN and callers treat them as
//! "outside".

use std::collections::HashMap;

pub const MAX_LEN: usize = 512;
pub const MAX_NODES: usize = 256;
pub const MAX_DEPTH: usize = 32;

#[derive(Clone, Debug, PartialEq)]
enum Node {
    Num(f64),
    Var(usize),
    Neg(Box<Node>),
    Bin(char, Box<Node>, Box<Node>),
    Call(Func, Vec<Node>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Func {
    Sin,
    Cos,
    Tan,
    Abs,
    Sqrt,
    Min,
    Max,
    Pow,
    Floor,
    Exp,
    Ln,
    Fract,
}

impl Func {
    fn by_name(n: &str) -> Option<(Func, usize)> {
        Some(match n {
            "sin" => (Func::Sin, 1),
            "cos" => (Func::Cos, 1),
            "tan" => (Func::Tan, 1),
            "abs" => (Func::Abs, 1),
            "sqrt" => (Func::Sqrt, 1),
            "min" => (Func::Min, 2),
            "max" => (Func::Max, 2),
            "pow" => (Func::Pow, 2),
            "floor" => (Func::Floor, 1),
            "exp" => (Func::Exp, 1),
            "ln" => (Func::Ln, 1),
            "fract" => (Func::Fract, 1),
            _ => return None,
        })
    }
}

/// Variables every expression may use, in this order.
pub const VARS: [&str; 4] = ["x", "y", "z", "cell"];

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    root: Node,
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    nodes: usize,
    vars: HashMap<&'static str, usize>,
}

impl<'a> Parser<'a> {
    fn ws(&mut self) {
        while self.i < self.s.len() && (self.s[self.i] as char).is_whitespace() {
            self.i += 1;
        }
    }
    fn peek(&mut self) -> Option<char> {
        self.ws();
        self.s.get(self.i).map(|c| *c as char)
    }
    fn node(&mut self, n: Node) -> Result<Node, String> {
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err(format!("zu lang (höchstens {} Bausteine)", MAX_NODES));
        }
        Ok(n)
    }
    fn expr(&mut self, depth: usize) -> Result<Node, String> {
        if depth > MAX_DEPTH {
            return Err("zu tief verschachtelt".into());
        }
        let mut a = self.term(depth + 1)?;
        while let Some(c) = self.peek() {
            if c == '+' || c == '-' {
                self.i += 1;
                let b = self.term(depth + 1)?;
                a = self.node(Node::Bin(c, Box::new(a), Box::new(b)))?;
            } else {
                break;
            }
        }
        Ok(a)
    }
    fn term(&mut self, depth: usize) -> Result<Node, String> {
        let mut a = self.power(depth + 1)?;
        while let Some(c) = self.peek() {
            if c == '*' || c == '/' {
                self.i += 1;
                let b = self.power(depth + 1)?;
                a = self.node(Node::Bin(c, Box::new(a), Box::new(b)))?;
            } else {
                break;
            }
        }
        Ok(a)
    }
    fn power(&mut self, depth: usize) -> Result<Node, String> {
        let a = self.unary(depth + 1)?;
        if self.peek() == Some('^') {
            self.i += 1;
            // right associative
            if depth > MAX_DEPTH {
                return Err("zu tief verschachtelt".into());
            }
            let b = self.power(depth + 1)?;
            return self.node(Node::Bin('^', Box::new(a), Box::new(b)));
        }
        Ok(a)
    }
    fn unary(&mut self, depth: usize) -> Result<Node, String> {
        if depth > MAX_DEPTH {
            return Err("zu tief verschachtelt".into());
        }
        match self.peek() {
            Some('-') => {
                self.i += 1;
                let a = self.unary(depth + 1)?;
                self.node(Node::Neg(Box::new(a)))
            }
            Some('+') => {
                self.i += 1;
                self.unary(depth + 1)
            }
            _ => self.atom(depth + 1),
        }
    }
    fn atom(&mut self, depth: usize) -> Result<Node, String> {
        match self.peek() {
            None => Err("unerwartetes Ende".into()),
            Some('(') => {
                self.i += 1;
                let a = self.expr(depth + 1)?;
                if self.peek() != Some(')') {
                    return Err("„)“ fehlt".into());
                }
                self.i += 1;
                Ok(a)
            }
            Some(c) if c.is_ascii_digit() || c == '.' => {
                let st = self.i;
                while self.i < self.s.len() && ((self.s[self.i] as char).is_ascii_digit() || self.s[self.i] == b'.') {
                    self.i += 1;
                }
                // exponent
                if self.i < self.s.len() && (self.s[self.i] == b'e' || self.s[self.i] == b'E') {
                    let save = self.i;
                    self.i += 1;
                    if self.i < self.s.len() && (self.s[self.i] == b'-' || self.s[self.i] == b'+') {
                        self.i += 1;
                    }
                    if self.i < self.s.len() && (self.s[self.i] as char).is_ascii_digit() {
                        while self.i < self.s.len() && (self.s[self.i] as char).is_ascii_digit() {
                            self.i += 1;
                        }
                    } else {
                        self.i = save;
                    }
                }
                let t = std::str::from_utf8(&self.s[st..self.i]).unwrap_or("");
                let v: f64 = t.parse().map_err(|_| format!("Zahl „{}“ ungültig", t))?;
                self.node(Node::Num(v))
            }
            Some(c) if c.is_ascii_alphabetic() => {
                let st = self.i;
                while self.i < self.s.len() && ((self.s[self.i] as char).is_ascii_alphanumeric() || self.s[self.i] == b'_') {
                    self.i += 1;
                }
                let name = std::str::from_utf8(&self.s[st..self.i]).unwrap_or("").to_string();
                if self.peek() == Some('(') {
                    let Some((f, arity)) = Func::by_name(&name) else {
                        return Err(format!("unbekannte Funktion „{}“", name));
                    };
                    self.i += 1;
                    let mut args = vec![];
                    loop {
                        args.push(self.expr(depth + 1)?);
                        match self.peek() {
                            Some(',') => self.i += 1,
                            Some(')') => {
                                self.i += 1;
                                break;
                            }
                            _ => return Err(format!("„)“ nach den Argumenten von {} fehlt", name)),
                        }
                    }
                    if args.len() != arity {
                        return Err(format!("{} braucht {} Argument(e)", name, arity));
                    }
                    return self.node(Node::Call(f, args));
                }
                match name.as_str() {
                    "pi" => self.node(Node::Num(std::f64::consts::PI)),
                    "e" => self.node(Node::Num(std::f64::consts::E)),
                    _ => match self.vars.get(name.as_str()) {
                        Some(&k) => self.node(Node::Var(k)),
                        None => Err(format!("unbekannte Variable „{}“ (erlaubt: x, y, z, cell, pi, e)", name)),
                    },
                }
            }
            Some(c) => Err(format!("unerwartetes Zeichen „{}“", c)),
        }
    }
}

impl Expr {
    pub fn parse(src: &str) -> Result<Expr, String> {
        if src.len() > MAX_LEN {
            return Err(format!("zu lang (höchstens {} Zeichen)", MAX_LEN));
        }
        if src.trim().is_empty() {
            return Err("leer".into());
        }
        let vars = VARS.iter().enumerate().map(|(i, v)| (*v, i)).collect();
        let mut p = Parser { s: src.as_bytes(), i: 0, nodes: 0, vars };
        let root = p.expr(0)?;
        if p.peek().is_some() {
            return Err(format!("unerwartetes „{}“", p.peek().unwrap()));
        }
        Ok(Expr { root })
    }
    /// Evaluates with `vars` in the order of [`VARS`]. Always terminates; NaN for undefined
    /// results (division by zero, sqrt of a negative number, overflow).
    pub fn eval(&self, vars: &[f64; 4]) -> f64 {
        let v = ev(&self.root, vars);
        if v.is_finite() {
            v
        } else {
            f64::NAN
        }
    }
}

fn ev(n: &Node, v: &[f64; 4]) -> f64 {
    match n {
        Node::Num(x) => *x,
        Node::Var(k) => v[*k],
        Node::Neg(a) => -ev(a, v),
        Node::Bin(op, a, b) => {
            let (a, b) = (ev(a, v), ev(b, v));
            match op {
                '+' => a + b,
                '-' => a - b,
                '*' => a * b,
                '/' => a / b,
                _ => a.powf(b),
            }
        }
        Node::Call(f, args) => {
            let a = ev(&args[0], v);
            match f {
                Func::Sin => a.sin(),
                Func::Cos => a.cos(),
                Func::Tan => a.tan(),
                Func::Abs => a.abs(),
                Func::Sqrt => a.sqrt(),
                Func::Floor => a.floor(),
                Func::Exp => a.min(700.0).exp(),
                Func::Ln => a.ln(),
                Func::Fract => a - a.floor(),
                Func::Min => a.min(ev(&args[1], v)),
                Func::Max => a.max(ev(&args[1], v)),
                Func::Pow => a.powf(ev(&args[1], v)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_math() {
        let e = Expr::parse("sin(pi/2) + 2^3^0 * max(x, y) - -z/cell").unwrap();
        assert!((e.eval(&[1.0, 3.0, 4.0, 2.0]) - (1.0 + 2.0 * 3.0 + 2.0)).abs() < 1e-12);
        assert!(Expr::parse("1/x").unwrap().eval(&[0.0; 4]).is_nan());
        assert!((Expr::parse("1.5e2").unwrap().eval(&[0.0; 4]) - 150.0).abs() < 1e-12);
    }

    #[test]
    fn rejects_everything_else() {
        for bad in ["", "system(1)", "x +", "(x", "x y", "foo", "sin(1,2)", "x; y", "\"a\"", "x[0]"] {
            assert!(Expr::parse(bad).is_err(), "{}", bad);
        }
        let long = "x+".repeat(400) + "x";
        assert!(Expr::parse(&long).is_err());
        let deep = "(".repeat(60) + "x" + &")".repeat(60);
        assert!(Expr::parse(&deep).is_err());
    }
}
