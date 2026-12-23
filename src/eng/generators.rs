//! Parametric component generators. Each generator builds an ordinary part (sketches and
//! solid features), so the result is editable CAD geometry. The generator settings travel with
//! the part ([`crate::apps::AppsData::generator`]) and are mirrored as model parameters; after
//! a parameter changes, [`rebuild`] recomputes the generated features in place and keeps every
//! feature the user added afterwards.

use super::gears::{rack_outline, Internal, Spur};
use super::springs;
use super::Args;
use crate::kernel::math::{V2, V3};
use crate::model::assembly::AsmCType;
use crate::model::expr::Vars;
use crate::model::features::*;
use crate::sketch::sketch::{SkKind, Sketch};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GeneratorSpec {
    SpurGear {
        module: f64,
        teeth: u32,
        pressure_angle: f64,
        shift: f64,
        width: f64,
        bore: f64,
        /// backlash share: tooth thickness taken off on the reference circle, mm
        #[serde(default)]
        backlash: f64,
    },
    /// helical gear: normal module and pressure angle, helix angle β in degrees (> 0 right hand)
    HelicalGear {
        module: f64,
        teeth: u32,
        pressure_angle: f64,
        helix_angle: f64,
        shift: f64,
        width: f64,
        bore: f64,
        #[serde(default)]
        backlash: f64,
    },
    InternalGear {
        module: f64,
        teeth: u32,
        pressure_angle: f64,
        width: f64,
        outer_diameter: f64,
        #[serde(default)]
        backlash: f64,
    },
    Rack { module: f64, pressure_angle: f64, teeth: u32, width: f64, back: f64 },
    CompressionSpring { wire: f64, mean_diameter: f64, free_length: f64, coils: f64, left_handed: bool },
    Shaft { sections: Vec<(f64, f64)>, chamfer: f64 },
    /// deep groove ball bearing from catalogue envelope dimensions (bore d, outside D, width B);
    /// ball size, ball count and raceways are a display model
    BallBearing { bore: f64, outer: f64, width: f64 },
    /// roller chain sprocket, ISO 606 tooth form; pitch and roller diameter from the chain
    /// catalogue
    Sprocket { pitch: f64, roller: f64, teeth: u32, width: f64, bore: f64 },
}

/// Generated features refer to each other by their index in the generated list until ids are
/// assigned: `REF + k` stands for the k-th generated feature.
const REF: u64 = u64::MAX - 1024;

fn resolve(kind: &mut FeatureKind, ids: &[u64]) {
    if let FeatureKind::Pattern(p) = kind {
        for f in &mut p.features {
            if *f >= REF {
                if let Some(id) = ids.get((*f - REF) as usize) {
                    *f = *id;
                }
            }
        }
    }
}

/// Ball diameter and count of the display model: Dw = 0.3·(D − d) (a common proportion for
/// series 60/62 bearings), balls spaced at 1.3·Dw on the pitch circle.
pub fn bearing_balls(bore: f64, outer: f64) -> (f64, u32) {
    let dw = 0.3 * (outer - bore);
    let rm = (bore + outer) / 4.0;
    let z = ((std::f64::consts::TAU * rm / (1.3 * dw)).floor() as u32).max(6);
    (dw, z)
}

/// One generator parameter: model parameter name, value, unit and meaning.
pub struct Param {
    pub name: &'static str,
    pub value: f64,
    pub unit: &'static str,
    pub note: &'static str,
}

