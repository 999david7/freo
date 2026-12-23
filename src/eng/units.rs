//! Quantities with units. A value is parsed into SI with a dimension vector (kg, m, s, angle)
//! and converted to the internal unit a calculation asks for; mismatched dimensions are an
//! error ("20 lbf" is not a length). Exact conversion factors: 1 in = 25.4 mm (by definition),
//! 1 lb = 0.45359237 kg, standard gravity 9.80665 m/s², 1 hp = 550 ft·lbf/s.

use std::f64::consts::PI;

/// Exponents of kg, m, s and plane angle.
pub type Dim = [i8; 4];

const LBF: f64 = 0.45359237 * 9.80665;

/// (symbol, SI factor, dimension)
const UNITS: &[(&str, f64, Dim)] = &[
    ("1", 1.0, [0, 0, 0, 0]),
    ("%", 0.01, [0, 0, 0, 0]),
    ("um", 1e-6, [0, 1, 0, 0]),
    ("µm", 1e-6, [0, 1, 0, 0]),
    ("mm", 1e-3, [0, 1, 0, 0]),
    ("cm", 1e-2, [0, 1, 0, 0]),
    ("dm", 1e-1, [0, 1, 0, 0]),
    ("m", 1.0, [0, 1, 0, 0]),
    ("km", 1e3, [0, 1, 0, 0]),
    ("in", 0.0254, [0, 1, 0, 0]),
    ("ft", 0.3048, [0, 1, 0, 0]),
    ("g", 1e-3, [1, 0, 0, 0]),
    ("kg", 1.0, [1, 0, 0, 0]),
    ("t", 1e3, [1, 0, 0, 0]),
    ("lb", 0.45359237, [1, 0, 0, 0]),
    ("s", 1.0, [0, 0, 1, 0]),
    ("min", 60.0, [0, 0, 1, 0]),
    ("h", 3600.0, [0, 0, 1, 0]),
    ("N", 1.0, [1, 1, -2, 0]),
    ("kN", 1e3, [1, 1, -2, 0]),
    ("MN", 1e6, [1, 1, -2, 0]),
    ("lbf", LBF, [1, 1, -2, 0]),
    ("kip", 1000.0 * LBF, [1, 1, -2, 0]),
    ("kgf", 9.80665, [1, 1, -2, 0]),
    ("Pa", 1.0, [1, -1, -2, 0]),
    ("kPa", 1e3, [1, -1, -2, 0]),
    ("MPa", 1e6, [1, -1, -2, 0]),
    ("GPa", 1e9, [1, -1, -2, 0]),
    ("bar", 1e5, [1, -1, -2, 0]),
    ("psi", LBF / (0.0254 * 0.0254), [1, -1, -2, 0]),
    ("ksi", 1000.0 * LBF / (0.0254 * 0.0254), [1, -1, -2, 0]),
    ("J", 1.0, [1, 2, -2, 0]),
    ("W", 1.0, [1, 2, -3, 0]),
    ("kW", 1e3, [1, 2, -3, 0]),
    ("hp", 550.0 * 0.3048 * LBF, [1, 2, -3, 0]),
    ("rad", 1.0, [0, 0, 0, 1]),
    ("deg", PI / 180.0, [0, 0, 0, 1]),
    ("°", PI / 180.0, [0, 0, 0, 1]),
    ("rev", 2.0 * PI, [0, 0, 0, 1]),
    ("rpm", 2.0 * PI / 60.0, [0, 0, -1, 1]),
    ("Hz", 1.0, [0, 0, -1, 0]),
];

/// Compound spellings and the internal unit names the calculations use.
const ALIASES: &[(&str, &str)] = &[
    ("Nm", "N*m"),
    ("Nmm", "N*mm"),
    ("lbfin", "lbf*in"),
    ("lbfft", "lbf*ft"),
    ("in-lbf", "lbf*in"),
    ("ft-lbf", "lbf*ft"),
    ("N/mm2", "MPa"),
    ("N/mm²", "MPa"),
    ("mm²", "mm2"),
    ("mm³", "mm3"),
    ("mm⁴", "mm4"),
    ("in²", "in2"),
    ("1/min", "rpm"),
    ("U/min", "rpm"),
    ("g/cm³", "g/cm3"),
];

