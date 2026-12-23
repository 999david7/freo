//! Preload and tightening torque of metric bolts after VDI 2230 Part 1 (2015), with the
//! thread geometry of ISO 724 and the property classes of ISO 898-1.

use super::{positive, Args, Report};
use std::f64::consts::PI;

/// Minimum 0.2 % proof stress (or lower yield strength) Rp0.2min, N/mm², ISO 898-1:2013 Table 3.
pub fn proof_stress(class: &str, d: f64) -> Option<f64> {
    Some(match class {
        "4.6" => 240.0,
        "4.8" => 340.0,
        "5.6" => 300.0,
        "5.8" => 420.0,
        "6.8" => 480.0,
        "8.8" => {
            if d <= 16.0 {
                640.0
            } else {
                660.0
            }
        }
        "9.8" => 720.0,
        "10.9" => 940.0,
        "12.9" => 1100.0,
        _ => return None,
    })
}

/// Pitch diameter d2 and minor diameter d3 of an ISO metric external thread (ISO 724).
pub fn diameters(d: f64, p: f64) -> (f64, f64) {
    (d - 0.649519 * p, d - 1.226869 * p)
}

/// Tensile stress area As = π/4·((d2 + d3)/2)²
pub fn stress_area(d: f64, p: f64) -> f64 {
    let (d2, d3) = diameters(d, p);
    PI / 4.0 * ((d2 + d3) / 2.0).powi(2)
}

pub fn report(a: &Args) -> Result<Report, String> {
    let d = positive("Nenndurchmesser d", a.req("d", "mm")?)?;
    let p = match a.q("pitch", "mm")? {
        Some(p) => positive("Steigung P", p)?,
        None => crate::model::threads::ISO.iter().find(|s| (s.major - d).abs() < 1e-9).map(|s| s.pitch).ok_or("Steigung P angeben (kein Regelgewinde mit diesem Durchmesser in der Tabelle).")?,
    };
    let class = a.text("class").unwrap_or("8.8");
    let rp = proof_stress(class, d).ok_or_else(|| format!("Festigkeitsklasse {class:?} unbekannt (4.6, 4.8, 5.6, 5.8, 6.8, 8.8, 9.8, 10.9, 12.9)."))?;
    let mu_g = a.or("mu_g", "1", 0.12)?;
    let mu_k = a.or("mu_k", "1", mu_g)?;
    let nu = a.or("utilization", "1", 0.9)?;
    if !(0.0..=0.4).contains(&mu_g) || !(0.0..=0.4).contains(&mu_k) {
        return Err("Reibungszahlen müssen zwischen 0 und 0,4 liegen.".into());
    }
    if !(0.1..=1.0).contains(&nu) {
        return Err("Der Ausnutzungsgrad ν muss zwischen 0,1 und 1 liegen.".into());
    }
    let mut r = Report::new("Schraubenverbindung: Montagevorspannkraft und Anziehdrehmoment", "VDI 2230 Blatt 1:2015, Gl. (R7/1) und (R7/2); ISO 898-1; ISO 724");
    r.input("Nenndurchmesser d", d, "mm");
    r.input("Steigung P", p, "mm");
    r.input("Rp0,2 min (Klasse)", rp, "MPa");
    r.input("Reibung Gewinde μG", mu_g, "1");
    r.input("Reibung Kopf μK", mu_k, "1");
    r.input("Ausnutzung ν", nu, "1");
    let (d2, d3) = diameters(d, p);
    let d0 = (d2 + d3) / 2.0;
    let a0 = stress_area(d, p);
    r.out("d2", "Flankendurchmesser d2", d2, "mm", "d2 = d − 0,649519·P");
    r.out("d3", "Kerndurchmesser d3", d3, "mm", "d3 = d − 1,226869·P");
    r.out("as", "Spannungsquerschnitt As", a0, "mm2", "As = π/4·((d2+d3)/2)²");
    let k = 1.5 * d2 / d0 * (p / (PI * d2) + 1.155 * mu_g);
    let fm = a0 * nu * rp / (1.0 + 3.0 * k * k).sqrt();
    r.out("fm", "Montagevorspannkraft FMzul", fm, "N", "FMzul = A0·ν·Rp0,2/√(1 + 3[3/2·d2/d0·(P/(π d2) + 1,155 μG)]²)");
    let (dkm, dkm_est) = match a.q("dkm", "mm")? {
        Some(v) => (v, false),
        None => {
            let dw = a.q("dw", "mm")?;
            let dh = a.q("dh", "mm")?;
            match (dw, dh) {
                (Some(dw), Some(dh)) => ((dw + dh) / 2.0, false),
                _ => {
                    let clear = crate::model::threads::ISO.iter().find(|s| (s.major - d).abs() < 1e-9).map_or(1.1 * d, |s| s.clear[1]);
                    let dw = dw.unwrap_or(1.6 * d);
                    (((dw + dh.unwrap_or(clear)) / 2.0), true)
                }
            }
        }
    };
    r.input("Reibdurchmesser Kopf DKm", dkm, "mm");
    if dkm_est {
        r.assume("DKm aus Auflagedurchmesser ≈ 1,6·d (Sechskant) und mittlerem Durchgangsloch ISO 273 geschätzt; dw und dh angeben für einen Nachweis.");
    }
    let ma = fm * (0.16 * p + 0.58 * d2 * mu_g + dkm / 2.0 * mu_k);
    let label = "Anziehdrehmoment MA";
    let f = "MA = FM(0,16 P + 0,58 d2 μG + DKm/2 μK)";
    if dkm_est {
        r.est("ma", label, ma, "N*mm", f);
    } else {
        r.out("ma", label, ma, "N*mm", f);
    }
    r.out("sigma_m", "Montage-Zugspannung σM", fm / a0, "MPa", "σM = FM/As");
    if let Some(fa) = a.q("axial_load", "N")? {
        r.input("Axiale Betriebskraft FA", fa, "N");
        if fa >= fm {
            r.warn("Die Betriebskraft übersteigt die Vorspannkraft: die Trennfuge klafft.");
        }
    }
    r.assume("Gewinde ohne Schaftverjüngung (d0 = (d2+d3)/2), ohne Setzbeträge und Anziehfaktor αA; Betriebsnachweis nach VDI 2230 R8 … R13 separat.");
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn m10_stress_area() {
        // ISO 898-1 Table 4: As,nom(M10) = 58.0 mm²
        assert!((stress_area(10.0, 1.5) - 58.0).abs() < 0.05);
        assert!((stress_area(8.0, 1.25) - 36.6).abs() < 0.05);
    }
}
