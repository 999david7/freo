//! Involute spur gears (ISO 21771 / DIN 3960 geometry, ISO 53 basic rack: addendum 1·m,
//! dedendum 1.25·m), internal gears, racks and planetary sets.

use super::{positive, Args, Report};
use crate::kernel::math::V2;
use std::f64::consts::{PI, TAU};

/// involute function inv(α) = tan α − α
pub fn inv(a: f64) -> f64 {
    a.tan() - a
}

/// α with inv(α) = v (Newton; v ≥ 0)
pub fn inv_inverse(v: f64) -> f64 {
    let mut a = (3.0 * v).cbrt().min(1.5);
    for _ in 0..60 {
        let f = inv(a) - v;
        let d = a.tan().powi(2);
        if d <= 0.0 {
            break;
        }
        let step = f / d;
        a -= step;
        if step.abs() < 1e-15 {
            break;
        }
    }
    a
}

/// Basic geometry of one external cylindrical gear in its transverse section (a spur gear,
/// or a helical gear with helix angle β: transverse module mt = mn/cos β).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spur {
    /// transverse module, mm
    pub m: f64,
    pub z: u32,
    /// transverse pressure angle, rad
    pub alpha: f64,
    /// profile shift coefficient (normal section)
    pub x: f64,
    /// tip clearance coefficient c* (0.25 for ISO 53)
    pub c: f64,
    /// normal module (= m for spur gears)
    pub mn: f64,
    /// normal pressure angle, rad
    pub alpha_n: f64,
    /// backlash share of this gear: transverse circular tooth thickness taken off on the
    /// reference circle, mm (a pair has circumferential backlash jt = js1 + js2)
    pub js: f64,
}

impl Spur {
    pub fn new(m: f64, z: u32, alpha_deg: f64, x: f64) -> Result<Spur, String> {
        Spur::helical(m, z, alpha_deg, 0.0, x)
    }

    /// Helical gear from the normal module, normal pressure angle and helix angle β (degrees).
    pub fn helical(mn: f64, z: u32, alpha_n_deg: f64, beta_deg: f64, x: f64) -> Result<Spur, String> {
        positive("Modul", mn)?;
        if z < 3 {
            return Err("Mindestens 3 Zähne.".into());
        }
        if !(10.0..=35.0).contains(&alpha_n_deg) {
            return Err("Der Eingriffswinkel muss zwischen 10° und 35° liegen.".into());
        }
        if !(-1.5..=1.5).contains(&x) {
            return Err("Die Profilverschiebung muss zwischen −1,5 und 1,5 liegen.".into());
        }
        if !(0.0..=45.0).contains(&beta_deg.abs()) {
            return Err("Der Schrägungswinkel muss zwischen 0° und 45° liegen.".into());
        }
        let cb = beta_deg.to_radians().cos();
        let an = alpha_n_deg.to_radians();
        let g = Spur { m: mn / cb, z, alpha: (an.tan() / cb).atan(), x, c: 0.25, mn, alpha_n: an, js: 0.0 };
        if g.rf() <= 0.0 {
            return Err("Der Fußkreis ist nicht positiv — mehr Zähne oder positive Profilverschiebung.".into());
        }
        if g.half_angle(g.ra()) <= 0.0 {
            return Err("Die Zähne werden spitz: kleinere Profilverschiebung oder mehr Zähne.".into());
        }
        Ok(g)
    }
    /// The same gear with the tooth thickness reduced by `js` (backlash share, mm).
    pub fn with_backlash(mut self, js: f64) -> Result<Spur, String> {
        if !(0.0..=0.25 * self.m).contains(&js) {
            return Err(format!("Das Flankenspiel muss zwischen 0 und m/4 = {:.3} mm liegen.", 0.25 * self.m));
        }
        self.js = js;
        if self.half_angle(self.ra()) <= 0.0 {
            return Err("Mit diesem Flankenspiel werden die Zähne spitz.".into());
        }
        Ok(self)
    }
    /// cos β of the helix angle
    pub fn cos_beta(&self) -> f64 {
        self.mn / self.m
    }
    pub fn r(&self) -> f64 {
        self.m * self.z as f64 / 2.0
    }
    pub fn rb(&self) -> f64 {
        self.r() * self.alpha.cos()
    }
    pub fn ra(&self) -> f64 {
        self.r() + self.mn * (1.0 + self.x)
    }
    pub fn rf(&self) -> f64 {
        self.r() - self.mn * (1.0 + self.c - self.x)
    }
    /// transverse circular tooth thickness on the reference circle
    pub fn s(&self) -> f64 {
        self.m * PI / 2.0 + 2.0 * self.x * self.mn * self.alpha_n.tan() - self.js
    }
    /// section turn (degrees) over the face width b: 360°·b·tan β/(π d)
    pub fn twist_per_width(&self) -> f64 {
        let cb = self.cos_beta().min(1.0);
        let tb = (1.0 - cb * cb).sqrt() / cb;
        360.0 * tb / (PI * 2.0 * self.r())
    }
    /// half the angular tooth thickness at radius ρ ≥ rb
    pub fn half_angle(&self, rho: f64) -> f64 {
        let a = (self.rb() / rho.max(self.rb())).clamp(-1.0, 1.0).acos();
        self.s() / (2.0 * self.r()) + inv(self.alpha) - inv(a)
    }
    /// smallest profile shift without undercut (ha* = 1)
    pub fn x_min(&self) -> f64 {
        // virtual number of teeth zn = z/cos³β
        1.0 - self.z as f64 / self.cos_beta().powi(3) * self.alpha_n.sin().powi(2) / 2.0
    }
    /// tooth thickness on the tip circle
    pub fn sa(&self) -> f64 {
        2.0 * self.ra() * self.half_angle(self.ra())
    }

