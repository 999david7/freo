//! The extended part range of the breadboard simulator: semiconductors, ICs, sensors,
//! actuators and bench instruments. `PartKind::Ext` wraps an [`ExtPart`]; every property the
//! breadboard needs of a part (pins, name, footprint, how it is plugged) is defined here.
//!
//! Footprints follow the real packages on a 0.1" grid:
//! * TO-92 and TO-220: three legs in a row, 2.54 mm apart;
//! * DIP-8 / DIP-14 (0.3"): pin 1 at the anchor hole in row e, pins counted to the right
//!   along row e and back along row f, so the package straddles the centre channel;
//! * 0.56" seven-segment display (rows 0.6" apart): pins 1–5 in row d, 6–10 in row h;
//! * relay SRD-05VDC on a breadboard adapter: coil and COM in row e, NC and NO in row f.

use super::bb_models::*;
use super::devices::LedColor;
use serde::{Deserialize, Serialize};

fn default_lux() -> f64 {
    300.0
}
fn room() -> f64 {
    25.0
}
fn one_k() -> f64 {
    1000.0
}
fn yes() -> bool {
    true
}
fn half_amp() -> f64 {
    0.5
}
fn mh() -> f64 {
    0.01
}
fn dcr() -> f64 {
    0.5
}
fn two_v() -> f64 {
    2.0
}
fn one_ms() -> f64 {
    1e-3
}

/// Function generator settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GenSettings {
    #[serde(default)]
    pub wave: Wave,
    #[serde(default = "one_k")]
    pub freq: f64,
    /// amplitude (peak), V
    #[serde(default = "two_v")]
    pub amp: f64,
    /// DC offset, V
    #[serde(default)]
    pub offset: f64,
    #[serde(default = "yes")]
    pub on: bool,
}

impl Default for GenSettings {
    fn default() -> Self {
        GenSettings { wave: Wave::Sine, freq: 1000.0, amp: 2.0, offset: 0.0, on: true }
    }
}

impl GenSettings {
    /// Open-circuit output voltage at time t.
    pub fn volts(&self, t: f64) -> f64 {
        if !self.on {
            return 0.0;
        }
        self.offset + self.amp * self.wave.at(self.freq * t)
    }
}

/// Oscilloscope settings (two channels, ground clip).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScopeSettings {
    /// volts per division of CH1 / CH2
    #[serde(default = "volts_div")]
    pub volts_div: [f64; 2],
    /// seconds per division
    #[serde(default = "one_ms")]
    pub time_div: f64,
    /// trigger level (CH1), V
    #[serde(default)]
    pub trigger: f64,
    #[serde(default = "yes")]
    pub ch2: bool,
}

fn volts_div() -> [f64; 2] {
    [1.0, 1.0]
}

impl Default for ScopeSettings {
    fn default() -> Self {
        ScopeSettings { volts_div: [1.0, 1.0], time_div: 1e-3, trigger: 0.0, ch2: true }
    }
}

/// The extended parts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ExtPart {
    /// bipolar transistor in TO-92
    Transistor {
        #[serde(default)]
        model: BjtType,
    },
    /// N-channel MOSFET (TO-92 or TO-220)
    Mosfet {
        #[serde(default)]
        model: MosType,
    },
    /// Zener diode, A K
    Zener {
        #[serde(default)]
        model: ZenerType,
    },
    /// linear voltage regulator
    Regulator {
        #[serde(default)]
        model: RegType,
        /// heat sink fitted (TO-220: 15 K/W instead of 65 K/W)
        #[serde(default)]
        heatsink: bool,
    },
    /// LM358 dual operational amplifier, DIP-8
    OpAmp,
    /// 74HC logic gate, DIP-14
    Logic {
        #[serde(default)]
        chip: LogicChip,
    },
    /// NE555 timer, DIP-8
    Timer555,
    /// 0.56" common cathode seven-segment display
    SevenSeg {
        #[serde(default = "red")]
        color: LedColor,
    },
    /// 5 mm RGB LED with common cathode: R − G B
    RgbLed,
    /// SRD-05VDC relay
    Relay,
    /// small DC motor with leads
    Motor,
    /// buzzer: active (built-in oscillator) or passive (magnetic transducer)
    Buzzer {
        #[serde(default = "yes")]
        active: bool,
    },
    /// GL5528 photoresistor at an illuminance
    Ldr {
        #[serde(default = "default_lux")]
        lux: f64,
    },
    /// 10 kΩ NTC thermistor at a temperature
    Ntc {
        #[serde(default = "room")]
        celsius: f64,
    },
    /// radial inductor
    Inductor {
        #[serde(default = "mh")]
        henry: f64,
        #[serde(default = "dcr")]
        ohms: f64,
    },
    /// resettable PTC fuse (polyfuse) with its hold current
    Fuse {
        #[serde(default = "half_amp")]
        amps: f64,
    },
    /// function generator with BNC clip leads
    FunctionGen {
        #[serde(default)]
        gen: GenSettings,
    },
    /// two-channel oscilloscope
    Scope {
        #[serde(default)]
        scope: ScopeSettings,
    },
}

