//! Settings of the advanced and experimental slicing features. Stored inside the process
//! profile (`Process::adv`) with `#[serde(default)]`, so profiles and projects written before
//! these features existed load unchanged with every feature off. `version` records the
//! schema; [`Advanced::migrate`] upgrades older stored values.

use crate::slicer::config::{Filament, InfillPattern};
use serde::{Deserialize, Serialize};

/// Current schema of [`Advanced`].
pub const ADV_VERSION: u32 = 1;

/// How the layers are shaped (one at a time; the planar default changes nothing).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum WarpMode {
    #[default]
    Planar,
    /// conical layers z = c + r·tan(angle) around a centre (B01 / I05)
    Conical,
    /// layers that follow the part's top surface, flat at the bed (A02 / C09)
    Curved,
    /// tilted layers of a belt printer (B09); needs a belt machine profile
    Belt,
}

impl WarpMode {
    pub const ALL: [WarpMode; 4] = [WarpMode::Planar, WarpMode::Conical, WarpMode::Curved, WarpMode::Belt];
    pub fn name(&self) -> &'static str {
        match self {
            WarpMode::Planar => "Planar (Standard)",
            WarpMode::Conical => "Konisch (experimentell)",
            WarpMode::Curved => "Gekrümmt, folgt der Oberseite (experimentell)",
            WarpMode::Belt => "Förderband (gekippte Schichten)",
        }
    }
}

/// Infill patterns beyond the classic ones. `Classic` uses `Process::infill_pattern`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum InfillExt {
    #[default]
    Classic,
    SchwarzP,
    SchwarzD,
    Neovius,
    Voronoi,
    /// body-centred cubic lattice (struts along the cube diagonals)
    Lattice,
    /// re-entrant honeycomb (negative Poisson ratio)
    Auxetic,
    /// implicit surface f(x, y, z) = 0 of a user expression
    Equation,
    /// parallel lines along a user direction on every layer
    Directional,
    /// lines traced along the principal stress directions of an imported stress field
    Stress,
}

impl InfillExt {
    pub const ALL: [InfillExt; 10] = [
        InfillExt::Classic,
        InfillExt::SchwarzP,
        InfillExt::SchwarzD,
        InfillExt::Neovius,
        InfillExt::Voronoi,
        InfillExt::Lattice,
        InfillExt::Auxetic,
        InfillExt::Equation,
        InfillExt::Directional,
        InfillExt::Stress,
    ];
    pub fn name(&self) -> &'static str {
        match self {
            InfillExt::Classic => "Klassisch (Füllmuster oben)",
            InfillExt::SchwarzP => "TPMS Schwarz Primitive",
            InfillExt::SchwarzD => "TPMS Schwarz Diamond",
            InfillExt::Neovius => "TPMS Neovius",
            InfillExt::Voronoi => "Voronoi (zellular)",
            InfillExt::Lattice => "Gitter-Struktur (BCC)",
            InfillExt::Auxetic => "Auxetisch (re-entrant)",
            InfillExt::Equation => "Eigene Gleichung f(x,y,z)",
            InfillExt::Directional => "Richtungsgebunden",
            InfillExt::Stress => "Spannungslinien (Feld-Import)",
        }
    }
}

/// Spatial density field for gradient / adaptive infill (C02 / C07).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum DensityField {
    #[default]
    Uniform,
    /// linear from `density_min` at the low end of `gradient_axis` to `density_max`
    Linear,
    /// dense next to the walls, sparse in the core (distance to the wall)
    WallDistance,
    /// from the stress field magnitude (C01)
    Stress,
}

impl DensityField {
    pub const ALL: [DensityField; 4] = [DensityField::Uniform, DensityField::Linear, DensityField::WallDistance, DensityField::Stress];
    pub fn name(&self) -> &'static str {
        match self {
            DensityField::Uniform => "Gleichmäßig",
            DensityField::Linear => "Linearer Verlauf",
            DensityField::WallDistance => "Dicht an den Wänden",
            DensityField::Stress => "Nach Spannungsfeld",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Axis {
    X,
    Y,
    #[default]
    Z,
}

impl Axis {
    pub const ALL: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];
    pub fn name(&self) -> &'static str {
        match self {
            Axis::X => "X",
            Axis::Y => "Y",
            Axis::Z => "Z",
        }
    }
}

