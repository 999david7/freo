//! Steckbrett (Breadboard): a solderless breadboard with its real contact layout, parts
//! plugged into its holes, jumper wires from hole to hole and an electrical simulation of
//! the result.
//!
//! Geometry (all millimetres, hole pitch 2,54 mm = 0,1"):
//! * full size: 63 columns × rows a–j plus four supply rails of 50 holes (830 contacts),
//!   165,1 × 54,6 × 8,5 mm; half size: 30 columns, rails of 25 holes (400 contacts);
//! * rows a–e of a column are one contact strip, rows f–j another; the 7,62 mm (0,3")
//!   centre channel separates them, so a DIP part or a board straddling it gets one strip
//!   per pin;
//! * each supply rail (+ red, − blue, top and bottom) is one strip along the whole board,
//!   or two halves when `split_rails` is set (as on many 830-contact boards);
//! * rail holes come in groups of five with a gap of one pitch.
//!
//! Electrical model (DC operating point, or time steps for capacitors):
//! * modified nodal analysis with Newton–Raphson; every contact strip, jumper and pin of
//!   the same name on a board is one node (ideal metal);
//! * LEDs and diodes follow the Shockley equation I = Iₛ·(e^(V/(n·V_T)) − 1) with a series
//!   resistance; LED saturation currents are chosen so the forward voltage at 20 mA is the
//!   datasheet value of the colour;
//! * batteries and USB rails are EMFs behind their internal resistance; the lab supply is
//!   a constant-voltage source that switches to constant current at its current limit;
//! * capacitors are open at DC; in time steps they use the backward-Euler companion model;
//! * the multimeter loads the circuit like a real one: 10 MΩ in V, a 0,05 Ω shunt in A and
//!   a 3 V / 3 kΩ test source in Ω;
//! * Arduino Nano and Raspberry Pi Pico run "pin programs": GPIO outputs are their logic
//!   level behind 25 Ω, inputs read the solved node.

use super::bb_parts::ExtPart;
use super::bb_sim::{self, DevEq, ExtState};
use super::circuit::Mode;
use super::devices::{BoardKind, LedColor};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Hole pitch (0,1").
pub const PITCH: f64 = 2.54;
/// Height of the board body.
pub const HEIGHT: f64 = 8.5;
/// Width of the board (across the rows).
pub const WIDTH: f64 = 54.61;
/// Thermal voltage kT/q at 25 °C.
pub const VT: f64 = 0.025693;
/// Leak from every node to the reference, keeps isolated nodes defined.
const GMIN: f64 = 1e-12;

/// Row names, from the top edge to the bottom edge.
pub const ROWS: [&str; 14] = ["T+", "T-", "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "B-", "B+"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BoardSize {
    /// 830 contacts
    #[default]
    Full,
    /// 400 contacts
    Half,
}

impl BoardSize {
    pub fn columns(self) -> u8 {
        match self {
            BoardSize::Full => 63,
            BoardSize::Half => 30,
        }
    }
    pub fn rail_holes(self) -> u8 {
        match self {
            BoardSize::Full => 50,
            BoardSize::Half => 25,
        }
    }
    pub fn length(self) -> f64 {
        match self {
            BoardSize::Full => 165.1,
            BoardSize::Half => 82.55,
        }
    }
    pub fn tie_points(self) -> usize {
        self.columns() as usize * 10 + self.rail_holes() as usize * 4
    }
    pub fn label(self) -> &'static str {
        match self {
            BoardSize::Full => "830 Kontakte (165 × 55 mm)",
            BoardSize::Half => "400 Kontakte (83 × 55 mm)",
        }
    }
}

/// A hole of the breadboard: row index into `ROWS`, column from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Hole {
    pub row: u8,
    pub col: u8,
}

impl Hole {
    pub fn new(row: u8, col: u8) -> Hole {
        Hole { row, col }
    }
    /// Terminal hole: row 'a'..='j', column from 1.
    pub fn t(row: char, col: u8) -> Hole {
        Hole { row: 2 + (row as u8 - b'a'), col }
    }
    pub fn is_rail(self) -> bool {
        self.row < 2 || self.row > 11
    }
    /// Terminal row index 0 (a) … 9 (j).
    pub fn term_index(self) -> Option<i32> {
        (!self.is_rail()).then(|| self.row as i32 - 2)
    }
    /// Rail polarity: +1 for a + rail, −1 for a − rail.
    pub fn rail_sign(self) -> i32 {
        match self.row {
            0 | 13 => 1,
            1 | 12 => -1,
            _ => 0,
        }
    }
    pub fn name(self) -> String {
        format!("{}{}", ROWS.get(self.row as usize).copied().unwrap_or("?"), self.col)
    }
    /// "a12", "J5", "T+3", "B-50" (also "T−3" with a minus sign).
    pub fn parse(s: &str) -> Option<Hole> {
        let s = s.trim().replace('−', "-");
        let lower = s.to_lowercase();
        for (i, r) in ROWS.iter().enumerate() {
            let r = r.to_lowercase();
            if i >= 2 && i <= 11 {
                continue;
            }
            if let Some(rest) = lower.strip_prefix(&r) {
                return rest.parse().ok().map(|c| Hole::new(i as u8, c));
            }
        }
        let mut ch = lower.chars();
        let c = ch.next()?;
        if !('a'..='j').contains(&c) {
            return None;
        }
        ch.as_str().parse().ok().map(|col| Hole::t(c, col))
    }
}

impl std::fmt::Display for Hole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name())
    }
}

/// Distance of a row's holes from the top edge of the board.
pub fn row_y(row: u8) -> f64 {
    let c = WIDTH / 2.0;
    let e = c - 1.5 * PITCH;
    let f = c + 1.5 * PITCH;
    match row {
        0 => e - 4.0 * PITCH - 2.5 * PITCH - PITCH,
        1 => e - 4.0 * PITCH - 2.5 * PITCH,
        2..=6 => e - (6 - row) as f64 * PITCH,
        7..=11 => f + (row - 7) as f64 * PITCH,
        12 => f + 4.0 * PITCH + 2.5 * PITCH,
        _ => f + 4.0 * PITCH + 2.5 * PITCH + PITCH,
    }
}

/// Hole centre in board coordinates: x along the columns, y from the top edge.
pub fn hole_xy(size: BoardSize, h: Hole) -> (f64, f64) {
    let len = size.length();
    let x = if h.is_rail() {
        let groups = size.rail_holes() as f64 / 5.0;
        let span = ((groups - 1.0) * 6.0 + 4.0) * PITCH;
        let k = h.col as f64 - 1.0;
        let (g, i) = ((k / 5.0).floor(), k % 5.0);
        len / 2.0 - span / 2.0 + (g * 6.0 + i) * PITCH
    } else {
        let span = (size.columns() as f64 - 1.0) * PITCH;
        len / 2.0 - span / 2.0 + (h.col as f64 - 1.0) * PITCH
    };
    (x, row_y(h.row))
}

/// Which contact strip a hole belongs to (an id unique on the board).
pub fn strip_id(size: BoardSize, split: bool, h: Hole) -> u32 {
    match h.row {
        2..=6 => h.col as u32 * 2,
        7..=11 => h.col as u32 * 2 + 1,
        r => 1000 + r as u32 * 2 + (split && h.col > size.rail_holes() / 2) as u32,
    }
}

/// Jumper wire colours (as in a jumper wire kit).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WireColor {
    #[default]
    Red,
    Black,
    Blue,
    Green,
    Yellow,
    Orange,
    White,
    Purple,
}

impl WireColor {
    pub const ALL: [WireColor; 8] = [Self::Red, Self::Black, Self::Blue, Self::Green, Self::Yellow, Self::Orange, Self::White, Self::Purple];
    pub fn rgb(self) -> [f32; 3] {
        match self {
            Self::Red => [0.80, 0.10, 0.08],
            Self::Black => [0.08, 0.08, 0.09],
            Self::Blue => [0.10, 0.25, 0.80],
            Self::Green => [0.10, 0.60, 0.20],
            Self::Yellow => [0.92, 0.80, 0.10],
            Self::Orange => [0.95, 0.45, 0.06],
            Self::White => [0.90, 0.90, 0.88],
            Self::Purple => [0.50, 0.18, 0.65],
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Red => "rot",
            Self::Black => "schwarz",
            Self::Blue => "blau",
            Self::Green => "grün",
            Self::Yellow => "gelb",
            Self::Orange => "orange",
            Self::White => "weiß",
            Self::Purple => "lila",
        }
    }
    pub fn parse(s: &str) -> Option<WireColor> {
        let s = s.trim().to_lowercase();
        Self::ALL.into_iter().find(|c| c.name() == s || format!("{c:?}").to_lowercase() == s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DiodeType {
    /// small-signal diode 1N4148
    #[default]
    N4148,
    /// rectifier 1N4007
    N4007,
}

impl DiodeType {
    pub fn name(self) -> &'static str {
        match self {
            DiodeType::N4148 => "1N4148",
            DiodeType::N4007 => "1N4007",
        }
    }
    /// SPICE model parameters of the datasheet models.
    pub fn params(self) -> DiodeParams {
        match self {
            DiodeType::N4148 => DiodeParams { is: 2.52e-9, n: 1.752, rs: 0.568 },
            DiodeType::N4007 => DiodeParams { is: 14.11e-9, n: 1.984, rs: 0.03389 },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MeterMode {
    #[default]
    Volt,
    Ampere,
    Ohm,
}

impl MeterMode {
    pub fn name(self) -> &'static str {
        match self {
            MeterMode::Volt => "V (Gleichspannung)",
            MeterMode::Ampere => "A (Gleichstrom)",
            MeterMode::Ohm => "Ω (Widerstand)",
        }
    }
}

/// Multimeter input resistance in V, shunt in A, test source in Ω.
pub const METER_RIN: f64 = 10e6;
pub const METER_SHUNT: f64 = 0.05;
pub const METER_OHM_V: f64 = 3.0;
pub const METER_OHM_R: f64 = 3000.0;

/// A pin program of a board (what its firmware does with a pin).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PinProgram {
    pub pin: String,
    pub mode: Mode,
}

/// What a plugged part is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PartKind {
    Resistor {
        ohms: f64,
        #[serde(default = "quarter_watt")]
        watts: f64,
    },
    Led {
        color: LedColor,
    },
    Diode {
        #[serde(default)]
        model: DiodeType,
    },
    Capacitor {
        farads: f64,
        #[serde(default)]
        electrolytic: bool,
        #[serde(default = "fifty_volts")]
        volts: f64,
    },
    /// 6 × 6 mm tactile switch: pins 1–2 and 3–4 always connected, pressed 1/2 to 3/4
    Button,
    /// slide switch: C to 1 when off, C to 2 when on
    Switch {
        #[serde(default)]
        on: bool,
    },
    /// potentiometer: track 1–3, wiper W at `pos` (0 at pin 1, 1 at pin 3)
    Potentiometer {
        ohms: f64,
        #[serde(default = "half")]
        pos: f64,
    },
    /// 9 V block with clip leads
    Battery9V,
    /// battery holder with AA cells in series
    BatteryAA {
        cells: u8,
    },
    /// lab power supply with current limit
    LabSupply {
        volts: f64,
        amps: f64,
        #[serde(default = "yes")]
        on: bool,
    },
    Multimeter {
        #[serde(default)]
        mode: MeterMode,
    },
    /// Arduino Nano or Raspberry Pi Pico plugged across the channel
    Board {
        kind: BoardKind,
        #[serde(default = "yes")]
        usb: bool,
        #[serde(default)]
        programs: Vec<PinProgram>,
    },
    /// transistors, ICs, sensors, actuators and instruments (`bb_parts`)
    Ext(ExtPart),
}

fn quarter_watt() -> f64 {
    0.25
}
fn fifty_volts() -> f64 {
    50.0
}
fn half() -> f64 {
    0.5
}
fn yes() -> bool {
    true
}

const NANO_LEFT: [&str; 15] = ["D12", "D11", "D10", "D9", "D8", "D7", "D6", "D5", "D4", "D3", "D2", "GND", "RESET", "D0", "D1"];
const NANO_RIGHT: [&str; 15] = ["D13", "3V3", "AREF", "A0", "A1", "A2", "A3", "A4", "A5", "A6", "A7", "5V", "RESET", "GND", "VIN"];
const PICO_LEFT: [&str; 20] = ["GP0", "GP1", "GND", "GP2", "GP3", "GP4", "GP5", "GND", "GP6", "GP7", "GP8", "GP9", "GND", "GP10", "GP11", "GP12", "GP13", "GND", "GP14", "GP15"];
const PICO_RIGHT: [&str; 20] = ["VBUS", "VSYS", "GND", "3V3_EN", "3V3", "ADC_VREF", "GP28", "GND", "GP27", "GP26", "RUN", "GP22", "GND", "GP21", "GP20", "GP19", "GP18", "GND", "GP17", "GP16"];

/// Boards that plug into a breadboard.
pub const BOARDS: [BoardKind; 2] = [BoardKind::ArduinoNano, BoardKind::PiPico];

/// Header pins of a breadboard board, (left row, right row) from the USB end.
fn board_rows(kind: BoardKind) -> (&'static [&'static str], &'static [&'static str], i32) {
    match kind {
        BoardKind::PiPico => (&PICO_LEFT, &PICO_RIGHT, 5),
        _ => (&NANO_LEFT, &NANO_RIGHT, 4),
    }
}