fn red() -> LedColor {
    LedColor::Red
}

/// Every kind of extended part with default settings (the palette).
pub fn catalogue() -> Vec<ExtPart> {
    vec![
        ExtPart::Transistor { model: BjtType::Bc547 },
        ExtPart::Transistor { model: BjtType::Bc557 },
        ExtPart::Transistor { model: BjtType::N2222 },
        ExtPart::Mosfet { model: MosType::N2n7000 },
        ExtPart::Mosfet { model: MosType::Irlz44n },
        ExtPart::Zener { model: ZenerType::Z5v1 },
        ExtPart::Regulator { model: RegType::L7805, heatsink: false },
        ExtPart::Regulator { model: RegType::Ams1117, heatsink: false },
        ExtPart::OpAmp,
        ExtPart::Logic { chip: LogicChip::Hc00 },
        ExtPart::Timer555,
        ExtPart::SevenSeg { color: LedColor::Red },
        ExtPart::RgbLed,
        ExtPart::Relay,
        ExtPart::Motor,
        ExtPart::Buzzer { active: true },
        ExtPart::Ldr { lux: 300.0 },
        ExtPart::Ntc { celsius: 25.0 },
        ExtPart::Inductor { henry: 0.01, ohms: 0.5 },
        ExtPart::Fuse { amps: 0.5 },
        ExtPart::FunctionGen { gen: GenSettings::default() },
        ExtPart::Scope { scope: ScopeSettings::default() },
    ]
}

/// DIP pin offsets: pin 1 at (0, 0), along the row to the right, back along the next row.
fn dip(n: i32) -> Vec<(i32, i32)> {
    let half = n / 2;
    (0..n).map(|k| if k < half { (k, 0) } else { (n - 1 - k, 1) }).collect()
}