fn atom(s: &str) -> Result<(f64, Dim), String> {
    let s = s.trim();
    let (name, exp) = if let Some((n, e)) = s.split_once('^') {
        (n, e.parse::<i8>().map_err(|_| format!("Exponent in {s:?} unlesbar."))?)
    } else {
        let digits = s.chars().rev().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 && digits < s.len() {
            (&s[..s.len() - digits], s[s.len() - digits..].parse::<i8>().map_err(|_| format!("Exponent in {s:?} unlesbar."))?)
        } else {
            (s, 1)
        }
    };
    let (_, f, d) = UNITS.iter().find(|u| u.0 == name).ok_or_else(|| format!("Unbekannte Einheit {name:?}."))?;
    Ok((f.powi(exp as i32), d.map(|x| x * exp)))
}

/// SI factor and dimension of a unit expression such as "N*mm", "lbf/in", "g/cm3" or "mm^4".
pub fn unit(expr: &str) -> Result<(f64, Dim), String> {
    let mut e = expr.trim().replace('·', "*").replace(' ', "");
    if let Some((_, to)) = ALIASES.iter().find(|a| a.0 == e) {
        e = to.to_string();
    }
    if e.is_empty() {
        return Ok((1.0, [0; 4]));
    }
    let mut parts = e.split('/');
    let mut f = 1.0;
    let mut d: Dim = [0; 4];
    for (i, part) in parts.by_ref().enumerate() {
        for a in part.split('*').filter(|a| !a.is_empty()) {
            if a == "1" {
                continue;
            }
            let (af, ad) = atom(a)?;
            if i == 0 {
                f *= af;
                for k in 0..4 {
                    d[k] += ad[k];
                }
            } else {
                f /= af;
                for k in 0..4 {
                    d[k] -= ad[k];
                }
            }
        }
    }
    Ok((f, d))
}

/// Parse "12.5", "12.5 mm", "0.5in", "1/2 in", "20 lbf" or "3e3 N*mm" and return the value in
/// `target` units. A bare number is already in the target unit.
pub fn parse_in(s: &str, target: &str) -> Result<f64, String> {
    let s = s.trim().replace(',', ".");
    let number = |t: &str| -> Result<f64, String> {
        if let Some((a, b)) = t.split_once('/') {
            let (a, b): (f64, f64) = (a.parse().map_err(|_| format!("{s:?} ist keine Zahl."))?, b.parse().map_err(|_| format!("{s:?} ist keine Zahl."))?);
            if b == 0.0 {
                return Err("Division durch null.".into());
            }
            Ok(a / b)
        } else {
            t.parse::<f64>().map_err(|_| format!("{s:?} ist keine Zahl."))
        }
    };
    // "1/2 in", "1500 1/min": the first word is the number; "12.5mm": the unit starts at the
    // first character that cannot belong to a number (an exponent 'e' needs a digit after it)
    let (v, rest) = match s.split_once(char::is_whitespace) {
        Some((a, b)) if number(a).is_ok() => (number(a)?, b.trim().to_string()),
        _ => {
            let b = s.as_bytes();
            let mut i = 0;
            while i < b.len() {
                let c = b[i] as char;
                let exp = matches!(c, 'e' | 'E') && i > 0 && b.get(i + 1).is_some_and(|n| n.is_ascii_digit() || *n == b'-' || *n == b'+');
                if c.is_ascii_digit() || matches!(c, '.' | '-' | '+') || exp {
                    i += if exp { 2 } else { 1 };
                } else {
                    break;
                }
            }
            (number(&s[..i])?, s[i..].trim().to_string())
        }
    };
    if !v.is_finite() {
        return Err(format!("{s:?} ist keine endliche Zahl."));
    }
    if rest.is_empty() {
        return Ok(v);
    }
    let (fs, ds) = unit(&rest)?;
    let (ft, dt) = unit(target)?;
    if ds != dt {
        return Err(format!("Einheit {rest:?} passt nicht zu {target:?}."));
    }
    Ok(v * fs / ft)
}