impl GeneratorSpec {
    pub fn label(&self) -> &'static str {
        match self {
            Self::SpurGear { .. } => "Stirnrad",
            Self::HelicalGear { .. } => "Schrägstirnrad",
            Self::InternalGear { .. } => "Hohlrad",
            Self::Rack { .. } => "Zahnstange",
            Self::Sprocket { .. } => "Kettenrad",
            Self::CompressionSpring { .. } => "Druckfeder",
            Self::Shaft { .. } => "Welle",
            Self::BallBearing { .. } => "Rillenkugellager",
        }
    }

    pub fn part_name(&self) -> String {
        match self {
            Self::SpurGear { module, teeth, .. } => format!("STIRNRAD_M{}_Z{}", n(*module), teeth),
            Self::HelicalGear { module, teeth, helix_angle, .. } => format!("SCHRAEGSTIRNRAD_M{}_Z{}_B{}", n(*module), teeth, n(*helix_angle)),
            Self::InternalGear { module, teeth, .. } => format!("HOHLRAD_M{}_Z{}", n(*module), teeth),
            Self::Rack { module, teeth, .. } => format!("ZAHNSTANGE_M{}_{}Z", n(*module), teeth),
            Self::Sprocket { pitch, teeth, .. } => format!("KETTENRAD_P{}_Z{}", n(*pitch), teeth),
            Self::CompressionSpring { wire, mean_diameter, free_length, .. } => format!("DRUCKFEDER_{}X{}X{}", n(*wire), n(*mean_diameter), n(*free_length)),
            Self::Shaft { sections, .. } => format!("WELLE_{}", n(sections.iter().map(|s| s.1).sum())),
            Self::BallBearing { bore, outer, width } => format!("RILLENKUGELLAGER_{}X{}X{}", n(*bore), n(*outer), n(*width)),
        }
    }

    /// Parameters mirrored into the part (numbers only; integers stay integral).
    pub fn params(&self) -> Vec<Param> {
        let p = |name, value, unit, note| Param { name, value, unit, note };
        match self {
            Self::SpurGear { module, teeth, pressure_angle, shift, width, bore, backlash } => vec![
                p("MODUL", *module, "mm", "Modul m"),
                p("ZAEHNE", *teeth as f64, "", "Zähnezahl z"),
                p("EINGRIFFSWINKEL", *pressure_angle, "°", "Eingriffswinkel α"),
                p("PROFILVERSCHIEBUNG", *shift, "", "Profilverschiebungsfaktor x"),
                p("BREITE", *width, "mm", "Zahnbreite b"),
                p("BOHRUNG", *bore, "mm", "Bohrungsdurchmesser (0 = keine)"),
                p("FLANKENSPIEL", *backlash, "mm", "Zahndickenabmaß am Teilkreis (Anteil am Verdrehflankenspiel)"),
            ],
            Self::HelicalGear { module, teeth, pressure_angle, helix_angle, shift, width, bore, backlash } => vec![
                p("MODUL", *module, "mm", "Normalmodul mn"),
                p("ZAEHNE", *teeth as f64, "", "Zähnezahl z"),
                p("EINGRIFFSWINKEL", *pressure_angle, "°", "Normaleingriffswinkel αn"),
                p("SCHRAEGUNG", *helix_angle, "°", "Schrägungswinkel β (negativ = linkssteigend)"),
                p("PROFILVERSCHIEBUNG", *shift, "", "Profilverschiebungsfaktor x"),
                p("BREITE", *width, "mm", "Zahnbreite b"),
                p("BOHRUNG", *bore, "mm", "Bohrungsdurchmesser (0 = keine)"),
                p("FLANKENSPIEL", *backlash, "mm", "Zahndickenabmaß am Teilkreis (Stirnschnitt)"),
            ],
            Self::InternalGear { module, teeth, pressure_angle, width, outer_diameter, backlash } => vec![
                p("MODUL", *module, "mm", "Modul m"),
                p("ZAEHNE", *teeth as f64, "", "Zähnezahl z"),
                p("EINGRIFFSWINKEL", *pressure_angle, "°", "Eingriffswinkel α"),
                p("BREITE", *width, "mm", "Zahnbreite b"),
                p("AUSSEN_D", *outer_diameter, "mm", "Außendurchmesser des Kranzes"),
                p("FLANKENSPIEL", *backlash, "mm", "Zahnlückenerweiterung am Teilkreis"),
            ],
            Self::Sprocket { pitch, roller, teeth, width, bore } => vec![
                p("TEILUNG", *pitch, "mm", "Kettenteilung p (Katalog)"),
                p("ROLLE_D", *roller, "mm", "Rollendurchmesser d1 (Katalog)"),
                p("ZAEHNE", *teeth as f64, "", "Zähnezahl z"),
                p("BREITE", *width, "mm", "Zahnbreite (Katalog: bf1)"),
                p("BOHRUNG", *bore, "mm", "Bohrungsdurchmesser (0 = keine)"),
            ],
            Self::Rack { module, pressure_angle, teeth, width, back } => vec![
                p("MODUL", *module, "mm", "Modul m"),
                p("EINGRIFFSWINKEL", *pressure_angle, "°", "Eingriffswinkel α"),
                p("ZAEHNE", *teeth as f64, "", "Anzahl Zähne"),
                p("BREITE", *width, "mm", "Zahnbreite b"),
                p("RUECKEN", *back, "mm", "Rückenhöhe unter dem Fußkreis"),
            ],
            Self::CompressionSpring { wire, mean_diameter, free_length, coils, .. } => vec![
                p("DRAHT_D", *wire, "mm", "Drahtdurchmesser d"),
                p("WINDUNG_D", *mean_diameter, "mm", "Mittlerer Windungsdurchmesser D"),
                p("LAENGE_L0", *free_length, "mm", "Ungespannte Länge L0"),
                p("WINDUNGEN", *coils, "", "Windungen der Wendel"),
            ],
            Self::Shaft { chamfer, .. } => vec![p("FASE", *chamfer, "mm", "Fase an den Wellenenden")],
            Self::BallBearing { bore, outer, width } => vec![
                p("BOHRUNG_D", *bore, "mm", "Bohrungsdurchmesser d (Katalog)"),
                p("AUSSEN_D", *outer, "mm", "Außendurchmesser D (Katalog)"),
                p("BREITE", *width, "mm", "Breite B (Katalog)"),
            ],
        }
    }

    /// The same generator with parameter values taken from `vars` (upper-case names).
    pub fn with_vars(&self, vars: &Vars) -> Result<GeneratorSpec, String> {
        let get = |k: &str, d: f64| vars.get(k).copied().unwrap_or(d);
        let int = |k: &str, d: u32| -> Result<u32, String> {
            let v = get(k, d as f64);
            if v.fract().abs() > 1e-9 || v < 1.0 {
                return Err(format!("{k} muss eine positive ganze Zahl sein."));
            }
            Ok(v as u32)
        };
        Ok(match self.clone() {
            Self::SpurGear { module, teeth, pressure_angle, shift, width, bore, backlash } => Self::SpurGear {
                module: get("MODUL", module),
                teeth: int("ZAEHNE", teeth)?,
                pressure_angle: get("EINGRIFFSWINKEL", pressure_angle),
                shift: get("PROFILVERSCHIEBUNG", shift),
                width: get("BREITE", width),
                bore: get("BOHRUNG", bore),
                backlash: get("FLANKENSPIEL", backlash),
            },
            Self::HelicalGear { module, teeth, pressure_angle, helix_angle, shift, width, bore, backlash } => Self::HelicalGear {
                module: get("MODUL", module),
                teeth: int("ZAEHNE", teeth)?,
                pressure_angle: get("EINGRIFFSWINKEL", pressure_angle),
                helix_angle: get("SCHRAEGUNG", helix_angle),
                shift: get("PROFILVERSCHIEBUNG", shift),
                width: get("BREITE", width),
                bore: get("BOHRUNG", bore),
                backlash: get("FLANKENSPIEL", backlash),
            },
            Self::InternalGear { module, teeth, pressure_angle, width, outer_diameter, backlash } => Self::InternalGear {
                module: get("MODUL", module),
                teeth: int("ZAEHNE", teeth)?,
                pressure_angle: get("EINGRIFFSWINKEL", pressure_angle),
                width: get("BREITE", width),
                outer_diameter: get("AUSSEN_D", outer_diameter),
                backlash: get("FLANKENSPIEL", backlash),
            },
            Self::Sprocket { pitch, roller, teeth, width, bore } => Self::Sprocket {
                pitch: get("TEILUNG", pitch),
                roller: get("ROLLE_D", roller),
                teeth: int("ZAEHNE", teeth)?,
                width: get("BREITE", width),
                bore: get("BOHRUNG", bore),
            },
            Self::Rack { module, pressure_angle, teeth, width, back } => Self::Rack {
                module: get("MODUL", module),
                pressure_angle: get("EINGRIFFSWINKEL", pressure_angle),
                teeth: int("ZAEHNE", teeth)?,
                width: get("BREITE", width),
                back: get("RUECKEN", back),
            },
            Self::CompressionSpring { wire, mean_diameter, free_length, coils, left_handed } => Self::CompressionSpring {
                wire: get("DRAHT_D", wire),
                mean_diameter: get("WINDUNG_D", mean_diameter),
                free_length: get("LAENGE_L0", free_length),
                coils: get("WINDUNGEN", coils),
                left_handed,
            },
            Self::Shaft { sections, chamfer } => Self::Shaft { sections, chamfer: get("FASE", chamfer) },
            Self::BallBearing { bore, outer, width } => Self::BallBearing { bore: get("BOHRUNG_D", bore), outer: get("AUSSEN_D", outer), width: get("BREITE", width) },
        })
    }

    /// The generated features, in order, as (name, kind).
    pub fn features(&self) -> Result<Vec<(String, FeatureKind)>, String> {
        let top = PlaneRef::Datum(TOP_ID);
        match self {
            Self::SpurGear { module, teeth, pressure_angle, shift, width, bore, backlash } => {
                pos("Zahnbreite", *width)?;
                let g = Spur::new(*module, *teeth, *pressure_angle, *shift)?.with_backlash(*backlash)?;
                let mut v = vec![("Verzahnung".to_string(), extrude(top, polygon(&g.outline(flank_points(*teeth))), "BREITE", *width, false))];
                if *bore > 0.0 {
                    if *bore >= 2.0 * g.rf() - 2.0 * module {
                        return Err("Die Bohrung ist zu groß für den Fußkreis (Restwand < 1·m).".into());
                    }
                    v.push(("Bohrung".into(), through_cut(Sketch::circle(bore / 2.0, 0.0, 0.0), *width)));
                }
                Ok(v)
            }
            Self::HelicalGear { module, teeth, pressure_angle, helix_angle, shift, width, bore, backlash } => {
                pos("Zahnbreite", *width)?;
                let g = Spur::helical(*module, *teeth, *pressure_angle, *helix_angle, *shift)?.with_backlash(*backlash)?;
                let k = g.twist_per_width() * helix_angle.signum();
                if (k * width).abs() >= 180.0 {
                    return Err("Die Zähne würden sich über die Breite um mehr als 180° verdrehen: kleinere Breite oder kleinerer Schrägungswinkel.".into());
                }
                let mut tooth = extrude(top, polygon(&g.outline(flank_points(*teeth))), "BREITE", *width, false);
                if let FeatureKind::Extrude(e) = &mut tooth {
                    // the turn follows the width parameter: φ = b·360°·tan β/(π d)
                    e.twist = Dim(format!("BREITE*{:.12}", k));
                }
                let mut v = vec![("Schrägverzahnung".to_string(), tooth)];
                if *bore > 0.0 {
                    if *bore >= 2.0 * g.rf() - 2.0 * module {
                        return Err("Die Bohrung ist zu groß für den Fußkreis (Restwand < 1·m).".into());
                    }
                    v.push(("Bohrung".into(), through_cut(Sketch::circle(bore / 2.0, 0.0, 0.0), *width)));
                }
                Ok(v)
            }
            Self::InternalGear { module, teeth, pressure_angle, width, outer_diameter, backlash } => {
                pos("Zahnbreite", *width)?;
                let g = Internal::new(*module, *teeth, *pressure_angle)?.with_backlash(*backlash)?;
                if *outer_diameter <= 2.0 * g.rf() + 2.0 * module {
                    return Err(format!("Der Außendurchmesser muss größer als {:.2} mm sein (Fußkreis + 2·m Kranz).", 2.0 * g.rf() + 2.0 * module));
                }
                Ok(vec![
                    ("Kranz".into(), extrude(top, Sketch::circle(outer_diameter / 2.0, 0.0, 0.0), "BREITE", *width, false)),
                    ("Innenverzahnung".into(), through_cut(polygon(&g.outline(flank_points(*teeth))), *width)),
                ])
            }
            Self::Sprocket { pitch, roller, teeth, width, bore } => {
                pos("Zahnbreite", *width)?;
                let s = super::sprockets::Sprocket::new(*pitch, *roller, *teeth)?;
                let pts = s.outline(if *teeth > 60 { 6 } else { 10 })?;
                let mut v = vec![("Verzahnung".to_string(), extrude(PlaneRef::Datum(TOP_ID), polygon(&pts), "BREITE", *width, false))];
                if *bore > 0.0 {
                    if *bore >= s.df() - 2.0 * pitch * 0.3 {
                        return Err("Die Bohrung ist zu groß für den Fußkreis.".into());
                    }
                    v.push(("Bohrung".into(), through_cut(Sketch::circle(bore / 2.0, 0.0, 0.0), *width)));
                }
                Ok(v)
            }
            Self::Rack { module, pressure_angle, teeth, width, back } => {
                pos("Zahnbreite", *width)?;
                let pts = rack_outline(*module, *pressure_angle, *teeth, *back)?;
                Ok(vec![("Zahnstange".into(), extrude(PlaneRef::Datum(FRONT_ID), polygon(&pts), "BREITE", *width, false))])
            }
            Self::CompressionSpring { wire, mean_diameter, free_length, coils, left_handed } => {
                let (d, dm, l0, nt) = (*wire, *mean_diameter, *free_length, *coils);
                pos("Drahtdurchmesser", d)?;
                pos("Windungen", nt)?;
                if dm <= d {
                    return Err("Der Windungsdurchmesser muss größer als der Draht sein.".into());
                }
                let pitch = (l0 - d) / nt;
                if pitch <= d * 1.0001 {
                    return Err(format!("L0 muss größer als (Windungen + 1)·d = {:.2} mm sein, sonst berühren sich die Windungen.", (nt + 1.0) * d));
                }
                // profile on VORNE: centreline = Y axis, the coil centre path at x = D/2
                let mut prof = Sketch::default();
                let (c0, c1) = (prof.add_point(V2::new(0.0, 0.0)), prof.add_point(V2::new(0.0, l0)));
                prof.add_entity(SkKind::Line, vec![c0, c1], 0.0, false, true);
                let (a, b) = (prof.add_point(V2::new(dm / 2.0, d / 2.0)), prof.add_point(V2::new(dm / 2.0, l0 - d / 2.0)));
                prof.add_line(a, b);
                let sec = Sketch::circle(d / 2.0, dm / 2.0, d / 2.0);
                Ok(vec![("Wendel".into(), FeatureKind::Helix(HelixDef { plane: Some(PlaneRef::Datum(FRONT_ID)), profile: prof, section: sec, pitch: Dim::v(pitch), left_handed: *left_handed, remove: false, pitch_points: vec![], volume: false }))])
            }
            Self::BallBearing { bore, outer, width } => {
                let (d, dd, b) = (*bore, *outer, *width);
                pos("Bohrung d", d)?;
                pos("Breite B", b)?;
                if dd <= d * 1.15 || dd - d < 4.0 {
                    return Err("Der Außendurchmesser muss deutlich größer als die Bohrung sein (D > 1,15·d und D − d ≥ 4 mm).".into());
                }
                let (dw, z) = bearing_balls(d, dd);
                if b < 1.05 * dw {
                    return Err(format!("Die Breite ist kleiner als die Kugel des Darstellungsmodells (Ø {:.2} mm).", dw));
                }
                let rm = (d + dd) / 4.0;
                let (a, h) = (0.515 * dw, 0.3 * dw);
                let yg = (a * a - h * h).sqrt();
                let axis = |sk: &mut Sketch| {
                    let (c0, c1) = (sk.add_point(V2::new(0.0, -b)), sk.add_point(V2::new(0.0, b)));
                    sk.add_entity(SkKind::Line, vec![c0, c1], 0.0, false, true);
                };
                // ring cross-sections with the raceway groove (radius 0.515·Dw about the ball
                // centre) sketched in, so the rings need no torus cut
                let mut outer_sk = Sketch::default();
                {
                    let xi = rm + h;
                    let p: Vec<i64> = [(xi, -b / 2.0), (dd / 2.0, -b / 2.0), (dd / 2.0, b / 2.0), (xi, b / 2.0), (xi, yg), (xi, -yg)].iter().map(|q| outer_sk.add_point(V2::new(q.0, q.1))).collect();
                    let c = outer_sk.add_point(V2::new(rm, 0.0));
                    outer_sk.add_line(p[0], p[1]);
                    outer_sk.add_line(p[1], p[2]);
                    outer_sk.add_line(p[2], p[3]);
                    outer_sk.add_line(p[3], p[4]);
                    outer_sk.add_arc(c, p[5], p[4]);
                    outer_sk.add_line(p[5], p[0]);
                }
                axis(&mut outer_sk);
                let mut inner_sk = Sketch::default();
                {
                    let xo = rm - h;
                    let p: Vec<i64> = [(d / 2.0, -b / 2.0), (xo, -b / 2.0), (xo, -yg), (xo, yg), (xo, b / 2.0), (d / 2.0, b / 2.0)].iter().map(|q| inner_sk.add_point(V2::new(q.0, q.1))).collect();
                    let c = inner_sk.add_point(V2::new(rm, 0.0));
                    inner_sk.add_line(p[0], p[1]);
                    inner_sk.add_line(p[1], p[2]);
                    inner_sk.add_arc(c, p[3], p[2]);
                    inner_sk.add_line(p[3], p[4]);
                    inner_sk.add_line(p[4], p[5]);
                    inner_sk.add_line(p[5], p[0]);
                }
                axis(&mut inner_sk);
                let revolve = |sk: Sketch| {
                    let FeatureKind::Revolve(mut rv) = FeatureKind::new_revolve() else { unreachable!() };
                    rv.plane = Some(PlaneRef::Datum(FRONT_ID));
                    rv.sketch = sk;
                    FeatureKind::Revolve(rv)
                };
                // one ball: a half disc turned about its own vertical diameter
                let r = dw / 2.0;
                let mut ball = Sketch::default();
                let (c, s0, e0) = (ball.add_point(V2::new(rm, 0.0)), ball.add_point(V2::new(rm, -r)), ball.add_point(V2::new(rm, r)));
                ball.add_arc(c, s0, e0);
                ball.add_line(e0, s0);
                let (a0, a1) = (ball.add_point(V2::new(rm, -r - 1.0)), ball.add_point(V2::new(rm, r + 1.0)));
                ball.add_entity(SkKind::Line, vec![a0, a1], 0.0, false, true);
                let FeatureKind::Pattern(mut pat) = FeatureKind::new_pattern() else { unreachable!() };
                pat.kind = PatternKind::Axis;
                pat.axis = AxisRef::WorldY;
                pat.axis_count = Dim::v(z as f64);
                pat.axis_angle = Dim::v(360.0 / z as f64);
                pat.features = vec![REF];
                // balls first: their unions stay small; the rings then join once each
                Ok(vec![
                    ("Kugel".into(), revolve(ball)),
                    ("Kugelsatz".into(), FeatureKind::Pattern(pat)),
                    ("Außenring".into(), revolve(outer_sk)),
                    ("Innenring".into(), revolve(inner_sk)),
                ])
            }
            Self::Shaft { sections, chamfer } => {
                if sections.is_empty() {
                    return Err("Die Welle braucht mindestens einen Absatz.".into());
                }
                for (dia, len) in sections {
                    pos("Absatzdurchmesser", *dia)?;
                    pos("Absatzlänge", *len)?;
                }
                let c = *chamfer;
                let (first, last) = (sections[0], sections[sections.len() - 1]);
                if c < 0.0 || c >= first.0.min(last.0) / 2.0 || c >= first.1.min(last.1) {
                    return Err("Die Fase ist zu groß für die Endabsätze.".into());
                }
                // half profile on VORNE, axis = Y
                let mut pts = vec![V2::new(0.0, 0.0), V2::new(first.0 / 2.0 - c, 0.0)];
                if c > 0.0 {
                    pts.push(V2::new(first.0 / 2.0, c));
                }
                let mut y = 0.0;
                for (i, (dia, len)) in sections.iter().enumerate() {
                    let r = dia / 2.0;
                    if i > 0 {
                        pts.push(V2::new(r, y));
                    }
                    y += len;
                    if i + 1 == sections.len() {
                        if c > 0.0 {
                            pts.push(V2::new(r, y - c));
                            pts.push(V2::new(r - c, y));
                        } else {
                            pts.push(V2::new(r, y));
                        }
                    } else {
                        pts.push(V2::new(r, y));
                    }
                }
                pts.push(V2::new(0.0, y));
                pts.dedup_by(|a, b| (*a - *b).length() < 1e-9);
                let mut sk = polygon(&pts);
                let (c0, c1) = (sk.add_point(V2::new(0.0, -1.0)), sk.add_point(V2::new(0.0, y + 1.0)));
                sk.add_entity(SkKind::Line, vec![c0, c1], 0.0, false, true);
                let FeatureKind::Revolve(mut rv) = FeatureKind::new_revolve() else { unreachable!() };
                rv.plane = Some(PlaneRef::Datum(FRONT_ID));
                rv.sketch = sk;
                Ok(vec![("Wellenkörper".into(), FeatureKind::Revolve(rv))])
            }
        }
    }
}