/// Surface texture of the outer wall (D03..D06).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Texture {
    #[default]
    None,
    /// fine grooves along `texture_angle` (brushed metal look)
    Brushed,
    /// over-under basket weave
    Woven,
    /// diamond knurl
    Knurl,
    /// horizontal ripples
    Ripple,
    /// grayscale image mapped around the part (white = out, black = in)
    Image,
}

impl Texture {
    pub const ALL: [Texture; 6] = [Texture::None, Texture::Brushed, Texture::Woven, Texture::Knurl, Texture::Ripple, Texture::Image];
    pub fn name(&self) -> &'static str {
        match self {
            Texture::None => "Keine",
            Texture::Brushed => "Gebürstet",
            Texture::Woven => "Gewebt",
            Texture::Knurl => "Rändel",
            Texture::Ripple => "Wellen",
            Texture::Image => "Bild (Graustufen)",
        }
    }
}

/// Shape of a modifier volume (A08).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum ModShape {
    #[default]
    Box,
    Sphere,
    /// vertical cylinder
    Cylinder,
}

impl ModShape {
    pub const ALL: [ModShape; 3] = [ModShape::Box, ModShape::Sphere, ModShape::Cylinder];
    pub fn name(&self) -> &'static str {
        match self {
            ModShape::Box => "Quader",
            ModShape::Sphere => "Kugel",
            ModShape::Cylinder => "Zylinder",
        }
    }
}

/// A modifier volume: a region of the part (printer coordinates) whose settings differ.
/// Modifiers apply in list order; a later modifier wins where they overlap (deterministic
/// precedence), and a value left at `None` keeps what applies below it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Modifier {
    pub name: String,
    pub enabled: bool,
    pub shape: ModShape,
    /// centre of the volume (mm, printer coordinates)
    pub center: [f64; 3],
    /// half extents (box), radius in [0] (sphere, cylinder) and half height in [2] (cylinder)
    pub size: [f64; 3],
    pub infill_density: Option<f64>,
    pub infill_pattern: Option<InfillPattern>,
    pub infill_ext: Option<InfillExt>,
    /// extruder used for the infill inside (functional material placement, F05)
    pub tool: Option<u8>,
    /// print everything inside solid
    pub solid: bool,
}

impl Default for Modifier {
    fn default() -> Self {
        Modifier {
            name: "Modifikator".into(),
            enabled: true,
            shape: ModShape::Box,
            center: [130.0, 130.0, 5.0],
            size: [10.0, 10.0, 5.0],
            infill_density: Some(0.5),
            infill_pattern: None,
            infill_ext: None,
            tool: None,
            solid: false,
        }
    }
}

impl Modifier {
    /// The modifier's cross-section at height z as a polygon (None when z misses it).
    pub fn section(&self, z: f64) -> Option<crate::slicer::poly::Shapes> {
        if !self.enabled {
            return None;
        }
        let [cx, cy, cz] = self.center;
        let circle = |r: f64| -> crate::slicer::poly::Shapes {
            let n = 64;
            vec![vec![(0..n)
                .map(|i| {
                    let a = std::f64::consts::TAU * i as f64 / n as f64;
                    [cx + r * a.cos(), cy + r * a.sin()]
                })
                .collect()]]
        };
        match self.shape {
            ModShape::Box => {
                let [hx, hy, hz] = self.size;
                ((z - cz).abs() <= hz && hx > 0.0 && hy > 0.0).then(|| crate::slicer::poly::rect(cx - hx, cy - hy, cx + hx, cy + hy))
            }
            ModShape::Sphere => {
                let r = self.size[0];
                let dz = z - cz;
                (dz.abs() < r).then(|| circle((r * r - dz * dz).sqrt()))
            }
            ModShape::Cylinder => ((z - cz).abs() <= self.size[2] && self.size[0] > 0.0).then(|| circle(self.size[0])),
        }
    }
}

/// A Z band printed with another sparse pattern (hybrid infill by layer, C14).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InfillBand {
    pub z_from: f64,
    pub z_to: f64,
    pub pattern: InfillPattern,
    pub ext: InfillExt,
}

impl Default for InfillBand {
    fn default() -> Self {
        InfillBand { z_from: 0.0, z_to: 10.0, pattern: InfillPattern::Gyroid, ext: InfillExt::Classic }
    }
}