pub fn convert(v: f64, from: &str, to: &str) -> Result<f64, String> {
    let (ff, df) = unit(from)?;
    let (ft, dt) = unit(to)?;
    if df != dt {
        return Err(format!("{from:?} lässt sich nicht in {to:?} umrechnen."));
    }
    Ok(v * ff / ft)
}

/// Imperial display unit for an internal unit; units without one are returned unchanged.
pub fn to_imperial(v: f64, u: &'static str) -> (f64, &'static str) {
    let to = match u {
        "mm" => "in",
        "mm2" => "in2",
        "mm3" => "in3",
        "mm4" => "in4",
        "N" => "lbf",
        "kN" => "kip",
        "MPa" => "psi",
        "N*mm" => "lbf*in",
        "N*m" => "lbf*ft",
        "N/mm" => "lbf/in",
        "N*mm/deg" => "lbf*in/deg",
        "kg" => "lb",
        "W" => "hp",
        "g/cm3" => "lb/in3",
        _ => return (v, u),
    };
    match convert(v, u, to) {
        Ok(x) => (x, to),
        Err(_) => (v, u),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_and_converts() {
        assert_eq!(parse_in("12.5", "mm").unwrap(), 12.5);
        assert!((parse_in("1/2 in", "mm").unwrap() - 12.7).abs() < 1e-12);
        assert!((parse_in("1 lbf", "N").unwrap() - 4.4482216152605).abs() < 1e-12);
        assert!((parse_in("50 Nm", "N*mm").unwrap() - 50_000.0).abs() < 1e-9);
        assert!((parse_in("1 ksi", "MPa").unwrap() - 6.894757293168).abs() < 1e-9);
        assert!((parse_in("7.85 g/cm3", "kg/m3").unwrap() - 7850.0).abs() < 1e-9);
        assert!((parse_in("1 hp", "W").unwrap() - 745.69987158227).abs() < 1e-6);
        assert!((parse_in("1500 1/min", "rpm").unwrap() - 1500.0).abs() < 1e-9);
        assert!((parse_in("2e3 N", "kN").unwrap() - 2.0).abs() < 1e-12);
        assert!(parse_in("20 lbf", "mm").is_err());
        assert!(parse_in("abc", "mm").is_err());
        let (v, u) = to_imperial(25.4, "mm");
        assert_eq!(u, "in");
        assert!((v - 1.0).abs() < 1e-12);
    }
}

/// Factor from `unit` to the model's units and the unit's dimension. Model units are Creo's
/// mmNs system (millimetre, newton, second; mass in tonnes, so 1 N stays 1 and 1 MPa stays 1)
/// with angles in degrees: 1 in → 25.4, 1 m → 1000, 1 rad → 57.29…, 1 kg → 0.001.
pub fn to_model(unit_expr: &str) -> Result<(f64, Dim), String> {
    let (f, d) = unit(unit_expr)?;
    let base = 1e3f64.powi(d[0] as i32) * 1e-3f64.powi(d[1] as i32) * (PI / 180.0).powi(d[3] as i32);
    Ok((f / base, d))
}

/// A readable name of a dimension ("Länge", "Winkel", …) for messages.
pub fn dim_name(d: Dim) -> String {
    match d {
        [0, 0, 0, 0] => "ohne Einheit".into(),
        [0, 1, 0, 0] => "Länge".into(),
        [0, 2, 0, 0] => "Fläche".into(),
        [0, 3, 0, 0] => "Volumen".into(),
        [0, 0, 0, 1] => "Winkel".into(),
        [1, 0, 0, 0] => "Masse".into(),
        [0, 0, 1, 0] => "Zeit".into(),
        [1, 1, -2, 0] => "Kraft".into(),
        [1, -1, -2, 0] => "Druck/Spannung".into(),
        [1, 2, -2, 0] => "Energie/Moment".into(),
        _ => format!("kg^{} m^{} s^{} rad^{}", d[0], d[1], d[2], d[3]),
    }
}
