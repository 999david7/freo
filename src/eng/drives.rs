//! Power transmission: torque/power/speed, open belt drives and roller chains.

use super::{positive, Args, Report};
use std::f64::consts::PI;

pub fn torque_report(a: &Args) -> Result<Report, String> {
    let n = a.q("rpm", "rpm")?;
    let t = a.q("torque", "N*mm")?;
    let p = a.q("power", "W")?;
    let mut r = Report::new("Leistung, Drehmoment, Drehzahl", "P = T·ω");
    match (p, t, n) {
        (None, Some(t), Some(n)) => {
            r.input("Drehmoment T", t, "N*mm");
            r.input("Drehzahl n", n, "rpm");
            r.out("power", "Leistung P", t / 1000.0 * 2.0 * PI * n / 60.0, "W", "P = T·2πn/60");
        }
        (Some(p), None, Some(n)) => {
            positive("Drehzahl", n)?;
            r.input("Leistung P", p, "W");
            r.input("Drehzahl n", n, "rpm");
            r.out("torque", "Drehmoment T", p / (2.0 * PI * n / 60.0) * 1000.0, "N*mm", "T = P/(2πn/60)");
        }
        (Some(p), Some(t), None) => {
            positive("Drehmoment", t)?;
            r.input("Leistung P", p, "W");
            r.input("Drehmoment T", t, "N*mm");
            r.out("rpm", "Drehzahl n", p / (t / 1000.0) * 60.0 / (2.0 * PI), "rpm", "n = P/T·60/(2π)");
        }
        _ => return Err("Genau zwei von power, torque und rpm angeben.".into()),
    }
    if let Some(eta) = a.q("efficiency", "1")? {
        if !(0.0..=1.0).contains(&eta) {
            return Err("Der Wirkungsgrad liegt zwischen 0 und 1.".into());
        }
        if let Some(pw) = r.get("power").or(p) {
            r.out("power_out", "Abtriebsleistung", pw * eta, "W", "Pab = η·P");
        }
    }
    Ok(r)
}

pub fn belt_report(a: &Args) -> Result<Report, String> {
    let d1 = positive("Durchmesser d1", a.req("d1", "mm")?)?;
    let d2 = positive("Durchmesser d2", a.req("d2", "mm")?)?;
    let c = positive("Achsabstand C", a.req("center", "mm")?)?;
    if c <= (d1 - d2).abs() / 2.0 {
        return Err("Der Achsabstand ist zu klein für die Scheiben.".into());
    }
    let mut r = Report::new("Offener Riementrieb", "Geometrie des offenen Riementriebs (Wirkdurchmesser)");
    r.input("Wirkdurchmesser d1", d1, "mm");
    r.input("Wirkdurchmesser d2", d2, "mm");
    r.input("Achsabstand C", c, "mm");
    let (small, big) = (d1.min(d2), d1.max(d2));
    let gamma = ((big - small) / (2.0 * c)).asin();
    let l = 2.0 * c * gamma.cos() + PI / 2.0 * (big + small) + gamma * (big - small);
    r.out("length", "Riemenlänge L (exakt)", l, "mm", "L = 2C cos γ + π(D+d)/2 + γ(D−d), sin γ = (D−d)/(2C)");
    r.out("wrap_small", "Umschlingung kleine Scheibe", (PI - 2.0 * gamma).to_degrees(), "deg", "β = π − 2γ");
    r.out("ratio", "Übersetzung i", d2 / d1, "1", "i = d2/d1");
    if let Some(p) = a.q("pitch", "mm")? {
        positive("Teilung", p)?;
        r.input("Riementeilung p", p, "mm");
        r.out("belt_teeth", "Riemenzähne (exakt)", l / p, "1", "zR = L/p");
        r.assume("Zahnriemen: die nächste lieferbare Zähnezahl wählen und den Achsabstand anpassen.");
    }
    Ok(r)
}

pub fn chain_report(a: &Args) -> Result<Report, String> {
    let p = positive("Teilung p", a.req("pitch", "mm")?)?;
    let z1 = a.req_int("z1")?;
    let z2 = a.req_int("z2")?;
    let c = positive("Achsabstand C", a.req("center", "mm")?)?;
    if z1 < 6 || z2 < 6 {
        return Err("Kettenräder brauchen mindestens 6 Zähne.".into());
    }
    let (z1f, z2f) = (z1 as f64, z2 as f64);
    let mut r = Report::new("Rollenkettentrieb", "Kettengeometrie nach ISO 606 (Teilkreis d = p/sin(180°/z))");
    r.input("Teilung p", p, "mm");
    r.input("Zähne z1", z1f, "1");
    r.input("Zähne z2", z2f, "1");
    r.input("Achsabstand C", c, "mm");
    r.out("d1", "Teilkreis d1", p / (PI / z1f).sin(), "mm", "d = p/sin(180°/z)");
    r.out("d2", "Teilkreis d2", p / (PI / z2f).sin(), "mm", "d = p/sin(180°/z)");
    let links = 2.0 * c / p + (z1f + z2f) / 2.0 + p / c * ((z2f - z1f) / (2.0 * PI)).powi(2);
    r.out("links", "Gliederzahl (rechnerisch)", links, "1", "X = 2C/p + (z1+z2)/2 + p/C·((z2−z1)/2π)²");
    let even = {
        let x = links.ceil() as i64;
        if x % 2 == 0 { x } else { x + 1 }
    };
    r.out("links_even", "Gliederzahl (gerade, aufgerundet)", even as f64, "1", "nächste gerade Zahl ≥ X");
    // centre distance for the chosen link count (inverse of the link formula)
    let xe = even as f64;
    let s = xe - (z1f + z2f) / 2.0;
    let k = ((z2f - z1f) / (2.0 * PI)).powi(2);
    let c_new = p / 4.0 * (s + (s * s - 8.0 * k).max(0.0).sqrt());
    r.out("center_new", "Achsabstand für gerade Gliederzahl", c_new, "mm", "C = p/4·(s + √(s² − 8((z2−z1)/2π)²)), s = X − (z1+z2)/2");
    r.out("ratio", "Übersetzung i", z2f / z1f, "1", "i = z2/z1");
    if z1.min(z2) < 17 {
        r.warn("Weniger als 17 Zähne am kleinen Rad: Polygoneffekt erhöht Ungleichförmigkeit und Verschleiß.");
    }
    Ok(r)
}