    /// Closed outline of the gear in the XY plane (counter-clockwise), with `n` points per
    /// involute flank. Below the base circle the flank continues radially to the root circle
    /// (no trochoidal fillet).
    pub fn outline(&self, n: usize) -> Vec<V2> {
        let n = n.max(3);
        let (ra, rb, rf) = (self.ra(), self.rb(), self.rf());
        let rstart = rb.max(rf);
        let pitch = TAU / self.z as f64;
        let mut pts = Vec::new();
        let polar = |r: f64, a: f64| V2::new(r * a.cos(), r * a.sin());
        for k in 0..self.z {
            let c = k as f64 * pitch;
            // rising flank (right side of the tooth seen from outside, angle c − θ)
            if rf < rb {
                pts.push(polar(rf, c - self.half_angle(rb)));
            }
            for i in 0..=n {
                let rho = rstart + (ra - rstart) * i as f64 / n as f64;
                pts.push(polar(rho, c - self.half_angle(rho)));
            }
            // tip land
            let ta = self.half_angle(ra);
            for i in 1..3 {
                pts.push(polar(ra, c - ta + 2.0 * ta * i as f64 / 3.0));
            }
            for i in (0..=n).rev() {
                let rho = rstart + (ra - rstart) * i as f64 / n as f64;
                pts.push(polar(rho, c + self.half_angle(rho)));
            }
            if rf < rb {
                pts.push(polar(rf, c + self.half_angle(rb)));
            }
            // root land to the next tooth
            let a0 = c + self.half_angle(rstart);
            let a1 = c + pitch - self.half_angle(rstart);
            for i in 1..4 {
                pts.push(polar(rf, a0 + (a1 - a0) * i as f64 / 4.0));
            }
        }
        pts
    }
}

/// Internal (ring) gear with an ISO 53 profile, without profile shift.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Internal {
    pub m: f64,
    pub z: u32,
    pub alpha: f64,
    /// backlash share: tooth space widened on the reference circle, mm
    pub js: f64,
}