/// The settings of every advanced feature. Feature IDs refer to the implementation ledger in
/// `docs/SLICER_ADVANCED_LEDGER.md`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Advanced {
    pub version: u32,
    // ---- A03 adaptive layer height ----
    pub adaptive_layers: bool,
    /// largest allowed stair-step (cusp) height, mm
    pub cusp: f64,
    pub adaptive_min: f64,
    pub adaptive_max: f64,
    /// largest ratio between neighbouring layer heights (smooth transitions)
    pub adaptive_ratio: f64,
    // ---- A04 variable extrusion width ----
    pub gap_fill: bool,
    /// narrowest and widest gap-fill bead, fractions of the nozzle diameter
    pub gap_min: f64,
    pub gap_max: f64,
    // ---- A08 regional overrides ----
    pub modifiers: Vec<Modifier>,
    // ---- A09 local layer subdivision ----
    /// outer wall printed in this many sublayers on steep, shallow-sloped walls (1 = off)
    pub outer_sublayers: u32,
    /// subdivide only where the wall slope is flatter than this (degrees from horizontal)
    pub sublayer_slope: f64,
    // ---- B02 / A10 brick layers ----
    pub brick_layers: bool,
    // ---- B03 arc overhangs ----
    pub arc_overhang: bool,
    pub arc_speed: f64,
    /// largest overhang area printed with arcs (mm²) on one layer
    pub arc_max_area: f64,
    // ---- A01 / A11 / B04 non-planar top surfaces ----
    pub nonplanar_top: bool,
    /// steepest surface printed conformally, degrees from horizontal
    pub np_max_angle: f64,
    /// conformal shells under the surface
    pub np_shells: u32,
    pub np_ironing: bool,
    // ---- A02 / B01 / B09 warped layers ----
    pub warp: WarpMode,
    /// cone angle, degrees (negative: the cone falls outward, for outward overhangs)
    pub cone_angle: f64,
    /// cone axis in XY (None = centre of the part)
    pub cone_center: Option<[f64; 2]>,
    /// steepest layer slope a curved warp may produce, degrees
    pub warp_max_slope: f64,
    // ---- C infill ----
    pub infill_ext: InfillExt,
    /// cell size of TPMS / lattice / Voronoi / auxetic cells, mm (0 = from the density)
    pub cell_size: f64,
    pub voronoi_seed: u64,
    /// implicit surface for InfillExt::Equation, in x, y, z (mm) with sin cos tan abs sqrt
    /// min max pow floor exp ln, operators + - * / ^ and constants pi, e, cell
    pub equation: String,
    pub directional_angle: f64,
    pub density_field: DensityField,
    pub density_min: f64,
    pub density_max: f64,
    pub gradient_axis: Axis,
    /// distance over which WallDistance falls from max to min, mm
    pub gradient_distance: f64,
    pub infill_bands: Vec<InfillBand>,
    /// stress field file (CSV: x,y,z,sx,sy,sz,txy,tyz,tzx in mm and MPa)
    pub stress_file: String,
    // ---- D surface ----
    pub scarf_seam: bool,
    pub scarf_length: f64,
    /// height the ramp starts at, fraction of the layer height
    pub scarf_start: f64,
    pub seam_stagger: bool,
    pub seam_stagger_step: f64,
    pub seam_scored: bool,
    pub seam_w_visibility: f64,
    pub seam_w_curvature: f64,
    pub seam_w_travel: f64,
    pub texture: Texture,
    /// peak displacement of the texture, mm (negative engraves into the wall)
    pub texture_depth: f64,
    pub texture_period: f64,
    pub texture_angle: f64,
    pub texture_image: String,
    /// size of the image on the part: width around the perimeter, height in Z (mm)
    pub texture_image_size: [f64; 2],
    pub texture_z_from: f64,
    pub adaptive_ironing: bool,
    // ---- E supports ----
    pub support_adaptive: bool,
    pub support_min_spacing: f64,
    pub support_max_spacing: f64,
    pub support_minimal_contact: bool,
    // ---- F multi material ----
    /// filaments of extruders 1.. (extruder 0 uses the main filament)
    pub tool_filaments: Vec<Filament>,
    /// volume purged at every tool change, mm³
    pub purge_volume: f64,
    pub purge_to_infill: bool,
    pub material_interlock: bool,
    // ---- G engineering ----
    /// shrinkage compensation, percent (positive scales the part up)
    pub shrink_xy: f64,
    pub shrink_z: f64,
    /// hole (inner contour) compensation, mm added to the radius
    pub hole_comp: f64,
    /// target part mass, g (0 = off): the infill density is solved for it
    pub target_mass: f64,
    // ---- H motion ----
    pub arc_fitting: bool,
    pub arc_tolerance: f64,
    pub dynamic_accel: bool,
    pub adaptive_pa: bool,
    /// H05 calibration: (volumetric flow mm³/s, pressure advance) points, at least two
    pub pa_points: Vec<[f64; 2]>,
    pub dynamic_cooling: bool,
    pub compress: bool,
    pub thermal_order: bool,
    /// nozzle travel above everything printed so far when a layer has non-planar paths
    pub safe_travel_clearance: f64,
    // ---- B10 sequential ----
    pub sequential: bool,
    // ---- B07 ----
    pub optimize_order: bool,
}

