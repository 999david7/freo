//! Expression evaluator for dimensions, parameters and relations.
//! Supports + - * / ^, parentheses, unary minus, parameters (case-insensitive) and
//! sin cos tan asin acos atan (degrees), sinh cosh tanh, sqrt abs min max floor ceil round
//! (floor/ceil/round with an optional number of decimals), mod, log ln exp, pi.
//! Comparisons == != <> ~= < <= > >= give 1 or 0; & (and), | (or) and ! or ~ (not) combine
//! them, as in Creo relations (true is any value other than 0).

use std::collections::HashMap;

pub type Vars = HashMap<String, f64>;
/// Values of string parameters, by upper-case name.
pub type Strs = HashMap<String, String>;

/// A value in a relation: a number (also Ja/Nein as 1/0 and integers) or a string.
#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Num(f64),
    Str(String),
}

impl Val {
    fn num(self, what: &str) -> Result<f64, String> {
        match self {
            Val::Num(v) => Ok(v),
            Val::Str(s) => Err(format!("{what}: Zahl erwartet, Text \"{s}\" gefunden")),
        }
    }
}

struct Parser<'a> {
    c: Vec<char>,
    pos: usize,
    vars: &'a Vars,
    strs: &'a Strs,
}

/// A numeric expression (dimensions, numeric parameters).
pub fn eval(text: &str, vars: &Vars) -> Result<f64, String> {
    let none = Strs::new();
    match eval_value(text, vars, &none)? {
        Val::Num(v) => Ok(v),
        Val::Str(_) => Err(format!("Ausdruck \"{}\" ergibt Text, eine Zahl wird erwartet", text)),
    }
}

/// An expression that may use and give strings ("…", + joins, == != compare, string functions).
pub fn eval_value(text: &str, vars: &Vars, strs: &Strs) -> Result<Val, String> {
    let mut p = Parser { c: text.chars().collect(), pos: 0, vars, strs };
    p.ws();
    if p.pos >= p.c.len() {
        return Err("Leerer Ausdruck".into());
    }
    let v = p.or()?;
    p.ws();
    if p.pos < p.c.len() {
        return Err(format!("Unerwartetes '{}' in \"{}\"", p.c[p.pos], text));
    }
    if let Val::Num(x) = v {
        if !x.is_finite() {
            return Err(format!("Ausdruck \"{}\" ist nicht endlich", text));
        }
    }
    Ok(v)
}

/// Names a formula refers to (parameters, not functions or constants), upper case.
pub fn identifiers(text: &str) -> Vec<String> {
    let c: Vec<char> = text.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < c.len() {
        if c[i] == '"' {
            i += 1;
            while i < c.len() && c[i] != '"' {
                i += 1;
            }
            i += 1;
            continue;
        }
        if c[i].is_ascii_digit() || c[i] == '.' {
            // a number, with an exponent
            while i < c.len() && (c[i].is_ascii_alphanumeric() || c[i] == '.') {
                i += 1;
            }
            continue;
        }
        if c[i].is_alphabetic() || c[i] == '_' {
            let st = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            let name: String = c[st..i].iter().collect::<String>().to_uppercase();
            let mut j = i;
            while j < c.len() && c[j].is_whitespace() {
                j += 1;
            }
            let call = j < c.len() && c[j] == '(';
            if !call && !matches!(name.as_str(), "PI" | "YES" | "NO" | "TRUE" | "FALSE") && !out.contains(&name) {
                out.push(name);
            }
            continue;
        }
        i += 1;
    }
    out
}

fn truth(b: bool) -> Val {
    Val::Num(if b { 1.0 } else { 0.0 })
}

impl<'a> Parser<'a> {
    fn ws(&mut self) {
        while self.pos < self.c.len() && self.c[self.pos].is_whitespace() {
            self.pos += 1;
        }
    }
    fn peek(&mut self) -> Option<char> {
        self.ws();
        self.c.get(self.pos).copied()
    }

    fn or(&mut self) -> Result<Val, String> {
        let mut v = self.and()?;
        while self.peek() == Some('|') {
            self.pos += 1;
            let r = self.and()?;
            v = truth(v.num("|")? != 0.0 || r.num("|")? != 0.0);
        }
        Ok(v)
    }