fn n(v: f64) -> String {
    let s = format!("{v}");
    s.replace('.', "_")
}

fn pos(what: &str, v: f64) -> Result<(), String> {
    if v.is_finite() && v > 0.0 { Ok(()) } else { Err(format!("{what} muss positiv sein.")) }
}

/// Points per involute flank: fewer for many teeth, so large gears stay light.
fn flank_points(z: u32) -> usize {
    if z > 120 { 4 } else if z > 60 { 6 } else { 8 }
}

fn polygon(pts: &[V2]) -> Sketch {
    let mut sk = Sketch::default();
    let ids: Vec<_> = pts.iter().map(|p| sk.add_point(*p)).collect();
    for i in 0..ids.len() {
        sk.add_line(ids[i], ids[(i + 1) % ids.len()]);
    }
    sk
}

fn extrude(plane: PlaneRef, sketch: Sketch, param: &str, depth: f64, remove: bool) -> FeatureKind {
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(plane);
    e.sketch = sketch;
    e.depth = if param.is_empty() { Dim::v(depth) } else { Dim(param.to_string()) };
    e.remove = remove;
    FeatureKind::Extrude(e)
}

/// A cut through the full width, sketched on the far face of the generated disc.
fn through_cut(sketch: Sketch, width: f64) -> FeatureKind {
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(TOP_ID));
    e.sketch = sketch;
    e.depth_type = DepthType::ThroughAll;
    e.depth = Dim::v(width);
    e.remove = true;
    FeatureKind::Extrude(e)
}

