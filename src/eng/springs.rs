//! Cylindrical helical springs of round wire: compression (EN 13906-1), extension
//! (EN 13906-2) and torsion springs (EN 13906-3).

use super::{positive, Args, Report};
use std::f64::consts::PI;

/// Shear modulus and Young's modulus of patented cold-drawn spring steel wire EN 10270-1 as
/// given in EN 13906-1, Table 2 (N/mm²).
pub const G_SPRING_STEEL: f64 = 81_500.0;
pub const E_SPRING_STEEL: f64 = 206_000.0;

/// Bergsträsser stress correction factor k = (w + 0.5)/(w − 0.75)
pub fn k_factor(w: f64) -> f64 {
    (w + 0.5) / (w - 0.75)
}

/// Spring rate R = G d⁴/(8 D³ n), N/mm
pub fn rate(g: f64, d: f64, dm: f64, n: f64) -> f64 {
    g * d.powi(4) / (8.0 * dm.powi(3) * n)
}

/// Uncorrected shear stress τ = 8 D F/(π d³)
pub fn tau(f: f64, d: f64, dm: f64) -> f64 {
    8.0 * dm * f / (PI * d.powi(3))
}

struct Coil {
    d: f64,
    dm: f64,
    n: f64,
    g: f64,
    e: f64,
    estimated_modulus: bool,
}

fn coil(a: &Args, r: &mut Report) -> Result<Coil, String> {
    let d = positive("Drahtdurchmesser d", a.req("d", "mm")?)?;
    let dm = match (a.q("dm", "mm")?, a.q("de", "mm")?, a.q("di", "mm")?) {
        (Some(v), _, _) => v,
        (None, Some(de), _) => de - d,
        (None, None, Some(di)) => di + d,
        _ => return Err("Mittlerer Windungsdurchmesser dm (oder de / di) fehlt.".into()),
    };
    positive("Windungsdurchmesser D", dm)?;
    let n = positive("Federnde Windungen n", a.req("n", "1")?)?;
    let (g, e) = (a.q("g", "MPa")?, a.q("e", "MPa")?);
    let estimated_modulus = g.is_none();
    let (g, e) = (g.unwrap_or(G_SPRING_STEEL), e.unwrap_or(E_SPRING_STEEL));
    let w = dm / d;
    r.input("Drahtdurchmesser d", d, "mm");
    r.input("Mittlerer Durchmesser D", dm, "mm");
    r.input("Federnde Windungen n", n, "1");
    r.input("Schubmodul G", g, "MPa");
    if estimated_modulus {
        r.assume(format!("G = {G_SPRING_STEEL} N/mm², E = {E_SPRING_STEEL} N/mm² für Federstahldraht EN 10270-1 (EN 13906-1, Tab. 2)."));
    }
    r.out("w", "Wickelverhältnis w", w, "1", "w = D/d");
    if !(4.0..=20.0).contains(&w) {
        r.warn(format!("Wickelverhältnis w = {w:.2} außerhalb des empfohlenen Bereichs 4 … 20."));
    }
    if w <= 0.75 {
        return Err("Das Wickelverhältnis ist zu klein.".into());
    }
    Ok(Coil { d, dm, n, g, e, estimated_modulus })
}

pub fn compression_report(a: &Args) -> Result<Report, String> {
    let mut r = Report::new("Zylindrische Druckfeder", "EN 13906-1:2013");
    let c = coil(a, &mut r)?;
    let l0 = positive("Ungespannte Länge L0", a.req("l0", "mm")?)?;
    r.input("Ungespannte Länge L0", l0, "mm");
    let ground = a.text("ends").is_none_or(|s| !s.eq_ignore_ascii_case("unground"));
    let nt = a.or("nt", "1", c.n + 2.0)?;
    r.input("Gesamtwindungen nt", nt, "1");
    let rate = rate(c.g, c.d, c.dm, c.n);
    r.out("rate", "Federrate R", rate, "N/mm", "R = G d⁴/(8 D³ n)");
    let lc = if ground { nt * c.d } else { (nt + 1.5) * c.d };
    r.out("lc", "Blocklänge Lc", lc, "mm", if ground { "Lc = nt·d (angeschliffen)" } else { "Lc ≈ (nt + 1,5)·d (nicht angeschliffen)" });
    if lc >= l0 {
        return Err(format!("Die Blocklänge {lc:.2} mm ist nicht kleiner als L0."));
    }
    let k = k_factor(c.dm / c.d);
    r.out("k", "Spannungskorrekturfaktor k", k, "1", "k = (w + 0,5)/(w − 0,75)");
    let fc = rate * (l0 - lc);
    r.out("fc", "Blockkraft Fc", fc, "N", "Fc = R (L0 − Lc)");
    r.out("tau_c", "Schubspannung bei Block τc", tau(fc, c.d, c.dm), "MPa", "τ = 8 D F/(π d³)");
    if let Some(f) = a.q("force", "N")? {
        r.input("Kraft F", f, "N");
        let s = f / rate;
        r.out("s", "Federweg s", s, "mm", "s = F/R");
        r.out("l", "Länge unter Last L", l0 - s, "mm", "L = L0 − s");
        r.out("tau", "Schubspannung τ", tau(f, c.d, c.dm), "MPa", "τ = 8 D F/(π d³)");
        r.out("tau_k", "Korrigierte Spannung τk", k * tau(f, c.d, c.dm), "MPa", "τk = k·τ");
        if l0 - s <= lc {
            r.warn("Die Feder geht vor Erreichen der Kraft auf Block.");
        }
        if let Some(tz) = a.q("tau_allow", "MPa")? {
            if tau(f, c.d, c.dm) > tz {
                r.warn(format!("τ = {:.0} N/mm² übersteigt die zulässige Spannung {tz:.0} N/mm².", tau(f, c.d, c.dm)));
            }
        }
    }
    // buckling (EN 13906-1, 9.5): critical deflection for seating coefficient ν
    let nu = a.or("nu", "1", 0.5)?;
    let gr = c.g / c.e;
    let root = 1.0 - (1.0 - gr) / (0.5 + gr) * (PI * c.dm / (nu * l0)).powi(2);
    if root >= 0.0 {
        let sk = l0 * 0.5 / (1.0 - gr) * (1.0 - root.sqrt());
        let r_sk = sk;
        if c.estimated_modulus {
            r.est("s_k", "Knickfederweg sK", r_sk, "mm", "sK = L0·0,5/(1−G/E)·(1 − √(1 − (1−G/E)/(0,5+G/E)·(πD/(ν L0))²))");
        } else {
            r.out("s_k", "Knickfederweg sK", r_sk, "mm", "sK = L0·0,5/(1−G/E)·(1 − √(1 − (1−G/E)/(0,5+G/E)·(πD/(ν L0))²))");
        }
        if r_sk < l0 - lc {
            r.warn("Die Feder kann vor dem Blockmaß ausknicken: Führung (Dorn/Hülse) vorsehen.");
        }
    } else {
        r.assume("Knicksicher für jeden Federweg (Wurzelausdruck negativ).");
    }
    r.input("Lagerungsbeiwert ν", nu, "1");
    Ok(r)
}