impl Internal {
    pub fn new(m: f64, z: u32, alpha_deg: f64) -> Result<Internal, String> {
        positive("Modul", m)?;
        if z < 12 {
            return Err("Ein Hohlrad braucht mindestens 12 Zähne.".into());
        }
        if !(10.0..=35.0).contains(&alpha_deg) {
            return Err("Der Eingriffswinkel muss zwischen 10° und 35° liegen.".into());
        }
        Ok(Internal { m, z, alpha: alpha_deg.to_radians(), js: 0.0 })
    }
    pub fn with_backlash(mut self, js: f64) -> Result<Internal, String> {
        if !(0.0..=0.25 * self.m).contains(&js) {
            return Err(format!("Das Flankenspiel muss zwischen 0 und m/4 = {:.3} mm liegen.", 0.25 * self.m));
        }
        self.js = js;
        Ok(self)
    }
    pub fn r(&self) -> f64 {
        self.m * self.z as f64 / 2.0
    }
    pub fn rb(&self) -> f64 {
        self.r() * self.alpha.cos()
    }
    /// tip circle (inside)
    pub fn ra(&self) -> f64 {
        self.r() - self.m
    }
    /// root circle (outside)
    pub fn rf(&self) -> f64 {
        self.r() + 1.25 * self.m
    }
    /// half the angular width of a tooth space at radius ρ (a space has the shape of an
    /// external tooth with thickness π·m/2 on the reference circle)
    pub fn half_space(&self, rho: f64) -> f64 {
        let a = (self.rb() / rho.max(self.rb())).clamp(-1.0, 1.0).acos();
        PI / (2.0 * self.z as f64) + self.js / (2.0 * self.r()) + inv(self.alpha) - inv(a)
    }
    /// Closed outline of the tooth contour (the boundary between material and the bore).
    pub fn outline(&self, n: usize) -> Vec<V2> {
        let n = n.max(3);
        let (ra, rb, rf) = (self.ra(), self.rb(), self.rf());
        let rstart = rb.max(ra);
        let pitch = TAU / self.z as f64;
        let polar = |r: f64, a: f64| V2::new(r * a.cos(), r * a.sin());
        let mut pts = Vec::new();
        for k in 0..self.z {
            let c = k as f64 * pitch;
            if ra < rb {
                pts.push(polar(ra, c - self.half_space(rb)));
            }
            for i in 0..=n {
                let rho = rstart + (rf - rstart) * i as f64 / n as f64;
                pts.push(polar(rho, c - self.half_space(rho)));
            }
            let t = self.half_space(rf);
            for i in 1..3 {
                pts.push(polar(rf, c - t + 2.0 * t * i as f64 / 3.0));
            }
            for i in (0..=n).rev() {
                let rho = rstart + (rf - rstart) * i as f64 / n as f64;
                pts.push(polar(rho, c + self.half_space(rho)));
            }
            if ra < rb {
                pts.push(polar(ra, c + self.half_space(rb)));
            }
            let a0 = c + self.half_space(rstart);
            let a1 = c + pitch - self.half_space(rstart);
            for i in 1..4 {
                pts.push(polar(ra, a0 + (a1 - a0) * i as f64 / 4.0));
            }
        }
        pts
    }
}

/// Outline of a straight rack (ISO 53 profile) with `teeth` teeth, pitch line on y = 0, the
/// back at y = −(1.25·m + back), the first tooth centred on x = 0.
pub fn rack_outline(m: f64, alpha_deg: f64, teeth: u32, back: f64) -> Result<Vec<V2>, String> {
    positive("Modul", m)?;
    positive("Rückenhöhe", back)?;
    if teeth == 0 {
        return Err("Mindestens ein Zahn.".into());
    }
    let t = alpha_deg.to_radians().tan();
    let p = PI * m;
    let (ha, hf) = (m, 1.25 * m);
    let half_tip = p / 4.0 - ha * t;
    if half_tip <= 0.0 {
        return Err("Der Eingriffswinkel ist für diese Zahnform zu groß.".into());
    }
    let mut pts = vec![V2::new(-p / 2.0, -hf - back)];
    for k in 0..teeth {
        let c = k as f64 * p;
        pts.push(V2::new(c - p / 2.0, -hf));
        pts.push(V2::new(c - p / 4.0 - hf * t, -hf));
        pts.push(V2::new(c - half_tip, ha));
        pts.push(V2::new(c + half_tip, ha));
        pts.push(V2::new(c + p / 4.0 + hf * t, -hf));
    }
    let end = (teeth as f64 - 0.5) * p;
    pts.push(V2::new(end, -hf));
    pts.push(V2::new(end, -hf - back));
    Ok(pts)
}

/// Working pressure angle and centre distance of a shifted external pair.
pub fn working(g1: &Spur, g2: &Spur) -> (f64, f64) {
    let zs = (g1.z + g2.z) as f64;
    let iw = inv(g1.alpha) + 2.0 * (g1.x + g2.x) * g1.alpha_n.tan() / zs;
    let aw = inv_inverse(iw);
    let a = g1.m * zs / 2.0;
    (aw, a * g1.alpha.cos() / aw.cos())
}

/// Transverse contact ratio εα of an external pair at its working centre distance.
pub fn contact_ratio(g1: &Spur, g2: &Spur) -> f64 {
    let (aw, a) = working(g1, g2);
    let l1 = (g1.ra().powi(2) - g1.rb().powi(2)).sqrt();
    let l2 = (g2.ra().powi(2) - g2.rb().powi(2)).sqrt();
    (l1 + l2 - a * aw.sin()) / (PI * g1.m * g1.alpha.cos())
}

