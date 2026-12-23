//! Stresses and twist of solid or hollow round shafts under bending and torsion (elementary
//! beam theory; von Mises equivalent stress).

use super::{positive, Args, Report};
use std::f64::consts::PI;

pub fn report(a: &Args) -> Result<Report, String> {
    let d = positive("Außendurchmesser d", a.req("d", "mm")?)?;
    let di = a.or("di", "mm", 0.0)?;
    if di < 0.0 || di >= d {
        return Err("Der Innendurchmesser muss zwischen 0 und d liegen.".into());
    }
    let t = a.or("torque", "N*mm", 0.0)?;
    let mb = a.or("moment", "N*mm", 0.0)?;
    let l = a.q("length", "mm")?;
    let g = a.q("g", "MPa")?;
    let mut r = Report::new("Welle: Biegung und Torsion", "Elementare Balkentheorie, Gestaltänderungsenergiehypothese");
    r.input("Außendurchmesser d", d, "mm");
    r.input("Innendurchmesser di", di, "mm");
    r.input("Torsionsmoment T", t, "N*mm");
    r.input("Biegemoment Mb", mb, "N*mm");
    let ip = PI * (d.powi(4) - di.powi(4)) / 32.0;
    let wt = 2.0 * ip / d;
    let wb = ip / d;
    r.out("ip", "Polares Flächenträgheitsmoment Ip", ip, "mm4", "Ip = π(d⁴ − di⁴)/32");
    r.out("wt", "Torsionswiderstandsmoment Wt", wt, "mm3", "Wt = 2 Ip/d");
    r.out("wb", "Biegewiderstandsmoment Wb", wb, "mm3", "Wb = Ip/d");
    let tau = t / wt;
    let sigma = mb / wb;
    r.out("tau", "Torsionsspannung τ", tau, "MPa", "τ = T/Wt");
    r.out("sigma", "Biegespannung σb", sigma, "MPa", "σb = Mb/Wb");
    r.out("sigma_v", "Vergleichsspannung σv", (sigma * sigma + 3.0 * tau * tau).sqrt(), "MPa", "σv = √(σb² + 3τ²)");
    if let (Some(l), Some(g)) = (l, g) {
        r.input("Länge L", l, "mm");
        r.input("Schubmodul G", g, "MPa");
        r.out("twist", "Verdrehwinkel φ", (t * l / (g * ip)).to_degrees(), "deg", "φ = T·L/(G·Ip)");
    }
    if let Some(allow) = a.q("allowable", "MPa")? {
        r.input("Zulässige Spannung", allow, "MPa");
        let sv = (sigma * sigma + 3.0 * tau * tau).sqrt();
        if sv > 0.0 {
            r.out("safety", "Sicherheit S", allow / sv, "1", "S = σzul/σv");
        }
        // smallest solid diameter for the same loads
        let me = (mb * mb + 0.75 * t * t).sqrt();
        r.out("d_min", "Mindestdurchmesser (Vollwelle)", (32.0 * me / (PI * allow)).cbrt(), "mm", "d = ∛(32·√(Mb² + 0,75 T²)/(π σzul))");
    }
    r.assume("Statische Last, ohne Kerbwirkung (Absätze, Nuten) und ohne Dauerfestigkeitsnachweis (DIN 743).");
    Ok(r)
}
