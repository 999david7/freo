//! Engineering workspace back end: machine-element calculations and parametric component
//! generators. Every calculation returns a [`Report`] that lists its inputs, the formulas used,
//! the standard they come from, the assumptions made and the results with units. Values that
//! rest on an assumed default rather than a user input are flagged as estimates.
//!
//! Internal units are mm, N, MPa (= N/mm²), N·mm, s, rpm and hours. [`units`] parses quantities
//! with units ("1/2 in", "20 lbf", "50 N*m") and converts results for imperial display.

pub mod bearings;
pub mod bolts;
pub mod drives;
pub mod gears;
pub mod materials;
pub mod planetary;
pub mod generators;
pub mod sheetmetal;
pub mod shafts;
pub mod springs;
pub mod sprockets;
pub mod units;

use serde_json::{json, Value};

/// One computed quantity.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub key: &'static str,
    pub label: &'static str,
    pub value: f64,
    /// internal unit symbol ("mm", "N", "MPa", "N*mm", "N/mm", "1", "h", "deg", "rpm", "W", "kg")
    pub unit: &'static str,
    pub formula: &'static str,
    /// the value depends on an assumed default rather than on the user's inputs alone
    pub estimate: bool,
}

/// The result of one engineering calculation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub title: &'static str,
    /// standard or reference the formulas follow
    pub basis: &'static str,
    pub inputs: Vec<(String, f64, &'static str)>,
    pub results: Vec<Item>,
    pub assumptions: Vec<String>,
    pub warnings: Vec<String>,
}

impl Report {
    pub fn new(title: &'static str, basis: &'static str) -> Report {
        Report { title, basis, ..Default::default() }
    }
    pub fn input(&mut self, name: &str, v: f64, unit: &'static str) {
        self.inputs.push((name.to_string(), v, unit));
    }
    pub fn out(&mut self, key: &'static str, label: &'static str, value: f64, unit: &'static str, formula: &'static str) {
        self.results.push(Item { key, label, value, unit, formula, estimate: false });
    }
    pub fn est(&mut self, key: &'static str, label: &'static str, value: f64, unit: &'static str, formula: &'static str) {
        self.results.push(Item { key, label, value, unit, formula, estimate: true });
    }
    pub fn get(&self, key: &str) -> Option<f64> {
        self.results.iter().find(|i| i.key == key).map(|i| i.value)
    }
    pub fn assume(&mut self, s: impl Into<String>) {
        self.assumptions.push(s.into());
    }
    pub fn warn(&mut self, s: impl Into<String>) {
        self.warnings.push(s.into());
    }

    /// Machine-readable form; `imperial` converts every result whose unit has an imperial
    /// counterpart.
    pub fn to_json(&self, imperial: bool) -> Value {
        let conv = |v: f64, u: &'static str| if imperial { units::to_imperial(v, u) } else { (v, u) };
        let inputs: Vec<Value> = self.inputs.iter().map(|(n, v, u)| {
            let (v, u) = conv(*v, u);
            json!({ "name": n, "value": round(v), "unit": u })
        }).collect();
        let results: Vec<Value> = self.results.iter().map(|i| {
            let (v, u) = conv(i.value, i.unit);
            json!({ "key": i.key, "label": i.label, "value": round(v), "unit": u, "formula": i.formula, "kind": if i.estimate { "estimate" } else { "calculated" } })
        }).collect();
        json!({ "title": self.title, "basis": self.basis, "unit_system": if imperial { "imperial" } else { "metric" },
            "inputs": inputs, "results": results, "assumptions": self.assumptions, "warnings": self.warnings })
    }

    /// Plain-text table for terminals and the calculator panel.
    pub fn to_text(&self, imperial: bool) -> String {
        let mut s = format!("{}\nGrundlage: {}\n\nEingaben:\n", self.title, self.basis);
        for (n, v, u) in &self.inputs {
            let (v, u) = if imperial { units::to_imperial(*v, u) } else { (*v, *u) };
            s += &format!("  {:<28} {:>14} {}\n", n, fmt(v), u);
        }
        s += "\nErgebnisse:\n";
        for i in &self.results {
            let (v, u) = if imperial { units::to_imperial(i.value, i.unit) } else { (i.value, i.unit) };
            s += &format!("  {:<28} {:>14} {:<8} {}{}\n", i.label, fmt(v), u, i.formula, if i.estimate { "  [Schätzwert]" } else { "" });
        }
        if !self.assumptions.is_empty() {
            s += "\nAnnahmen:\n";
            for a in &self.assumptions {
                s += &format!("  - {a}\n");
            }
        }
        if !self.warnings.is_empty() {
            s += "\nWarnungen:\n";
            for a in &self.warnings {
                s += &format!("  ! {a}\n");
            }
        }
        s
    }
}

fn round(v: f64) -> f64 {
    if v == 0.0 || !v.is_finite() {
        return v;
    }
    let mag = 10f64.powi(9 - v.abs().log10().ceil() as i32);
    (v * mag).round() / mag
}