/// A new part holding the generated component.
pub fn generate(spec: &GeneratorSpec) -> Result<ModelData, String> {
    let feats = spec.features()?;
    let mut m = ModelData::new_part_template(&spec.part_name());
    for p in spec.params() {
        m.parameters.push(Parameter { name: p.name.into(), expr: format!("{}", p.value), note: format!("{} [{}] — Generator {}", p.note, p.unit, spec.label()), kind: Default::default(), unit: String::new() });
    }
    let ids: Vec<u64> = (0..feats.len() as u64).map(|k| m.next_id + k).collect();
    for (id, (name, mut kind)) in ids.iter().zip(feats) {
        resolve(&mut kind, &ids);
        m.features.push(Feature { id: *id, name, kind, suppressed: false, hidden: false });
    }
    m.next_id += ids.len() as u64;
    m.apps.generator = Some(Generated { spec: spec.clone(), features: ids });
    match spec {
        GeneratorSpec::SpurGear { .. } | GeneratorSpec::HelicalGear { .. } | GeneratorSpec::InternalGear { .. } => {
            m.appearance.color = [0.70, 0.72, 0.75];
            m.interface = vec![
                IfaceItem { name: "Radachse".into(), ty: AsmCType::Coincident, r: IfaceRef::Axis(6) },
                IfaceItem { name: "Stirnfläche".into(), ty: AsmCType::Coincident, r: IfaceRef::Surface { face: FaceRef { point: V3::ZERO, normal: -V3::Y, owner: None, key: None }, planar: true } },
            ];
        }
        GeneratorSpec::CompressionSpring { .. } => {
            m.appearance.color = [0.35, 0.36, 0.38];
            m.interface = vec![IfaceItem { name: "Federachse".into(), ty: AsmCType::Coincident, r: IfaceRef::Axis(6) }];
        }
        GeneratorSpec::BallBearing { .. } => {
            m.appearance.color = [0.74, 0.76, 0.79];
            m.interface = vec![IfaceItem { name: "Lagerachse".into(), ty: AsmCType::Coincident, r: IfaceRef::Axis(6) }];
        }
        GeneratorSpec::Shaft { .. } => {
            m.appearance.color = [0.62, 0.64, 0.67];
            m.interface = vec![IfaceItem { name: "Wellenachse".into(), ty: AsmCType::Coincident, r: IfaceRef::Axis(6) }];
        }
        GeneratorSpec::Rack { .. } => m.appearance.color = [0.70, 0.72, 0.75],
        GeneratorSpec::Sprocket { .. } => {
            m.appearance.color = [0.55, 0.57, 0.60];
            m.interface = vec![IfaceItem { name: "Radachse".into(), ty: AsmCType::Coincident, r: IfaceRef::Axis(6) }];
        }
    }
    Ok(m)
}

