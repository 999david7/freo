//! Sheet metal bend calculations: bend allowance, outside setback, bend deduction and the
//! K-factor from a measured allowance.

use super::{positive, Args, Report};

pub fn report(a: &Args) -> Result<Report, String> {
    let t = positive("Blechdicke t", a.req("t", "mm")?)?;
    let ri = a.req("r", "mm")?;
    if ri < 0.0 {
        return Err("Der Innenradius darf nicht negativ sein.".into());
    }
    let ang = a.req("angle", "deg")?;
    if !(0.0 < ang && ang < 180.0) {
        return Err("Der Biegewinkel (Ablenkung) liegt zwischen 0° und 180°.".into());
    }
    let mut r = Report::new("Blech: Biegezugabe und Biegeabzug", "Neutrale Faser bei K·t vom Innenradius (DIN 6935 Ansatz mit K-Faktor)");
    r.input("Blechdicke t", t, "mm");
    r.input("Innenradius r", ri, "mm");
    r.input("Biegewinkel θ", ang, "deg");
    let th = ang.to_radians();
    let ossb = (th / 2.0).tan() * (ri + t);
    let k = match (a.q("k", "1")?, a.q("ba_measured", "mm")?) {
        (_, Some(ba)) => {
            let k = (ba / th - ri) / t;
            r.input("Gemessene Biegezugabe", ba, "mm");
            r.out("k", "K-Faktor (aus Messung)", k, "1", "K = (BA/θ − r)/t");
            k
        }
        (Some(k), None) => {
            r.input("K-Faktor", k, "1");
            k
        }
        (None, None) => {
            // DIN 6935: k = 0.65 + 0.5·log10(r/t) for r/t < 5, then 1 (k here is the DIN
            // correction factor, K = k/2)
            let ratio = ri / t;
            let kdin = if ratio < 5.0 { (0.65 + 0.5 * ratio.max(1e-6).log10()).clamp(0.0, 1.0) } else { 1.0 };
            r.est("k", "K-Faktor (DIN 6935)", kdin / 2.0, "1", "K = (0,65 + 0,5·lg(r/t))/2 für r/t < 5, sonst 0,5");
            r.assume("K-Faktor nach DIN 6935 aus r/t; für genaue Abwicklungen einen gemessenen Wert verwenden.");
            kdin / 2.0
        }
    };
    if !(0.0..=1.0).contains(&k) {
        return Err(format!("K-Faktor {k:.3} liegt außerhalb 0 … 1."));
    }
    let ba = crate::model::sheet::bend_allowance(ang, ri, k, t);
    r.out("ba", "Biegezugabe BA", ba, "mm", "BA = θ(r + K·t)");
    r.out("ossb", "Äußerer Rückversatz OSSB", ossb, "mm", "OSSB = tan(θ/2)(r + t)");
    r.out("bd", "Biegeabzug BD", 2.0 * ossb - ba, "mm", "BD = 2·OSSB − BA");
    if let Some(min) = a.q("min_ratio", "1")? {
        r.input("Mindest-Biegeradius r/t (Werkstoff)", min, "1");
        if ri / t < min {
            r.warn(format!("r/t = {:.2} unterschreitet den Mindestwert {min} des Werkstoffs: Rissgefahr.", ri / t));
        }
    }
    if let (Some(l1), Some(l2)) = (a.q("leg1", "mm")?, a.q("leg2", "mm")?) {
        r.input("Schenkel 1 (außen)", l1, "mm");
        r.input("Schenkel 2 (außen)", l2, "mm");
        r.out("flat", "Gestreckte Länge", l1 + l2 - (2.0 * ossb - ba), "mm", "L = l1 + l2 − BD");
    }
    Ok(r)
}