fn fmt(v: f64) -> String {
    if v != 0.0 && (v.abs() >= 1e7 || v.abs() < 1e-3) {
        format!("{v:.4e}")
    } else {
        format!("{:.4}", v)
    }
}

/// Named numeric arguments of a calculation, as given on the command line, in a script or by
/// the calculator panel. Values are plain numbers in internal units or quantities with units.
#[derive(Clone, Debug, Default)]
pub struct Args(pub Vec<(String, String)>);

impl Args {
    pub fn parse<'a>(it: impl IntoIterator<Item = &'a str>) -> Result<Args, String> {
        let mut v = Vec::new();
        for a in it {
            let (k, val) = a.split_once('=').ok_or_else(|| format!("Argument {a:?} hat nicht die Form name=wert."))?;
            v.push((k.trim().to_lowercase(), val.trim().to_string()));
        }
        Ok(Args(v))
    }
    pub fn from_json(o: &serde_json::Map<String, Value>) -> Args {
        Args(o.iter().map(|(k, v)| (k.to_lowercase(), match v { Value::String(s) => s.clone(), other => other.to_string() })).collect())
    }
    fn raw(&self, k: &str) -> Option<&str> {
        self.0.iter().rev().find(|(n, _)| n == k).map(|(_, v)| v.trim()).filter(|v| !v.is_empty())
    }
    /// A quantity of the given dimension converted to the internal unit `unit`.
    pub fn q(&self, k: &str, unit: &str) -> Result<Option<f64>, String> {
        match self.raw(k) {
            None => Ok(None),
            Some(s) => units::parse_in(s, unit).map(Some).map_err(|e| format!("{k}: {e}")),
        }
    }
    pub fn req(&self, k: &str, unit: &str) -> Result<f64, String> {
        self.q(k, unit)?.ok_or_else(|| format!("Der Wert {k} fehlt."))
    }
    pub fn or(&self, k: &str, unit: &str, d: f64) -> Result<f64, String> {
        Ok(self.q(k, unit)?.unwrap_or(d))
    }
    pub fn has(&self, k: &str) -> bool {
        self.raw(k).is_some()
    }
    pub fn text(&self, k: &str) -> Option<&str> {
        self.raw(k)
    }
    pub fn int(&self, k: &str) -> Result<Option<i64>, String> {
        match self.raw(k) {
            None => Ok(None),
            Some(s) => {
                let v: f64 = s.parse().map_err(|_| format!("{k}: {s:?} ist keine Zahl."))?;
                if v.fract() != 0.0 {
                    return Err(format!("{k} muss ganzzahlig sein."));
                }
                Ok(Some(v as i64))
            }
        }
    }
    pub fn req_int(&self, k: &str) -> Result<i64, String> {
        self.int(k)?.ok_or_else(|| format!("Der Wert {k} fehlt."))
    }
}

/// Every calculation by name, for the CLI, scripts and the calculator panel.
pub const CALCULATIONS: &[(&str, &str)] = &[
    ("gear", "Stirnradpaar (gerade oder schräg): Geometrie, Achsabstand, Überdeckung — ISO 21771"),
    ("gear-strength", "Zahnfußspannung nach Lewis (Abschätzung)"),
    ("planetary", "Planetengetriebe: Zähnezahlbedingungen und Übersetzung (Willis)"),
    ("compression-spring", "Druckfeder — EN 13906-1"),
    ("extension-spring", "Zugfeder — EN 13906-2"),
    ("torsion-spring", "Schenkelfeder — EN 13906-3"),
    ("bolt", "Schraubenvorspannung und Anziehmoment — VDI 2230-1"),
    ("bearing", "Nominelle Lebensdauer — ISO 281"),
    ("shaft", "Wellenspannung und Verdrehwinkel (Vollwelle/Hohlwelle)"),
    ("torque", "Leistung, Drehmoment und Drehzahl"),
    ("belt", "Riemenlänge und Umschlingungswinkel (offener Trieb)"),
    ("chain", "Rollenkette: Gliederzahl und Teilkreisdurchmesser"),
    ("sprocket", "Kettenrad: Zahnform-Grenzwerte — ISO 606"),
    ("bend", "Blech: Biegezugabe, Biegeabzug, K-Faktor"),
];

