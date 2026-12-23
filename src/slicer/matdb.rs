//! SolidWork Materials for printing (§8): filament material records where every value says
//! where it comes from, a local versioned database (no internet needed), import of measured
//! values, comparison, recommendations, drying profiles, spools and batch tracking.
//!
//! Built-in generic records hold **estimates**: typical ranges of public technical data
//! sheets for the polymer family, not a specific product. A manufacturer value or a measured
//! value (imported) always wins over an estimate. Printed parts are anisotropic: the
//! `z_factor` is the estimated fraction of in-plane strength across layers and is marked as
//! an estimate unless measured.

use super::config::Material;
use serde::{Deserialize, Serialize};

pub const DB_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Provenance {
    /// typical value of the polymer family (generic)
    Estimated,
    /// from a manufacturer's data sheet (document name / version)
    Manufacturer(String),
    /// measured by the user (date, method)
    Measured(String),
}

impl Provenance {
    pub fn label(&self) -> String {
        match self {
            Provenance::Estimated => "geschätzt".into(),
            Provenance::Manufacturer(s) => format!("Hersteller ({})", s),
            Provenance::Measured(s) => format!("gemessen ({})", s),
        }
    }
    fn rank(&self) -> u8 {
        match self {
            Provenance::Estimated => 0,
            Provenance::Manufacturer(_) => 1,
            Provenance::Measured(_) => 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Value {
    pub v: f64,
    pub src: Provenance,
}

fn est(v: f64) -> Option<Value> {
    Some(Value { v, src: Provenance::Estimated })
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub name: String,
    pub family: Option<Material>,
    pub maker: String,
    /// g/cm³
    pub density: Option<Value>,
    /// MPa
    pub modulus: Option<Value>,
    pub tensile: Option<Value>,
    pub elongation: Option<Value>,
    /// °C
    pub tg: Option<Value>,
    pub melt: Option<Value>,
    /// W/(m·K)
    pub conductivity: Option<Value>,
    /// J/(kg·K)
    pub heat_capacity: Option<Value>,
    /// 1/K
    pub cte: Option<Value>,
    /// fraction of in-plane tensile strength across layers (0..1)
    pub z_factor: Option<Value>,
    /// moisture absorption at saturation, %
    pub moisture: Option<Value>,
    /// drying: °C and hours
    pub dry_temp: Option<Value>,
    pub dry_hours: Option<Value>,
    /// qualitative ratings 0..3 (estimated unless stated in notes)
    pub uv: u8,
    pub chemical: u8,
    pub recycled: bool,
    pub notes: String,
}

impl Record {
    /// The fields as (label, unit, value) for tables and comparison.
    pub fn fields(&self) -> Vec<(&'static str, &'static str, Option<&Value>)> {
        vec![
            ("Dichte", "g/cm³", self.density.as_ref()),
            ("E-Modul", "MPa", self.modulus.as_ref()),
            ("Zugfestigkeit", "MPa", self.tensile.as_ref()),
            ("Bruchdehnung", "%", self.elongation.as_ref()),
            ("Glasübergang", "°C", self.tg.as_ref()),
            ("Schmelzpunkt", "°C", self.melt.as_ref()),
            ("Wärmeleitfähigkeit", "W/(m·K)", self.conductivity.as_ref()),
            ("Wärmekapazität", "J/(kg·K)", self.heat_capacity.as_ref()),
            ("Wärmeausdehnung", "1/K", self.cte.as_ref()),
            ("Festigkeit quer zu Schichten", "×", self.z_factor.as_ref()),
            ("Feuchteaufnahme", "%", self.moisture.as_ref()),
            ("Trocknen", "°C", self.dry_temp.as_ref()),
            ("Trockenzeit", "h", self.dry_hours.as_ref()),
        ]
    }
    fn field_mut(&mut self, key: &str) -> Option<&mut Option<Value>> {
        Some(match key {
            "density" => &mut self.density,
            "modulus" => &mut self.modulus,
            "tensile" => &mut self.tensile,
            "elongation" => &mut self.elongation,
            "tg" => &mut self.tg,
            "melt" => &mut self.melt,
            "conductivity" => &mut self.conductivity,
            "heat_capacity" => &mut self.heat_capacity,
            "cte" => &mut self.cte,
            "z_factor" => &mut self.z_factor,
            "moisture" => &mut self.moisture,
            "dry_temp" => &mut self.dry_temp,
            "dry_hours" => &mut self.dry_hours,
            _ => return None,
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn generic(name: &str, fam: Material, rho: f64, e: f64, ts: f64, el: f64, tg: f64, k: f64, cp: f64, cte: f64, z: f64, moist: f64, dry: (f64, f64), uv: u8, chem: u8) -> Record {
    Record {
        name: name.into(),
        family: Some(fam),
        maker: "generisch".into(),
        density: est(rho),
        modulus: est(e),
        tensile: est(ts),
        elongation: est(el),
        tg: est(tg),
        melt: None,
        conductivity: est(k),
        heat_capacity: est(cp),
        cte: est(cte),
        z_factor: est(z),
        moisture: est(moist),
        dry_temp: est(dry.0),
        dry_hours: est(dry.1),
        uv,
        chemical: chem,
        recycled: false,
        notes: "Typische Werte der Polymerfamilie aus öffentlichen Datenblättern (Spannbreite herstellerabhängig); keine Produktangabe.".into(),
    }
}

/// Generic polymer records (estimates).
pub fn builtin() -> Vec<Record> {
    use Material::*;
    vec![
        generic("PLA (generisch)", Pla, 1.24, 3500.0, 55.0, 4.0, 60.0, 0.13, 1800.0, 68e-6, 0.6, 0.5, (45.0, 4.0), 1, 1),
        generic("PETG (generisch)", Petg, 1.27, 2100.0, 50.0, 20.0, 80.0, 0.2, 1200.0, 60e-6, 0.7, 0.2, (65.0, 4.0), 2, 2),
        generic("ABS (generisch)", Abs, 1.04, 2200.0, 40.0, 10.0, 105.0, 0.17, 1400.0, 90e-6, 0.5, 0.3, (80.0, 4.0), 1, 2),
        generic("ASA (generisch)", Asa, 1.07, 2100.0, 40.0, 15.0, 100.0, 0.17, 1300.0, 90e-6, 0.5, 0.3, (80.0, 4.0), 3, 2),
        generic("PC (generisch)", Pc, 1.20, 2300.0, 60.0, 50.0, 147.0, 0.2, 1200.0, 68e-6, 0.6, 0.3, (90.0, 6.0), 2, 2),
        generic("PA (generisch)", Pa, 1.14, 1500.0, 50.0, 30.0, 60.0, 0.25, 1700.0, 90e-6, 0.6, 3.0, (80.0, 8.0), 1, 3),
        generic("TPU 95A (generisch)", Tpu, 1.21, 26.0, 30.0, 500.0, -30.0, 0.2, 1800.0, 150e-6, 0.8, 1.0, (50.0, 6.0), 2, 2),
        generic("PP (generisch)", Pp, 0.90, 1300.0, 30.0, 100.0, -10.0, 0.2, 1900.0, 110e-6, 0.6, 0.05, (55.0, 4.0), 1, 3),
    ]
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spool {
    pub id: String,
    pub material: String,
    pub color: [u8; 3],
    /// filament left (g)
    pub grams: f64,
    pub batch: String,
    /// date dried last (ISO) and opened
    pub dried: String,
    pub opened: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Db {
    pub version: u32,
    /// user records override built-in ones with the same name, value by value
    pub records: Vec<Record>,
    pub spools: Vec<Spool>,
    /// consumption log: (spool id, grams, job name)
    pub usage: Vec<(String, f64, String)>,
}

impl Db {
    pub fn load(text: &str) -> Result<Db, String> {
        let mut db: Db = serde_json::from_str(text).map_err(|e| format!("Materialdatenbank: {}", e))?;
        if db.version > DB_VERSION {
            return Err(format!("Materialdatenbank Version {} ist neuer als diese SolidWork-Version ({}).", db.version, DB_VERSION));
        }
        db.version = DB_VERSION;
        Ok(db)
    }
    pub fn save(&self) -> String {
        serde_json::to_string_pretty(&Db { version: DB_VERSION, ..self.clone() }).unwrap_or_default()
    }
    /// Built-in records merged with the user's: a user value replaces a built-in value only
    /// when its provenance ranks at least as high (measured > manufacturer > estimated).
    pub fn all(&self) -> Vec<Record> {
        let mut out = builtin();
        for r in &self.records {
            match out.iter_mut().find(|b| b.name == r.name) {
                Some(b) => {
                    for key in ["density", "modulus", "tensile", "elongation", "tg", "melt", "conductivity", "heat_capacity", "cte", "z_factor", "moisture", "dry_temp", "dry_hours"] {
                        let mut rr = r.clone();
                        let nv = rr.field_mut(key).unwrap().clone();
                        let slot = b.field_mut(key).unwrap();
                        if let Some(nv) = nv {
                            if slot.as_ref().is_none_or(|o| nv.src.rank() >= o.src.rank()) {
                                *slot = Some(nv);
                            }
                        }
                    }
                }
                None => out.push(r.clone()),
            }
        }
        out
    }
    /// Imports measured values: CSV lines `material,key,value[,date/method]`.
    pub fn import_measured(&mut self, csv: &str) -> Result<usize, String> {
        let mut n = 0;
        for (ln, line) in csv.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.to_lowercase().starts_with("material,") {
                continue;
            }
            let f: Vec<&str> = line.split(',').map(|x| x.trim()).collect();
            if f.len() < 3 {
                return Err(format!("Zeile {}: material,eigenschaft,wert[,datum/methode] erwartet.", ln + 1));
            }
            let v: f64 = f[2].parse().map_err(|_| format!("Zeile {}: „{}“ ist keine Zahl.", ln + 1, f[2]))?;
            if !v.is_finite() {
                return Err(format!("Zeile {}: Wert ungültig.", ln + 1));
            }
            let how = f.get(3).map(|s| s.to_string()).unwrap_or_else(|| "ohne Angabe".into());
            let idx = match self.records.iter().position(|r| r.name == f[0]) {
                Some(i) => i,
                None => {
                    self.records.push(Record { name: f[0].into(), ..Default::default() });
                    self.records.len() - 1
                }
            };
            let slot = self.records[idx].field_mut(f[1]).ok_or_else(|| format!("Zeile {}: Eigenschaft „{}“ unbekannt.", ln + 1, f[1]))?;
            *slot = Some(Value { v, src: Provenance::Measured(how) });
            n += 1;
        }
        Ok(n)
    }
    /// Books filament used by a print against a spool.
    pub fn consume(&mut self, spool: &str, grams: f64, job: &str) -> Result<f64, String> {
        let s = self.spools.iter_mut().find(|s| s.id == spool).ok_or_else(|| format!("Spule {} nicht gefunden.", spool))?;
        if grams > s.grams + 1e-9 {
            return Err(format!("Spule {}: nur noch {:.0} g, der Druck braucht {:.0} g.", spool, s.grams, grams));
        }
        s.grams -= grams;
        self.usage.push((spool.into(), grams, job.into()));
        Ok(s.grams)
    }
}

/// Requirements for a recommendation.
#[derive(Clone, Debug, Default)]
pub struct Need {
    pub min_service_temp: Option<f64>,
    pub flexible: bool,
    pub outdoor: bool,
    pub min_tensile: Option<f64>,
}

/// Records that meet the need, best first (score: margin over the requirement), with reasons.
pub fn recommend(all: &[Record], need: &Need) -> Vec<(String, f64, Vec<String>)> {
    let mut out = vec![];
    for r in all {
        let mut why = vec![];
        let mut score = 0.0;
        if let Some(t) = need.min_service_temp {
            // service temperature limited by Tg for amorphous polymers (estimate)
            match &r.tg {
                Some(tg) if tg.v >= t + 10.0 => {
                    score += (tg.v - t) / 50.0;
                    why.push(format!("Glasübergang {:.0} °C ({})", tg.v, tg.src.label()));
                }
                _ if r.family.is_some_and(|f| matches!(f, Material::Tpu | Material::Pp)) && t < 80.0 => why.push("teilkristallin/elastisch".into()),
                _ => continue,
            }
        }
        if need.flexible {
            match &r.elongation {
                Some(e) if e.v >= 100.0 => {
                    score += 1.0;
                    why.push(format!("Bruchdehnung {:.0} %", e.v));
                }
                _ => continue,
            }
        }
        if need.outdoor {
            if r.uv < 2 {
                continue;
            }
            score += r.uv as f64 * 0.3;
            why.push("UV-beständig".into());
        }
        if let Some(m) = need.min_tensile {
            match &r.tensile {
                Some(ts) if ts.v * r.z_factor.as_ref().map(|z| z.v).unwrap_or(0.5) >= m => {
                    score += 0.5;
                    why.push(format!("Zugfestigkeit quer zu Schichten ≈ {:.0} MPa", ts.v * r.z_factor.as_ref().map(|z| z.v).unwrap_or(0.5)));
                }
                _ => continue,
            }
        }
        out.push((r.name.clone(), score, why));
    }
    out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measured_overrides_estimate_and_roundtrips() {
        let mut db = Db::default();
        let n = db.import_measured("material,key,value,how\nPLA (generisch),tensile,48.5,2026-12-01 ISO 527 XY\nMein PETG,density,1.29,Wägung").unwrap();
        assert_eq!(n, 2);
        let all = db.all();
        let pla = all.iter().find(|r| r.name == "PLA (generisch)").unwrap();
        assert_eq!(pla.tensile.as_ref().unwrap().v, 48.5);
        assert!(matches!(pla.tensile.as_ref().unwrap().src, Provenance::Measured(_)));
        assert!(matches!(pla.density.as_ref().unwrap().src, Provenance::Estimated));
        assert!(all.iter().any(|r| r.name == "Mein PETG"));
        let back = Db::load(&db.save()).unwrap();
        assert_eq!(back, Db { version: DB_VERSION, ..db.clone() });
        assert!(db.import_measured("PLA (generisch),tensile,abc").is_err());
        assert!(db.import_measured("PLA (generisch),colour,1").is_err());
        assert!(Db::load("{\"version\": 99}").is_err());
    }

    #[test]
    fn recommend_and_spools() {
        let all = builtin();
        let hot = recommend(&all, &Need { min_service_temp: Some(90.0), ..Default::default() });
        assert!(hot.iter().all(|(n, ..)| !n.starts_with("PLA") && !n.starts_with("PETG")));
        assert_eq!(hot[0].0, "PC (generisch)");
        let flex = recommend(&all, &Need { flexible: true, ..Default::default() });
        assert!(flex.iter().any(|(n, ..)| n.starts_with("TPU")));
        let out = recommend(&all, &Need { outdoor: true, ..Default::default() });
        assert_eq!(out[0].0, "ASA (generisch)");
        let mut db = Db { spools: vec![Spool { id: "S1".into(), material: "PLA (generisch)".into(), color: [0; 3], grams: 100.0, batch: "L42".into(), dried: String::new(), opened: String::new() }], ..Default::default() };
        assert_eq!(db.consume("S1", 30.0, "Halter").unwrap(), 70.0);
        assert!(db.consume("S1", 80.0, "zu viel").is_err());
        assert_eq!(db.usage.len(), 1);
    }
}