    fn and(&mut self) -> Result<Val, String> {
        let mut v = self.not()?;
        while self.peek() == Some('&') {
            self.pos += 1;
            let r = self.not()?;
            v = truth(v.num("&")? != 0.0 && r.num("&")? != 0.0);
        }
        Ok(v)
    }

    fn not(&mut self) -> Result<Val, String> {
        if let Some(ch) = self.peek() {
            // `!=` and `~=` are comparisons, not a negation
            if (ch == '!' || ch == '~') && self.c.get(self.pos + 1) != Some(&'=') {
                self.pos += 1;
                let v = self.not()?;
                return Ok(truth(v.num("!")? == 0.0));
            }
        }
        self.cmp()
    }

    fn cmp(&mut self) -> Result<Val, String> {
        let v = self.expr()?;
        self.ws();
        let two: String = self.c.iter().skip(self.pos).take(2).collect();
        let one = self.c.get(self.pos).copied();
        let (op, len) = match (two.as_str(), one) {
            ("==", _) => ("==", 2),
            ("!=", _) | ("<>", _) | ("~=", _) => ("!=", 2),
            ("<=", _) => ("<=", 2),
            (">=", _) => (">=", 2),
            (_, Some('<')) => ("<", 1),
            (_, Some('>')) => (">", 1),
            (_, Some('=')) => return Err("Vergleich mit „==“ schreiben".into()),
            _ => return Ok(v),
        };
        self.pos += len;
        let r = self.expr()?;
        let b = match (&v, &r) {
            (Val::Num(a), Val::Num(b)) => match op {
                "==" => a == b,
                "!=" => a != b,
                "<=" => a <= b,
                ">=" => a >= b,
                "<" => a < b,
                _ => a > b,
            },
            (Val::Str(a), Val::Str(b)) => match op {
                "==" => a == b,
                "!=" => a != b,
                "<=" => a <= b,
                ">=" => a >= b,
                "<" => a < b,
                _ => a > b,
            },
            _ => return Err("Text und Zahl lassen sich nicht vergleichen".into()),
        };
        if matches!(self.peek(), Some('<' | '>' | '=')) {
            return Err("Vergleiche nicht verketten: mit & verbinden".into());
        }
        Ok(truth(b))
    }

    fn expr(&mut self) -> Result<Val, String> {
        let mut v = self.term()?;
        while let Some(ch) = self.peek() {
            if ch != '+' && ch != '-' {
                break;
            }
            self.pos += 1;
            let r = self.term()?;
            v = match (v, r, ch) {
                (Val::Str(a), Val::Str(b), '+') => Val::Str(a + &b),
                (Val::Num(a), Val::Num(b), '+') => Val::Num(a + b),
                (Val::Num(a), Val::Num(b), _) => Val::Num(a - b),
                (Val::Str(_), Val::Str(_), _) => return Err("Text lässt sich nicht subtrahieren".into()),
                _ => return Err("Text und Zahl mit itos()/rtos() verbinden".into()),
            };
        }
        Ok(v)
    }

    fn term(&mut self) -> Result<Val, String> {
        let mut v = self.unary()?;
        while let Some(ch) = self.peek() {
            if ch != '*' && ch != '/' {
                break;
            }
            self.pos += 1;
            let r = self.unary()?.num(if ch == '*' { "*" } else { "/" })?;
            let l = v.num(if ch == '*' { "*" } else { "/" })?;
            if ch == '*' {
                v = Val::Num(l * r)
            } else {
                if r == 0.0 {
                    return Err("Division durch null".into());
                }
                v = Val::Num(l / r);
            }
        }
        Ok(v)
    }

    fn unary(&mut self) -> Result<Val, String> {
        if let Some(ch) = self.peek() {
            if ch == '-' || ch == '+' {
                self.pos += 1;
                let v = self.unary()?.num("Vorzeichen")?;
                return Ok(Val::Num(if ch == '-' { -v } else { v }));
            }
        }
        let base = self.atom()?;
        if self.peek() == Some('^') {
            self.pos += 1;
            let e = self.unary()?.num("^")?;
            return Ok(Val::Num(base.num("^")?.powf(e)));
        }
        Ok(base)
    }

