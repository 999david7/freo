//! Live-Simulation studies stored with the part: study type, material, constraints and loads.
//! Units follow the model: mm, N, MPa, t/mm³ for the mechanics; W, °C for heat; m/s for flow.

use crate::kernel::topology::{FaceRef, Topology};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StudyKind {
    Structural,
    Thermal,
    TransientThermal,
    LayeredThermal,
    Modal,
    Fluid,
    RealWorld,
}

impl StudyKind {
    pub const ALL: [StudyKind; 7] = [StudyKind::Structural, StudyKind::Thermal, StudyKind::TransientThermal, StudyKind::LayeredThermal, StudyKind::Modal, StudyKind::Fluid, StudyKind::RealWorld];
    pub fn title(self) -> &'static str {
        match self {
            StudyKind::Structural => "Struktur-Simulationsstudie",
            StudyKind::TransientThermal => "Instationäre Wärmeleitung",
            StudyKind::LayeredThermal => "Wärmeleitung in Schichten",
            StudyKind::Thermal => "Thermische Simulationsstudie",
            StudyKind::Modal => "Modal-Simulationsstudie",
            StudyKind::Fluid => "Fluidsimulationsstudie",
            StudyKind::RealWorld => "Real World",
        }
    }
    pub fn text(self) -> &'static str {
        match self {
            StudyKind::Structural => "Spannung und Deformation in einem Volumenmodell auswerten",
            StudyKind::TransientThermal => "Temperaturverlauf mit Wärmespeicherung und innerer Wärmequelle berechnen",
            StudyKind::LayeredThermal => "Stationäre Wärmeleitung durch vollflächig verbundene Quader mit eigenen Werkstoffen",
            StudyKind::Thermal => "Wärmeleitfähigkeit des Volumenmodells auswerten",
            StudyKind::Modal => "Dynamische Reaktion eines Volumenmodells auswerten",
            StudyKind::Fluid => "Leistung eines internen oder externen Fluidströmungssystems auswerten",
            StudyKind::RealWorld => "Standort, Wetter, Wärme und mechanische Belastung gemeinsam auswerten",
        }
    }
    pub fn short(self) -> &'static str {
        match self {
            StudyKind::Structural => "Struktur",
            StudyKind::LayeredThermal => "Schichtwärme",
            StudyKind::Thermal => "Thermisch",
            StudyKind::TransientThermal => "Wärmeverlauf",
            StudyKind::Modal => "Modal",
            StudyKind::Fluid => "Fluid",
            StudyKind::RealWorld => "Real World",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemKind {
    Fixed,
    Displacement,
    Frictionless,
    Symmetry,
    Force,
    Moment,
    Pressure,
    Gravity,
    Centrifugal,
    LinAccel,
    Temperature,
    Convection,
    HeatFlow,
    HeatFlux,
    Inlet,
    Outlet,
    Wind,
}

impl ItemKind {
    pub fn name(self) -> &'static str {
        match self {
            ItemKind::Fixed => "Fest",
            ItemKind::Displacement => "Verschiebung",
            ItemKind::Frictionless => "Reibungsfrei",
            ItemKind::Symmetry => "Symmetrie",
            ItemKind::Force => "Kraft",
            ItemKind::Moment => "Moment",
            ItemKind::Pressure => "Druck",
            ItemKind::Gravity => "Gravitation",
            ItemKind::Centrifugal => "Zentrifugal",
            ItemKind::LinAccel => "Lineare Beschleunigung",
            ItemKind::Temperature => "Temperatur",
            ItemKind::Convection => "Konvektion",
            ItemKind::HeatFlow => "Wärmestrom",
            ItemKind::HeatFlux => "Wärmefluss",
            ItemKind::Inlet => "Einlass",
            ItemKind::Outlet => "Auslass",
            ItemKind::Wind => "Anströmung",
        }
    }
    /// The item acts on picked faces (the others act on the whole body or the surroundings).
    pub fn needs_faces(self) -> bool {
        !matches!(self, ItemKind::Gravity | ItemKind::Centrifugal | ItemKind::LinAccel | ItemKind::Wind)
    }
    pub fn is_load(self) -> bool {
        matches!(
            self,
            ItemKind::Force | ItemKind::Moment | ItemKind::Pressure | ItemKind::Gravity | ItemKind::Centrifugal | ItemKind::LinAccel | ItemKind::HeatFlow | ItemKind::HeatFlux
        )
    }
    pub fn is_thermal(self) -> bool {
        matches!(self, ItemKind::Temperature | ItemKind::Convection | ItemKind::HeatFlow | ItemKind::HeatFlux)
    }
    pub fn is_fluid(self) -> bool {
        matches!(self, ItemKind::Inlet | ItemKind::Outlet | ItemKind::Wind)
    }
    /// Whether a study of `kind` (with thermal objects included or not) takes this item.
    pub fn fits(self, kind: StudyKind, thermal: bool) -> bool {
        match kind {
            StudyKind::Structural => (!self.is_thermal() && !self.is_fluid()) || (thermal && self.is_thermal()),
            StudyKind::Modal => matches!(self, ItemKind::Fixed | ItemKind::Frictionless | ItemKind::Symmetry),
            StudyKind::Thermal | StudyKind::TransientThermal | StudyKind::LayeredThermal => self.is_thermal(),
            StudyKind::Fluid => self.is_fluid(),
            StudyKind::RealWorld => !self.is_fluid() && self != ItemKind::Gravity,
        }
    }
}

