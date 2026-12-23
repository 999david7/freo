//! Basic rating life of rolling bearings after ISO 281:2007.

use super::{positive, Args, Report};

/// Life adjustment factor a1 for reliability, ISO 281:2007 Table 12.
pub fn a1(reliability_pct: f64) -> Option<f64> {
    const T: &[(f64, f64)] = &[(90.0, 1.0), (95.0, 0.64), (96.0, 0.55), (97.0, 0.47), (98.0, 0.37), (99.0, 0.25)];
    T.iter().find(|t| (t.0 - reliability_pct).abs() < 1e-9).map(|t| t.1)
}

pub fn report(a: &Args) -> Result<Report, String> {
    let c = positive("Dynamische Tragzahl C", a.req("c", "N")?)?;
    let fr = a.or("fr", "N", 0.0)?;
    let fa = a.or("fa", "N", 0.0)?;
    let kind = a.text("type").unwrap_or("ball").to_lowercase();
    let p_exp = match kind.as_str() {
        "ball" | "kugel" => 3.0,
        "roller" | "rolle" => 10.0 / 3.0,
        _ => return Err("type muss ball oder roller sein.".into()),
    };
    let x = a.or("x", "1", 1.0)?;
    let y = a.or("y", "1", 0.0)?;
    if fa > 0.0 && !a.has("y") && !a.has("p") {
        return Err("Bei Axiallast die Faktoren X und Y aus dem Lagerkatalog angeben (oder P direkt).".into());
    }
    let p = match a.q("p", "N")? {
        Some(p) => p,
        None => x * fr + y * fa,
    };
    positive("Äquivalente Last P", p)?;
    let rel = a.or("reliability", "1", 90.0)?;
    let a1 = a1(rel).ok_or("Zuverlässigkeit: 90, 95, 96, 97, 98 oder 99 %.")?;
    let mut r = Report::new("Wälzlager: nominelle Lebensdauer", "ISO 281:2007");
    r.input("Dynamische Tragzahl C", c, "N");
    r.input("Radiallast Fr", fr, "N");
    r.input("Axiallast Fa", fa, "N");
    r.input("Zuverlässigkeit", rel, "%");
    r.out("p", "Äquivalente Last P", p, "N", "P = X·Fr + Y·Fa");
    let l10 = (c / p).powf(p_exp);
    r.out("p_exp", "Lebensdauerexponent p", p_exp, "1", "Kugellager 3, Rollenlager 10/3");
    r.out("l10", "L10 (Mio. Umdrehungen)", l10, "1", "L10 = (C/P)^p");
    r.out("lna", "Lna (Mio. Umdrehungen)", a1 * l10, "1", "Lna = a1·L10");
    if let Some(n) = a.q("rpm", "rpm")? {
        positive("Drehzahl", n)?;
        r.input("Drehzahl n", n, "rpm");
        r.out("l10h", "L10h", l10 * 1e6 / (60.0 * n), "h", "L10h = 10⁶·L10/(60 n)");
        r.out("lnah", "Lnah", a1 * l10 * 1e6 / (60.0 * n), "h", "Lnah = a1·L10h");
    }
    if p > 0.5 * c {
        r.warn("P > 0,5·C: außerhalb des Gültigkeitsbereichs der Lebensdauergleichung.");
    }
    r.assume("Ohne Lebensdauerbeiwert aISO (Schmierung, Verunreinigung): modifizierte Lebensdauer nach ISO 281 Abschnitt 9 mit Herstellerdaten.");
    Ok(r)
}
