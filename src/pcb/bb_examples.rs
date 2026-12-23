//! Ready-made breadboard circuits: one per family of parts, each wired as on a real
//! bench so that it works when simulated and can be taken apart and changed.

use super::bb_models::*;
use super::bb_parts::*;
use super::breadboard::*;
use super::devices::LedColor;

/// One example circuit.
pub struct Example {
    pub key: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub build: fn() -> Breadboard,
}

/// All example circuits, in the order the menu lists them.
pub fn examples() -> Vec<Example> {
    vec![
        Example { key: "led", title: "LED mit Taster", description: "9-V-Batterie, Taster, 470 Ω und rote LED – die erste Schaltung.", build: example },
        Example { key: "blinker_555", title: "Blinker mit NE555", description: "NE555 astabil: 1 kΩ, 47 kΩ, 10 µF – die LED blinkt mit etwa 1,5 Hz. Das Oszilloskop zeigt Ausgang und Kondensator.", build: blinker_555 },
        Example { key: "transistor_switch", title: "Transistor als Schalter", description: "BC547 schaltet eine LED: Taster an der Basis über 10 kΩ, 330 Ω im Kollektor.", build: transistor_switch },
        Example { key: "night_light", title: "Dämmerungsschalter", description: "10 kΩ und Fotowiderstand als Teiler: im Dunkeln steigt der Widerstand, die Spannung an der Basis auch – der BC547 schaltet die LED ein.", build: night_light },
        Example { key: "mosfet_motor", title: "Motor mit MOSFET", description: "IRLZ44N schaltet einen 130er-Motor an 5 V, Freilaufdiode 1N4007, Gate-Pulldown 10 kΩ.", build: mosfet_motor },
        Example { key: "regulator", title: "Spannungsregler 7805", description: "9-V-Batterie, L7805 mit 100-nF-Kondensatoren, LED am 5-V-Ausgang.", build: regulator },
        Example { key: "opamp_amplifier", title: "Verstärker mit LM358", description: "Nichtinvertierender Verstärker (1 + 10 kΩ/1 kΩ = 11) an 9 V: 100 mV Sinus über 10 µF auf 0,4 V Vorspannung, Ein- und Ausgang auf dem Oszilloskop.", build: opamp_amplifier },
        Example { key: "nand_gate", title: "Logikgatter 74HC00", description: "Zwei Taster mit Pulldowns an einem NAND-Gatter, die LED geht nur aus, wenn beide gedrückt sind.", build: nand_gate },
        Example { key: "relay", title: "Relais mit Freilaufdiode", description: "BC547 schaltet das 5-V-Relais, 1N4007 über der Spule, der Schließer schaltet eine grüne LED.", build: relay },
        Example { key: "rc_filter", title: "RC-Tiefpass", description: "Funktionsgenerator 1 kHz Rechteck an 1 kΩ und 100 nF – auf dem Oszilloskop sieht man die Lade- und Entladekurven (τ = 0,1 ms).", build: rc_filter },
        Example { key: "seven_segment", title: "7-Segment-Anzeige", description: "Gemeinsame Kathode, Segmente b und c über 330 Ω – die Anzeige zeigt eine 1.", build: seven_segment },
        Example { key: "zener", title: "Zener-Stabilisierung", description: "9 V über 470 Ω auf eine 5,1-V-Zenerdiode, das Multimeter misst die stabilisierte Spannung.", build: zener },
    ]
}

/// Builds the example with this key.
pub fn by_key(key: &str) -> Option<Breadboard> {
    examples().into_iter().find(|e| e.key == key).map(|e| (e.build)())
}

fn h(s: &str) -> Hole {
    Hole::parse(s).unwrap_or_else(|| panic!("example hole {s}"))
}

struct B(Breadboard);

