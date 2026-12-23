//! Material property data for the engineering estimates (G02, G03, G05) and the material
//! compatibility analysis (F08).
//!
//! Values are typical datasheet / handbook values for unfilled grades (sources: manufacturer
//! technical data sheets of common FFF filaments; Callister, "Materials Science and
//! Engineering", polymer property tables). They vary by grade by ±20 % or more. Where no
//! defensible single value exists (fibre-filled grades are strongly anisotropic, water-soluble
//! PVA has no meaningful CTE in a printed part) the value is `None` and every estimate that
//! needs it says "unknown" instead of inventing a number.

use crate::slicer::config::Material;

#[derive(Clone, Copy, Debug)]
pub struct Props {
    /// glass transition, °C
    pub tg: Option<f64>,
    /// linear thermal expansion, 1/K
    pub cte: Option<f64>,
    /// specific heat, J/(kg·K)
    pub cp: f64,
    /// nozzle temperature window, °C
    pub nozzle: (f64, f64),
}

pub fn props(m: Material) -> Props {
    use Material::*;
    let p = |tg: Option<f64>, cte: Option<f64>, cp: f64, lo: f64, hi: f64| Props { tg, cte, cp, nozzle: (lo, hi) };
    match m {
        Pla | PlaPlus | PlaSilk | PlaMatte => p(Some(60.0), Some(68e-6), 1800.0, 190.0, 230.0),
        PlaCf => p(Some(60.0), None, 1700.0, 200.0, 240.0),
        Petg => p(Some(80.0), Some(60e-6), 1200.0, 220.0, 255.0),
        PetgCf => p(Some(80.0), None, 1150.0, 230.0, 265.0),
        Abs => p(Some(105.0), Some(90e-6), 1400.0, 230.0, 260.0),
        Asa => p(Some(100.0), Some(95e-6), 1300.0, 235.0, 265.0),
        Tpu => p(None, None, 1800.0, 210.0, 240.0),
        Pa => p(Some(55.0), Some(85e-6), 1700.0, 240.0, 280.0),
        PaCf => p(Some(55.0), None, 1600.0, 250.0, 290.0),
        Pc => p(Some(147.0), Some(68e-6), 1200.0, 260.0, 300.0),
        Pva => p(Some(85.0), None, 1500.0, 190.0, 220.0),
        Hips => p(Some(100.0), Some(80e-6), 1300.0, 230.0, 250.0),
        Pp => p(None, Some(150e-6), 1900.0, 210.0, 240.0),
    }
}

/// How two materials bond at an interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bond {
    /// known to fuse well
    Good,
    /// known to separate easily (useful as breakaway support, bad for one part)
    Poor,
    /// known support pairing: dissolves or breaks away cleanly by design
    SupportPair,
    /// no reliable data: not guessed
    Unknown,
}

impl Bond {
    pub fn name(&self) -> &'static str {
        match self {
            Bond::Good => "verbindet sich gut",
            Bond::Poor => "haftet schlecht (trennt sich)",
            Bond::SupportPair => "bekanntes Stützmaterial-Paar",
            Bond::Unknown => "unbekannt – keine verlässlichen Daten",
        }
    }
}

fn family(m: Material) -> &'static str {
    use Material::*;
    match m {
        Pla | PlaPlus | PlaSilk | PlaMatte | PlaCf => "PLA",
        Petg | PetgCf => "PETG",
        Abs => "ABS",
        Asa => "ASA",
        Tpu => "TPU",
        Pa | PaCf => "PA",
        Pc => "PC",
        Pva => "PVA",
        Hips => "HIPS",
        Pp => "PP",
    }
}

/// Interface behaviour of two materials, from widely reported pairings only.
pub fn bond(a: Material, b: Material) -> Bond {
    let (x, y) = (family(a), family(b));
    if x == y {
        return Bond::Good;
    }
    let pair = |p: &str, q: &str| (x == p && y == q) || (x == q && y == p);
    if pair("PLA", "PVA") || pair("ABS", "HIPS") || pair("PETG", "PVA") {
        Bond::SupportPair
    } else if pair("PLA", "TPU") || pair("PETG", "TPU") || pair("ABS", "ASA") || pair("ABS", "PC") || pair("ABS", "TPU") {
        Bond::Good
    } else if pair("PLA", "PETG") || pair("PLA", "ABS") || pair("PP", "PLA") || pair("PP", "PETG") || pair("PP", "ABS") || pair("PLA", "PC") {
        Bond::Poor
    } else {
        Bond::Unknown
    }
}

/// Compatibility of two filaments: bonding and whether one nozzle temperature serves both.
#[derive(Clone, Debug)]
pub struct Compat {
    pub bond: Bond,
    /// overlap of the nozzle temperature windows, °C (None when they do not overlap)
    pub overlap: Option<(f64, f64)>,
    pub notes: Vec<String>,
}

pub fn compat(a: &crate::slicer::config::Filament, b: &crate::slicer::config::Filament) -> Compat {
    let (pa, pb) = (props(a.material), props(b.material));
    let lo = pa.nozzle.0.max(pb.nozzle.0);
    let hi = pa.nozzle.1.min(pb.nozzle.1);
    let overlap = (lo <= hi).then_some((lo, hi));
    let bnd = bond(a.material, b.material);
    let mut notes = vec![];
    if overlap.is_none() {
        notes.push(format!("Temperaturfenster überlappen nicht ({:.0}–{:.0} °C und {:.0}–{:.0} °C): jedes Werkzeug braucht seine eigene Temperatur.", pa.nozzle.0, pa.nozzle.1, pb.nozzle.0, pb.nozzle.1));
    }
    if (a.bed_temp - b.bed_temp).abs() > 25.0 {
        notes.push(format!("Betttemperaturen liegen {:.0} °C auseinander: ein Kompromiss ist nötig.", (a.bed_temp - b.bed_temp).abs()));
    }
    if a.material.enclosure() != b.material.enclosure() {
        notes.push("Nur eines der Materialien braucht einen geschlossenen Bauraum.".into());
    }
    Compat { bond: bnd, overlap, notes }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_and_unknown_pairs() {
        assert_eq!(bond(Material::Pla, Material::Pva), Bond::SupportPair);
        assert_eq!(bond(Material::Petg, Material::Pla), Bond::Poor);
        assert_eq!(bond(Material::Tpu, Material::Pla), Bond::Good);
        assert_eq!(bond(Material::Pc, Material::Pva), Bond::Unknown);
        assert!(props(Material::PlaCf).cte.is_none());
    }
}