impl ExtPart {
    pub fn pin_names(&self) -> Vec<String> {
        let v: Vec<&str> = match self {
            ExtPart::Transistor { model } => model.pins().to_vec(),
            ExtPart::Mosfet { model } => model.pins().to_vec(),
            ExtPart::Zener { .. } => vec!["A", "K"],
            ExtPart::Regulator { model, .. } => model.pins().to_vec(),
            ExtPart::OpAmp => LM358_PINS.to_vec(),
            ExtPart::Logic { chip } => chip.pins().to_vec(),
            ExtPart::Timer555 => NE555_PINS.to_vec(),
            ExtPart::SevenSeg { .. } => SEVEN_SEG_PINS.to_vec(),
            ExtPart::RgbLed => vec!["R", "-", "G", "B"],
            ExtPart::Relay => vec!["A1", "COM", "A2", "NC", "NO"],
            ExtPart::Motor => vec!["+", "-"],
            ExtPart::Buzzer { .. } => vec!["+", "-"],
            ExtPart::Ldr { .. } | ExtPart::Ntc { .. } | ExtPart::Inductor { .. } | ExtPart::Fuse { .. } => vec!["1", "2"],
            ExtPart::FunctionGen { .. } => vec!["OUT", "COM"],
            ExtPart::Scope { .. } => vec!["CH1", "CH2", "GND"],
        };
        v.into_iter().map(String::from).collect()
    }
    pub fn prefix(&self) -> &'static str {
        match self {
            ExtPart::Transistor { .. } | ExtPart::Mosfet { .. } => "Q",
            ExtPart::Zener { .. } => "D",
            ExtPart::Regulator { .. } | ExtPart::OpAmp | ExtPart::Logic { .. } | ExtPart::Timer555 => "IC",
            ExtPart::SevenSeg { .. } => "DS",
            ExtPart::RgbLed => "LED",
            ExtPart::Relay => "K",
            ExtPart::Motor => "M",
            ExtPart::Buzzer { .. } => "BZ",
            ExtPart::Ldr { .. } => "LDR",
            ExtPart::Ntc { .. } => "TH",
            ExtPart::Inductor { .. } => "L",
            ExtPart::Fuse { .. } => "F",
            ExtPart::FunctionGen { .. } => "FG",
            ExtPart::Scope { .. } => "OSZ",
        }
    }
    pub fn name(&self) -> String {
        match self {
            ExtPart::Transistor { model } => format!("Transistor {}", model.name()),
            ExtPart::Mosfet { model } => format!("MOSFET {}", model.name()),
            ExtPart::Zener { model } => format!("Z-Diode {} ({} V)", model.name(), super::breadboard::num(model.volts())),
            ExtPart::Regulator { model, heatsink } => format!("Spannungsregler {}{}", model.name(), if *heatsink { " mit Kühlkörper" } else { "" }),
            ExtPart::OpAmp => "Operationsverstärker LM358 (2-fach)".into(),
            ExtPart::Logic { chip } => format!("Logik-IC {}", chip.name()),
            ExtPart::Timer555 => "Timer NE555".into(),
            ExtPart::SevenSeg { color } => format!("7-Segment-Anzeige 0,56\" {} (gem. Kathode)", color.name()),
            ExtPart::RgbLed => "RGB-LED 5 mm (gem. Kathode)".into(),
            ExtPart::Relay => "Relais SRD-05VDC".into(),
            ExtPart::Motor => "Gleichstrommotor 3–6 V".into(),
            ExtPart::Buzzer { active } => if *active { "Aktiver Summer 5 V".into() } else { "Passiver Summer (Piezo-Lautsprecher)".into() },
            ExtPart::Ldr { lux } => format!("Fotowiderstand GL5528 ({} lx)", super::breadboard::num(*lux)),
            ExtPart::Ntc { celsius } => format!("NTC 10 kΩ ({} °C)", super::breadboard::num(*celsius)),
            ExtPart::Inductor { henry, .. } => format!("Spule {}", henry_text(*henry)),
            ExtPart::Fuse { amps } => format!("Polyfuse {} A", super::breadboard::num(*amps)),
            ExtPart::FunctionGen { .. } => "Funktionsgenerator".into(),
            ExtPart::Scope { .. } => "Oszilloskop (2 Kanäle)".into(),
        }
    }
    /// Short name for the palette.
    pub fn short(&self) -> String {
        match self {
            ExtPart::Transistor { model } => match model {
                BjtType::Bc547 => "BC547".into(),
                BjtType::Bc557 => "BC557".into(),
                BjtType::N2222 => "2N2222".into(),
            },
            ExtPart::Mosfet { model } => match model {
                MosType::N2n7000 => "2N7000".into(),
                MosType::Irlz44n => "IRLZ44N".into(),
            },
            ExtPart::Zener { .. } => "Z-Diode".into(),
            ExtPart::Regulator { model, .. } => match model {
                RegType::L7805 => "7805".into(),
                RegType::Ams1117 => "AMS1117".into(),
            },
            ExtPart::OpAmp => "LM358".into(),
            ExtPart::Logic { .. } => "74HC".into(),
            ExtPart::Timer555 => "NE555".into(),
            ExtPart::SevenSeg { .. } => "7-Segment".into(),
            ExtPart::RgbLed => "RGB-LED".into(),
            ExtPart::Relay => "Relais".into(),
            ExtPart::Motor => "Motor".into(),
            ExtPart::Buzzer { .. } => "Summer".into(),
            ExtPart::Ldr { .. } => "LDR".into(),
            ExtPart::Ntc { .. } => "NTC".into(),
            ExtPart::Inductor { .. } => "Spule".into(),
            ExtPart::Fuse { .. } => "Polyfuse".into(),
            ExtPart::FunctionGen { .. } => "Funktionsgen.".into(),
            ExtPart::Scope { .. } => "Oszilloskop".into(),
        }
    }
    /// Parts whose pins sit at fixed offsets (packages that cannot be bent).
    pub fn fixed(&self) -> bool {
        matches!(self, ExtPart::OpAmp | ExtPart::Logic { .. } | ExtPart::Timer555 | ExtPart::SevenSeg { .. } | ExtPart::Relay | ExtPart::Regulator { .. } | ExtPart::Mosfet { model: MosType::Irlz44n })
    }
    /// Parts connected by flying leads.
    pub fn leads(&self) -> bool {
        matches!(self, ExtPart::Motor | ExtPart::FunctionGen { .. } | ExtPart::Scope { .. })
    }
    pub fn offsets(&self) -> Vec<(i32, i32)> {
        match self {
            ExtPart::Transistor { .. } | ExtPart::Mosfet { .. } | ExtPart::Regulator { .. } => vec![(0, 0), (1, 0), (2, 0)],
            ExtPart::Zener { .. } => vec![(0, 0), (3, 0)],
            ExtPart::OpAmp | ExtPart::Timer555 => dip(8),
            ExtPart::Logic { .. } => dip(14),
            ExtPart::SevenSeg { .. } => (0..10).map(|k| if k < 5 { (k, 0) } else { (9 - k, 4) }).collect(),
            ExtPart::RgbLed => vec![(0, 0), (1, 0), (2, 0), (3, 0)],
            ExtPart::Relay => vec![(0, 0), (2, 0), (4, 0), (0, 1), (4, 1)],
            ExtPart::Buzzer { .. } => vec![(0, 0), (3, 0)],
            ExtPart::Ldr { .. } | ExtPart::Ntc { .. } => vec![(0, 0), (2, 0)],
            ExtPart::Inductor { .. } | ExtPart::Fuse { .. } => vec![(0, 0), (2, 0)],
            ExtPart::Scope { .. } => vec![(0, 0), (2, 0), (0, 1)],
            ExtPart::Motor | ExtPart::FunctionGen { .. } => vec![(0, 0), (0, 1)],
        }
    }
    pub fn anchor_row(&self) -> Option<char> {
        match self {
            ExtPart::OpAmp | ExtPart::Logic { .. } | ExtPart::Timer555 | ExtPart::Relay => Some('e'),
            ExtPart::SevenSeg { .. } => Some('d'),
            _ => None,
        }
    }
    /// Pin names that are one node inside the part (common pins).
    pub fn joined(&self) -> bool {
        matches!(self, ExtPart::SevenSeg { .. })
    }
    /// Whether the parameters are in range.
    pub fn validate(&self) -> Result<(), String> {
        match self {
            ExtPart::Ldr { lux } if !(*lux >= 0.0 && *lux <= 100_000.0) => Err("Beleuchtung 0–100 000 lx.".into()),
            ExtPart::Ntc { celsius } if !(-40.0..=150.0).contains(celsius) => Err("Temperatur −40 bis 150 °C.".into()),
            ExtPart::Inductor { henry, ohms } if !(*henry > 0.0 && *henry <= 10.0 && *ohms >= 0.0) => Err("Spule: 0–10 H, Wicklungswiderstand ≥ 0.".into()),
            ExtPart::Fuse { amps } if !(*amps > 0.0 && *amps <= 5.0) => Err("Polyfuse: Haltestrom 0–5 A.".into()),
            ExtPart::FunctionGen { gen } if !(gen.freq > 0.0 && gen.freq <= 1e6 && gen.amp >= 0.0 && gen.amp <= 10.0 && gen.offset.abs() <= 10.0) => {
                Err("Funktionsgenerator: 0–1 MHz, Amplitude 0–10 V, Offset ±10 V.".into())
            }
            ExtPart::Scope { scope } if !(scope.time_div > 0.0 && scope.volts_div.iter().all(|v| *v > 0.0)) => Err("Oszilloskop: Zeit- und Spannungsablenkung > 0.".into()),
            _ => Ok(()),
        }
    }
    /// What is inside (for the properties panel).
    pub fn description(&self) -> &'static str {
        match self {
            ExtPart::Transistor { .. } => "Ebers-Moll-Modell (wie SPICE): Basisstrom steuert den Kollektorstrom (β ≈ 300). Beine von der flachen Seite gesehen.",
            ExtPart::Mosfet { .. } => "Quadratisches Modell mit Unterschwellbereich: Gate-Spannung über U_th schaltet Drain–Source. Gate nie offen lassen.",
            ExtPart::Zener { .. } => "Leitet in Sperrrichtung ab der Z-Spannung (bei 5 mA, ≈ 50 Ω differentiell), in Durchlassrichtung wie eine Diode.",
            ExtPart::Regulator { .. } => "Ausgang = Nennspannung, solange U_ein − U_aus über der Dropout-Spannung liegt. Verlustleistung erwärmt den Chip, über 150 °C schaltet er ab.",
            ExtPart::OpAmp => "Leerlaufverstärkung 100 dB, Ausgang bis 1,5 V unter V+ und bis an GND. Beide Verstärker brauchen VCC an Pin 8 und GND an Pin 4.",
            ExtPart::Logic { .. } => "74HC-CMOS: Eingang HIGH über 70 %, LOW unter 30 % von VCC, Ausgang ≈ 50 Ω. Offene Eingänge sind undefiniert.",
            ExtPart::Timer555 => "Bipolarer NE555: Komparatoren bei ⅓ und ⅔ VCC (Pin 5), Flipflop, Entladetransistor an Pin 7, Ausgang ≈ VCC − 1,7 V.",
            ExtPart::SevenSeg { .. } => "Acht LEDs (a–g, Punkt) mit gemeinsamer Kathode an Pin 3 und 8. Jedes Segment braucht seinen eigenen Vorwiderstand.",
            ExtPart::RgbLed => "Drei LEDs mit gemeinsamer Kathode (langes Bein). Rot ≈ 2,0 V, Grün und Blau ≈ 3,2 V bei 20 mA.",
            ExtPart::Relay => "Spule 70 Ω / 20 mH, zieht bei 3,75 V an, fällt unter 0,5 V ab. Ohne Freilaufdiode entsteht beim Abschalten eine hohe Spannungsspitze.",
            ExtPart::Motor => "Typ 130: Ankerwiderstand 8 Ω, Gegen-EMK ∝ Drehzahl, Trägheit und Reibung. Läuft hoch und zieht beim Anlauf mehr Strom.",
            ExtPart::Buzzer { .. } => "Aktiv: eingebauter Oszillator, braucht nur Gleichspannung (Polung beachten). Passiv: braucht ein Wechselsignal (Funktionsgenerator, 555).",
            ExtPart::Ldr { .. } => "Widerstand sinkt mit der Helligkeit: ≈ 10 kΩ bei 10 lx, γ = 0,7, ≈ 1 MΩ im Dunkeln.",
            ExtPart::Ntc { .. } => "10 kΩ bei 25 °C, B = 3950 K: Widerstand sinkt mit steigender Temperatur.",
            ExtPart::Inductor { .. } => "Induktivität mit Wicklungswiderstand: Strom ändert sich nur langsam (Zeitschritte), Abschalten erzeugt Spannungsspitzen.",
            ExtPart::Fuse { .. } => "Rückstellende PTC-Sicherung: löst beim doppelten Haltestrom aus und wird hochohmig, bis der Strom abgeschaltet wird.",
            ExtPart::FunctionGen { .. } => "Sinus, Rechteck, Dreieck oder Sägezahn bis 1 MHz, Ausgangswiderstand 50 Ω.",
            ExtPart::Scope { .. } => "Zwei Kanäle gegen die Masseklemme, Eingangswiderstand 1 MΩ. Zeichnet bei laufender Simulation auf.",
        }
    }
}

