//! Machine capability model: what a printer can physically and logically do beyond planar
//! three-axis printing. Stored in the printer profile (`Printer::caps`, serde default), so old
//! printer files load as a conventional three-axis machine with conservative values.
//!
//! The print head is modelled as rotationally symmetric around the nozzle axis:
//! a tip of radius `tip_radius` at the nozzle orifice, a cone whose flank rises at
//! `flank_angle` above horizontal up to `nozzle_length` (the free nozzle length below the
//! heater block or fan duct), then a flat-bottomed block of radius `head_radius`. Above the
//! block, a gantry beam at `gantry_height` spans the whole bed in X (sequential printing).

use crate::slicer::config::{Flavor, Printer};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Kinematics {
    /// Cartesian / CoreXY / delta: a vertical nozzle moving in X, Y, Z
    #[default]
    ThreeAxis,
    /// gantry tilted by `belt_angle` over an endless belt that is the Z axis
    Belt,
    /// three linear axes plus a trunnion table: A tilts about X, C rotates about the table
    /// normal (tool stays vertical)
    FiveAxisAC,
}

impl Kinematics {
    pub const ALL: [Kinematics; 3] = [Kinematics::ThreeAxis, Kinematics::Belt, Kinematics::FiveAxisAC];
    pub fn name(&self) -> &'static str {
        match self {
            Kinematics::ThreeAxis => "3 Achsen (kartesisch, CoreXY, Delta)",
            Kinematics::Belt => "Förderband (gekippte Brücke)",
            Kinematics::FiveAxisAC => "5 Achsen (Dreh-Schwenk-Tisch A/C)",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MachineCaps {
    pub kinematics: Kinematics,
    /// gantry angle above the belt (belt printers), degrees
    pub belt_angle: f64,
    /// firmware accepts G2/G3 (Marlin ARC_SUPPORT, Klipper [gcode_arcs], RRF, Bambu)
    pub arcs: bool,
    /// head geometry (see the module documentation), mm and degrees
    pub tip_radius: f64,
    pub flank_angle: f64,
    pub nozzle_length: f64,
    pub head_radius: f64,
    /// the head geometry was measured on this machine (required for non-planar printing)
    pub head_measured: bool,
    /// height of the X gantry's underside above the nozzle tip (sequential printing)
    pub gantry_height: f64,
    /// radius around the nozzle that the carriage, fans and cables need (sequential)
    pub carriage_radius: f64,
    /// number of extruders / tools
    pub tools: u32,
    /// XY offset of every tool from tool 0 (mm); missing entries are 0
    pub tool_offsets: Vec<[f64; 2]>,
    /// a mixing hot end (several filaments into one nozzle, M163/M164 or M567)
    pub mixing: bool,
    /// five axis: tilt limits of A (degrees) and the table's pivot point (printer coords)
    pub a_min: f64,
    pub a_max: f64,
    pub pivot: [f64; 3],
}

impl Default for MachineCaps {
    fn default() -> Self {
        MachineCaps {
            kinematics: Kinematics::ThreeAxis,
            belt_angle: 45.0,
            arcs: false,
            tip_radius: 0.5,
            flank_angle: 45.0,
            nozzle_length: 3.0,
            head_radius: 18.0,
            head_measured: false,
            gantry_height: 25.0,
            carriage_radius: 35.0,
            tools: 1,
            tool_offsets: vec![],
            mixing: false,
            a_min: -90.0,
            a_max: 90.0,
            pivot: [0.0, 0.0, 0.0],
        }
    }
}

impl MachineCaps {
    /// Sensible capabilities for a firmware (arcs are only assumed where the firmware supports
    /// them out of the box).
    pub fn for_flavor(f: Flavor) -> MachineCaps {
        MachineCaps { arcs: matches!(f, Flavor::RepRapFirmware | Flavor::Bambu), ..Default::default() }
    }
    /// Height of the head's underside above the nozzle tip at horizontal distance `d` from the
    /// nozzle axis: printed material taller than this collides. Infinity outside the head.
    pub fn head_clearance(&self, d: f64) -> f64 {
        if d <= self.tip_radius {
            return 0.0;
        }
        let cone = (d - self.tip_radius) * self.flank_angle.to_radians().tan();
        if cone < self.nozzle_length {
            cone
        } else if d <= self.head_radius {
            self.nozzle_length
        } else {
            f64::INFINITY
        }
    }
    pub fn tool_offset(&self, t: u8) -> [f64; 2] {
        self.tool_offsets.get(t as usize).copied().unwrap_or([0.0, 0.0])
    }
}

/// Every feature of the specification, by ledger ID.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Feature {
    NonPlanarTop,
    Conical,
    Curved,
    Belt,
    BrickLayers,
    ArcOverhang,
    ArcFitting,
    AdaptivePa,
    MultiTool,
    FiveAxis,
    Sequential,
}

/// Whether a feature can run on the selected machine.
#[derive(Clone, Debug, PartialEq)]
pub enum Gate {
    Available,
    /// works, but is experimental and not validated on hardware
    Experimental,
    /// cannot run here; the text says why
    Blocked(String),
}

impl Gate {
    pub fn allowed(&self) -> bool {
        !matches!(self, Gate::Blocked(_))
    }
    pub fn reason(&self) -> Option<&str> {
        match self {
            Gate::Blocked(r) => Some(r),
            _ => None,
        }
    }
}

/// Capability check for one feature on a printer.
pub fn gate(p: &Printer, f: Feature) -> Gate {
    let c = &p.caps;
    let three = c.kinematics == Kinematics::ThreeAxis;
    match f {
        Feature::NonPlanarTop | Feature::Curved | Feature::Conical => {
            if c.kinematics == Kinematics::Belt {
                Gate::Blocked("Auf Förderband-Druckern sind die Schichten schon gekippt; gekrümmte Schichten werden dort nicht unterstützt.".into())
            } else if !c.head_measured {
                Gate::Blocked("Kopfgeometrie nicht vermessen: im Drucker-Dialog Düsenlänge, Flankenwinkel und Kopfradius messen und bestätigen.".into())
            } else if c.nozzle_length < 1.0 {
                Gate::Blocked(format!("Freie Düsenlänge {:.1} mm ist zu kurz für nicht-planare Bahnen (mindestens 1 mm).", c.nozzle_length))
            } else {
                Gate::Experimental
            }
        }
        Feature::Belt => {
            if c.kinematics == Kinematics::Belt {
                Gate::Experimental
            } else {
                Gate::Blocked("Nur für Drucker mit Förderband (Kinematik „Förderband“ im Drucker-Dialog).".into())
            }
        }
        Feature::BrickLayers | Feature::ArcOverhang => {
            if three {
                Gate::Experimental
            } else {
                Gate::Blocked("Nur auf 3-Achs-Druckern mit planaren Schichten.".into())
            }
        }
        Feature::ArcFitting => {
            if c.arcs {
                Gate::Available
            } else {
                Gate::Blocked(match p.flavor {
                    Flavor::Klipper => "Klipper braucht [gcode_arcs] in printer.cfg; danach „G2/G3 unterstützt“ im Drucker-Dialog einschalten.".into(),
                    Flavor::Marlin => "Marlin braucht ARC_SUPPORT; danach „G2/G3 unterstützt“ im Drucker-Dialog einschalten.".into(),
                    _ => "Die Firmware ist nicht als G2/G3-fähig eingetragen.".into(),
                })
            }
        }
        Feature::AdaptivePa => match p.flavor {
            Flavor::Klipper | Flavor::Marlin | Flavor::RepRapFirmware => Gate::Available,
            Flavor::Bambu => Gate::Blocked("Bambu-Firmware regelt Pressure Advance selbst (keine doppelte Kompensation).".into()),
        },
        Feature::MultiTool => {
            if p.flavor == Flavor::Bambu {
                Gate::Blocked("Bambu-AMS wechselt mit einer eigenen Wechselsequenz, die SolidWork nicht schreibt – mehrfarbig in Bambu Studio slicen.".into())
            } else if c.tools >= 2 {
                Gate::Available
            } else {
                Gate::Blocked("Der Drucker hat nur ein Werkzeug (Anzahl Werkzeuge im Drucker-Dialog).".into())
            }
        }
        Feature::FiveAxis => {
            if c.kinematics == Kinematics::FiveAxisAC {
                Gate::Experimental
            } else {
                Gate::Blocked("Nur für 5-Achs-Maschinen (Kinematik „5 Achsen“).".into())
            }
        }
        Feature::Sequential => {
            if three && c.gantry_height > 0.0 && c.carriage_radius > 0.0 {
                Gate::Available
            } else {
                Gate::Blocked("Braucht Brückenhöhe und Wagenradius des Druckkopfs (Drucker-Dialog).".into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn head_envelope() {
        let c = MachineCaps { tip_radius: 0.5, flank_angle: 45.0, nozzle_length: 3.0, head_radius: 18.0, ..Default::default() };
        assert_eq!(c.head_clearance(0.3), 0.0);
        assert!((c.head_clearance(2.5) - 2.0).abs() < 1e-12);
        assert_eq!(c.head_clearance(10.0), 3.0);
        assert!(c.head_clearance(19.0).is_infinite());
    }

    #[test]
    fn gates_follow_the_machine() {
        let mut p = crate::slicer::printers::artillery_m1_pro();
        assert!(!gate(&p, Feature::NonPlanarTop).allowed());
        p.caps.head_measured = true;
        assert_eq!(gate(&p, Feature::NonPlanarTop), Gate::Experimental);
        assert!(!gate(&p, Feature::Belt).allowed());
        assert!(!gate(&p, Feature::FiveAxis).allowed());
        assert!(!gate(&p, Feature::ArcFitting).allowed());
        p.caps.arcs = true;
        assert!(gate(&p, Feature::ArcFitting).allowed());
        p.caps.kinematics = Kinematics::Belt;
        assert!(gate(&p, Feature::Belt).allowed() && !gate(&p, Feature::NonPlanarTop).allowed());
    }
}