    fn atom(&mut self) -> Result<Val, String> {
        let ch = self.peek().ok_or("Unerwartetes Ende des Ausdrucks")?;
        if ch == '"' {
            self.pos += 1;
            let mut s = String::new();
            while self.pos < self.c.len() && self.c[self.pos] != '"' {
                s.push(self.c[self.pos]);
                self.pos += 1;
            }
            if self.pos >= self.c.len() {
                return Err("Fehlendes schließendes \"".into());
            }
            self.pos += 1;
            return Ok(Val::Str(s));
        }
        if ch == '(' {
            self.pos += 1;
            let v = self.or()?;
            if self.peek() != Some(')') {
                return Err("Fehlende ')'".into());
            }
            self.pos += 1;
            return Ok(v);
        }
        if ch.is_ascii_digit() || ch == '.' {
            let mut s = String::new();
            while self.pos < self.c.len() && (self.c[self.pos].is_ascii_digit() || self.c[self.pos] == '.') {
                s.push(self.c[self.pos]);
                self.pos += 1;
            }
            if self.pos < self.c.len() && (self.c[self.pos] == 'e' || self.c[self.pos] == 'E') {
                let save = self.pos;
                let mut e = String::from("e");
                self.pos += 1;
                if self.pos < self.c.len() && (self.c[self.pos] == '-' || self.c[self.pos] == '+') {
                    e.push(self.c[self.pos]);
                    self.pos += 1;
                }
                let mut digits = String::new();
                while self.pos < self.c.len() && self.c[self.pos].is_ascii_digit() {
                    digits.push(self.c[self.pos]);
                    self.pos += 1;
                }
                if digits.is_empty() {
                    self.pos = save;
                } else {
                    s += &e;
                    s += &digits;
                }
            }
            return s.parse::<f64>().map(Val::Num).map_err(|_| format!("Ungültige Zahl '{}'", s));
        }
        if ch.is_alphabetic() || ch == '_' {
            let mut name = String::new();
            while self.pos < self.c.len() && (self.c[self.pos].is_alphanumeric() || self.c[self.pos] == '_') {
                name.push(self.c[self.pos]);
                self.pos += 1;
            }
            let upper = name.to_uppercase();
            if self.peek() == Some('(') {
                self.pos += 1;
                let mut args = Vec::new();
                if self.peek() != Some(')') {
                    args.push(self.or()?);
                    while self.peek() == Some(',') {
                        self.pos += 1;
                        args.push(self.or()?);
                    }
                }
                if self.peek() != Some(')') {
                    return Err(format!("Fehlende ')' nach {}(", name));
                }
                self.pos += 1;
                if let Some(v) = string_call(&upper, &args)? {
                    return Ok(v);
                }
                let nums: Vec<f64> = args.into_iter().map(|a| a.num(&name.to_lowercase())).collect::<Result<_, _>>()?;
                return call(&upper, &nums).map(Val::Num);
            }
            match upper.as_str() {
                "PI" => return Ok(Val::Num(std::f64::consts::PI)),
                "YES" | "TRUE" => return Ok(Val::Num(1.0)),
                "NO" | "FALSE" => return Ok(Val::Num(0.0)),
                _ => {}
            }
            if let Some(s) = self.strs.get(&upper) {
                return Ok(Val::Str(s.clone()));
            }
            return self.vars.get(&upper).copied().map(Val::Num).ok_or(format!("Unbekannter Parameter '{}'", name));
        }
        Err(format!("Unerwartetes '{}'", ch))
    }
}