pub fn pair_report(a: &Args) -> Result<Report, String> {
    let m = a.req("module", "mm")?;
    let z1 = a.req_int("z1")?;
    let z2 = a.req_int("z2")?;
    if z1 <= 0 || z2 <= 0 {
        return Err("Zähnezahlen müssen positiv sein.".into());
    }
    let alpha = a.or("alpha", "deg", 20.0)?;
    let beta = a.or("beta", "deg", 0.0)?;
    let x1 = a.or("x1", "1", 0.0)?;
    let x2 = a.or("x2", "1", 0.0)?;
    let b = a.q("width", "mm")?;
    let g1 = Spur::helical(m, z1 as u32, alpha, beta, x1)?;
    let g2 = Spur::helical(m, z2 as u32, alpha, -beta, x2)?;
    let mut r = Report::new(if beta == 0.0 { "Stirnradpaar, Geradverzahnung" } else { "Stirnradpaar, Schrägverzahnung" }, "ISO 21771 / DIN 3960, Bezugsprofil ISO 53 (ha* = 1, c* = 0,25)");
    r.input("Normalmodul mn", m, "mm");
    r.input("Schrägungswinkel β", beta, "deg");
    r.input("Zähnezahl z1", z1 as f64, "1");
    r.input("Zähnezahl z2", z2 as f64, "1");
    r.input("Eingriffswinkel α", alpha, "deg");
    r.input("Profilverschiebung x1", x1, "1");
    r.input("Profilverschiebung x2", x2, "1");
    let (aw, a_w) = working(&g1, &g2);
    r.out("ratio", "Übersetzung i", z2 as f64 / z1 as f64, "1", "i = z2/z1");
    for (g, d, db, da, df, s) in [(&g1, "d1", "db1", "da1", "df1", "s1"), (&g2, "d2", "db2", "da2", "df2", "s2")] {
        r.out(d, d, 2.0 * g.r(), "mm", "d = mt·z, mt = mn/cos β");
        r.out(db, db, 2.0 * g.rb(), "mm", "db = d·cos αt");
        r.out(da, da, 2.0 * g.ra(), "mm", "da = d + 2mn(1 + x)");
        r.out(df, df, 2.0 * g.rf(), "mm", "df = d − 2mn(1,25 − x)");
        r.out(s, s, g.s(), "mm", "st = mt·π/2 + 2x·mn·tan αn");
    }
    if beta != 0.0 {
        r.out("mt", "Stirnmodul mt", g1.m, "mm", "mt = mn/cos β");
        r.out("alpha_t", "Stirneingriffswinkel αt", g1.alpha.to_degrees(), "deg", "tan αt = tan αn/cos β");
    }
    r.out("p", "Stirnteilung pt", PI * g1.m, "mm", "pt = π·mt");
    r.out("pb", "Grundkreisteilung pbt", PI * g1.m * g1.alpha.cos(), "mm", "pbt = pt·cos αt");
    r.out("a", "Null-Achsabstand a", g1.m * (z1 + z2) as f64 / 2.0, "mm", "a = mt(z1 + z2)/2");
    r.out("aw", "Betriebsachsabstand aw", a_w, "mm", "aw = a·cos αt / cos αwt");
    r.out("alpha_w", "Betriebseingriffswinkel αwt", aw.to_degrees(), "deg", "inv αwt = inv αt + 2 tan αn (x1+x2)/(z1+z2)");
    let eps = contact_ratio(&g1, &g2);
    r.out("eps_alpha", "Profilüberdeckung εα", eps, "1", "εα = (√(ra1²−rb1²) + √(ra2²−rb2²) − aw sin αwt)/(π mt cos αt)");
    if let Some(b) = b {
        r.input("Zahnbreite b", b, "mm");
        if beta != 0.0 {
            let eb = b * beta.to_radians().sin().abs() / (PI * m);
            r.out("eps_beta", "Sprungüberdeckung εβ", eb, "1", "εβ = b·sin β/(π mn)");
            r.out("eps_gamma", "Gesamtüberdeckung εγ", eps + eb, "1", "εγ = εα + εβ");
        }
    }
    if (x1 + x2).abs() > 1e-12 {
        r.assume("Die Kopfkreise sind nicht um eine Kopfkürzung korrigiert; bei x1+x2 ≠ 0 das Kopfspiel prüfen.");
    }
    r.assume("Zahnfuß unterhalb des Grundkreises radial, ohne Trochoiden-Ausrundung.");
    for (g, n) in [(&g1, "Rad 1"), (&g2, "Rad 2")] {
        if g.x < g.x_min() - 1e-9 {
            r.warn(format!("{n}: Unterschnitt (x = {:.3} < xmin = {:.3}).", g.x, g.x_min()));
        }
        if g.sa() < 0.2 * m {
            r.warn(format!("{n}: Zahnkopfdicke {:.3} mm < 0,2·m.", g.sa()));
        }
    }
    if eps < 1.1 {
        r.warn(format!("Profilüberdeckung {eps:.3} < 1,1: kein ruhiger Lauf."));
    }
    Ok(r)
}