impl PartKind {
    pub fn pin_names(&self) -> Vec<String> {
        let v: &[&str] = match self {
            PartKind::Resistor { .. } => &["1", "2"],
            PartKind::Led { .. } | PartKind::Diode { .. } => &["A", "K"],
            PartKind::Capacitor { .. } | PartKind::Battery9V | PartKind::BatteryAA { .. } | PartKind::LabSupply { .. } => &["+", "-"],
            PartKind::Button => &["1", "2", "3", "4"],
            PartKind::Switch { .. } => &["1", "C", "2"],
            PartKind::Potentiometer { .. } => &["1", "W", "3"],
            PartKind::Multimeter { .. } => &["V", "COM"],
            PartKind::Board { kind, .. } => {
                let (l, r, _) = board_rows(*kind);
                return l.iter().zip(r.iter()).flat_map(|(a, b)| [a.to_string(), b.to_string()]).collect();
            }
            PartKind::Ext(e) => return e.pin_names(),
        };
        v.iter().map(|s| s.to_string()).collect()
    }
    /// Reference designator prefix.
    pub fn prefix(&self) -> &'static str {
        match self {
            PartKind::Resistor { .. } => "R",
            PartKind::Led { .. } => "LED",
            PartKind::Diode { .. } => "D",
            PartKind::Capacitor { .. } => "C",
            PartKind::Button => "S",
            PartKind::Switch { .. } => "SW",
            PartKind::Potentiometer { .. } => "RV",
            PartKind::Battery9V | PartKind::BatteryAA { .. } => "BT",
            PartKind::LabSupply { .. } => "PS",
            PartKind::Multimeter { .. } => "MM",
            PartKind::Board { .. } => "U",
            PartKind::Ext(e) => e.prefix(),
        }
    }
    pub fn name(&self) -> String {
        match self {
            PartKind::Resistor { ohms, watts } => format!("Widerstand {} ({} W)", ohm_text(*ohms), num(*watts)),
            PartKind::Led { color } => format!("LED 5 mm {}", color.name()),
            PartKind::Diode { model } => format!("Diode {}", model.name()),
            PartKind::Capacitor { farads, electrolytic, volts } => {
                format!("{} {} {} V", if *electrolytic { "Elko" } else { "Keramikkondensator" }, farad_text(*farads), num(*volts))
            }
            PartKind::Button => "Taster 6 × 6 mm".into(),
            PartKind::Switch { .. } => "Schiebeschalter (Umschalter)".into(),
            PartKind::Potentiometer { ohms, .. } => format!("Potentiometer {}", ohm_text(*ohms)),
            PartKind::Battery9V => "9-V-Blockbatterie mit Clip".into(),
            PartKind::BatteryAA { cells } => format!("Batteriehalter {} × AA ({} V)", cells, num(*cells as f64 * 1.5)),
            PartKind::LabSupply { volts, amps, .. } => format!("Labornetzteil {} V / {} A", num(*volts), num(*amps)),
            PartKind::Multimeter { .. } => "Multimeter".into(),
            PartKind::Board { kind, .. } => kind.name().into(),
            PartKind::Ext(e) => e.name(),
        }
    }
    /// Parts whose pins sit at fixed offsets (the others have bendable leads or clips).
    pub fn fixed(&self) -> bool {
        match self {
            PartKind::Ext(e) => e.fixed(),
            _ => matches!(self, PartKind::Button | PartKind::Switch { .. } | PartKind::Potentiometer { .. } | PartKind::Board { .. }),
        }
    }
    /// Parts connected by flying leads (clips, probes) rather than plugged legs.
    pub fn leads(&self) -> bool {
        match self {
            PartKind::Ext(e) => e.leads(),
            _ => matches!(self, PartKind::Battery9V | PartKind::BatteryAA { .. } | PartKind::LabSupply { .. } | PartKind::Multimeter { .. }),
        }
    }
    /// Default pin offsets (columns, terminal rows) from the first pin.
    pub fn offsets(&self) -> Vec<(i32, i32)> {
        match self {
            PartKind::Resistor { .. } => vec![(0, 0), (4, 0)],
            PartKind::Diode { .. } => vec![(0, 0), (3, 0)],
            PartKind::Led { .. } | PartKind::Capacitor { .. } => vec![(0, 0), (1, 0)],
            PartKind::Button => vec![(0, 0), (0, 1), (2, 0), (2, 1)],
            PartKind::Switch { .. } | PartKind::Potentiometer { .. } => vec![(0, 0), (1, 0), (2, 0)],
            PartKind::Board { kind, .. } => {
                let (l, _, across) = board_rows(*kind);
                (0..l.len() as i32).flat_map(|i| [(i, 0), (i, across)]).collect()
            }
            PartKind::Ext(e) => e.offsets(),
            _ => vec![(0, 0), (0, 1)],
        }
    }
    /// The first row a fixed part needs so it straddles the channel (None: any).
    pub fn anchor_row(&self) -> Option<char> {
        match self {
            PartKind::Button => Some('e'),
            PartKind::Board { kind: BoardKind::PiPico, .. } => Some('c'),
            PartKind::Board { .. } => Some('d'),
            PartKind::Ext(e) => e.anchor_row(),
            _ => None,
        }
    }
}

pub fn num(v: f64) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.replace('.', ",")
}

pub fn ohm_text(r: f64) -> String {
    if r >= 1e6 {
        format!("{} MΩ", num(r / 1e6))
    } else if r >= 1e3 {
        format!("{} kΩ", num(r / 1e3))
    } else {
        format!("{} Ω", num(r))
    }
}

pub fn farad_text(c: f64) -> String {
    if c >= 1e-6 {
        format!("{} µF", num(c * 1e6))
    } else if c >= 1e-9 {
        format!("{} nF", num(c * 1e9))
    } else {
        format!("{} pF", num(c * 1e12))
    }
}

/// Parses "220", "4k7", "4.7k", "10 kΩ", "1M".
pub fn parse_ohms(s: &str) -> Option<f64> {
    let s = s.trim().replace(['Ω', ' '], "").replace("ohm", "").replace(',', ".").to_lowercase();
    for (suf, k) in [("k", 1e3), ("m", 1e6), ("r", 1.0)] {
        if let Some(i) = s.find(suf) {
            let (a, b) = (&s[..i], &s[i + 1..]);
            let v: f64 = if b.is_empty() { a.parse().ok()? } else { format!("{a}.{b}").parse().ok()? };
            return Some(v * k);
        }
    }
    s.parse().ok()
}

/// Parses "100n", "10µ", "10u", "100nF", "1e-6".
pub fn parse_farads(s: &str) -> Option<f64> {
    let s = s.trim().replace([' ', 'F', 'f'], "").replace(',', ".").replace('µ', "u");
    for (suf, k) in [("p", 1e-12), ("n", 1e-9), ("u", 1e-6), ("m", 1e-3)] {
        if let Some(i) = s.find(suf) {
            let (a, b) = (&s[..i], &s[i + 1..]);
            let v: f64 = if b.is_empty() { a.parse().ok()? } else { format!("{a}.{b}").parse().ok()? };
            return Some(v * k);
        }
    }
    s.parse().ok()
}

/// Shockley diode with series resistance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiodeParams {
    /// saturation current, A
    pub is: f64,
    /// emission coefficient
    pub n: f64,
    /// series resistance, Ω
    pub rs: f64,
}