/// Unit dimension of an expression (exponents of kg, m, s, angle), for the unit check of
/// relations: `dims` gives the dimension of parameters with a unit; numbers are without unit,
/// parameters without a unit fit anything (None). Adding, subtracting or comparing quantities
/// of different dimension is an error. Strings and unknown names give None.
pub fn dimension(text: &str, dims: &HashMap<String, [i8; 4]>) -> Result<Option<[i8; 4]>, String> {
    /// Any: a parameter without unit (fits anything); Num: a plain number (adapts to the other
    /// side of + − and comparisons, neutral in * /); Dim: a quantity with a unit
    #[derive(Clone, Copy, PartialEq)]
    enum Q {
        Any,
        Num,
        Dim([i8; 4]),
    }
    type R = Result<Q, String>;
    fn same(a: Q, b: Q, op: &str) -> R {
        match (a, b) {
            (Q::Dim(x), Q::Dim(y)) if x != y => Err(format!(
                "Einheiten passen nicht zusammen: {} {} {}",
                crate::eng::units::dim_name(x),
                op,
                crate::eng::units::dim_name(y)
            )),
            (Q::Dim(x), _) | (_, Q::Dim(x)) => Ok(Q::Dim(x)),
            (Q::Num, Q::Num) => Ok(Q::Num),
            _ => Ok(Q::Any),
        }
    }
    struct D<'a> {
        c: Vec<char>,
        pos: usize,
        dims: &'a HashMap<String, [i8; 4]>,
    }
    impl D<'_> {
        fn peek(&mut self) -> Option<char> {
            while self.pos < self.c.len() && self.c[self.pos].is_whitespace() {
                self.pos += 1;
            }
            self.c.get(self.pos).copied()
        }
        fn eat(&mut self, s: &str) -> bool {
            self.peek();
            let t: Vec<char> = s.chars().collect();
            if self.c[self.pos..].starts_with(&t) {
                self.pos += t.len();
                true
            } else {
                false
            }
        }
        fn or(&mut self) -> R {
            let mut v = self.cmp()?;
            while self.eat("&") || self.eat("|") {
                self.cmp()?;
                v = Q::Num;
            }
            Ok(v)
        }
        fn cmp(&mut self) -> R {
            let a = self.sum()?;
            for op in ["==", "!=", "<>", "~=", "<=", ">=", "<", ">"] {
                if self.eat(op) {
                    let b = self.sum()?;
                    same(a, b, op)?;
                    return Ok(Q::Num);
                }
            }
            Ok(a)
        }
        fn sum(&mut self) -> R {
            let mut v = self.prod()?;
            while let Some(ch) = self.peek() {
                if ch != '+' && ch != '-' {
                    break;
                }
                self.pos += 1;
                let r = self.prod()?;
                v = same(v, r, if ch == '+' { "+" } else { "−" })?;
            }
            Ok(v)
        }
        fn prod(&mut self) -> R {
            let mut v = self.unary()?;
            while let Some(ch) = self.peek() {
                if ch != '*' && ch != '/' {
                    break;
                }
                self.pos += 1;
                let r = self.unary()?;
                v = match (v, r) {
                    (Q::Any, _) | (_, Q::Any) => Q::Any,
                    (Q::Num, Q::Num) => Q::Num,
                    (Q::Dim(a), Q::Num) => Q::Dim(a),
                    (Q::Num, Q::Dim(b)) => Q::Dim(if ch == '*' { b } else { b.map(|x| -x) }),
                    (Q::Dim(a), Q::Dim(b)) => Q::Dim(std::array::from_fn(|k| if ch == '*' { a[k] + b[k] } else { a[k] - b[k] })),
                };
                if v == Q::Dim([0; 4]) {
                    v = Q::Num;
                }
            }
            Ok(v)
        }
        fn unary(&mut self) -> R {
            if self.eat("-") || self.eat("+") || self.eat("!") || self.eat("~") {
                return self.unary();
            }
            let base = self.atom()?;
            if self.eat("^") {
                let start = self.pos;
                let e = self.unary()?;
                let txt: String = self.c[start..self.pos].iter().collect();
                if let Q::Dim(b) = base {
                    if matches!(e, Q::Dim(_)) {
                        return Err("Ein Exponent muss ohne Einheit sein".into());
                    }
                    return Ok(match txt.trim().parse::<f64>() {
                        Ok(n) if n.fract() == 0.0 => Q::Dim(b.map(|x| x * n as i8)),
                        _ => Q::Any,
                    });
                }
                return Ok(base);
            }
            Ok(base)
        }
        fn atom(&mut self) -> R {
            let ch = self.peek().ok_or("Unerwartetes Ende des Ausdrucks")?;
            if ch == '"' {
                self.pos += 1;
                while self.pos < self.c.len() && self.c[self.pos] != '"' {
                    self.pos += 1;
                }
                self.pos += 1;
                return Ok(Q::Any);
            }
            if ch == '(' {
                self.pos += 1;
                let v = self.or()?;
                self.eat(")");
                return Ok(v);
            }
            if ch.is_ascii_digit() || ch == '.' {
                while self.pos < self.c.len() && (self.c[self.pos].is_ascii_digit() || self.c[self.pos] == '.') {
                    self.pos += 1;
                }
                if self.pos < self.c.len() && (self.c[self.pos] == 'e' || self.c[self.pos] == 'E') {
                    let save = self.pos;
                    self.pos += 1;
                    if self.pos < self.c.len() && (self.c[self.pos] == '-' || self.c[self.pos] == '+') {
                        self.pos += 1;
                    }
                    let d0 = self.pos;
                    while self.pos < self.c.len() && self.c[self.pos].is_ascii_digit() {
                        self.pos += 1;
                    }
                    if self.pos == d0 {
                        self.pos = save;
                    }
                }
                return Ok(Q::Num);
            }
            if ch.is_alphabetic() || ch == '_' {
                let mut name = String::new();
                while self.pos < self.c.len() && (self.c[self.pos].is_alphanumeric() || self.c[self.pos] == '_') {
                    name.push(self.c[self.pos]);
                    self.pos += 1;
                }
                let upper = name.to_uppercase();
                if self.peek() == Some('(') {
                    self.pos += 1;
                    let mut args = vec![];
                    if self.peek() != Some(')') {
                        args.push(self.or()?);
                        while self.eat(",") {
                            args.push(self.or()?);
                        }
                    }
                    self.eat(")");
                    let a0 = args.first().copied().unwrap_or(Q::Any);
                    return match upper.as_str() {
                        "SIN" | "COS" | "TAN" => {
                            if matches!(a0, Q::Dim(d) if d != [0, 0, 0, 1]) {
                                return Err(format!("{}() erwartet einen Winkel", name.to_lowercase()));
                            }
                            Ok(Q::Num)
                        }
                        "ASIN" | "ACOS" | "ATAN" => Ok(Q::Dim([0, 0, 0, 1])),
                        "SQRT" => Ok(match a0 {
                            Q::Dim(d) if d.iter().all(|x| x % 2 == 0) => Q::Dim(d.map(|x| x / 2)),
                            Q::Dim(_) => Q::Any,
                            x => x,
                        }),
                        "ABS" | "FLOOR" | "CEIL" | "ROUND" => Ok(a0),
                        "MIN" | "MAX" => {
                            let mut v = a0;
                            for a in args.iter().skip(1) {
                                v = same(v, *a, ",")?;
                            }
                            Ok(v)
                        }
                        _ => Ok(Q::Any),
                    };
                }
                return Ok(match upper.as_str() {
                    "PI" | "YES" | "TRUE" | "NO" | "FALSE" => Q::Num,
                    _ => self.dims.get(&upper).map(|d| Q::Dim(*d)).unwrap_or(Q::Any),
                });
            }
            Err(format!("Unerwartetes '{}'", ch))
        }
    }
    let mut d = D { c: text.chars().collect(), pos: 0, dims };
    Ok(match d.or()? {
        Q::Dim(x) => Some(x),
        Q::Num => Some([0; 4]),
        Q::Any => None,
    })
}