pub fn henry_text(h: f64) -> String {
    use super::breadboard::num;
    if h >= 1.0 {
        format!("{} H", num(h))
    } else if h >= 1e-3 {
        format!("{} mH", num(h * 1e3))
    } else {
        format!("{} µH", num(h * 1e6))
    }
}

/// Parses "10m", "100u", "1", "4.7mH".
pub fn parse_henry(s: &str) -> Option<f64> {
    let s = s.trim().replace([' ', 'H', 'h'], "").replace(',', ".").replace('µ', "u");
    // divide by the inverse factor: 100/1e6 is exactly 1e-4, 100·1e-6 is not
    for (suf, k) in [("n", 1e9), ("u", 1e6), ("m", 1e3)] {
        if let Some(i) = s.find(suf) {
            let (a, b) = (&s[..i], &s[i + 1..]);
            let v: f64 = if b.is_empty() { a.parse().ok()? } else { format!("{a}.{b}").parse().ok()? };
            return Some(v / k);
        }
    }
    s.parse().ok()
}

/// Parses "1k", "2.5kHz", "50", "1M".
pub fn parse_hertz(s: &str) -> Option<f64> {
    let s = s.trim().replace([' '], "").replace("Hz", "").replace("hz", "").replace(',', ".");
    for (suf, k) in [("k", 1e3), ("M", 1e6), ("m", 1e-3)] {
        if let Some(i) = s.find(suf) {
            let (a, b) = (&s[..i], &s[i + 1..]);
            let v: f64 = if b.is_empty() { a.parse().ok()? } else { format!("{a}.{b}").parse().ok()? };
            return Some(v * k);
        }
    }
    s.parse().ok()
}