/// Generator settings stored with a part, and the ids of the features it made.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Generated {
    pub spec: GeneratorSpec,
    pub features: Vec<u64>,
}

/// Recompute the generated features from the part's current parameter values. Features the
/// user added are kept; generated features keep their ids so references to them survive.
pub fn rebuild(m: &ModelData) -> Result<ModelData, String> {
    let g = m.apps.generator.as_ref().ok_or("Das Teil wurde nicht von einem Generator erzeugt.")?;
    let vars = crate::model::regen::run(m).vars;
    let spec = g.spec.with_vars(&vars)?;
    let feats = spec.features()?;
    if feats.len() != g.features.len() {
        // a feature appears or disappears (a bore set to 0): rebuild the generated block
        let mut out = m.clone();
        let pos = g.features.first().and_then(|id| out.index_of(*id)).unwrap_or(out.features.len());
        out.features.retain(|f| !g.features.contains(&f.id));
        let ids: Vec<u64> = (0..feats.len())
            .map(|k| {
                g.features.get(k).copied().unwrap_or_else(|| {
                    out.next_id += 1;
                    out.next_id - 1
                })
            })
            .collect();
        for (k, (name, mut kind)) in feats.into_iter().enumerate() {
            resolve(&mut kind, &ids);
            out.features.insert((pos + k).min(out.features.len()), Feature { id: ids[k], name, kind, suppressed: false, hidden: false });
        }
        out.apps.generator = Some(Generated { spec, features: ids });
        return Ok(out);
    }
    let mut out = m.clone();
    for (id, (_, mut kind)) in g.features.iter().zip(feats) {
        resolve(&mut kind, &g.features);
        if let Some(i) = out.index_of(*id) {
            out.features[i].kind = kind;
        }
    }
    out.apps.generator = Some(Generated { spec, features: g.features.clone() });
    Ok(out)
}