impl Default for Advanced {
    fn default() -> Self {
        Advanced {
            version: ADV_VERSION,
            adaptive_layers: false,
            cusp: 0.1,
            adaptive_min: 0.08,
            adaptive_max: 0.28,
            adaptive_ratio: 1.3,
            gap_fill: false,
            gap_min: 0.3,
            gap_max: 2.0,
            modifiers: vec![],
            outer_sublayers: 1,
            sublayer_slope: 35.0,
            brick_layers: false,
            arc_overhang: false,
            arc_speed: 5.0,
            arc_max_area: 2500.0,
            nonplanar_top: false,
            np_max_angle: 15.0,
            np_shells: 2,
            np_ironing: false,
            warp: WarpMode::Planar,
            cone_angle: -15.0,
            cone_center: None,
            warp_max_slope: 20.0,
            infill_ext: InfillExt::Classic,
            cell_size: 0.0,
            voronoi_seed: 1,
            equation: "sin(2*pi*x/cell)*cos(2*pi*y/cell) + sin(2*pi*z/cell)".into(),
            directional_angle: 0.0,
            density_field: DensityField::Uniform,
            density_min: 0.1,
            density_max: 0.4,
            gradient_axis: Axis::Z,
            gradient_distance: 6.0,
            infill_bands: vec![],
            stress_file: String::new(),
            scarf_seam: false,
            scarf_length: 10.0,
            scarf_start: 0.5,
            seam_stagger: false,
            seam_stagger_step: 2.0,
            seam_scored: false,
            seam_w_visibility: 1.0,
            seam_w_curvature: 1.0,
            seam_w_travel: 0.2,
            texture: Texture::None,
            texture_depth: 0.3,
            texture_period: 2.0,
            texture_angle: 45.0,
            texture_image: String::new(),
            texture_image_size: [40.0, 20.0],
            texture_z_from: 0.0,
            adaptive_ironing: false,
            support_adaptive: false,
            support_min_spacing: 1.5,
            support_max_spacing: 5.0,
            support_minimal_contact: false,
            tool_filaments: vec![],
            purge_volume: 60.0,
            purge_to_infill: false,
            material_interlock: false,
            shrink_xy: 0.0,
            shrink_z: 0.0,
            hole_comp: 0.0,
            target_mass: 0.0,
            arc_fitting: false,
            arc_tolerance: 0.02,
            dynamic_accel: false,
            adaptive_pa: false,
            pa_points: vec![],
            dynamic_cooling: false,
            compress: false,
            thermal_order: false,
            safe_travel_clearance: 1.0,
            sequential: false,
            optimize_order: false,
        }
    }
}

