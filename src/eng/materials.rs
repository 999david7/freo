//! Engineering materials with their source. Only values that come from a cited standard or
//! reference are filled in; anything else stays `None` (shown as "–"). Strength values are the
//! standard's minimum or characteristic values for the stated product form and thickness.
//! Users add their own records (with a mandatory source) in `materials.json` in the
//! SolidWork settings folder; they are validated on load.
//!
//! Physical engineering materials are kept separate from visual appearance.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Material {
    pub name: String,
    pub category: String,
    /// grade designation and product form the values apply to
    pub grade: String,
    /// standard or reference every filled-in value comes from
    pub source: String,
    /// kg/m³
    pub density: f64,
    /// Young's modulus, MPa
    #[serde(default)]
    pub e: Option<f64>,
    #[serde(default)]
    pub poisson: Option<f64>,
    /// shear modulus, MPa
    #[serde(default)]
    pub g: Option<f64>,
    /// minimum yield / 0.2 % proof strength, MPa
    #[serde(default)]
    pub yield_strength: Option<f64>,
    /// minimum tensile strength, MPa
    #[serde(default)]
    pub tensile_strength: Option<f64>,
    /// W/(m·K)
    #[serde(default)]
    pub thermal_conductivity: Option<f64>,
    /// linear expansion coefficient, 1/K
    #[serde(default)]
    pub expansion: Option<f64>,
    /// J/(kg·K)
    #[serde(default)]
    pub specific_heat: Option<f64>,
    /// melting point (or softening temperature), °C
    #[serde(default)]
    pub melting: Option<f64>,
    /// electrical conductivity, MS/m
    #[serde(default)]
    pub electrical_conductivity: Option<f64>,
    /// manufacturing processes the material is commonly used with
    #[serde(default)]
    pub processes: Vec<String>,
    /// cost per kg in the given currency, only when the user supplies it
    #[serde(default)]
    pub cost_per_kg: Option<(f64, String)>,
    #[serde(default)]
    pub notes: String,
    /// true for records from the user's materials.json
    #[serde(default, skip_serializing)]
    pub user: bool,
}

const EC3: &str = "EN 1993-1-1:2005, 3.2.6 (E, G, ν, α); EN 1993-1-2:2005, 3.4.1 (λ, c bei 20 °C); EN 1991-1-1 Anh. A (ρ)";
const EC9: &str = "EN 1999-1-1:2007, 3.2.5 (E, G, ν, α, ρ)";
const CRC: &str = "CRC Handbook of Chemistry and Physics (Reinelement, 20–25 °C)";

#[allow(clippy::too_many_arguments)]
fn m(name: &str, category: &str, grade: &str, source: &str, density: f64) -> Material {
    Material {
        name: name.into(),
        category: category.into(),
        grade: grade.into(),
        source: source.into(),
        density,
        e: None,
        poisson: None,
        g: None,
        yield_strength: None,
        tensile_strength: None,
        thermal_conductivity: None,
        expansion: None,
        specific_heat: None,
        melting: None,
        electrical_conductivity: None,
        processes: vec![],
        cost_per_kg: None,
        notes: String::new(),
        user: false,
    }
}

fn procs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn structural_steel(grade: &str, fy: f64, fu: f64) -> Material {
    let mut s = m(&format!("Baustahl {grade}"), "Stahl", &format!("{grade} nach EN 10025-2, Nenndicke ≤ 16 mm"), &format!("EN 10025-2:2019, Tab. 7 (ReH, Rm min); {EC3}"), 7850.0);
    s.e = Some(210_000.0);
    s.g = Some(81_000.0);
    s.poisson = Some(0.3);
    s.yield_strength = Some(fy);
    s.tensile_strength = Some(fu);
    s.expansion = Some(12e-6);
    // EN 1993-1-2: λ = 54 − 3.33·10⁻²·θ, c = 425 + 0.773θ − 1.69·10⁻³θ² + 2.22·10⁻⁶θ³ at θ = 20 °C
    s.thermal_conductivity = Some(54.0 - 3.33e-2 * 20.0);
    s.specific_heat = Some(425.0 + 0.773 * 20.0 - 1.69e-3 * 400.0 + 2.22e-6 * 8000.0);
    s.processes = procs(&["Schweißen", "Zerspanen", "Laserschneiden", "Biegen"]);
    s
}

fn aluminium_alloy(name: &str, grade: &str, src: &str, f0: f64, fu: f64) -> Material {
    let mut a = m(name, "Aluminium", grade, &format!("{src}; {EC9}"), 2700.0);
    a.e = Some(70_000.0);
    a.g = Some(27_000.0);
    a.poisson = Some(0.3);
    a.expansion = Some(23e-6);
    a.yield_strength = Some(f0);
    a.tensile_strength = Some(fu);
    a.processes = procs(&["Strangpressen", "Zerspanen", "Schweißen (WIG/MIG)"]);
    a
}