/// Forward voltage at 20 mA and series resistance of a 5 mm LED.
pub fn led_rating(c: LedColor) -> (f64, f64) {
    match c {
        LedColor::Red => (2.0, 10.0),
        LedColor::Yellow => (2.1, 10.0),
        LedColor::Green => (2.2, 10.0),
        LedColor::Blue | LedColor::White => (3.2, 15.0),
    }
}

/// LED model: the forward voltage at 20 mA is the rating of the colour.
pub fn led_params(c: LedColor) -> DiodeParams {
    let (vf, rs) = led_rating(c);
    let n = 2.0;
    let i = 0.020;
    DiodeParams { is: i / (((vf - i * rs) / (n * VT)).exp() - 1.0), n, rs }
}

/// Continuous LED current rating, and the current that destroys it.
pub const LED_MAX_MA: f64 = 20.0;
pub const LED_BURN_MA: f64 = 50.0;

/// A part plugged into the breadboard.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub id: u64,
    pub kind: PartKind,
    /// hole of each pin, in the order of `PartKind::pin_names`
    pub pins: Vec<Hole>,
    #[serde(default)]
    pub label: String,
    /// destroyed by overload in an earlier simulation (stays broken until replaced)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub broken: bool,
}

impl Part {
    pub fn pin(&self, name: &str) -> Option<Hole> {
        self.kind.pin_names().iter().position(|n| n == name).and_then(|i| self.pins.get(i).copied())
    }
}

/// A jumper wire from hole to hole.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Jumper {
    pub id: u64,
    pub a: Hole,
    pub b: Hole,
    #[serde(default)]
    pub color: WireColor,
}

/// The breadboard with everything on it (saved with the PCB project).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Breadboard {
    pub size: BoardSize,
    /// supply rails split in the middle
    pub split_rails: bool,
    pub parts: Vec<Part>,
    pub wires: Vec<Jumper>,
    pub next_id: u64,
}

impl Default for Breadboard {
    fn default() -> Self {
        Breadboard { size: BoardSize::Full, split_rails: false, parts: vec![], wires: vec![], next_id: 1 }
    }
}

impl Breadboard {
    pub fn new(size: BoardSize) -> Breadboard {
        Breadboard { size, ..Default::default() }
    }
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty() && self.wires.is_empty()
    }
    pub fn valid(&self, h: Hole) -> bool {
        h.col >= 1 && h.row < 14 && h.col <= if h.is_rail() { self.size.rail_holes() } else { self.size.columns() }
    }
    /// Every hole of the board.
    pub fn holes(&self) -> Vec<Hole> {
        let mut v = vec![];
        for row in 0..14u8 {
            let n = if row < 2 || row > 11 { self.size.rail_holes() } else { self.size.columns() };
            for col in 1..=n {
                v.push(Hole::new(row, col));
            }
        }
        v
    }
    pub fn strip(&self, h: Hole) -> u32 {
        strip_id(self.size, self.split_rails, h)
    }
    /// Holes connected to `h` by the board's own contact strip.
    pub fn strip_holes(&self, h: Hole) -> Vec<Hole> {
        let s = self.strip(h);
        self.holes().into_iter().filter(|&x| self.strip(x) == s).collect()
    }
    /// What is plugged into each hole.
    pub fn occupied(&self) -> HashMap<Hole, String> {
        let mut m = HashMap::new();
        for p in &self.parts {
            for (n, h) in p.kind.pin_names().iter().zip(&p.pins) {
                m.insert(*h, format!("{} · {}", p.label, n));
            }
        }
        for w in &self.wires {
            m.insert(w.a, format!("Draht {}", w.id));
            m.insert(w.b, format!("Draht {}", w.id));
        }
        m
    }
    pub fn part(&self, id: u64) -> Option<&Part> {
        self.parts.iter().find(|p| p.id == id)
    }
    pub fn part_mut(&mut self, id: u64) -> Option<&mut Part> {
        self.parts.iter_mut().find(|p| p.id == id)
    }
    pub fn part_by_label(&self, label: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.label.eq_ignore_ascii_case(label.trim()))
    }
    fn next_label(&self, kind: &PartKind) -> String {
        let pre = kind.prefix();
        let n = (1..).find(|k| !self.parts.iter().any(|p| p.label == format!("{pre}{k}"))).unwrap_or(1);
        format!("{pre}{n}")
    }
    fn check_free(&self, holes: &[Hole], ignore: Option<u64>) -> Result<(), String> {
        let mut seen = HashSet::new();
        for &h in holes {
            if !self.valid(h) {
                return Err(format!("Loch {h} gibt es auf diesem Steckbrett nicht."));
            }
            if !seen.insert(h) {
                return Err(format!("Zwei Anschlüsse im selben Loch {h}."));
            }
            let used = self.parts.iter().filter(|p| Some(p.id) != ignore).any(|p| p.pins.contains(&h)) || self.wires.iter().any(|w| w.a == h || w.b == h);
            if used {
                return Err(format!("Loch {h} ist schon belegt ({}).", self.occupied().get(&h).cloned().unwrap_or_default()));
            }
        }
        Ok(())
    }
    /// The holes of a part placed with its first pin at `at` (fixed parts and default leg
    /// spacings), turned by `rot` quarter turns.
    pub fn footprint(&self, kind: &PartKind, at: Hole, rot: u8) -> Result<Vec<Hole>, String> {
        let offs = kind.offsets();
        if at.is_rail() {
            if offs.iter().all(|o| o.1 == 0) && rot % 2 == 0 {
                // along a rail (e.g. a capacitor between the rails is placed pin by pin)
                return offs.iter().map(|&(dc, _)| Hole::new(at.row, (at.col as i32 + if rot == 2 { -dc } else { dc }) as u8)).map(Ok).collect();
            }
            return Err("Dieses Bauteil wird in die Reihen a–j gesteckt.".into());
        }
        let r0 = at.term_index().unwrap();
        offs.iter()
            .map(|&(dc, dr)| {
                let (dc, dr) = match rot % 4 {
                    0 => (dc, dr),
                    1 => (-dr, dc),
                    2 => (-dc, -dr),
                    _ => (dr, -dc),
                };
                let (c, r) = (at.col as i32 + dc, r0 + dr);
                if !(0..10).contains(&r) || c < 1 || c > self.size.columns() as i32 {
                    return Err(format!("{} passt an {at} nicht auf das Steckbrett.", kind.name()));
                }
                Ok(Hole::new(2 + r as u8, c as u8))
            })
            .collect()
    }
    /// Plugs a part into the given holes; returns its id.
    pub fn add_part(&mut self, kind: PartKind, pins: Vec<Hole>) -> Result<u64, String> {
        let n = kind.pin_names().len();
        if pins.len() != n {
            return Err(format!("{} hat {} Anschlüsse, angegeben sind {}.", kind.name(), n, pins.len()));
        }
        self.check_free(&pins, None)?;
        validate_kind(&kind)?;
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        let label = self.next_label(&kind);
        self.parts.push(Part { id, kind, pins, label, broken: false });
        Ok(id)
    }
    /// Plugs a jumper wire; returns its id.
    pub fn add_wire(&mut self, a: Hole, b: Hole, color: WireColor) -> Result<u64, String> {
        if a == b {
            return Err("Anfang und Ende des Drahts sind dasselbe Loch.".into());
        }
        self.check_free(&[a, b], None)?;
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        self.wires.push(Jumper { id, a, b, color });
        Ok(id)
    }
    /// Removes a part or a wire by id.
    pub fn remove(&mut self, id: u64) -> bool {
        let n = self.parts.len() + self.wires.len();
        self.parts.retain(|p| p.id != id);
        self.wires.retain(|w| w.id != id);
        n != self.parts.len() + self.wires.len()
    }
    /// Moves a part to new holes.
    pub fn move_part(&mut self, id: u64, pins: Vec<Hole>) -> Result<(), String> {
        let p = self.part(id).ok_or("Bauteil nicht gefunden.")?;
        if pins.len() != p.pins.len() {
            return Err("Falsche Anzahl Anschlüsse.".into());
        }
        self.check_free(&pins, Some(id))?;
        self.part_mut(id).unwrap().pins = pins;
        Ok(())
    }
    /// Whether two holes are electrically the same node (strips, jumpers, pins of the same
    /// name on a board, a button's fixed pairs).
    pub fn connected(&self, a: Hole, b: Hole) -> bool {
        let net = Netlist::build(self);
        net.node(a).is_some() && net.node(a) == net.node(b)
    }
    pub fn netlist(&self) -> Netlist {
        Netlist::build(self)
    }
    /// Marks the parts a simulation destroyed as broken; returns their labels.
    pub fn apply_damage(&mut self, sol: &Solution) -> Vec<String> {
        let mut out = vec![];
        for p in &mut self.parts {
            if !p.broken && sol.parts.get(&p.id).is_some_and(|s| s.destroyed) && can_break(&p.kind) {
                p.broken = true;
                out.push(p.label.clone());
            }
        }
        out
    }
    /// Replaces a broken part by a new one of the same kind.
    pub fn repair(&mut self, id: u64) -> bool {
        match self.part_mut(id) {
            Some(p) if p.broken => {
                p.broken = false;
                true
            }
            _ => false,
        }
    }
    pub fn broken_parts(&self) -> Vec<&Part> {
        self.parts.iter().filter(|p| p.broken).collect()
    }
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
    pub fn from_json(s: &str) -> Result<Breadboard, String> {
        serde_json::from_str(s).map_err(|e| e.to_string())
    }
}

/// Parts that can be destroyed (sources, boards and instruments only warn).
pub fn can_break(k: &PartKind) -> bool {
    match k {
        PartKind::Battery9V | PartKind::BatteryAA { .. } | PartKind::LabSupply { .. } | PartKind::Board { .. } | PartKind::Button | PartKind::Switch { .. } => false,
        PartKind::Multimeter { mode } => *mode == MeterMode::Ampere,
        PartKind::Ext(e) => !matches!(e, ExtPart::FunctionGen { .. } | ExtPart::Scope { .. } | ExtPart::Fuse { .. }),
        _ => true,
    }
}

