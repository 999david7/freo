//! Roller chain sprockets with the ISO 606 tooth form.
//!
//! Chain pitch p and roller diameter d1 come from the chain manufacturer's catalogue (no chain
//! size table is built in). The tooth gap is built from the ISO 606 profile limits:
//!
//! ```text
//! pitch circle        d   = p / sin(180°/z)
//! roller seating      ri  = 0.505·d1 … 0.505·d1 + 0.069·∛d1
//! seating angle       α   = 120° − 90°/z … 140° − 90°/z
//! tooth flank radius  re  = 0.12·d1·(z + 2) … 0.008·d1·(z² + 180)
//! tip diameter        da  = d + p·(1 − 1.6/z) − d1 … d + 1.25·p − d1
//! root diameter       df  = d − d1
//! ```
//!
//! The generated profile takes the middle of each range, so it lies inside both limits.

use super::{positive, Args, Report};
use crate::kernel::math::V2;
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sprocket {
    pub p: f64,
    pub d1: f64,
    pub z: u32,
}

/// Limits of one profile quantity (min, max).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range(pub f64, pub f64);

impl Range {
    pub fn mid(&self) -> f64 {
        (self.0 + self.1) / 2.0
    }
}

impl Sprocket {
    pub fn new(p: f64, d1: f64, z: u32) -> Result<Sprocket, String> {
        positive("Teilung p", p)?;
        positive("Rollendurchmesser d1", d1)?;
        if z < 6 {
            return Err("Kettenräder brauchen mindestens 6 Zähne.".into());
        }
        if z > 200 {
            return Err("Höchstens 200 Zähne.".into());
        }
        if d1 >= 0.85 * p {
            return Err("Der Rollendurchmesser muss deutlich kleiner als die Teilung sein (d1 < 0,85·p).".into());
        }
        let s = Sprocket { p, d1, z };
        s.outline(6)?;
        Ok(s)
    }
    pub fn d(&self) -> f64 {
        self.p / (PI / self.z as f64).sin()
    }
    pub fn df(&self) -> f64 {
        self.d() - self.d1
    }
    pub fn ri(&self) -> Range {
        Range(0.505 * self.d1, 0.505 * self.d1 + 0.069 * self.d1.cbrt())
    }
    /// seating angle, degrees
    pub fn alpha(&self) -> Range {
        let z = self.z as f64;
        Range(120.0 - 90.0 / z, 140.0 - 90.0 / z)
    }
    pub fn re(&self) -> Range {
        let z = self.z as f64;
        let (a, b) = (0.12 * self.d1 * (z + 2.0), 0.008 * self.d1 * (z * z + 180.0));
        Range(a.min(b), a.max(b))
    }
    pub fn da(&self) -> Range {
        let z = self.z as f64;
        Range(self.d() + self.p * (1.0 - 1.6 / z) - self.d1, self.d() + 1.25 * self.p - self.d1)
    }

    /// Closed outline (counter-clockwise), roller k seated at angle k·360°/z; `n` points per arc.
    pub fn outline(&self, n: usize) -> Result<Vec<V2>, String> {
        let n = n.max(3);
        let (rp, ri, al, re, ra) = (self.d() / 2.0, self.ri().mid(), self.alpha().mid().to_radians(), self.re().mid(), self.da().mid() / 2.0);
        // gap 0 in its own frame: roller centre C = (rp, 0), material outside the seat circle
        let c = V2::new(rp, 0.0);
        let h = al / 2.0;
        // upper end of the seat: direction from C rotated from −x by −h
        let u = V2::new(-h.cos(), h.sin());
        let ph = c + u * ri;
        let cf = c + u * (ri + re);
        // flank circle (cf, re) meets the tip circle (0, ra): the intersection nearer to ph
        let dd = cf.length();
        if dd > re + ra || dd < (re - ra).abs() {
            return Err("Die Zahnflanke erreicht den Kopfkreis nicht.".into());
        }
        let a = (ra * ra - re * re + dd * dd) / (2.0 * dd);
        let hh = (ra * ra - a * a).max(0.0).sqrt();
        let base = cf * (a / dd);
        let perp = V2::new(-cf.y, cf.x) / dd;
        let (t1, t2) = (base + perp * hh, base - perp * hh);
        let th = if (t1 - ph).length() < (t2 - ph).length() { t1 } else { t2 };
        if th.y <= 0.0 || th.length() < ph.length() {
            return Err("Die Zahnform ist für diese Zähnezahl nicht konstruierbar.".into());
        }
        let psi = th.y.atan2(th.x);
        let tau = TAU / self.z as f64;
        if tau - 2.0 * psi <= 1e-6 {
            return Err("Die Zähne werden spitz: Rollendurchmesser zu groß für die Teilung.".into());
        }
        // one gap from the lower tip point to the upper tip point
        let arc = |ctr: V2, r: f64, from: V2, to: V2, n: usize| -> Vec<V2> {
            let a0 = (from - ctr).y.atan2((from - ctr).x);
            let mut a1 = (to - ctr).y.atan2((to - ctr).x);
            while a1 - a0 > PI {
                a1 -= TAU;
            }
            while a0 - a1 > PI {
                a1 += TAU;
            }
            (0..=n).map(|i| ctr + V2::from_angle(a0 + (a1 - a0) * i as f64 / n as f64) * r).collect()
        };
        let mirror = |p: V2| V2::new(p.x, -p.y);
        let upper_flank = arc(cf, re, ph, th, n);
        let lower_flank: Vec<V2> = upper_flank.iter().rev().map(|p| mirror(*p)).collect();
        // seat from the lower end through the bottom to the upper end (angles about C)
        let seat: Vec<V2> = (0..=2 * n).map(|i| {
            let phi = -h + 2.0 * h * i as f64 / (2 * n) as f64;
            c + V2::new(-phi.cos(), -phi.sin()) * ri
        }).collect();
        let mut gap: Vec<V2> = lower_flank;
        gap.extend(seat.into_iter().skip(1));
        gap.extend(upper_flank.into_iter().skip(1));
        let mut out = vec![];
        for k in 0..self.z {
            let rot = V2::from_angle(k as f64 * tau);
            out.extend(gap.iter().map(|p| rot.rotate(*p)));
            // tip arc to the next gap
            let (a0, a1) = (k as f64 * tau + psi, (k + 1) as f64 * tau - psi);
            for i in 1..n {
                out.push(V2::from_angle(a0 + (a1 - a0) * i as f64 / n as f64) * ra);
            }
        }
        Ok(out)
    }
}