/// Lewis bending stress σ = Ft/(b·m·Y) with the Lewis form factor Y of a 20° full-depth tooth
/// (tabulated, interpolated). An estimate: no dynamic, load-distribution or stress-concentration
/// factors (ISO 6336 is the rating standard).
pub fn lewis_report(a: &Args) -> Result<Report, String> {
    let m = a.req("module", "mm")?;
    let z = a.req_int("z")?;
    let b = positive("Zahnbreite", a.req("width", "mm")?)?;
    let t = positive("Drehmoment", a.req("torque", "N*mm")?)?;
    if z < 12 {
        return Err("Lewis-Faktoren sind ab 12 Zähnen tabelliert.".into());
    }
    let d = m * z as f64;
    let ft = 2.0 * t / d;
    // Lewis form factor Y for 20° full depth (Shigley, Table 14-2)
    const Y: &[(f64, f64)] = &[(12.0, 0.245), (13.0, 0.261), (14.0, 0.277), (15.0, 0.290), (16.0, 0.296), (17.0, 0.303), (18.0, 0.309), (19.0, 0.314), (20.0, 0.322), (21.0, 0.328), (22.0, 0.331), (24.0, 0.337), (26.0, 0.346), (28.0, 0.353), (30.0, 0.359), (34.0, 0.371), (38.0, 0.384), (43.0, 0.397), (50.0, 0.409), (60.0, 0.422), (75.0, 0.435), (100.0, 0.447), (150.0, 0.460), (300.0, 0.472), (400.0, 0.480)];
    let zf = (z as f64).min(400.0);
    let k = Y.iter().position(|p| p.0 >= zf).unwrap_or(Y.len() - 1).max(1);
    let (p0, p1) = (Y[k - 1], Y[k]);
    let y = p0.1 + (p1.1 - p0.1) * (zf - p0.0) / (p1.0 - p0.0);
    let mut r = Report::new("Zahnfußspannung nach Lewis", "Lewis-Gleichung, Formfaktor Y für 20°-Normalverzahnung (Shigley, Tab. 14-2)");
    r.input("Modul m", m, "mm");
    r.input("Zähnezahl z", z as f64, "1");
    r.input("Zahnbreite b", b, "mm");
    r.input("Drehmoment T", t, "N*mm");
    r.out("ft", "Umfangskraft Ft", ft, "N", "Ft = 2T/d");
    r.out("y", "Lewis-Formfaktor Y", y, "1", "Tabelle, linear interpoliert");
    r.est("sigma", "Biegespannung σ", ft / (b * m * y), "MPa", "σ = Ft/(b·m·Y)");
    r.assume("Ohne Dynamik-, Breiten- und Kerbfaktoren: nur zur Vorauslegung, Nachweis nach ISO 6336.");
    Ok(r)
}