fn validate_kind(k: &PartKind) -> Result<(), String> {
    match k {
        PartKind::Resistor { ohms, watts } if !(*ohms > 0.0 && ohms.is_finite() && *watts > 0.0) => Err("Widerstandswert muss größer als 0 sein.".into()),
        PartKind::Capacitor { farads, volts, .. } if !(*farads > 0.0 && *volts > 0.0) => Err("Kapazität muss größer als 0 sein.".into()),
        PartKind::Potentiometer { ohms, pos } if !(*ohms > 0.0 && (0.0..=1.0).contains(pos)) => Err("Potentiometer: Wert > 0, Schleifer 0–1.".into()),
        PartKind::BatteryAA { cells } if *cells == 0 || *cells > 8 => Err("1 bis 8 AA-Zellen.".into()),
        PartKind::LabSupply { volts, amps, .. } if !(*volts >= 0.0 && *volts <= 30.0 && *amps > 0.0 && *amps <= 5.0) => Err("Labornetzteil: 0–30 V, 0–5 A.".into()),
        PartKind::Board { kind, .. } if !BOARDS.contains(kind) => Err(format!("{} passt nicht auf ein Steckbrett (Arduino Nano oder Raspberry Pi Pico).", kind.name())),
        PartKind::Ext(e) => e.validate(),
        _ => Ok(()),
    }
}

// ------------------------------------------------------------------ netlist

/// Electrical nodes of the breadboard.
#[derive(Clone, Debug, Default)]
pub struct Netlist {
    pub size: BoardSize,
    pub split: bool,
    /// contact strip → node
    pub strips: HashMap<u32, usize>,
    /// node of each pin of each part, by part index
    pub pins: Vec<Vec<usize>>,
    pub nodes: usize,
}

fn find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