/// Spring rate of a generated compression spring (EN 13906-1), with n = coils − 2 active
/// coils and the standard modulus of spring steel; None for other generators.
pub fn spring_rate(spec: &GeneratorSpec) -> Option<f64> {
    match spec {
        GeneratorSpec::CompressionSpring { wire, mean_diameter, coils, .. } if *coils > 2.0 => Some(springs::rate(springs::G_SPRING_STEEL, *wire, *mean_diameter, coils - 2.0)),
        _ => None,
    }
}

/// A generator spec from named arguments (CLI kind names: spur-gear, internal-gear, rack,
/// compression-spring, shaft with sections="DxL,DxL").
pub fn spec_from_args(kind: &str, a: &Args) -> Result<GeneratorSpec, String> {
    let f = |k: &str, d: Option<f64>| -> Result<f64, String> {
        match a.q(k, if k.contains("angle") { "deg" } else if k == "shift" || k == "coils" { "1" } else { "mm" })? {
            Some(v) => Ok(v),
            None => d.ok_or_else(|| format!("Der Wert {k} fehlt.")),
        }
    };
    let int = |k: &str, d: Option<i64>| -> Result<u32, String> {
        let v = a.int(k)?.or(d).ok_or_else(|| format!("Der Wert {k} fehlt."))?;
        u32::try_from(v).map_err(|_| format!("{k} muss positiv sein."))
    };
    Ok(match kind {
        "spur-gear" => GeneratorSpec::SpurGear { module: f("module", None)?, teeth: int("teeth", None)?, pressure_angle: f("pressure_angle", Some(20.0))?, shift: f("shift", Some(0.0))?, width: f("width", None)?, bore: f("bore", Some(0.0))?, backlash: f("backlash", Some(0.0))? },
        "helical-gear" => GeneratorSpec::HelicalGear { module: f("module", None)?, teeth: int("teeth", None)?, pressure_angle: f("pressure_angle", Some(20.0))?, helix_angle: f("helix_angle", None)?, shift: f("shift", Some(0.0))?, width: f("width", None)?, bore: f("bore", Some(0.0))?, backlash: f("backlash", Some(0.0))? },
        "internal-gear" => GeneratorSpec::InternalGear { module: f("module", None)?, teeth: int("teeth", None)?, pressure_angle: f("pressure_angle", Some(20.0))?, width: f("width", None)?, outer_diameter: f("outer_diameter", None)?, backlash: f("backlash", Some(0.0))? },
        "sprocket" => GeneratorSpec::Sprocket { pitch: f("pitch", None)?, roller: f("roller", None)?, teeth: int("teeth", None)?, width: f("width", None)?, bore: f("bore", Some(0.0))? },
        "rack" => GeneratorSpec::Rack { module: f("module", None)?, pressure_angle: f("pressure_angle", Some(20.0))?, teeth: int("teeth", None)?, width: f("width", None)?, back: f("back", None)? },
        "compression-spring" => GeneratorSpec::CompressionSpring {
            wire: f("wire", None)?,
            mean_diameter: f("mean_diameter", None)?,
            free_length: f("free_length", None)?,
            coils: f("coils", None)?,
            left_handed: a.text("hand").is_some_and(|h| h.eq_ignore_ascii_case("left")),
        },
        "ball-bearing" => GeneratorSpec::BallBearing { bore: f("bore", None)?, outer: f("outer", None)?, width: f("width", None)? },
        "shaft" => {
            let txt = a.text("sections").ok_or("sections=DxL,DxL,… fehlt.")?;
            let mut sections = Vec::new();
            for s in txt.split(',') {
                let (d, l) = s.split_once(['x', 'X']).ok_or_else(|| format!("Absatz {s:?} hat nicht die Form DurchmesserxLänge."))?;
                let p = |t: &str| t.trim().parse::<f64>().map_err(|_| format!("{t:?} ist keine Zahl."));
                sections.push((p(d)?, p(l)?));
            }
            GeneratorSpec::Shaft { sections, chamfer: f("chamfer", Some(0.0))? }
        }
        _ => return Err(format!("Unbekannte Bauteilart {kind:?}.")),
    })
}