pub fn hertz_text(f: f64) -> String {
    use super::breadboard::num;
    if f >= 1e6 {
        format!("{} MHz", num(f / 1e6))
    } else if f >= 1e3 {
        format!("{} kHz", num(f / 1e3))
    } else {
        format!("{} Hz", num(f))
    }
}

/// Seconds as an oscilloscope time base text ("500 µs/Div").
pub fn time_text(t: f64) -> String {
    use super::breadboard::num;
    if t >= 1.0 {
        format!("{} s", num(t))
    } else if t >= 1e-3 {
        format!("{} ms", num(t * 1e3))
    } else if t >= 1e-6 {
        format!("{} µs", num(t * 1e6))
    } else {
        format!("{} ns", num(t * 1e9))
    }
}

/// 1-2-5 steps for oscilloscope knobs.
pub fn step_125(x: f64, up: bool) -> f64 {
    let e = x.log10().floor();
    let m = x / 10f64.powf(e);
    let steps = [1.0, 2.0, 5.0, 10.0];
    let k = steps.iter().position(|s| (m - s).abs() < 1e-6 * s).unwrap_or(0);
    let (k, e) = if up {
        if k >= 2 {
            (0, e + 1.0)
        } else {
            (k + 1, e)
        }
    } else if k == 0 {
        (2, e - 1.0)
    } else {
        (k - 1, e)
    };
    steps[k] * 10f64.powf(e)
}