impl Netlist {
    pub fn build(bb: &Breadboard) -> Netlist {
        let mut raw: HashMap<u32, usize> = HashMap::new();
        let id = |s: u32, raw: &mut HashMap<u32, usize>| {
            let n = raw.len();
            *raw.entry(s).or_insert(n)
        };
        for p in &bb.parts {
            for &h in &p.pins {
                id(bb.strip(h), &mut raw);
            }
        }
        for w in &bb.wires {
            id(bb.strip(w.a), &mut raw);
            id(bb.strip(w.b), &mut raw);
        }
        let mut parent: Vec<usize> = (0..raw.len()).collect();
        let join = |a: Hole, b: Hole, parent: &mut Vec<usize>| {
            let (x, y) = (raw[&bb.strip(a)], raw[&bb.strip(b)]);
            let (rx, ry) = (find(parent, x), find(parent, y));
            parent[rx] = ry;
        };
        for w in &bb.wires {
            join(w.a, w.b, &mut parent);
        }
        for p in &bb.parts {
            let names = p.kind.pin_names();
            match &p.kind {
                PartKind::Button if p.pins.len() == 4 => {
                    join(p.pins[0], p.pins[1], &mut parent);
                    join(p.pins[2], p.pins[3], &mut parent);
                }
                PartKind::Board { .. } | PartKind::Ext(ExtPart::SevenSeg { .. }) => {
                    for i in 0..p.pins.len() {
                        for j in i + 1..p.pins.len() {
                            if names[i] == names[j] {
                                join(p.pins[i], p.pins[j], &mut parent);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        let mut roots: HashMap<usize, usize> = HashMap::new();
        let mut strips = HashMap::new();
        let mut keys: Vec<(u32, usize)> = raw.iter().map(|(k, v)| (*k, *v)).collect();
        keys.sort();
        for (s, v) in keys {
            let r = find(&mut parent, v);
            let n = roots.len();
            strips.insert(s, *roots.entry(r).or_insert(n));
        }
        let pins = bb.parts.iter().map(|p| p.pins.iter().map(|h| strips[&bb.strip(*h)]).collect()).collect();
        Netlist { size: bb.size, split: bb.split_rails, strips, pins, nodes: roots.len() }
    }
    pub fn node(&self, h: Hole) -> Option<usize> {
        self.strips.get(&strip_id(self.size, self.split, h)).copied()
    }
}

// ------------------------------------------------------------------ simulation

/// What the user does while testing (not saved).
#[derive(Clone, Debug, Default)]
pub struct Stimulus {
    /// buttons held down
    pub pressed: HashSet<u64>,
    /// simulation time in seconds (blinking pins)
    pub time: f64,
}

/// State carried between time steps: capacitor voltages (+ minus −).
#[derive(Clone, Debug, Default)]
pub struct SimState {
    pub caps: HashMap<u64, f64>,
    pub time: f64,
    /// flip-flops, relays, coil currents, motor speeds, temperatures
    pub ext: ExtState,
    /// oscilloscope recordings by part
    pub traces: HashMap<u64, bb_sim::Trace>,
}

/// Result of one part.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartState {
    /// voltage across the part (first pin minus second, LED/diode A−K, battery + − −)
    pub volts: f64,
    /// current through the part in mA (into the first pin; out of + for sources)
    pub ma: f64,
    /// dissipated power, mW
    pub mw: f64,
    /// LED brightness 0–1
    pub glow: f32,
    pub status: String,
    /// multimeter display
    pub reading: Option<String>,
    /// on-board lamps of a board: (name, brightness)
    pub lamps: Vec<(String, f32)>,
    /// overloaded (shown dark red / smoking)
    pub damaged: bool,
    /// overloaded far enough to be destroyed (`Breadboard::apply_damage` marks it broken)
    pub destroyed: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Solution {
    pub net: Netlist,
    /// node voltages against the reference node
    pub v: Vec<f64>,
    /// nodes connected to a source (others read "offen")
    pub defined: Vec<bool>,
    /// node used as 0 V (minus of the first source)
    pub ground: Option<usize>,
    pub parts: HashMap<u64, PartState>,
    pub warnings: Vec<String>,
    pub converged: bool,
    /// Newton iterations used
    pub iterations: usize,
    /// state of the extended parts after this solve (traces, relays, motors …)
    pub ext: ExtState,
    /// absolute node voltages including internal nodes (extended parts)
    pub v_abs: Vec<f64>,
    pub ext_j: HashMap<(u64, u8), (usize, usize)>,
}

impl Solution {
    /// Voltage of a hole against ground; None while the hole floats.
    pub fn voltage(&self, h: Hole) -> Option<f64> {
        let n = self.net.node(h)?;
        self.defined.get(n).copied().unwrap_or(false).then(|| self.v[n])
    }
    /// Voltage between two holes (red minus black probe).
    pub fn between(&self, red: Hole, black: Hole) -> Option<f64> {
        let (a, b) = (self.net.node(red)?, self.net.node(black)?);
        (self.defined[a] && self.defined[b]).then(|| self.v[a] - self.v[b])
    }
    pub fn part(&self, id: u64) -> Option<&PartState> {
        self.parts.get(&id)
    }
}

#[derive(Clone, Copy, Debug)]
pub enum El {
    G { a: usize, b: usize, g: f64 },
    /// Norton source: v(p) − v(n) = v behind conductance g
    Src { p: usize, n: usize, v: f64, g: f64 },
    /// like `Src`, but an internal offset of a device model (a breakdown or threshold
    /// voltage): it powers nothing by itself
    Off { p: usize, n: usize, v: f64, g: f64 },
    /// current i out of node n, through the source, into node p
    Cur { p: usize, n: usize, i: f64 },
    D { a: usize, k: usize, is: f64, nvt: f64, idx: usize },
    /// nonlinear multi-terminal device (`bb_sim::DevEq`), terminals in `n`
    Dev { eq: DevEq, n: [usize; 5], idx: usize },
}

impl El {
    /// Nodes the element touches.
    fn nodes(&self) -> Vec<usize> {
        match *self {
            El::G { a, b, .. } => vec![a, b],
            El::Src { p, n, .. } | El::Off { p, n, .. } | El::Cur { p, n, .. } => vec![p, n],
            El::D { a, k, .. } => vec![a, k],
            El::Dev { eq, n, .. } => n[..eq.terminals()].to_vec(),
        }
    }
    /// Nodes between which current can flow (a MOSFET gate and op-amp inputs draw none).
    fn conducting(&self) -> Vec<usize> {
        match *self {
            El::Dev { eq: DevEq::Mos(_), n, .. } => vec![n[0], n[2]],
            El::Dev { eq: DevEq::OpAmp(_), n, .. } => vec![n[2], n[3], n[4]],
            _ => self.nodes(),
        }
    }
}

pub fn pnjlim_pub(vnew: f64, vold: f64, vt: f64, vcrit: f64) -> f64 {
    pnjlim(vnew, vold, vt, vcrit)
}

/// Dense Gaussian elimination with partial pivoting.
fn gauss(n: usize, mut g: Vec<f64>, mut rhs: Vec<f64>) -> Vec<f64> {
    for col in 0..n {
        let piv = (col..n).max_by(|&a, &b| g[a * n + col].abs().partial_cmp(&g[b * n + col].abs()).unwrap()).unwrap();
        if g[piv * n + col].abs() < 1e-300 {
            continue;
        }
        if piv != col {
            for k in 0..n {
                g.swap(col * n + k, piv * n + k);
            }
            rhs.swap(col, piv);
        }
        let d = g[col * n + col];
        for row in col + 1..n {
            let f = g[row * n + col] / d;
            if f != 0.0 {
                for k in col..n {
                    g[row * n + k] -= f * g[col * n + k];
                }
                rhs[row] -= f * rhs[col];
            }
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let mut s = rhs[row];
        for k in row + 1..n {
            s -= g[row * n + k] * x[k];
        }
        let d = g[row * n + row];
        x[row] = if d.abs() < 1e-300 { 0.0 } else { s / d };
    }
    x
}

fn pnjlim(vnew: f64, vold: f64, vt: f64, vcrit: f64) -> f64 {
    if vnew > vcrit && (vnew - vold).abs() > 2.0 * vt {
        if vold > 0.0 {
            let arg = 1.0 + (vnew - vold) / vt;
            if arg > 0.0 {
                vold + vt * arg.ln()
            } else {
                vcrit
            }
        } else {
            vt * (vnew / vt).ln()
        }
    } else {
        vnew
    }
}

/// Newton–Raphson state carried between solves of one operating point.
#[derive(Default)]
struct Warm {
    vd: Vec<f64>,
    dv: Vec<[f64; 5]>,
    v: Vec<f64>,
}

/// Newton–Raphson on the nodal equations; `w` holds the diode voltages, the device
/// linearisation points and the node voltages between calls. If the full circuit does not
/// converge, the sources are ramped up from zero (source stepping, as SPICE does).
/// Iterations after which junctions carrying less than 1 nA count as converged.
const LOOSE_AFTER: usize = 50;

fn newton(n: usize, els: &[El], w: &mut Warm, prefer: Option<usize>) -> (Vec<f64>, bool, usize) {
    let (v, ok, it) = newton_at(n, els, w, prefer, 1.0);
    if ok {
        return (v, ok, it);
    }
    let mut total = it;
    let mut ok_all = true;
    w.v = vec![0.0; n];
    for k in 1..=20 {
        let scale = k as f64 / 20.0;
        let (_, ok, it) = newton_at(n, els, w, prefer, scale);
        total += it;
        ok_all &= ok;
    }
    let (v, ok, it) = newton_at(n, els, w, prefer, 1.0);
    (v, ok && ok_all || ok, total + it)
}

fn newton_at(n: usize, els: &[El], w: &mut Warm, prefer: Option<usize>, scale: f64) -> (Vec<f64>, bool, usize) {
    let mut parent: Vec<usize> = (0..n).collect();
    let mut touched = vec![false; n];
    for e in els {
        let ns = e.nodes();
        for &a in &ns {
            touched[a] = true;
        }
        for pair in ns.windows(2) {
            let (ra, rb) = (find(&mut parent, pair[0]), find(&mut parent, pair[1]));
            parent[ra] = rb;
        }
    }
    let mut tie: HashMap<usize, usize> = HashMap::new();
    if let Some(g) = prefer.filter(|&g| g < n) {
        let r = find(&mut parent, g);
        tie.insert(r, g);
    }
    for i in 0..n {
        let r = find(&mut parent, i);
        tie.entry(r).or_insert(i);
    }
    let ties: HashSet<usize> = tie.values().copied().collect();
    // clusters without any source carry no current: their junctions need no convergence
    let mut powered: HashSet<usize> = HashSet::new();
    for e in els {
        if let El::Src { p, .. } | El::Cur { p, .. } = *e {
            powered.insert(find(&mut parent, p));
        }
    }
    let live: Vec<bool> = (0..n).map(|i| powered.contains(&find(&mut parent, i))).collect();
    if w.v.len() != n {
        w.v = vec![0.0; n];
    }
    let mut v = w.v.clone();
    let has_nonlinear = els.iter().any(|e| matches!(e, El::D { .. } | El::Dev { .. }));
    for it in 1..=400 {
        let mut g = vec![0.0; n * n];
        let mut rhs = vec![0.0; n];
        for i in 0..n {
            if ties.contains(&i) {
                g[i * n + i] += 1.0;
            } else if !touched[i] {
                g[i * n + i] += GMIN;
            }
        }
        let stamp = |a: usize, b: usize, c: f64, g: &mut Vec<f64>| {
            g[a * n + a] += c;
            g[b * n + b] += c;
            g[a * n + b] -= c;
            g[b * n + a] -= c;
        };
        for e in els {
            match *e {
                El::G { a, b, g: c } => stamp(a, b, c, &mut g),
                El::Src { p, n: m, v: e, g: c } | El::Off { p, n: m, v: e, g: c } => {
                    stamp(p, m, c, &mut g);
                    rhs[p] += e * c * scale;
                    rhs[m] -= e * c * scale;
                }
                El::Cur { p, n: m, i } => {
                    rhs[p] += i * scale;
                    rhs[m] -= i * scale;
                }
                El::D { a, k, is, nvt, idx } => {
                    let x = w.vd[idx];
                    let ex = (x / nvt).min(80.0).exp();
                    let id = is * (ex - 1.0);
                    let gd = is / nvt * ex + GMIN;
                    let ieq = id - gd * x;
                    stamp(a, k, gd, &mut g);
                    rhs[a] -= ieq;
                    rhs[k] += ieq;
                }
                El::Dev { eq, n: nn, idx } => {
                    let k = eq.terminals();
                    let vv: Vec<f64> = (0..k).map(|t| v[nn[t]]).collect();
                    let (ev, v0) = bb_sim::dev_eval(&eq, &vv, &mut w.dv[idx]);
                    for x in 0..k {
                        let mut lin = 0.0;
                        for y in 0..k {
                            g[nn[x] * n + nn[y]] += ev.j[x][y];
                            lin += ev.j[x][y] * v0[y];
                        }
                        rhs[nn[x]] -= ev.i[x] - lin;
                    }
                    // GMIN across the controlling junctions
                    match eq {
                        DevEq::Bjt(_) => {
                            stamp(nn[1], nn[2], GMIN, &mut g);
                            stamp(nn[1], nn[0], GMIN, &mut g);
                        }
                        DevEq::Mos(_) => {
                            stamp(nn[0], nn[2], GMIN, &mut g);
                            stamp(nn[1], nn[2], GMIN, &mut g);
                        }
                        DevEq::OpAmp(_) => {
                            stamp(nn[2], nn[4], GMIN, &mut g);
                            stamp(nn[0], nn[4], GMIN, &mut g);
                            stamp(nn[1], nn[4], GMIN, &mut g);
                        }
                        DevEq::Reg(_) => stamp(nn[2], nn[1], GMIN, &mut g),
                    }
                }
            }
        }
        let new = gauss(n, g, rhs);
        let mut done = true;
        for e in els {
            match *e {
                El::D { a, k, is, nvt, idx } => {
                    let raw = new[a] - new[k];
                    let vcrit = nvt * (nvt / (std::f64::consts::SQRT_2 * is)).ln();
                    let lim = pnjlim(raw, w.vd[idx], nvt, vcrit);
                    // converged when the junction voltage stands still, or when what still
                    // moves changes the junction current by less than a femtoampere (a
                    // floating anode creeps towards 0 V on GMIN alone)
                    let di = is * (((raw / nvt).min(80.0)).exp() - ((w.vd[idx] / nvt).min(80.0)).exp()) + GMIN * (raw - w.vd[idx]);
                    // after 50 iterations a junction below 1 nA may still jitter: such a node
                    // floats between leakage currents, its voltage is rounding noise and no
                    // current anyone could see depends on it
                    let tiny = it > LOOSE_AFTER && is * ((raw / nvt).min(80.0).exp() - 1.0).abs() < 1e-9 && is * ((w.vd[idx] / nvt).min(80.0).exp() - 1.0).abs() < 1e-9;
                    if (raw - w.vd[idx]).abs() > 1e-10 && di.abs() > 1e-15 && !tiny && live[a] {
                        done = false;
                    }
                    w.vd[idx] = lim;
                }
                El::Dev { eq, n: nn, idx } => {
                    let vv: Vec<f64> = (0..eq.terminals()).map(|t| new[nn[t]]).collect();
                    if live[nn[0]] && !bb_sim::dev_converged(&eq, &vv, &w.dv[idx], it > LOOSE_AFTER) {
                        done = false;
                    }
                }
                _ => {}
            }
        }
        v = new;
        // an unpowered island carries no current: all its nodes sit at its reference
        for i in 0..n {
            if !live[i] {
                v[i] = v[tie[&find(&mut parent, i)]];
            }
        }
        if done && (it > 1 || !has_nonlinear) {
            w.v = v.clone();
            return (v, true, it);
        }
    }
    w.v = v.clone();
    (v, false, 400)
}

/// How a board is supplied.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Power {
    Off,
    Usb,
    Input(usize),
}

struct Builder<'a> {
    bb: &'a Breadboard,
    net: &'a Netlist,
    stim: &'a Stimulus,
    /// first internal node (diode junctions)
    extra: usize,
}

struct Plan {
    els: Vec<El>,
    nodes: usize,
    /// per part: internal node of a diode/LED and its diode index
    junction: HashMap<u64, (usize, usize)>,
    /// diode index → parameters
    diodes: Vec<DiodeParams>,
    /// junctions of extended parts by (part, key)
    ext_j: HashMap<(u64, u8), (usize, usize)>,
    /// number of `El::Dev` devices
    devs: usize,
}

/// Time step input of a solve: capacitor voltages, extended part states, step and time.
#[derive(Clone, Copy)]
struct Dyn<'a> {
    caps: Option<(&'a HashMap<u64, f64>, f64)>,
    ext: &'a ExtState,
    t: f64,
    traces: Option<&'a HashMap<u64, bb_sim::Trace>>,
}

impl<'a> Builder<'a> {
    fn node(&self, part: usize, pin: &str) -> Option<usize> {
        let p = &self.bb.parts[part];
        p.kind.pin_names().iter().position(|n| n == pin).map(|i| self.net.pins[part][i])
    }

    fn plan(&self, power: &[Power], cc: &[bool], reads: &HashMap<(usize, String), bool>, dy: Dyn, ext: &ExtState) -> Plan {
        let caps = dy.caps;
        let mut els = vec![];
        let mut nodes = self.extra;
        let mut junction = HashMap::new();
        let mut diodes = vec![];
        let mut ext_j = HashMap::new();
        let mut devs = 0;
        for (i, p) in self.bb.parts.iter().enumerate() {
            let pin = |k: usize| self.net.pins[i][k];
            if p.broken {
                match &p.kind {
                    // destroyed passive parts are open; an ammeter with a blown fuse too
                    PartKind::Resistor { .. } | PartKind::Led { .. } | PartKind::Capacitor { .. } | PartKind::Potentiometer { .. } => continue,
                    PartKind::Diode { .. } => continue,
                    PartKind::Multimeter { mode: MeterMode::Ampere } => continue,
                    _ => {}
                }
            }
            match &p.kind {
                PartKind::Ext(e) => {
                    let mut st = Stamp { els: &mut els, nodes: &mut nodes, diodes: &mut diodes, ext_j: &mut ext_j, devs: &mut devs };
                    bb_sim::stamp(&mut st, p, e, &self.net.pins[i], &ext.dev(p.id), dy.t, caps.map(|c| c.1));
                }
                PartKind::Resistor { ohms, .. } => els.push(El::G { a: pin(0), b: pin(1), g: 1.0 / ohms }),
                PartKind::Led { .. } | PartKind::Diode { .. } => {
                    let d = match &p.kind {
                        PartKind::Led { color } => led_params(*color),
                        PartKind::Diode { model } => model.params(),
                        _ => unreachable!(),
                    };
                    let mid = nodes;
                    nodes += 1;
                    els.push(El::G { a: pin(0), b: mid, g: 1.0 / d.rs.max(1e-6) });
                    els.push(El::D { a: mid, k: pin(1), is: d.is, nvt: d.n * VT, idx: diodes.len() });
                    junction.insert(p.id, (mid, diodes.len()));
                    diodes.push(d);
                }
                PartKind::Capacitor { farads, .. } => {
                    if let Some((st, dt)) = caps {
                        let g = farads / dt;
                        let v0 = st.get(&p.id).copied().unwrap_or(0.0);
                        els.push(El::Src { p: pin(0), n: pin(1), v: v0, g });
                    }
                }
                PartKind::Button => {
                    if self.stim.pressed.contains(&p.id) {
                        els.push(El::G { a: pin(0), b: pin(2), g: 1.0 / 0.03 });
                    }
                }
                PartKind::Switch { on } => {
                    els.push(El::G { a: pin(1), b: pin(if *on { 2 } else { 0 }), g: 1.0 / 0.03 });
                }
                PartKind::Potentiometer { ohms, pos } => {
                    let pos = pos.clamp(0.0, 1.0);
                    let r1 = (ohms * pos).max(0.5);
                    let r2 = (ohms * (1.0 - pos)).max(0.5);
                    els.push(El::G { a: pin(0), b: pin(1), g: 1.0 / r1 });
                    els.push(El::G { a: pin(1), b: pin(2), g: 1.0 / r2 });
                }
                PartKind::Battery9V => els.push(El::Src { p: pin(0), n: pin(1), v: 9.0, g: 1.0 / 1.5 }),
                PartKind::BatteryAA { cells } => els.push(El::Src { p: pin(0), n: pin(1), v: 1.5 * *cells as f64, g: 1.0 / (0.15 * *cells as f64) }),
                PartKind::LabSupply { volts, amps, on } => {
                    if *on {
                        if cc[i] {
                            els.push(El::Cur { p: pin(0), n: pin(1), i: *amps });
                        } else {
                            els.push(El::Src { p: pin(0), n: pin(1), v: *volts, g: 1.0 / SUPPLY_R });
                        }
                    }
                }
                PartKind::Multimeter { mode } => match mode {
                    MeterMode::Volt => els.push(El::G { a: pin(0), b: pin(1), g: 1.0 / METER_RIN }),
                    MeterMode::Ampere => els.push(El::G { a: pin(0), b: pin(1), g: 1.0 / METER_SHUNT }),
                    MeterMode::Ohm => els.push(El::Src { p: pin(0), n: pin(1), v: METER_OHM_V, g: 1.0 / METER_OHM_R }),
                },
                PartKind::Board { kind, programs, .. } => {
                    let s = kind.spec();
                    let Some(gnd) = self.node(i, "GND") else { continue };
                    let rails: &[(&str, f64)] = match power[i] {
                        Power::Off => &[],
                        Power::Usb => s.usb,
                        Power::Input(k) => s.inputs[k].2,
                    };
                    for &(rail, v) in rails {
                        if let Some(n) = self.node(i, rail) {
                            els.push(El::Src { p: n, n: gnd, v, g: 1.0 / RAIL_R });
                        }
                    }
                    if power[i] == Power::Off {
                        continue;
                    }
                    if let Power::Input(k) = power[i] {
                        if let Some(n) = self.node(i, s.inputs[k].0) {
                            // the board's own consumption, about 25 mA
                            els.push(El::G { a: n, b: gnd, g: 0.025 / s.inputs[k].1.max(3.3) });
                        }
                    }
                    for pr in programs {
                        let Some(n) = self.node(i, &pr.pin) else { continue };
                        if !kind.is_gpio(&pr.pin) {
                            continue;
                        }
                        let level = match &pr.mode {
                            Mode::Pullup => {
                                els.push(El::Src { p: n, n: gnd, v: s.logic, g: 1.0 / PULLUP_R });
                                continue;
                            }
                            Mode::Input => continue,
                            _ if kind.input_only(&pr.pin) => continue,
                            m => drive_level(m, self.stim.time, |pin| reads.get(&(i, pin.to_string())).copied().unwrap_or(false)),
                        };
                        els.push(El::Src { p: n, n: gnd, v: if level { s.logic } else { 0.0 }, g: 1.0 / GPIO_R });
                    }
                }
            }
        }
        Plan { els, nodes, junction, diodes, ext_j, devs }
    }
}

use bb_sim::Stamp;

/// Lab supply output resistance, board rail resistance, GPIO driver resistance, pull-up.
pub const SUPPLY_R: f64 = 0.005;
pub const RAIL_R: f64 = 0.3;
pub const GPIO_R: f64 = 25.0;
pub const PULLUP_R: f64 = 35_000.0;

fn drive_level(m: &Mode, time: f64, read: impl Fn(&str) -> bool) -> bool {
    match m {
        Mode::High => true,
        Mode::Low => false,
        Mode::Blink(ms) => ((time * 1000.0 / (*ms).max(1) as f64).floor() as i64) % 2 == 0,
        Mode::Follow { input, invert } => read(input) != *invert,
        _ => false,
    }
}

/// DC operating point (capacitors open).
pub fn simulate(bb: &Breadboard, stim: &Stimulus) -> Solution {
    let ext = ExtState::default();
    run(bb, stim, Dyn { caps: None, ext: &ext, t: stim.time, traces: None })
}

/// DC operating point with the discrete states (relays, flip-flops, tripped fuses …) of a
/// running simulation.
pub fn simulate_with(bb: &Breadboard, stim: &Stimulus, state: &SimState) -> Solution {
    run(bb, stim, Dyn { caps: None, ext: &state.ext, t: state.time, traces: Some(&state.traces) })
}

/// One time step of `dt` seconds: capacitors charge and discharge; `state` is updated.
pub fn step(bb: &Breadboard, stim: &Stimulus, state: &mut SimState, dt: f64) -> Solution {
    let dt = dt.max(1e-9);
    let t = state.time + dt;
    let mut sol = run(bb, stim, Dyn { caps: Some((&state.caps, dt)), ext: &state.ext, t, traces: Some(&state.traces) });
    // integrate the extended parts over the step
    let mut ext = std::mem::take(&mut sol.ext);
    if bb.parts.iter().any(|p| matches!(p.kind, PartKind::Ext(_))) {
        let net = &sol.net;
        let v_abs = &sol.v_abs;
        let ext_j = &sol.ext_j;
        let view = bb_sim::View { v: v_abs, ext_j };
        let mut log = vec![];
        for (i, p) in bb.parts.iter().enumerate() {
            if let PartKind::Ext(e) = &p.kind {
                let mut d = ext.dev(p.id);
                bb_sim::post_step(p, e, &net.pins[i], &view, &mut d, t, dt, &mut log);
                ext.devs.insert(p.id, d);
                if let ExtPart::Scope { .. } = e {
                    let pins = &net.pins[i];
                    let g = view.at(pins[2]);
                    state.traces.entry(p.id).or_default().push(t, view.at(pins[0]) - g, view.at(pins[1]) - g);
                }
            }
        }
        for l in log {
            ext.log(t, l);
        }
    }
    ext.events.retain(|(et, _)| t - et < 5.0 || *et > t);
    ext.devs.retain(|id, _| bb.part(*id).is_some());
    state.traces.retain(|id, _| bb.part(*id).is_some());
    state.ext = ext.clone();
    sol.ext = ext;
    for p in &bb.parts {
        if let PartKind::Capacitor { .. } = p.kind {
            if let Some(ps) = sol.parts.get(&p.id) {
                state.caps.insert(p.id, ps.volts);
            }
        }
    }
    state.caps.retain(|id, _| bb.part(*id).is_some());
    state.time += dt;
    sol
}

/// Advances `total` seconds in steps of at most `max_dt`.
pub fn advance(bb: &Breadboard, stim: &Stimulus, state: &mut SimState, total: f64, max_dt: f64) -> Solution {
    let n = (total / max_dt).ceil().max(1.0) as usize;
    let dt = total / n as f64;
    let mut sol = Solution::default();
    for _ in 0..n {
        sol = step(bb, stim, state, dt);
    }
    sol
}

fn run(bb: &Breadboard, stim: &Stimulus, dy: Dyn) -> Solution {
    let caps = dy.caps;
    let net = Netlist::build(bb);
    let builder = Builder { bb, net: &net, stim, extra: net.nodes };
    let count = bb.parts.len();
    let mut power: Vec<Power> = bb.parts.iter().map(|p| if matches!(p.kind, PartKind::Board { usb: true, .. }) { Power::Usb } else { Power::Off }).collect();
    let mut cc = vec![false; count];
    let mut reads: HashMap<(usize, String), bool> = HashMap::new();
    let mut warm = Warm::default();
    let mut ext = dy.ext.clone();
    let mut total_it = 0;
    let mut pass = 0;
    let (plan, result, settled) = loop {
        pass += 1;
        let plan = builder.plan(&power, &cc, &reads, dy, &ext);
        if warm.vd.len() != plan.diodes.len() {
            warm.vd = plan.diodes.iter().map(|d| if d.n > 3.0 { 0.0 } else { 0.6 * d.n }).collect();
        }
        if warm.dv.len() != plan.devs {
            warm.dv = vec![[0.0; 5]; plan.devs];
        }
        let result = newton(plan.nodes.max(1), &plan.els, &mut warm, ground_hint(bb, &net));
        total_it += result.2;
        let v = &result.0;
        let mut changed = false;
        {
            let view = bb_sim::View { v, ext_j: &plan.ext_j };
            for (i, p) in bb.parts.iter().enumerate() {
                if let PartKind::Ext(e) = &p.kind {
                    let mut d = ext.dev(p.id);
                    if bb_sim::update(p, e, &net.pins[i], &view, &mut d, caps.map(|c| c.1)) {
                        changed = true;
                    }
                    ext.devs.insert(p.id, d);
                }
            }
        }
        for (i, p) in bb.parts.iter().enumerate() {
            match &p.kind {
                PartKind::LabSupply { volts, amps, on: true } => {
                    let (a, b) = (net.pins[i][0], net.pins[i][1]);
                    let vt = v[a] - v[b];
                    if !cc[i] {
                        let out = (volts - vt) / SUPPLY_R;
                        if out > *amps * (1.0 + 1e-9) {
                            cc[i] = true;
                            changed = true;
                        }
                    } else if vt > *volts * (1.0 + 1e-9) {
                        cc[i] = false;
                        changed = true;
                    }
                }
                PartKind::Board { kind, usb, programs } => {
                    let s = kind.spec();
                    let Some(gnd) = builder.node(i, "GND") else { continue };
                    let new = if *usb {
                        Power::Usb
                    } else {
                        s.inputs
                            .iter()
                            .enumerate()
                            .position(|(k, (rail, min, _))| {
                                // a rail the board drives itself does not count as supply
                                let driven = match power[i] {
                                    Power::Input(j) => s.inputs[j].2.iter().any(|r| r.0 == *rail) && j != k,
                                    _ => false,
                                };
                                !driven && builder.node(i, rail).is_some_and(|r| v[r] - v[gnd] >= min - 1e-9)
                            })
                            .map_or(Power::Off, Power::Input)
                    };
                    if new != power[i] {
                        power[i] = new;
                        changed = true;
                    }
                    for pr in programs {
                        if let Mode::Follow { input, .. } = &pr.mode {
                            let level = builder.node(i, input).is_some_and(|n| v[n] - v[gnd] > 0.5 * s.logic);
                            if reads.insert((i, input.clone()), level) != Some(level) {
                                changed = true;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if !changed || pass >= 24 {
            break (plan, result, !changed);
        }
    };
    let (v_abs, converged, _) = result;
    let n_all = plan.nodes.max(1);
    let v_abs = if v_abs.len() == n_all { v_abs } else { vec![0.0; n_all] };

    // nodes tied to a source through conducting elements
    let mut parent: Vec<usize> = (0..n_all).collect();
    let mut sourced = vec![false; n_all];
    for e in &plan.els {
        let ns = e.conducting();
        for pair in ns.windows(2) {
            let (ra, rb) = (find(&mut parent, pair[0]), find(&mut parent, pair[1]));
            parent[ra] = rb;
        }
        if matches!(e, El::Src { .. } | El::Cur { .. }) {
            sourced[ns[0]] = true;
        }
    }
    let mut live = HashSet::new();
    for i in 0..n_all {
        if sourced[i] {
            live.insert(find(&mut parent, i));
        }
    }
    // capacitors (open at DC) still pass the reference across in a time step
    let ground = bb.parts.iter().enumerate().find_map(|(i, p)| match &p.kind {
        PartKind::Battery9V | PartKind::BatteryAA { .. } | PartKind::LabSupply { on: true, .. } => Some(net.pins[i][1]),
        PartKind::Board { .. } if power[i] != Power::Off => builder.node(i, "GND"),
        PartKind::Ext(ExtPart::FunctionGen { .. }) => Some(net.pins[i][1]),
        _ => None,
    });
    let v0 = ground.map_or(0.0, |g| v_abs[g]);
    let mut sol = Solution { net: net.clone(), converged, iterations: total_it, ground, ..Default::default() };
    let ext_parts = bb.parts.iter().any(|p| matches!(p.kind, PartKind::Ext(_)));
    sol.v = v_abs[..net.nodes].iter().map(|x| x - v0).collect();
    sol.defined = (0..net.nodes).map(|i| live.contains(&find(&mut parent, i))).collect();

    let d = |a: usize, b: usize| v_abs[a] - v_abs[b];
    let mut warn = |s: String| {
        if !sol.warnings.contains(&s) {
            sol.warnings.push(s);
        }
    };
    let mut states = HashMap::new();
    for (i, p) in bb.parts.iter().enumerate() {
        let pin = |k: usize| net.pins[i][k];
        let mut st = PartState::default();
        let name = format!("{} ({})", p.label, p.kind.name());
        // both legs of a two-legged part in one strip: it is bridged
        if p.pins.len() >= 2 && !p.kind.leads() && !matches!(p.kind, PartKind::Board { .. } | PartKind::Button) {
            // two legs: also when a wire joins their strips; more legs (ICs, relays): only
            // legs in one strip count, pins tied together by wires are a circuit choice
            let shorted = if p.pins.len() == 2 {
                net.pins[i][0] == net.pins[i][1]
            } else {
                let strips: HashSet<u32> = p.pins.iter().map(|h| strip_id(bb.size, bb.split_rails, *h)).collect();
                strips.len() < p.pins.len()
            };
            if shorted {
                warn(format!("{}: Beine im selben Kontaktstreifen – das Bauteil ist kurzgeschlossen.", p.label));
            }
        }
        if p.broken && !matches!(p.kind, PartKind::Ext(_)) {
            st.damaged = true;
            st.destroyed = true;
            st.status = match &p.kind {
                PartKind::Resistor { .. } => "defekt – verbrannt, unterbrochen".into(),
                PartKind::Led { .. } => "defekt – durchgebrannt".into(),
                PartKind::Capacitor { .. } => "defekt – aufgeplatzt".into(),
                PartKind::Multimeter { .. } => "Sicherung defekt – A-Bereich misst nicht".into(),
                _ => "defekt – ersetzen".into(),
            };
            if let PartKind::Multimeter { mode } = &p.kind {
                if *mode != MeterMode::Ampere {
                    st.status.clear();
                }
            }
            if !st.status.is_empty() {
                states.insert(p.id, st);
                continue;
            }
            st.damaged = false;
            st.destroyed = false;
        }
        match &p.kind {
            PartKind::Ext(e) => {
                let dl = |n: usize| sol.defined.get(n).copied().unwrap_or(true);
                let ctx = bb_sim::Ctx { view: bb_sim::View { v: &v_abs, ext_j: &plan.ext_j }, defined: &dl, dt: caps.map(|c| c.1), t: dy.t, traces: dy.traces };
                let mut ws = vec![];
                st = bb_sim::results(p, e, &net.pins[i], &ctx, &ext.dev(p.id), &mut ws);
                for x in ws {
                    warn(x);
                }
            }
            PartKind::Resistor { ohms, watts } => {
                st.volts = d(pin(0), pin(1));
                st.ma = st.volts / ohms * 1000.0;
                st.mw = st.volts * st.volts / ohms * 1000.0;
                if st.mw > watts * 2000.0 {
                    st.damaged = true;
                    st.destroyed = true;
                    warn(format!("{name}: {:.0} mW – verbrennt (zulässig {} W).", st.mw, num(*watts)));
                } else if st.mw > watts * 1000.0 {
                    warn(format!("{name}: {:.0} mW – über der Nennleistung {} W, wird sehr heiß.", st.mw, num(*watts)));
                }
                st.status = format!("{} · {}", fmt_ma(st.ma.abs()), fmt_v(st.volts.abs()));
            }
            PartKind::Led { .. } | PartKind::Diode { .. } => {
                let (mid, _) = plan.junction[&p.id];
                let dp = plan.diodes[plan.junction[&p.id].1];
                st.volts = d(pin(0), pin(1));
                st.ma = d(pin(0), mid) / dp.rs.max(1e-6) * 1000.0;
                st.mw = st.volts * st.ma;
                if let PartKind::Led { .. } = p.kind {
                    let ma = st.ma.max(0.0);
                    st.glow = if ma > 0.02 { ((ma / LED_MAX_MA).sqrt() as f32).clamp(0.18, 1.0) } else { 0.0 };
                    if ma > LED_BURN_MA {
                        st.damaged = true;
                        st.destroyed = true;
                        st.glow = 0.0;
                        warn(format!("{name}: {:.0} mA – die LED brennt durch! Vorwiderstand fehlt oder ist zu klein.", ma));
                    } else if ma > LED_MAX_MA * 1.25 {
                        warn(format!("{name}: {:.0} mA – zu viel Strom (Nennstrom 20 mA), Vorwiderstand vergrößern.", ma));
                    }
                    if -st.volts > 5.0 {
                        warn(format!("{name}: {:.1} V in Sperrrichtung – LEDs vertragen höchstens 5 V.", -st.volts));
                    }
                    st.status = if ma > 0.02 {
                        format!("leuchtet · {} · {}", fmt_ma(ma), fmt_v(st.volts))
                    } else if st.volts < -0.5 {
                        "aus · in Sperrrichtung (falsch herum?)".into()
                    } else {
                        "aus".into()
                    };
                } else {
                    let ma = st.ma.max(0.0);
                    let max = if matches!(p.kind, PartKind::Diode { model: DiodeType::N4148 }) { 300.0 } else { 1000.0 };
                    if ma > max {
                        st.damaged = true;
                        st.destroyed = true;
                        warn(format!("{name}: {:.0} mA – über dem Grenzstrom {:.0} mA.", ma, max));
                    }
                    st.status = if ma > 0.01 { format!("leitet · {} · {}", fmt_ma(ma), fmt_v(st.volts)) } else { format!("sperrt · {}", fmt_v(st.volts)) };
                }
            }
            PartKind::Capacitor { farads, electrolytic, volts } => {
                st.volts = d(pin(0), pin(1));
                if let Some((stc, dt)) = caps {
                    let v0 = stc.get(&p.id).copied().unwrap_or(0.0);
                    st.ma = farads * (st.volts - v0) / dt * 1000.0;
                }
                if st.volts.abs() > *volts {
                    st.damaged = true;
                    st.destroyed = st.volts.abs() > volts * 1.5;
                    warn(format!("{name}: {:.1} V – über der Spannungsfestigkeit {} V.", st.volts.abs(), num(*volts)));
                }
                if *electrolytic && st.volts < -1.0 {
                    st.damaged = true;
                    st.destroyed = st.volts < -3.0;
                    warn(format!("{name}: Elko verpolt ({:.1} V) – Plus an die höhere Spannung!", st.volts));
                }
                st.status = format!("{} · Ladung {:.3} mC", fmt_v(st.volts), farads * st.volts * 1000.0).replace('.', ",");
            }
            PartKind::Button => {
                let pressed = stim.pressed.contains(&p.id);
                st.volts = d(pin(0), pin(2));
                st.ma = if pressed { st.volts / 0.03 * 1000.0 } else { 0.0 };
                st.status = if pressed { format!("gedrückt · {}", fmt_ma(st.ma.abs())) } else { "offen".into() };
                if !pressed && net.pins[i][0] == net.pins[i][2] {
                    warn(format!("{}: der Taster ist dauerhaft überbrückt – um 90° drehen, so dass er den Mittelkanal überspannt.", p.label));
                }
            }
            PartKind::Switch { on } => {
                let k = if *on { 2 } else { 0 };
                st.volts = d(pin(1), pin(k));
                st.ma = st.volts / 0.03 * 1000.0;
                st.status = format!("{} · C–{}", if *on { "ein" } else { "aus" }, if *on { 2 } else { 1 });
            }
            PartKind::Potentiometer { ohms, pos } => {
                st.volts = d(pin(1), pin(2));
                let r1 = (ohms * pos).max(0.5);
                let r2 = (ohms * (1.0 - pos)).max(0.5);
                let a = d(pin(0), pin(1));
                let b = d(pin(1), pin(2));
                st.mw = (a * a / r1 + b * b / r2) * 1000.0;
                st.ma = a / r1 * 1000.0;
                st.status = format!("Schleifer {:.0} % · W–3 {}", pos * 100.0, fmt_v(st.volts));
                if st.mw > 500.0 {
                    st.damaged = true;
                    st.destroyed = true;
                    warn(format!("{name}: {:.0} mW – über 0,5 W, die Widerstandsbahn brennt durch.", st.mw));
                }
            }
            PartKind::Battery9V | PartKind::BatteryAA { .. } => {
                let (emf, r) = match p.kind {
                    PartKind::Battery9V => (9.0, 1.5),
                    PartKind::BatteryAA { cells } => (1.5 * cells as f64, 0.15 * cells as f64),
                    _ => unreachable!(),
                };
                st.volts = d(pin(0), pin(1));
                st.ma = (emf - st.volts) / r * 1000.0;
                st.mw = st.volts * st.ma;
                if pin(0) == pin(1) {
                    warn(format!("{name}: Kurzschluss – Plus und Minus liegen am selben Kontaktstreifen!"));
                    st.damaged = true;
                } else if st.ma > 2000.0 {
                    warn(format!("{name}: Kurzschluss – {:.1} A aus der Batterie, sie wird heiß!", st.ma / 1000.0).replace('.', ","));
                    st.damaged = true;
                }
                st.status = format!("{} · {}", fmt_v(st.volts), fmt_ma(st.ma));
            }
            PartKind::LabSupply { volts, amps, on } => {
                st.volts = d(pin(0), pin(1));
                st.ma = if !on {
                    0.0
                } else if cc[i] {
                    amps * 1000.0
                } else {
                    (volts - st.volts) / SUPPLY_R * 1000.0
                };
                st.mw = st.volts * st.ma;
                st.status = if !on {
                    "aus".into()
                } else if cc[i] {
                    format!("CC · Strombegrenzung · {} · {}", fmt_v(st.volts), fmt_ma(st.ma))
                } else {
                    format!("CV · {} · {}", fmt_v(st.volts), fmt_ma(st.ma))
                };
                st.reading = Some(format!("{:05.2} V  {:.3} A", st.volts.max(0.0), st.ma / 1000.0).replace('.', ","));
                if *on && cc[i] {
                    if pin(0) == pin(1) || st.volts < 0.05 * volts {
                        warn(format!("{name}: Kurzschluss – das Netzteil begrenzt auf {} A (CC).", num(*amps)));
                    } else {
                        warn(format!("{name}: Strombegrenzung aktiv (CC), die Ausgangsspannung bricht auf {} ein.", fmt_v(st.volts)));
                    }
                }
            }
            PartKind::Multimeter { mode } => {
                let x = d(pin(0), pin(1));
                st.volts = x;
                let (text, ma) = match mode {
                    MeterMode::Volt => (format!("{} V", meter_digits(x)), x / METER_RIN * 1000.0),
                    MeterMode::Ampere => {
                        let a = x / METER_SHUNT;
                        if a.abs() > 10.0 {
                            st.damaged = true;
                            st.destroyed = true;
                            warn(format!("{}: über 10 A – die Sicherung des Multimeters brennt durch (im A-Bereich parallel zur Quelle gemessen?).", p.label));
                        }
                        (if a.abs() < 0.2 { format!("{} mA", meter_digits(a * 1000.0)) } else { format!("{} A", meter_digits(a)) }, a * 1000.0)
                    }
                    MeterMode::Ohm => {
                        let i_test = (METER_OHM_V - x) / METER_OHM_R;
                        let r = if i_test > 1e-12 { x / i_test } else { f64::INFINITY };
                        let text = if !(r.is_finite()) || r > 40e6 || r < -1.0 {
                            "OL".to_string()
                        } else if r >= 1e6 {
                            format!("{} MΩ", meter_digits(r / 1e6))
                        } else if r >= 1e3 {
                            format!("{} kΩ", meter_digits(r / 1e3))
                        } else {
                            format!("{} Ω", meter_digits(r))
                        };
                        (text, i_test * 1000.0)
                    }
                };
                if *mode == MeterMode::Ohm {
                    let energized = bb.parts.iter().enumerate().any(|(j, q)| j != i && is_source(&q.kind, power[j]));
                    if energized {
                        warn(format!("{}: Widerstandsmessung in einer Schaltung unter Spannung – Versorgung abklemmen, der Wert ist ungültig.", p.label));
                    }
                }
                st.ma = ma;
                st.status = format!("{} · {}", mode.name(), text);
                st.reading = Some(text);
            }
            PartKind::Board { kind, programs, .. } => {
                let s = kind.spec();
                let gnd = builder.node(i, "GND").unwrap_or(0);
                st.status = match power[i] {
                    Power::Off => "aus – keine Versorgung (USB oder 5V/VIN)".into(),
                    Power::Usb => "läuft über USB".into(),
                    Power::Input(k) => format!("läuft über {} ({})", s.inputs[k].0, fmt_v(builder.node(i, s.inputs[k].0).map_or(0.0, |n| d(n, gnd)))),
                };
                if power[i] != Power::Off {
                    if let Some(l) = s.power_lamp {
                        st.lamps.push((l.into(), 1.0));
                    }
                    if let Some((lamp, pinname, high)) = s.led {
                        let level = match builder.node(i, pinname) {
                            Some(n) => d(n, gnd) > 0.6 * s.logic,
                            None => programs.iter().find(|pr| pr.pin == pinname).is_some_and(|pr| drive_level(&pr.mode, stim.time, |_| false)),
                        };
                        if level == high {
                            st.lamps.push((lamp.into(), 1.0));
                        }
                    }
                    // GPIO load
                    for pr in programs {
                        if !pr.mode.is_output() || kind.input_only(&pr.pin) {
                            continue;
                        }
                        let Some(n) = builder.node(i, &pr.pin) else { continue };
                        let level = drive_level(&pr.mode, stim.time, |pin| reads.get(&(i, pin.to_string())).copied().unwrap_or(false));
                        let target = if level { s.logic } else { 0.0 };
                        let ma = (target - d(n, gnd)) / GPIO_R * 1000.0;
                        if ma.abs() > s.max_ma * 2.0 {
                            warn(format!("{}: {} liefert {:.0} mA – höchstens {:.0} mA pro Pin, der Ausgang wird beschädigt.", p.label, pr.pin, ma.abs(), s.max_ma));
                        } else if ma.abs() > s.max_ma {
                            warn(format!("{}: {} liefert {:.0} mA (empfohlen höchstens {:.0} mA).", p.label, pr.pin, ma.abs(), s.max_ma));
                        }
                    }
                }
                if s.logic < 4.0 {
                    for (k, name) in p.kind.pin_names().iter().enumerate() {
                        let n = net.pins[i][k];
                        if kind.is_gpio(name) && sol.defined.get(n).copied().unwrap_or(false) && d(n, gnd) > 3.6 {
                            warn(format!("{}: {:.1} V an {name} – der Eingang verträgt höchstens 3,6 V.", p.label, d(n, gnd)).replace('.', ","));
                        }
                    }
                }
            }
        }
        states.insert(p.id, st);
    }
    sol.parts = states;
    if !converged {
        sol.warnings.push("Die Simulation ist nicht konvergiert – Werte sind Näherungen.".into());
    }
    if !settled && caps.is_none() {
        sol.warnings.push("Die Schaltung findet keinen Gleichstrom-Zustand (Rückkopplung schwingt) – Simulation starten, um sie im Zeitverlauf zu sehen.".into());
    }
    if ext_parts {
        sol.v_abs = v_abs.clone();
        sol.ext_j = plan.ext_j.clone();
    }
    sol.ext = ext;
    sol
}

/// The minus of the first battery or supply (the node shown as 0 V).
fn ground_hint(bb: &Breadboard, net: &Netlist) -> Option<usize> {
    bb.parts.iter().enumerate().find_map(|(i, p)| match &p.kind {
        PartKind::Battery9V | PartKind::BatteryAA { .. } | PartKind::LabSupply { on: true, .. } => net.pins[i].get(1).copied(),
        _ => None,
    })
    .or_else(|| {
        bb.parts.iter().enumerate().find_map(|(i, p)| match &p.kind {
            PartKind::Ext(ExtPart::FunctionGen { .. }) => net.pins[i].get(1).copied(),
            _ => None,
        })
    })
}

fn is_source(k: &PartKind, power: Power) -> bool {
    match k {
        PartKind::Battery9V | PartKind::BatteryAA { .. } => true,
        PartKind::LabSupply { on, .. } => *on,
        PartKind::Board { .. } => power != Power::Off,
        PartKind::Ext(e) => bb_sim::is_source(e),
        _ => false,
    }
}

/// "12,3 mA", "1,24 A", "850 µA".
pub fn fmt_ma(ma: f64) -> String {
    let a = ma.abs();
    let s = if a >= 1000.0 {
        format!("{:.2} A", ma / 1000.0)
    } else if a >= 1.0 {
        format!("{:.1} mA", ma)
    } else {
        format!("{:.0} µA", ma * 1000.0)
    };
    s.replace('.', ",")
}

pub fn fmt_v(v: f64) -> String {
    format!("{:.2} V", v).replace('.', ",")
}

/// A 4-digit multimeter display.
pub fn meter_digits(x: f64) -> String {
    let a = x.abs();
    let s = if a >= 1000.0 {
        format!("{:.0}", x)
    } else if a >= 100.0 {
        format!("{:.1}", x)
    } else if a >= 10.0 {
        format!("{:.2}", x)
    } else {
        format!("{:.3}", x)
    };
    s.replace('.', ",")
}

// ------------------------------------------------------------------ examples

/// A first circuit: 9 V battery on the rails, 470 Ω and a red LED, a button in series.
pub fn example() -> Breadboard {
    let mut bb = Breadboard::default();
    let t = Hole::t;
    bb.add_part(PartKind::Battery9V, vec![Hole::new(0, 1), Hole::new(1, 1)]).unwrap();
    bb.add_wire(Hole::new(0, 3), t('a', 5), WireColor::Red).unwrap();
    let foot = bb.footprint(&PartKind::Button, t('e', 7), 0).unwrap();
    bb.add_part(PartKind::Button, foot).unwrap();
    bb.add_wire(t('b', 5), t('b', 7), WireColor::Yellow).unwrap();
    bb.add_part(PartKind::Resistor { ohms: 470.0, watts: 0.25 }, vec![t('h', 9), t('h', 13)]).unwrap();
    bb.add_part(PartKind::Led { color: LedColor::Red }, vec![t('g', 13), t('g', 14)]).unwrap();
    bb.add_wire(t('j', 14), Hole::new(12, 12), WireColor::Black).unwrap();
    bb.add_wire(Hole::new(1, 2), Hole::new(12, 2), WireColor::Black).unwrap();
    bb
}