pub fn report(a: &Args) -> Result<Report, String> {
    let p = a.req("pitch", "mm")?;
    let d1 = a.req("roller", "mm")?;
    let z = a.req_int("z")?;
    let s = Sprocket::new(p, d1, u32::try_from(z).map_err(|_| "z muss positiv sein.".to_string())?)?;
    let mut r = Report::new("Kettenrad", "Zahnform nach ISO 606 (Grenzwerte), Kettendaten aus dem Herstellerkatalog");
    r.input("Teilung p", p, "mm");
    r.input("Rollendurchmesser d1", d1, "mm");
    r.input("Zähne z", z as f64, "1");
    r.out("d", "Teilkreis d", s.d(), "mm", "d = p/sin(180°/z)");
    r.out("df", "Fußkreis df", s.df(), "mm", "df = d − d1");
    r.out("da_min", "Kopfkreis da min", s.da().0, "mm", "da,min = d + p(1 − 1,6/z) − d1");
    r.out("da_max", "Kopfkreis da max", s.da().1, "mm", "da,max = d + 1,25p − d1");
    r.out("ri_min", "Rollenbettradius ri min", s.ri().0, "mm", "ri,min = 0,505·d1");
    r.out("ri_max", "Rollenbettradius ri max", s.ri().1, "mm", "ri,max = 0,505·d1 + 0,069·∛d1");
    r.out("alpha_min", "Rollenbettwinkel α min", s.alpha().0, "°", "α,min = 120° − 90°/z");
    r.out("alpha_max", "Rollenbettwinkel α max", s.alpha().1, "°", "α,max = 140° − 90°/z");
    r.out("re_small", "Flankenradius re (kleiner Grenzwert)", s.re().0, "mm", "min(0,12·d1(z+2), 0,008·d1(z²+180))");
    r.out("re_large", "Flankenradius re (großer Grenzwert)", s.re().1, "mm", "max(0,12·d1(z+2), 0,008·d1(z²+180))");
    r.assume("Der Generator verwendet für ri, α, re und da jeweils die Mitte der Grenzwerte.");
    r.assume("Teilung und Rollendurchmesser aus dem Katalog der verwendeten Kette übernehmen.");
    if z < 17 {
        r.warn("Weniger als 17 Zähne: Polygoneffekt erhöht Ungleichförmigkeit und Verschleiß.");
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollers_sit_in_the_seats_and_teeth_reach_the_tip_circle() {
        for z in [9u32, 17, 25, 60] {
            let s = Sprocket::new(12.7, 8.51, z).unwrap();
            let o = s.outline(16).unwrap();
            let (rmax, rmin) = o.iter().fold((0.0f64, f64::INFINITY), |(a, b), p| (a.max(p.length()), b.min(p.length())));
            assert!((2.0 * rmax - s.da().mid()).abs() < 1e-9, "z{z}: tip");
            // seat bottom at rp − ri: below the root circle df/2 = rp − d1/2 by ri − d1/2
            assert!((rmin - (s.d() / 2.0 - s.ri().mid())).abs() < 1e-9, "z{z}: seat bottom");
            // every roller centre is ri away from the nearest outline point
            for k in 0..z {
                let c = V2::from_angle(k as f64 * TAU / z as f64) * (s.d() / 2.0);
                let dmin = o.iter().map(|p| (*p - c).length()).fold(f64::INFINITY, f64::min);
                assert!((dmin - s.ri().mid()).abs() < 1e-6, "z{z} roller {k}: {dmin}");
            }
        }
        // profile limits from the formulas, 08B chain (p 12.7, d1 8.51), z 20
        let s = Sprocket::new(12.7, 8.51, 20).unwrap();
        assert!((s.d() - 81.1839).abs() < 1e-3, "{}", s.d());
        assert!((s.alpha().0 - 115.5).abs() < 1e-12 && (s.alpha().1 - 135.5).abs() < 1e-12);
        assert!(Sprocket::new(12.7, 11.5, 20).is_err());
    }
}