/// Segments a–g lit for a hexadecimal digit (bit 0 = a … bit 6 = g).
pub fn seven_seg_pattern(d: u8) -> u8 {
    const P: [u8; 16] = [0x3F, 0x06, 0x5B, 0x4F, 0x66, 0x6D, 0x7D, 0x07, 0x7F, 0x6F, 0x77, 0x7C, 0x39, 0x5E, 0x79, 0x71];
    P[(d & 15) as usize]
}

/// The digit shown by a set of lit segments (bit 0 = a … bit 6 = g), if it is one.
pub fn seven_seg_digit(bits: u8) -> Option<char> {
    (0..16u8).find(|d| seven_seg_pattern(*d) == bits & 0x7F).map(|d| std::char::from_digit(d as u32, 16).unwrap().to_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footprints_match_pins() {
        for p in catalogue() {
            assert_eq!(p.pin_names().len(), p.offsets().len(), "{}", p.name());
            p.validate().unwrap();
        }
    }

    #[test]
    fn dip_numbering() {
        let d = dip(8);
        assert_eq!(d[0], (0, 0));
        assert_eq!(d[3], (3, 0));
        assert_eq!(d[4], (3, 1));
        assert_eq!(d[7], (0, 1));
    }

    #[test]
    fn knob_steps() {
        assert!((step_125(1.0, true) - 2.0).abs() < 1e-12);
        assert!((step_125(5.0, true) - 10.0).abs() < 1e-12);
        assert!((step_125(1e-3, false) - 5e-4).abs() < 1e-15);
        assert!((step_125(0.2, false) - 0.1).abs() < 1e-12);
    }

    #[test]
    fn parsing() {
        assert_eq!(parse_henry("10m"), Some(0.01));
        assert_eq!(parse_henry("100u"), Some(1e-4));
        assert_eq!(parse_hertz("2k5"), Some(2500.0));
        assert_eq!(parse_hertz("50 Hz"), Some(50.0));
        assert_eq!(seven_seg_digit(seven_seg_pattern(7)), Some('7'));
        assert_eq!(seven_seg_digit(0x7F), Some('8'));
        assert_eq!(seven_seg_digit(0x01), None);
    }
}