impl B {
    fn new() -> Self {
        B(Breadboard::default())
    }
    fn part(&mut self, kind: PartKind, pins: &[&str]) -> u64 {
        let hs = pins.iter().map(|p| h(p)).collect();
        self.0.add_part(kind, hs).unwrap_or_else(|e| panic!("example: {e}"))
    }
    fn foot(&mut self, kind: PartKind, at: &str) -> u64 {
        let f = self.0.footprint(&kind, h(at), 0).unwrap_or_else(|e| panic!("example footprint at {at}: {e}"));
        self.0.add_part(kind, f).unwrap_or_else(|e| panic!("example: {e}"))
    }
    fn ext(&mut self, e: ExtPart, pins: &[&str]) -> u64 {
        self.part(PartKind::Ext(e), pins)
    }
    fn wire(&mut self, a: &str, b: &str, c: WireColor) {
        self.0.add_wire(h(a), h(b), c).unwrap_or_else(|e| panic!("example: {e}"));
    }
    fn r(&mut self, ohms: f64, a: &str, b: &str) {
        self.part(PartKind::Resistor { ohms, watts: 0.25 }, &[a, b]);
    }
    fn led(&mut self, color: LedColor, a: &str, k: &str) -> u64 {
        self.part(PartKind::Led { color }, &[a, k])
    }
    fn cap(&mut self, farads: f64, electrolytic: bool, a: &str, b: &str) {
        self.part(PartKind::Capacitor { farads, electrolytic, volts: if electrolytic { 16.0 } else { 50.0 } }, &[a, b]);
    }
    /// Lab supply on the top rails, both rail pairs linked.
    fn lab(&mut self, volts: f64) {
        self.part(PartKind::LabSupply { volts, amps: 1.0, on: true }, &["T+1", "T-1"]);
        self.rails();
    }
    fn battery(&mut self) {
        self.part(PartKind::Battery9V, &["T+1", "T-1"]);
        self.rails();
    }
    fn rails(&mut self) {
        self.wire("T+48", "B+48", WireColor::Red);
        self.wire("T-49", "B-49", WireColor::Black);
    }
    fn done(self) -> Breadboard {
        self.0
    }
}

const SCOPE_PINS: [&str; 3] = ["CH1", "CH2", "GND"];

fn scope(time_div: f64, volts_div: [f64; 2], trigger: f64) -> ExtPart {
    ExtPart::Scope { scope: ScopeSettings { volts_div, time_div, trigger, ch2: true } }
}

/// NE555 astable on 9 V: f = 1.44/((R1 + 2 R2)·C) ≈ 1.5 Hz.
pub fn blinker_555() -> Breadboard {
    let mut b = B::new();
    b.battery();
    // GND TRIG OUT RESET | CTRL THR DIS VCC
    b.ext(ExtPart::Timer555, &["e20", "e21", "e22", "e23", "f23", "f22", "f21", "f20"]);
    b.wire("a20", "T-20", WireColor::Black);
    b.wire("j20", "B+20", WireColor::Red);
    b.wire("a23", "T+23", WireColor::Red);
    b.r(1000.0, "B+19", "j21");
    b.r(47_000.0, "i21", "i22");
    b.wire("b21", "h22", WireColor::Yellow);
    b.cap(10e-6, true, "j22", "B-24");
    b.cap(10e-9, false, "g23", "B-25");
    b.r(470.0, "c22", "c27");
    b.led(LedColor::Red, "d27", "d28");
    b.wire("a28", "T-28", WireColor::Black);
    let _ = SCOPE_PINS;
    b.ext(scope(0.2, [2.0, 2.0], 4.0), &["b22", "g22", "T-40"]);
    b.done()
}

/// BC547 low-side switch, button at the base.
pub fn transistor_switch() -> Breadboard {
    let mut b = B::new();
    b.lab(5.0);
    // button straddling the channel at columns 10/12, top column 10 on +5 V
    b.foot(PartKind::Button, "e10");
    b.wire("a10", "T+10", WireColor::Red);
    b.r(10_000.0, "j12", "j16");
    b.r(100_000.0, "i16", "B-16");
    // C B E at f15/f16/f17 (flat side facing you)
    b.ext(ExtPart::Transistor { model: BjtType::Bc547 }, &["g15", "g16", "g17"]);
    b.wire("j17", "B-17", WireColor::Black);
    b.r(330.0, "B+20", "j20");
    b.led(LedColor::Green, "h20", "h15");
    b.done()
}