/// Creo's string functions: itos, rtos, string_length, search, extract, upper, lower.
fn string_call(f: &str, a: &[Val]) -> Result<Option<Val>, String> {
    let s = |i: usize| match a.get(i) {
        Some(Val::Str(s)) => Ok(s.clone()),
        _ => Err(format!("{}: Text als Argument {} erwartet", f.to_lowercase(), i + 1)),
    };
    let n = |i: usize| match a.get(i) {
        Some(Val::Num(v)) => Ok(*v),
        _ => Err(format!("{}: Zahl als Argument {} erwartet", f.to_lowercase(), i + 1)),
    };
    Ok(Some(match f {
        // integer to string (rounded, as Creo truncates the fraction of an integer parameter)
        "ITOS" => Val::Str(format!("{}", n(0)?.round() as i64)),
        "RTOS" => {
            let v = n(0)?;
            let t = format!("{:.6}", v);
            Val::Str(t.trim_end_matches('0').trim_end_matches('.').to_string())
        }
        "STRING_LENGTH" => Val::Num(s(0)?.chars().count() as f64),
        // 1-based position of the substring, 0 when absent
        "SEARCH" => {
            let (h, k) = (s(0)?, s(1)?);
            Val::Num(h.find(&k).map(|b| h[..b].chars().count() as f64 + 1.0).unwrap_or(0.0))
        }
        // extract(s, position (1-based), length)
        "EXTRACT" => {
            let (h, p, l) = (s(0)?, n(1)?, n(2)?);
            if p < 1.0 || l < 0.0 {
                return Err("extract: Position ab 1, Länge nicht negativ".into());
            }
            Val::Str(h.chars().skip(p as usize - 1).take(l as usize).collect())
        }
        "UPPER" => Val::Str(s(0)?.to_uppercase()),
        "LOWER" => Val::Str(s(0)?.to_lowercase()),
        _ => return Ok(None),
    }))
}