/// A picked face, found again after regeneration by a point on it and its normal there.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SimFace {
    pub face: FaceRef,
    pub planar: bool,
}

impl SimFace {
    pub fn of(topo: &Topology, f: usize) -> SimFace {
        SimFace { face: topo.surface_ref(f), planar: topo.faces[f].planar }
    }
    pub fn resolve(&self, topo: &Topology) -> Option<usize> {
        if self.planar {
            let f = topo.match_ref(&self.face)?;
            // the stored centre may lie in a hole of the face: only its plane has to agree
            ((self.face.point - topo.faces[f].center).dot(topo.faces[f].normal).abs() <= (topo.bbox.diagonal() * 2e-3).max(1e-3)).then_some(f)
        } else {
            topo.match_surface_ref(&self.face)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SimItem {
    pub id: u64,
    pub name: String,
    pub kind: ItemKind,
    pub faces: Vec<SimFace>,
    /// force N, moment N·mm, displacement mm, acceleration mm/s², rotation axis, flow direction
    pub vec: [f64; 3],
    /// pressure MPa, temperature °C, film coefficient W/(m²·K), heat W, heat flux W/mm², speed m/s, rotation 1/min
    pub value: f64,
    /// ambient temperature °C (Konvektion)
    pub value2: f64,
    /// Verschiebung: which components are prescribed
    pub fixed: [bool; 3],
}

impl SimItem {
    pub fn new(id: u64, name: String, kind: ItemKind) -> SimItem {
        let (vec, value, value2) = match kind {
            ItemKind::Force => ([0.0, -100.0, 0.0], 0.0, 0.0),
            ItemKind::Moment => ([0.0, 0.0, 1000.0], 0.0, 0.0),
            ItemKind::Pressure => ([0.0; 3], 1.0, 0.0),
            ItemKind::Gravity => ([0.0, -9810.0, 0.0], 0.0, 0.0),
            ItemKind::LinAccel => ([0.0, 0.0, 9810.0], 0.0, 0.0),
            ItemKind::Centrifugal => ([0.0, 1.0, 0.0], 3000.0, 0.0),
            ItemKind::Temperature => ([0.0; 3], 100.0, 0.0),
            ItemKind::Convection => ([0.0; 3], 25.0, 20.0),
            ItemKind::HeatFlow => ([0.0; 3], 10.0, 0.0),
            ItemKind::HeatFlux => ([0.0; 3], 0.01, 0.0),
            ItemKind::Inlet => ([0.0; 3], 1.0, 0.0),
            ItemKind::Wind => ([1.0, 0.0, 0.0], 10.0, 0.0),
            _ => ([0.0; 3], 0.0, 0.0),
        };
        SimItem { id, name, kind, faces: vec![], vec, value, value2, fixed: [true; 3] }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    pub name: &'static str,
    /// Elastizitätsmodul MPa
    pub e: f64,
    pub nu: f64,
    /// kg/m³
    pub rho: f64,
    /// Wärmeausdehnung 1/K
    pub alpha: f64,
    /// Wärmeleitfähigkeit W/(m·K)
    pub k: f64,
    /// Streckgrenze MPa
    pub yield_mpa: f64,
}

pub const MATERIALS: [Material; 9] = [
    Material { name: "Stahl", e: 210000.0, nu: 0.30, rho: 7850.0, alpha: 1.2e-5, k: 50.0, yield_mpa: 235.0 },
    Material { name: "Edelstahl", e: 193000.0, nu: 0.29, rho: 8000.0, alpha: 1.6e-5, k: 16.0, yield_mpa: 215.0 },
    Material { name: "Aluminium", e: 69000.0, nu: 0.33, rho: 2700.0, alpha: 2.36e-5, k: 167.0, yield_mpa: 275.0 },
    Material { name: "Kupfer", e: 117000.0, nu: 0.34, rho: 8940.0, alpha: 1.7e-5, k: 390.0, yield_mpa: 70.0 },
    Material { name: "Messing", e: 100000.0, nu: 0.34, rho: 8500.0, alpha: 1.9e-5, k: 120.0, yield_mpa: 200.0 },
    Material { name: "Titan", e: 110000.0, nu: 0.34, rho: 4430.0, alpha: 8.6e-6, k: 7.0, yield_mpa: 880.0 },
    Material { name: "ABS", e: 2300.0, nu: 0.35, rho: 1050.0, alpha: 9.0e-5, k: 0.17, yield_mpa: 40.0 },
    Material { name: "PLA", e: 3500.0, nu: 0.36, rho: 1240.0, alpha: 6.8e-5, k: 0.13, yield_mpa: 60.0 },
    Material { name: "Nylon (PA6)", e: 2700.0, nu: 0.39, rho: 1140.0, alpha: 8.0e-5, k: 0.25, yield_mpa: 70.0 },
];

/// Further materials to choose. (Kept apart: a part's material is recognised by its density
/// among `MATERIALS`.) For brittle ones `yield_mpa` is the strength in tension.
pub const MORE_MATERIALS: [Material; 13] = [
    Material { name: "Vergütungsstahl 42CrMo4", e: 210000.0, nu: 0.30, rho: 7850.0, alpha: 1.2e-5, k: 42.0, yield_mpa: 650.0 },
    Material { name: "Gusseisen (GJL-250)", e: 110000.0, nu: 0.26, rho: 7200.0, alpha: 1.0e-5, k: 48.0, yield_mpa: 165.0 },
    Material { name: "Aluminium 7075-T6", e: 71700.0, nu: 0.33, rho: 2810.0, alpha: 2.36e-5, k: 130.0, yield_mpa: 480.0 },
    Material { name: "Magnesium AZ31", e: 45000.0, nu: 0.35, rho: 1770.0, alpha: 2.6e-5, k: 96.0, yield_mpa: 150.0 },
    Material { name: "PETG", e: 2100.0, nu: 0.38, rho: 1270.0, alpha: 6.0e-5, k: 0.2, yield_mpa: 48.0 },
    Material { name: "Polycarbonat (PC)", e: 2350.0, nu: 0.37, rho: 1200.0, alpha: 6.8e-5, k: 0.2, yield_mpa: 60.0 },
    Material { name: "POM", e: 2900.0, nu: 0.37, rho: 1410.0, alpha: 1.1e-4, k: 0.31, yield_mpa: 65.0 },
    Material { name: "Polypropylen (PP)", e: 1400.0, nu: 0.42, rho: 905.0, alpha: 1.5e-4, k: 0.22, yield_mpa: 30.0 },
    Material { name: "TPU 95A", e: 60.0, nu: 0.45, rho: 1210.0, alpha: 1.5e-4, k: 0.2, yield_mpa: 9.0 },
    Material { name: "CFK (quasi-isotrop)", e: 50000.0, nu: 0.30, rho: 1550.0, alpha: 3.0e-6, k: 5.0, yield_mpa: 400.0 },
    Material { name: "Holz (Fichte, längs)", e: 11000.0, nu: 0.35, rho: 450.0, alpha: 5.0e-6, k: 0.13, yield_mpa: 35.0 },
    Material { name: "Glas", e: 70000.0, nu: 0.22, rho: 2500.0, alpha: 9.0e-6, k: 1.0, yield_mpa: 30.0 },
    Material { name: "Beton (C25/30)", e: 31000.0, nu: 0.20, rho: 2400.0, alpha: 1.0e-5, k: 2.0, yield_mpa: 2.6 },
];

pub fn all_materials() -> impl Iterator<Item = &'static Material> {
    MATERIALS.iter().chain(&MORE_MATERIALS)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Metal,
    Plastic,
    Other,
}

impl Group {
    pub const ALL: [Group; 3] = [Group::Metal, Group::Plastic, Group::Other];
    pub fn label(self) -> &'static str {
        match self {
            Group::Metal => "Metall",
            Group::Plastic => "Kunststoff",
            Group::Other => "Andere",
        }
    }
    /// Usual safety factor: plastics creep and vary with printing, the others break suddenly.
    pub fn safety(self) -> f64 {
        match self {
            Group::Metal => 1.5,
            Group::Plastic => 2.0,
            Group::Other => 3.0,
        }
    }
}

impl Material {
    pub fn group(&self) -> Group {
        match self.name.split(' ').next().unwrap_or_default() {
            "ABS" | "PLA" | "Nylon" | "PETG" | "Polycarbonat" | "POM" | "Polypropylen" | "TPU" => Group::Plastic,
            "CFK" | "Holz" | "Glas" | "Beton" => Group::Other,
            _ => Group::Metal,
        }
    }

    /// What the calculation leaves out for this material.
    pub fn note(&self) -> Option<&'static str> {
        Some(match self.name.split(' ').next().unwrap_or_default() {
            "Holz" => "Gilt längs zur Faser. Quer dazu hält Holz nur einen Bruchteil.",
            "CFK" => "Gilt für Lagen in allen Richtungen, nicht für einzelne Faserrichtungen.",
            "Glas" | "Beton" | "Gusseisen" => "Sprödes Material: bricht ohne Vorwarnung. Das Ergebnis ist ein Richtwert auf Zug.",
            "TPU" => "Weiches Material: bei großer Verformung ist das Ergebnis nur ein Richtwert.",
            _ if self.group() == Group::Plastic => "Werte für volles Material. Gedruckte Teile halten quer zu den Schichten weniger.",
            _ => return None,
        })
    }
}

pub fn material(name: &str) -> Material {
    all_materials().copied().find(|m| m.name == name).unwrap_or(MATERIALS[0])
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fluid {
    pub name: &'static str,
    /** kg/m³ */
    pub rho: f64,
    /** kinematic viscosity m²/s */
    pub nu: f64,
}

pub const FLUIDS: [Fluid; 3] =
    [Fluid { name: "Luft", rho: 1.204, nu: 1.516e-5 }, Fluid { name: "Wasser", rho: 998.2, nu: 1.004e-6 }, Fluid { name: "Öl (ISO VG 46)", rho: 870.0, nu: 4.6e-5 }];

pub fn fluid(name: &str) -> Fluid {
    FLUIDS.iter().copied().find(|m| m.name == name).unwrap_or(FLUIDS[0])
}

/// Fixed site and weather for one steady exposure. Axes: east +X, up +Y, north -Z.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Environment {
    pub latitude_deg: f64,
    pub longitude_deg: f64,
    pub elevation_m: f64,
    pub pressure_hpa: f64,
    /// Convert a sea-level weather observation to site pressure using the standard troposphere.
    pub sea_level_pressure: bool,
    /// Ambient absolute pressure in the stress-free reference state of the part.
    pub reference_pressure_hpa: f64,
    pub air_c: f64,
    pub humidity_pct: f64,
    /// Air velocity towards +X, +Y, +Z (m/s).
    pub wind_m_s: [f64; 3],
    pub still_air_h: f64,
    pub radiant_c: Option<f64>,
    pub emissivity: f64,
    pub solar_w_m2: f64,
    pub absorptivity: f64,
    pub day_of_year: u16,
    pub utc_hour: f64,
    pub rain_mm_h: f64,
    pub rain_c: f64,
    pub drop_speed_m_s: f64,
}
impl Environment {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}
impl Default for Environment {
    fn default() -> Self {
        Self {
            latitude_deg: 45.0,
            longitude_deg: 0.0,
            elevation_m: 0.0,
            pressure_hpa: 1013.25,
            sea_level_pressure: true,
            reference_pressure_hpa: 1013.25,
            air_c: 20.0,
            humidity_pct: 50.0,
            wind_m_s: [0.0; 3],
            still_air_h: 5.0,
            radiant_c: None,
            emissivity: 0.8,
            solar_w_m2: 0.0,
            absorptivity: 0.6,
            day_of_year: 172,
            utc_hour: 12.0,
            rain_mm_h: 0.0,
            rain_c: 15.0,
            drop_speed_m_s: 7.0,
        }
    }
}

fn default_modes() -> usize {
    4
}
fn default_ref_temp() -> f64 {
    20.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransientHeat {
    pub version: u32,
    pub initial_c: f64,
    pub dt_s: f64,
    pub steps: usize,
    /// Uniform power per occupied volume. Positive adds heat.
    pub source_w_m3: f64,
    /// Only the thermal properties used by the solve are frozen in the document.
    pub properties: ThermalProperties,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThermalProperties {
    pub name: String,
    pub grade: String,
    pub source: String,
    pub density_kg_m3: f64,
    pub conductivity_w_mk: f64,
    pub specific_heat_j_kgk: f64,
}

impl ThermalProperties {
    pub fn from_record(m: &crate::eng::materials::Material) -> Result<Self, String> {
        crate::eng::materials::validate(m)?;
        Ok(Self {
            name: m.name.clone(),
            grade: m.grade.clone(),
            source: m.source.clone(),
            density_kg_m3: m.density,
            conductivity_w_mk: m.thermal_conductivity.ok_or("Wärmeleitfähigkeit fehlt.")?,
            specific_heat_j_kgk: m.specific_heat.ok_or("Spezifische Wärmekapazität fehlt.")?,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayeredHeat {
    pub version: u32,
    pub perfect_contact: bool,
    pub regions: Vec<HeatRegion>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeatRegion {
    pub body_id: u64,
    pub properties: ThermalProperties,
    pub source_w_m3: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Study {
    pub id: u64,
    pub name: String,
    pub kind: StudyKind,
    pub material: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transient: Option<TransientHeat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layers: Option<LayeredHeat>,
    #[serde(default, skip_serializing_if = "Environment::is_default")]
    pub environment: Environment,
    pub items: Vec<SimItem>,
    /// Studie ▸ Thermische Objekte einschließen: thermal conditions load a structural study
    #[serde(default)]
    pub include_thermal: bool,
    #[serde(default)]
    pub fluid: String,
    #[serde(default = "default_modes")]
    pub modes: usize,
    /// stress-free temperature °C
    #[serde(default = "default_ref_temp")]
    pub ref_temp: f64,
    #[serde(default)]
    pub next_item: u64,
}

impl Study {
    pub fn new(id: u64, name: String, kind: StudyKind) -> Study {
        let transient = (kind == StudyKind::TransientThermal).then(|| {
            let properties = crate::eng::materials::builtin().iter().find_map(|m| ThermalProperties::from_record(m).ok()).expect("thermal reference material");
            TransientHeat { version: 1, initial_c: 20.0, dt_s: 1.0, steps: 10, source_w_m3: 0.0, properties }
        });
        Study {
            id,
            name,
            kind,
            environment: Environment::default(),
            material: transient.as_ref().map_or_else(|| MATERIALS[0].name.into(), |t| t.properties.name.clone()),
            transient,
            layers: (kind == StudyKind::LayeredThermal).then(|| LayeredHeat { version: 1, perfect_contact: false, regions: vec![] }),
            items: vec![],
            include_thermal: false,
            fluid: FLUIDS[0].name.into(),
            modes: 4,
            ref_temp: 20.0,
            next_item: 1,
        }
    }
    pub fn item_name(&self, kind: ItemKind) -> String {
        let n = self.items.iter().filter(|i| i.kind == kind).count() + 1;
        format!("{} {}", kind.name(), n)
    }
}