/// Dark switch: LDR on top, 10 kΩ below; the base sees the divider through 10 kΩ.
pub fn night_light() -> Breadboard {
    let mut b = B::new();
    b.lab(5.0);
    b.r(10_000.0, "T+10", "a10");
    b.ext(ExtPart::Ldr { lux: 2.0 }, &["b10", "T-10"]);
    b.r(10_000.0, "c10", "c15");
    b.ext(ExtPart::Transistor { model: BjtType::Bc547 }, &["e14", "e15", "e16"]);
    b.wire("a16", "T-16", WireColor::Black);
    b.r(330.0, "T+20", "a20");
    b.led(LedColor::Yellow, "b20", "b14");
    b.done()
}

/// IRLZ44N switching a motor with a flyback diode.
pub fn mosfet_motor() -> Breadboard {
    let mut b = B::new();
    b.lab(5.0);
    // G D S
    b.ext(ExtPart::Mosfet { model: MosType::Irlz44n }, &["e30", "e31", "e32"]);
    b.wire("a32", "T-32", WireColor::Black);
    b.part(PartKind::Switch { on: true }, &["c26", "c27", "c28"]);
    b.wire("a27", "a30", WireColor::Yellow);
    b.wire("a28", "T+28", WireColor::Red);
    b.wire("a26", "T-26", WireColor::Black);
    b.r(10_000.0, "b30", "T-30");
    b.ext(ExtPart::Motor, &["T+34", "b31"]);
    b.part(PartKind::Diode { model: DiodeType::N4007 }, &["c31", "T+31"]);
    b.done()
}

/// L7805 on a 9 V battery with its input and output capacitors.
pub fn regulator() -> Breadboard {
    let mut b = B::new();
    b.battery();
    // IN GND OUT
    b.ext(ExtPart::Regulator { model: RegType::L7805, heatsink: false }, &["e40", "e41", "e42"]);
    b.wire("a40", "T+40", WireColor::Red);
    b.wire("a41", "T-41", WireColor::Black);
    b.cap(330e-9, false, "b40", "b41");
    b.cap(100e-9, false, "c41", "c42");
    b.r(220.0, "d42", "d46");
    b.led(LedColor::Blue, "c46", "c47");
    b.wire("a47", "T-47", WireColor::Black);
    b.part(PartKind::Multimeter { mode: MeterMode::Volt }, &["a42", "T-43"]);
    b.done()
}

/// LM358 non-inverting amplifier with a function generator and an oscilloscope.
pub fn opamp_amplifier() -> Breadboard {
    let mut b = B::new();
    b.lab(9.0);
    // OUT1 IN1− IN1+ GND | IN2+ IN2− OUT2 VCC
    b.ext(ExtPart::OpAmp, &["e50", "e51", "e52", "e53", "f53", "f52", "f51", "f50"]);
    b.wire("a53", "T-47", WireColor::Black);
    b.wire("j50", "B+50", WireColor::Red);
    // second amplifier as a follower on ground (unused amplifiers must not float)
    b.wire("j51", "j52", WireColor::Yellow);
    b.wire("j53", "B-45", WireColor::Black);
    // input biased to 0.4 V (21.5 kΩ / 1 kΩ), generator coupled through 10 µF;
    // DC gain 11 puts the output at 4.4 V, in the middle of its swing
    b.r(21_500.0, "T+35", "a35");
    b.r(1000.0, "b35", "T-36");
    b.wire("c35", "a52", WireColor::Yellow);
    b.cap(10e-6, true, "d35", "d38");
    b.ext(ExtPart::FunctionGen { gen: GenSettings { wave: Wave::Sine, freq: 1000.0, amp: 0.1, offset: 0.0, on: true } }, &["a38", "T-38"]);
    // gain network: 10 kΩ OUT → IN−, 1 kΩ IN− → GND
    b.r(10_000.0, "b50", "b51");
    b.r(1000.0, "c51", "T-44");
    b.ext(scope(0.5e-3, [0.1, 1.0], 4.4), &["e35", "d50", "T-43"]);
    b.done()
}