pub fn extension_report(a: &Args) -> Result<Report, String> {
    let mut r = Report::new("Zylindrische Zugfeder", "EN 13906-2:2013");
    let c = coil(a, &mut r)?;
    let f0 = a.or("f0", "N", 0.0)?;
    if f0 < 0.0 {
        return Err("Die innere Vorspannkraft F0 darf nicht negativ sein.".into());
    }
    r.input("Innere Vorspannkraft F0", f0, "N");
    let rate = rate(c.g, c.d, c.dm, c.n);
    r.out("rate", "Federrate R", rate, "N/mm", "R = G d⁴/(8 D³ n)");
    let k = k_factor(c.dm / c.d);
    r.out("k", "Spannungskorrekturfaktor k", k, "1", "k = (w + 0,5)/(w − 0,75)");
    r.out("tau0", "Spannung aus Vorspannung τ0", tau(f0, c.d, c.dm), "MPa", "τ0 = 8 D F0/(π d³)");
    r.out("lk", "Körperlänge LK", (c.n + 1.0) * c.d, "mm", "LK = (n + 1)·d");
    if let Some(f) = a.q("force", "N")? {
        r.input("Kraft F", f, "N");
        r.out("s", "Federweg s", ((f - f0) / rate).max(0.0), "mm", "s = (F − F0)/R");
        r.out("tau", "Schubspannung τ", tau(f, c.d, c.dm), "MPa", "τ = 8 D F/(π d³)");
        r.out("tau_k", "Korrigierte Spannung τk", k * tau(f, c.d, c.dm), "MPa", "τk = k·τ");
        if f < f0 {
            r.warn("Die Kraft ist kleiner als die innere Vorspannung: die Feder öffnet sich nicht.");
        }
    }
    r.assume("Ösen sind nicht nachgewiesen (Biegespannung in der Öse nach EN 13906-2, 9.4 separat prüfen).");
    Ok(r)
}

pub fn torsion_report(a: &Args) -> Result<Report, String> {
    let mut r = Report::new("Zylindrische Schenkelfeder", "EN 13906-3:2014");
    let c = coil(a, &mut r)?;
    r.input("E-Modul E", c.e, "MPa");
    let rmt = c.d.powi(4) * c.e / (3667.0 * c.dm * c.n);
    r.out("rate", "Federmoment je Grad RMT", rmt, "N*mm/deg", "RMT = d⁴E/(3667·D·n)");
    let w = c.dm / c.d;
    let q = (w + 0.07) / (w - 0.75);
    r.out("q", "Spannungsbeiwert q", q, "1", "q = (w + 0,07)/(w − 0,75)");
    if let Some(mt) = a.q("moment", "N*mm")? {
        r.input("Moment M", mt, "N*mm");
        r.out("angle", "Drehwinkel α", mt / rmt, "deg", "α = M/RMT");
        let sigma = 32.0 * mt / (PI * c.d.powi(3));
        r.out("sigma", "Biegespannung σ", sigma, "MPa", "σ = 32 M/(π d³)");
        r.out("sigma_q", "Korrigierte Spannung σq", q * sigma, "MPa", "σq = q·σ");
    }
    r.assume("Schenkelbiegung vernachlässigt (kurze Schenkel); Reibung am Dorn nicht berücksichtigt.");
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rate_reference() {
        // d 2, D 20, n 10, G 81500: R = 81500·16/(8·8000·10) = 2.0375 N/mm
        assert!((rate(81_500.0, 2.0, 20.0, 10.0) - 2.0375).abs() < 1e-12);
        // k(w = 10) = 10.5/9.25
        assert!((k_factor(10.0) - 1.135135135).abs() < 1e-8);
    }
}