/// Input fields of each calculation: (key, default, label). Values may carry units.
pub fn inputs(name: &str) -> &'static [(&'static str, &'static str, &'static str)] {
    match name {
        "gear" => &[("module", "2", "Normalmodul mn [mm]"), ("z1", "20", "Zähnezahl z1"), ("z2", "40", "Zähnezahl z2"), ("alpha", "20", "Normaleingriffswinkel αn [°]"), ("beta", "0", "Schrägungswinkel β [°]"), ("width", "20", "Zahnbreite b [mm]"), ("x1", "0", "Profilverschiebung x1"), ("x2", "0", "Profilverschiebung x2")],
        "gear-strength" => &[("module", "2", "Modul m [mm]"), ("z", "20", "Zähnezahl z"), ("width", "20", "Zahnbreite b [mm]"), ("torque", "20 N*m", "Drehmoment T")],
        "planetary" => &[("zs", "12", "Zähne Sonne"), ("zp", "18", "Zähne Planet"), ("planets", "3", "Anzahl Planeten"), ("module", "1", "Modul m [mm]")],
        "compression-spring" => &[("d", "2", "Drahtdurchmesser d [mm]"), ("dm", "20", "Mittlerer Durchmesser D [mm]"), ("n", "8", "Federnde Windungen n"), ("l0", "50", "Ungespannte Länge L0 [mm]"), ("force", "20", "Kraft F [N]"), ("nu", "0.5", "Lagerungsbeiwert ν")],
        "extension-spring" => &[("d", "1", "Drahtdurchmesser d [mm]"), ("dm", "8", "Mittlerer Durchmesser D [mm]"), ("n", "20", "Federnde Windungen n"), ("f0", "5", "Innere Vorspannkraft F0 [N]"), ("force", "15", "Kraft F [N]")],
        "torsion-spring" => &[("d", "2", "Drahtdurchmesser d [mm]"), ("dm", "16", "Mittlerer Durchmesser D [mm]"), ("n", "5", "Federnde Windungen n"), ("moment", "100", "Moment M [N·mm]")],
        "bolt" => &[("d", "10", "Nenndurchmesser d [mm]"), ("class", "8.8", "Festigkeitsklasse"), ("mu_g", "0.12", "Reibung Gewinde μG"), ("mu_k", "0.12", "Reibung Kopf μK"), ("dw", "16", "Auflagedurchmesser dw [mm]"), ("dh", "11", "Durchgangsloch dh [mm]"), ("utilization", "0.9", "Ausnutzung ν")],
        "bearing" => &[("c", "10 kN", "Dynamische Tragzahl C"), ("fr", "1 kN", "Radiallast Fr"), ("rpm", "1000", "Drehzahl n [1/min]"), ("type", "ball", "Bauart (ball/roller)"), ("reliability", "90", "Zuverlässigkeit [%]")],
        "shaft" => &[("d", "20", "Außendurchmesser d [mm]"), ("di", "0", "Innendurchmesser di [mm]"), ("torque", "50 N*m", "Torsionsmoment T"), ("moment", "30 N*m", "Biegemoment Mb"), ("length", "200", "Länge L [mm]"), ("g", "80000", "Schubmodul G [MPa]"), ("allowable", "200", "Zulässige Spannung [MPa]")],
        "torque" => &[("torque", "10 N*m", "Drehmoment T"), ("rpm", "1500", "Drehzahl n [1/min]"), ("efficiency", "0.95", "Wirkungsgrad η")],
        "belt" => &[("d1", "60", "Wirkdurchmesser d1 [mm]"), ("d2", "120", "Wirkdurchmesser d2 [mm]"), ("center", "300", "Achsabstand C [mm]"), ("pitch", "", "Zahnriementeilung p [mm] (optional)")],
        "sprocket" => &[("pitch", "12.7", "Teilung p [mm] (Katalog)"), ("roller", "8.51", "Rollendurchmesser d1 [mm] (Katalog)"), ("z", "20", "Zähne z")],
        "chain" => &[("pitch", "12.7", "Teilung p [mm]"), ("z1", "17", "Zähne z1"), ("z2", "34", "Zähne z2"), ("center", "400", "Achsabstand C [mm]")],
        "bend" => &[("t", "2", "Blechdicke t [mm]"), ("r", "2", "Innenradius r [mm]"), ("angle", "90", "Biegewinkel θ [°]"), ("k", "", "K-Faktor (leer = DIN 6935)"), ("leg1", "50", "Schenkel 1 außen [mm]"), ("leg2", "30", "Schenkel 2 außen [mm]")],
        _ => &[],
    }
}

pub fn run(name: &str, a: &Args) -> Result<Report, String> {
    match name {
        "gear" => gears::pair_report(a),
        "gear-strength" => gears::lewis_report(a),
        "planetary" => gears::planetary_report(a),
        "compression-spring" => springs::compression_report(a),
        "extension-spring" => springs::extension_report(a),
        "torsion-spring" => springs::torsion_report(a),
        "bolt" => bolts::report(a),
        "bearing" => bearings::report(a),
        "shaft" => shafts::report(a),
        "torque" => drives::torque_report(a),
        "belt" => drives::belt_report(a),
        "chain" => drives::chain_report(a),
        "sprocket" => sprockets::report(a),
        "bend" => sheetmetal::report(a),
        _ => Err(format!("Unbekannte Berechnung {name:?}. Verfügbar: {}", CALCULATIONS.iter().map(|c| c.0).collect::<Vec<_>>().join(", "))),
    }
}

pub(crate) fn positive(name: &str, v: f64) -> Result<f64, String> {
    if v.is_finite() && v > 0.0 { Ok(v) } else { Err(format!("{name} muss positiv sein.")) }
}