fn element(name: &str, sym: &str, rho: f64, lambda: f64, alpha: f64, cp: f64, melt: f64, sigma: f64) -> Material {
    let mut e = m(name, "Reinmetall", &format!("{sym}, rein; Festigkeit hängt vom Zustand ab und ist nicht angegeben"), CRC, rho);
    e.thermal_conductivity = Some(lambda);
    e.expansion = Some(alpha);
    e.specific_heat = Some(cp);
    e.melting = Some(melt);
    e.electrical_conductivity = Some(sigma);
    e
}

/// The built-in records.
pub fn builtin() -> Vec<Material> {
    let mut v = vec![structural_steel("S235JR", 235.0, 360.0), structural_steel("S275JR", 275.0, 410.0), structural_steel("S355JR", 355.0, 470.0)];

    let mut ss = m("Edelstahl 1.4301 (X5CrNi18-10)", "Edelstahl", "1.4301 kaltgewalztes Band (C)", "EN 1993-1-4:2006, Tab. 2.1 (fy, fu) und 2.1.3 (E, G); EN 10088-1:2014, Anh. (ρ, α 20–100 °C, λ, c)", 7900.0);
    ss.e = Some(200_000.0);
    ss.g = Some(76_900.0);
    ss.poisson = Some(0.3);
    ss.yield_strength = Some(230.0);
    ss.tensile_strength = Some(540.0);
    ss.expansion = Some(16e-6);
    ss.thermal_conductivity = Some(15.0);
    ss.specific_heat = Some(500.0);
    ss.processes = procs(&["Schweißen", "Zerspanen", "Tiefziehen", "Laserschneiden"]);
    v.push(ss);

    v.push(aluminium_alloy("Aluminium EN AW-6061 T6", "EN AW-6061 T6, Strangpressprofil, t ≤ 20 mm", "EN 1999-1-1:2007, Tab. 3.2b (f0, fu)", 240.0, 260.0));
    v.push(aluminium_alloy("Aluminium EN AW-6082 T6", "EN AW-6082 T6, offenes Strangpressprofil, t ≤ 5 mm", "EN 1999-1-1:2007, Tab. 3.2b (f0, fu)", 250.0, 290.0));

    let mut spring = m("Federstahldraht EN 10270-1", "Stahl", "patentiert gezogener Federstahldraht; Rm hängt vom Drahtdurchmesser ab (EN 10270-1, Tab. 4)", "EN 13906-1:2013, Tab. 2 (E, G)", 7850.0);
    spring.e = Some(206_000.0);
    spring.g = Some(81_500.0);
    spring.processes = procs(&["Federwinden"]);
    v.push(spring);

    v.push(element("Aluminium (rein)", "Al", 2699.0, 237.0, 23.1e-6, 897.0, 660.32, 37.7));
    v.push(element("Kupfer (rein)", "Cu", 8960.0, 401.0, 16.5e-6, 385.0, 1084.62, 59.6));
    v.push(element("Titan (rein)", "Ti", 4506.0, 21.9, 8.6e-6, 523.0, 1668.0, 2.38));
    v.push(element("Magnesium (rein)", "Mg", 1738.0, 156.0, 24.8e-6, 1023.0, 650.0, 22.8));

    let mut glass = m("Kalk-Natronsilikatglas (Floatglas)", "Glas", "Floatglas nach EN 572-1/-2", "EN 572-1:2012, Tab. 1", 2500.0);
    glass.e = Some(70_000.0);
    glass.poisson = Some(0.2);
    glass.expansion = Some(9e-6);
    glass.thermal_conductivity = Some(1.0);
    glass.specific_heat = Some(720.0);
    glass.notes = "Charakteristische Biegefestigkeit 45 N/mm² (EN 572-1); keine Zugfestigkeit als Werkstoffkennwert.".into();
    v.push(glass);

    let mut wood = m("Nadelholz C24", "Holz", "Festigkeitsklasse C24 (Vollholz)", "EN 338:2016, Tab. 1 (Mittelwerte E0, G, ρmean; charakteristische ft,0,k)", 420.0);
    wood.e = Some(11_000.0);
    wood.g = Some(690.0);
    wood.tensile_strength = Some(14.5);
    wood.notes = "Biegefestigkeit fm,k = 24 N/mm², ρk = 350 kg/m³. Werte parallel zur Faser; Holz ist anisotrop.".into();
    wood.processes = procs(&["Sägen", "Fräsen"]);
    v.push(wood);
    v
}