pub fn planetary_report(a: &Args) -> Result<Report, String> {
    let zs = a.req_int("zs")?;
    let zp = a.req_int("zp")?;
    let n = a.or("planets", "1", 3.0)? as i64;
    let m = a.or("module", "mm", 1.0)?;
    if zs < 6 || zp < 6 {
        return Err("Sonne und Planeten brauchen mindestens 6 Zähne.".into());
    }
    if n < 1 {
        return Err("Mindestens ein Planet.".into());
    }
    let zr = a.int("zr")?.unwrap_or(zs + 2 * zp);
    let mut r = Report::new("Planetengetriebe (Hohlrad fest, Sonne treibt, Steg abtrieb)", "Willis-Gleichung; Zähnezahlbedingungen für Nullräder");
    r.input("Zähne Sonne zs", zs as f64, "1");
    r.input("Zähne Planet zp", zp as f64, "1");
    r.input("Zähne Hohlrad zr", zr as f64, "1");
    r.input("Anzahl Planeten", n as f64, "1");
    r.input("Modul m", m, "mm");
    if zr != zs + 2 * zp {
        return Err(format!("Koaxialbedingung verletzt: zr muss zs + 2·zp = {} sein (Nullräder).", zs + 2 * zp));
    }
    r.out("ratio", "Übersetzung i (Sonne → Steg)", 1.0 + zr as f64 / zs as f64, "1", "i = 1 + zr/zs");
    r.out("ratio_ring_out", "Übersetzung i (Steg fest, Sonne → Hohlrad)", -(zr as f64) / zs as f64, "1", "i = −zr/zs");
    r.out("center", "Achsabstand Sonne–Planet", m * (zs + zp) as f64 / 2.0, "mm", "a = m(zs + zp)/2");
    if (zs + zr) % n != 0 {
        r.warn(format!("Montagebedingung: (zs + zr)/N = {}/{} ist nicht ganzzahlig, die Planeten lassen sich nicht gleichmäßig verteilen.", zs + zr, n));
    }
    // neighbour condition: tip circles of adjacent planets must not touch
    let gap = (zs + zp) as f64 * (PI / n as f64).sin() - (zp as f64 + 2.0);
    r.out("neighbour_gap", "Kopfspiel benachbarter Planeten", gap * m, "mm", "(zs+zp)·m·sin(π/N) − (zp+2)·m");
    if gap <= 0.0 {
        r.warn("Nachbarbedingung verletzt: die Planeten kollidieren.");
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn involute_inverse_roundtrip() {
        for deg in [5.0f64, 14.5, 20.0, 25.0, 35.0, 50.0] {
            let a = deg.to_radians();
            assert!((inv_inverse(inv(a)) - a).abs() < 1e-12, "{deg}");
        }
        // inv 20° = 0.014904383867336
        assert!((inv(20f64.to_radians()) - 0.014904383867336).abs() < 1e-14);
    }
    #[test]
    fn contact_ratio_reference() {
        // m 2, z 20/40, α 20°: (√(22² − 18.79385²) + √(42² − 37.58770²) − 60 sin 20°)/(2π cos 20°)
        // = (11.43640 + 18.73937 − 20.52121)/5.90426 = 1.63519
        let g1 = Spur::new(2.0, 20, 20.0, 0.0).unwrap();
        let g2 = Spur::new(2.0, 40, 20.0, 0.0).unwrap();
        assert!((contact_ratio(&g1, &g2) - 1.63519).abs() < 2e-5, "{}", contact_ratio(&g1, &g2));
        let (aw, a) = working(&g1, &g2);
        assert!((aw.to_degrees() - 20.0).abs() < 1e-9 && (a - 60.0).abs() < 1e-9);
    }
    #[test]
    fn shifted_pair_centre_distance() {
        // z 12/30, x 0.5/0, m 1, α 20°: inv αw = 0.0149044 + 2·0.36397·0.5/42 = 0.0235704;
        // inv 23.0° = 0.023049, inv 23.2° = 0.023755 → αw ≈ 23.15°
        let g1 = Spur::new(1.0, 12, 20.0, 0.5).unwrap();
        let g2 = Spur::new(1.0, 30, 20.0, 0.0).unwrap();
        let (aw, a) = working(&g1, &g2);
        let expect = 21.0 * 20f64.to_radians().cos() / aw.cos();
        assert!((a - expect).abs() < 1e-12);
        assert!(aw.to_degrees() > 23.1 && aw.to_degrees() < 23.2, "{}", aw.to_degrees());
    }
    #[test]
    fn outline_has_true_involute_points() {
        let g = Spur::new(2.0, 24, 20.0, 0.0).unwrap();
        let pts = g.outline(8);
        let rmax = pts.iter().map(|p| p.length()).fold(0.0, f64::max);
        let rmin = pts.iter().map(|p| p.length()).fold(f64::INFINITY, f64::min);
        assert!((rmax - g.ra()).abs() < 1e-9 && (rmin - g.rf()).abs() < 1e-9);
        // tooth thickness on the reference circle = π m / 2
        assert!((2.0 * g.r() * g.half_angle(g.r()) - PI).abs() < 1e-12);
    }
}