impl Advanced {
    /// Upgrades values stored by an older schema (currently only stamps the version).
    pub fn migrate(&mut self) {
        if self.version < ADV_VERSION {
            self.version = ADV_VERSION;
        }
    }
    /// Whether any feature that changes the tool paths is on.
    pub fn any(&self) -> bool {
        *self != Advanced { version: self.version, ..Advanced::default() }
    }
    /// Problems in the advanced values that stop slicing.
    pub fn validate(&self, nozzle: f64) -> Vec<String> {
        let mut e = vec![];
        let pos = |v: f64| v.is_finite() && v > 0.0;
        if self.adaptive_layers {
            if !pos(self.cusp) || !pos(self.adaptive_min) || self.adaptive_max < self.adaptive_min {
                e.push("Adaptive Schichthöhe: Stufenhöhe und Grenzen müssen positiv sein (min ≤ max).".into());
            }
            if self.adaptive_max > nozzle * 0.85 {
                e.push(format!("Adaptive Schichthöhe: höchstens {:.2} mm für diese Düse.", nozzle * 0.85));
            }
            if !(1.0..=3.0).contains(&self.adaptive_ratio) {
                e.push("Adaptive Schichthöhe: Übergangsverhältnis zwischen 1 und 3.".into());
            }
        }
        if self.gap_fill && !(self.gap_min > 0.0 && self.gap_max > self.gap_min && self.gap_max <= 3.0) {
            e.push("Spaltfüllung: Breiten zwischen 0 und 3 × Düse, min < max.".into());
        }
        if self.nonplanar_top && !(1.0..=60.0).contains(&self.np_max_angle) {
            e.push("Nicht-planare Oberseiten: Winkel zwischen 1° und 60°.".into());
        }
        if self.warp == WarpMode::Conical && !(self.cone_angle.abs() > 0.5 && self.cone_angle.abs() <= 60.0) {
            e.push("Konische Schichten: Kegelwinkel zwischen 0,5° und 60° (Betrag).".into());
        }
        if !(0.0..=1.0).contains(&self.density_min) || !(0.0..=1.0).contains(&self.density_max) {
            e.push("Dichteverlauf: Werte zwischen 0 und 100 %.".into());
        }
        if self.cell_size < 0.0 || !self.cell_size.is_finite() {
            e.push("Zellgröße darf nicht negativ sein.".into());
        }
        if self.infill_ext == InfillExt::Equation {
            if let Err(m) = super::expr::Expr::parse(&self.equation) {
                e.push(format!("Eigene Gleichung: {}", m));
            }
        }
        if self.scarf_seam && !(pos(self.scarf_length) && (0.0..1.0).contains(&self.scarf_start)) {
            e.push("Schäl-Naht: Länge > 0 und Starthöhe zwischen 0 und 100 %.".into());
        }
        if self.texture != Texture::None && (self.texture_depth.abs() > nozzle * 2.0 || !pos(self.texture_period)) {
            e.push(format!("Textur: Tiefe höchstens {:.2} mm, Periode > 0.", nozzle * 2.0));
        }
        if self.shrink_xy.abs() > 10.0 || self.shrink_z.abs() > 10.0 {
            e.push("Schrumpfausgleich: höchstens ±10 %.".into());
        }
        if self.hole_comp.abs() > 1.0 {
            e.push("Lochausgleich: höchstens ±1 mm.".into());
        }
        if self.arc_fitting && !(0.001..=0.5).contains(&self.arc_tolerance) {
            e.push("Bogen-Annäherung: Toleranz zwischen 0,001 und 0,5 mm.".into());
        }
        if self.support_adaptive && !(pos(self.support_min_spacing) && self.support_max_spacing >= self.support_min_spacing) {
            e.push("Adaptive Stützendichte: Abstände > 0, min ≤ max.".into());
        }
        if self.purge_volume < 0.0 {
            e.push("Spülvolumen darf nicht negativ sein.".into());
        }
        for (i, m) in self.modifiers.iter().enumerate() {
            if m.size.iter().any(|v| !v.is_finite() || *v < 0.0) || m.center.iter().any(|v| !v.is_finite()) {
                e.push(format!("Modifikator {}: ungültige Größe oder Lage.", i + 1));
            }
            if m.infill_density.is_some_and(|d| !(0.0..=1.0).contains(&d)) {
                e.push(format!("Modifikator {}: Dichte zwischen 0 und 100 %.", i + 1));
            }
        }
        e
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_profiles_load_with_features_off() {
        // a process stored before the advanced block existed
        let q: crate::slicer::config::Process = serde_json::from_str(r#"{"name":"alt","layer_height":0.2}"#).unwrap();
        assert_eq!(q.adv, Advanced::default());
        assert!(!q.adv.any());
        // round trip keeps every value
        let mut a = Advanced { nonplanar_top: true, modifiers: vec![Modifier::default()], ..Default::default() };
        a.version = 0;
        let s = serde_json::to_string(&a).unwrap();
        let mut b: Advanced = serde_json::from_str(&s).unwrap();
        assert_eq!(a, b);
        b.migrate();
        assert_eq!(b.version, ADV_VERSION);
        assert!(b.any());
    }

    #[test]
    fn modifier_sections() {
        let m = Modifier { shape: ModShape::Sphere, center: [0.0, 0.0, 10.0], size: [5.0, 0.0, 0.0], ..Default::default() };
        assert!(m.section(16.0).is_none());
        let a = crate::slicer::poly::area(&m.section(10.0).unwrap());
        assert!((a - std::f64::consts::PI * 25.0).abs() < 0.2);
        let b = Modifier { shape: ModShape::Box, center: [0.0, 0.0, 0.0], size: [1.0, 2.0, 3.0], ..Default::default() };
        assert!((crate::slicer::poly::area(&b.section(2.9).unwrap()) - 8.0).abs() < 1e-9);
        assert!(b.section(3.1).is_none());
    }
}