fn call(f: &str, a: &[f64]) -> Result<f64, String> {
    let one = |v: f64| -> Result<f64, String> {
        if a.len() != 1 {
            Err(format!("{} erwartet 1 Argument", f.to_lowercase()))
        } else {
            Ok(v)
        }
    };
    let x = a.first().copied().unwrap_or(0.0);
    match f {
        "SIN" => one(x.to_radians().sin()),
        "COS" => one(x.to_radians().cos()),
        "TAN" => one(x.to_radians().tan()),
        "ASIN" => one(x.asin().to_degrees()),
        "ACOS" => one(x.acos().to_degrees()),
        "ATAN" => one(x.atan().to_degrees()),
        "SQRT" => one(x.sqrt()),
        "ABS" => one(x.abs()),
        "SINH" => one(x.sinh()),
        "COSH" => one(x.cosh()),
        "TANH" => one(x.tanh()),
        // optional second argument: decimal places, as Creo's ceil(x, n) / floor(x, n)
        "FLOOR" | "CEIL" | "ROUND" if a.len() == 2 => {
            let k = 10f64.powi(a[1].round() as i32);
            Ok(match f {
                "FLOOR" => (x * k).floor() / k,
                "CEIL" => (x * k).ceil() / k,
                _ => (x * k).round() / k,
            })
        }
        "FLOOR" => one(x.floor()),
        "CEIL" => one(x.ceil()),
        "ROUND" => one(x.round()),
        "MOD" => {
            if a.len() != 2 {
                return Err("mod erwartet 2 Argumente".into());
            }
            if a[1] == 0.0 {
                return Err("mod: Division durch null".into());
            }
            Ok(a[0] - a[1] * (a[0] / a[1]).trunc())
        }
        "LOG" => one(x.log10()),
        "LN" => one(x.ln()),
        "EXP" => one(x.exp()),
        "MIN" => a.iter().copied().reduce(f64::min).ok_or("min benötigt Argumente".into()),
        "MAX" => a.iter().copied().reduce(f64::max).ok_or("max benötigt Argumente".into()),
        _ => Err(format!("Unbekannte Funktion '{}'", f.to_lowercase())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn basics() {
        let mut v = Vars::new();
        v.insert("W".into(), 10.0);
        assert_eq!(eval("w*2+1", &v).unwrap(), 21.0);
        assert!((eval("sin(30)", &v).unwrap() - 0.5).abs() < 1e-12);
        assert_eq!(eval("-2^2", &v).unwrap(), -4.0);
        assert_eq!(eval("max(1, W, 3)", &v).unwrap(), 10.0);
        assert!(eval("foo", &v).is_err());
    }
}