/// 74HC00 with two buttons and pull-downs; LED on 1Y.
pub fn nand_gate() -> Breadboard {
    let mut b = B::new();
    b.lab(5.0);
    b.ext(ExtPart::Logic { chip: LogicChip::Hc00 }, &["e20", "e21", "e22", "e23", "e24", "e25", "e26", "f26", "f25", "f24", "f23", "f22", "f21", "f20"]);
    b.wire("a26", "T-26", WireColor::Black);
    b.wire("j20", "B+20", WireColor::Red);
    // unused inputs to ground
    for c in ["a23", "a24"] {
        b.wire(c, &format!("T-{}", &c[1..]), WireColor::Black);
    }
    for c in ["j21", "j22", "j24", "j25"] {
        b.wire(c, &format!("B-{}", &c[1..]), WireColor::Black);
    }
    // buttons A and B from +5 V to the inputs, 10 kΩ pull-downs
    b.part(PartKind::Button, &["e8", "f8", "e10", "f10"]);
    b.wire("a8", "T+8", WireColor::Red);
    b.wire("b10", "b20", WireColor::Yellow);
    b.r(10_000.0, "c10", "T-12");
    b.part(PartKind::Button, &["e13", "f13", "e15", "f15"]);
    b.wire("a13", "T+13", WireColor::Red);
    b.wire("b15", "b21", WireColor::Yellow);
    b.r(10_000.0, "c15", "T-17");
    b.r(330.0, "b22", "b30");
    b.led(LedColor::Red, "c30", "c31");
    b.wire("a31", "T-31", WireColor::Black);
    b.done()
}

/// Relay switched by a BC547, flyback diode, LED on the normally open contact.
pub fn relay() -> Breadboard {
    let mut b = B::new();
    b.lab(5.0);
    // COIL+ COM COIL− | NC NO
    b.ext(ExtPart::Relay, &["e5", "e7", "e9", "f5", "f9"]);
    b.wire("a5", "T+5", WireColor::Red);
    b.wire("a7", "T+7", WireColor::Red);
    b.ext(ExtPart::Transistor { model: BjtType::Bc547 }, &["a9", "a10", "a11"]);
    b.part(PartKind::Switch { on: true }, &["c12", "c13", "c14"]);
    b.wire("a12", "T-12", WireColor::Black);
    b.wire("a14", "T+14", WireColor::Red);
    b.r(1000.0, "b13", "b10");
    b.wire("b11", "T-11", WireColor::Black);
    b.part(PartKind::Diode { model: DiodeType::N4007 }, &["b9", "b5"]);
    b.r(330.0, "j9", "j14");
    b.led(LedColor::Green, "i14", "i15");
    b.wire("j15", "B-15", WireColor::Black);
    b.done()
}

/// 1 kHz square wave into 1 kΩ / 100 nF.
pub fn rc_filter() -> Breadboard {
    let mut b = B::new();
    b.ext(ExtPart::FunctionGen { gen: GenSettings { wave: Wave::Square, freq: 1000.0, amp: 2.5, offset: 2.5, on: true } }, &["a5", "T-5"]);
    b.r(1000.0, "b5", "b10");
    b.cap(100e-9, false, "c10", "T-10");
    b.ext(scope(0.2e-3, [2.0, 2.0], 2.5), &["c5", "d10", "T-12"]);
    b.done()
}

/// Common-cathode display showing "1".
pub fn seven_segment() -> Breadboard {
    let mut b = B::new();
    b.lab(5.0);
    b.ext(ExtPart::SevenSeg { color: LedColor::Red }, &["d30", "d31", "d32", "d33", "d34", "h34", "h33", "h32", "h31", "h30"]);
    b.r(330.0, "T+33", "a33");
    b.r(330.0, "B+34", "j34");
    b.wire("a32", "T-32", WireColor::Black);
    b.done()
}

/// 5.1 V Zener on 9 V through 470 Ω.
pub fn zener() -> Breadboard {
    let mut b = B::new();
    b.battery();
    b.r(470.0, "T+10", "a10");
    b.ext(ExtPart::Zener { model: ZenerType::Z5v1 }, &["T-12", "c10"]);
    b.part(PartKind::Multimeter { mode: MeterMode::Volt }, &["e10", "T-14"]);
    b.done()
}