/// The user's material file.
pub fn user_file() -> Option<std::path::PathBuf> {
    let base = if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Library/Application Support/SolidWork"))
    } else if cfg!(windows) {
        std::env::var_os("APPDATA").map(|h| std::path::PathBuf::from(h).join("SolidWork"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config"))).map(|p| p.join("solidwork"))
    };
    base.map(|b| b.join("materials.json"))
}

/// Checks a record: a source, a physical density and plausible signs and ranges.
pub fn validate(mat: &Material) -> Result<(), String> {
    if mat.name.trim().is_empty() {
        return Err("Werkstoff ohne Namen.".into());
    }
    if mat.source.trim().is_empty() {
        return Err(format!("{}: Quelle fehlt (Norm, Datenblatt oder Messprotokoll angeben).", mat.name));
    }
    if !(1.0..=25_000.0).contains(&mat.density) {
        return Err(format!("{}: Dichte {} kg/m³ ist unplausibel.", mat.name, mat.density));
    }
    let pos = |v: Option<f64>, what: &str| match v {
        Some(x) if !(x.is_finite() && x > 0.0) => Err(format!("{}: {what} muss positiv sein.", mat.name)),
        _ => Ok(()),
    };
    pos(mat.e, "E-Modul")?;
    pos(mat.g, "Schubmodul")?;
    pos(mat.yield_strength, "Streckgrenze")?;
    pos(mat.tensile_strength, "Zugfestigkeit")?;
    pos(mat.thermal_conductivity, "Wärmeleitfähigkeit")?;
    pos(mat.specific_heat, "Wärmekapazität")?;
    pos(mat.electrical_conductivity, "elektrische Leitfähigkeit")?;
    if let Some(nu) = mat.poisson {
        if !(-1.0..0.5).contains(&nu) {
            return Err(format!("{}: Querkontraktionszahl {nu} außerhalb −1 … 0,5.", mat.name));
        }
    }
    if let (Some(y), Some(u)) = (mat.yield_strength, mat.tensile_strength) {
        if y > u {
            return Err(format!("{}: Streckgrenze größer als Zugfestigkeit.", mat.name));
        }
    }
    if let (Some(e), Some(g), Some(nu)) = (mat.e, mat.g, mat.poisson) {
        // isotropic: G = E/(2(1+ν)) within 5 %
        let gi = e / (2.0 * (1.0 + nu));
        if (g - gi).abs() > 0.05 * gi {
            return Err(format!("{}: E, G und ν passen nicht zusammen (G = E/(2(1+ν)) = {gi:.0} N/mm²).", mat.name));
        }
    }
    Ok(())
}

/// Parse a list of user records; every record is validated.
pub fn parse_user(text: &str) -> Result<Vec<Material>, String> {
    let mut v: Vec<Material> = serde_json::from_str(text).map_err(|e| format!("materials.json: {e}"))?;
    for mat in &mut v {
        validate(mat)?;
        mat.user = true;
    }
    Ok(v)
}

/// Built-in records followed by the user's (invalid user files are reported, not loaded).
pub fn all() -> (Vec<Material>, Option<String>) {
    let mut v = builtin();
    let mut err = None;
    if let Some(p) = user_file().filter(|p| p.exists()) {
        match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| parse_user(&t)) {
            Ok(u) => v.extend(u),
            Err(e) => err = Some(format!("{}: {e}", p.display())),
        }
    }
    (v, err)
}

/// Adds records to the user file (replacing records with the same name).
pub fn import_user(records: Vec<Material>) -> Result<usize, String> {
    for r in &records {
        validate(r)?;
    }
    let p = user_file().ok_or("Kein Einstellungsordner gefunden.")?;
    let mut cur: Vec<Material> = if p.exists() { parse_user(&std::fs::read_to_string(&p).map_err(|e| e.to_string())?)? } else { vec![] };
    let n = records.len();
    for r in records {
        cur.retain(|c| c.name != r.name);
        cur.push(r);
    }
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&cur).map_err(|e| e.to_string())?;
    crate::model::fileio::write_atomic(&p, text).map_err(|e| e.to_string())?;
    Ok(n)
}

pub fn search<'a>(all: &'a [Material], q: &str) -> Vec<&'a Material> {
    let q = q.trim().to_lowercase();
    all.iter().filter(|m| q.is_empty() || [&m.name, &m.category, &m.grade].iter().any(|s| s.to_lowercase().contains(&q))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn builtin_records_are_consistent() {
        for mat in builtin() {
            validate(&mat).unwrap_or_else(|e| panic!("{e}"));
        }
        let s355 = builtin().into_iter().find(|m| m.name.contains("S355")).unwrap();
        assert_eq!(s355.yield_strength, Some(355.0));
        // EN 1993-1-2 at 20 °C
        assert!((s355.thermal_conductivity.unwrap() - 53.334).abs() < 1e-9);
        assert!((s355.specific_heat.unwrap() - 439.8017).abs() < 1e-3);
    }
    #[test]
    fn user_records_need_a_source() {
        let bad = r#"[{"name":"PLA X","category":"Kunststoff","grade":"","source":"","density":1240}]"#;
        assert!(parse_user(bad).is_err());
        let ok = r#"[{"name":"PLA X","category":"Kunststoff","grade":"Filament","source":"Datenblatt Hersteller X, Rev. 3","density":1240,"tensile_strength":50}]"#;
        let v = parse_user(ok).unwrap();
        assert!(v[0].user && v[0].e.is_none());
        let inconsistent = r#"[{"name":"Y","category":"","grade":"","source":"s","density":7800,"e":210000,"g":50000,"poisson":0.3}]"#;
        assert!(parse_user(inconsistent).is_err());
    }
}