/// Generator kinds with their inputs (key, default, label) for forms and help texts.
pub const KINDS: &[(&str, &str, &[(&str, &str, &str)])] = &[
    ("spur-gear", "Stirnrad (Evolvente)", &[("module", "2", "Modul m [mm]"), ("teeth", "24", "Zähnezahl z"), ("pressure_angle", "20", "Eingriffswinkel α [°]"), ("shift", "0", "Profilverschiebung x"), ("width", "10", "Zahnbreite b [mm]"), ("bore", "8", "Bohrung [mm] (0 = keine)"), ("backlash", "0", "Flankenspiel-Anteil js [mm] (Zahndickenabmaß)")]),
    ("helical-gear", "Schrägstirnrad", &[("module", "2", "Normalmodul mn [mm]"), ("teeth", "24", "Zähnezahl z"), ("pressure_angle", "20", "Normaleingriffswinkel αn [°]"), ("helix_angle", "15", "Schrägungswinkel β [°] (negativ = links)"), ("shift", "0", "Profilverschiebung x"), ("width", "12", "Zahnbreite b [mm]"), ("bore", "8", "Bohrung [mm] (0 = keine)"), ("backlash", "0", "Flankenspiel-Anteil js [mm] (Zahndickenabmaß)")]),
    ("internal-gear", "Hohlrad", &[("module", "1.5", "Modul m [mm]"), ("teeth", "60", "Zähnezahl z"), ("pressure_angle", "20", "Eingriffswinkel α [°]"), ("width", "12", "Zahnbreite b [mm]"), ("outer_diameter", "110", "Außendurchmesser [mm]"), ("backlash", "0", "Flankenspiel-Anteil js [mm] (Lückenerweiterung)")]),
    ("rack", "Zahnstange", &[("module", "2", "Modul m [mm]"), ("pressure_angle", "20", "Eingriffswinkel α [°]"), ("teeth", "10", "Anzahl Zähne"), ("width", "15", "Zahnbreite b [mm]"), ("back", "5", "Rückenhöhe [mm]")]),
    ("compression-spring", "Druckfeder", &[("wire", "2", "Drahtdurchmesser d [mm]"), ("mean_diameter", "20", "Mittlerer Durchmesser D [mm]"), ("free_length", "40", "Länge L0 [mm]"), ("coils", "8", "Windungen"), ("hand", "right", "Wicklung (right/left)")]),
    ("sprocket", "Kettenrad (ISO 606, Kettendaten aus Katalog)", &[("pitch", "12.7", "Teilung p [mm] (Katalog)"), ("roller", "8.51", "Rollendurchmesser d1 [mm] (Katalog)"), ("teeth", "20", "Zähnezahl z"), ("width", "7.2", "Zahnbreite [mm] (Katalog)"), ("bore", "10", "Bohrung [mm] (0 = keine)")]),
    ("ball-bearing", "Rillenkugellager (Katalogmaße)", &[("bore", "20", "Bohrung d [mm] (Katalog)"), ("outer", "47", "Außendurchmesser D [mm] (Katalog)"), ("width", "14", "Breite B [mm] (Katalog)")]),
    ("shaft", "Welle (abgesetzt)", &[("sections", "20x30,30x40,20x30", "Absätze Ø×Länge, kommagetrennt"), ("chamfer", "1", "Fase an den Enden [mm]")]),
];
