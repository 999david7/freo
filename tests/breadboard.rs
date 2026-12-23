//! Steckbrett (breadboard) simulator: contact layout, netlist and the electrical results
//! against values worked out by hand (Ohm, Kirchhoff, Shockley).
//!
//! Tolerances: linear circuits are solved exactly up to the 1e-12 S node leak (relative
//! error below 1e-9), so they are checked to 1e-9 relative. Diode circuits are checked
//! against a bisection of the same Shockley equation; Newton stops below 1e-10 V, so 1e-7
//! relative is safe.

use freo::pcb::breadboard::*;
use freo::pcb::circuit::Mode;
use freo::pcb::devices::{BoardKind, LedColor};
use std::collections::HashSet;

fn t(r: char, c: u8) -> Hole {
    Hole::t(r, c)
}
const TP: u8 = 0; // T+
const TM: u8 = 1; // T-
const BM: u8 = 12; // B-

fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1e-12)
}

/// Current through a source (emf, series resistance r) feeding a diode (Shockley + rs).
fn diode_current(emf: f64, r: f64, d: DiodeParams) -> f64 {
    let f = |i: f64| emf - i * (r + d.rs) - d.n * VT * (i / d.is + 1.0).ln();
    let (mut lo, mut hi) = (0.0, emf / (r + d.rs));
    for _ in 0..200 {
        let m = (lo + hi) / 2.0;
        if f(m) > 0.0 {
            lo = m
        } else {
            hi = m
        }
    }
    (lo + hi) / 2.0
}

fn none() -> Stimulus {
    Stimulus::default()
}

// ------------------------------------------------------------------ geometry

#[test]
fn contact_counts_and_pitch() {
    assert_eq!(BoardSize::Full.tie_points(), 830);
    assert_eq!(BoardSize::Half.tie_points(), 400);
    let bb = Breadboard::default();
    assert_eq!(bb.holes().len(), 830);
    let s = BoardSize::Full;
    let (a1, a2) = (hole_xy(s, t('a', 1)), hole_xy(s, t('a', 2)));
    assert!((a2.0 - a1.0 - 2.54).abs() < 1e-12);
    // rows a..e and f..j are 2.54 apart, the channel e–f is 0.3" = 7.62 mm
    assert!((hole_xy(s, t('b', 1)).1 - a1.1 - 2.54).abs() < 1e-12);
    assert!((hole_xy(s, t('f', 1)).1 - hole_xy(s, t('e', 1)).1 - 7.62).abs() < 1e-12);
    // column 1 to 63 spans 62 pitches, centred on the 165.1 mm board
    let a63 = hole_xy(s, t('a', 63));
    assert!((a63.0 - a1.0 - 62.0 * 2.54).abs() < 1e-9);
    assert!(((a1.0 + a63.0) / 2.0 - 165.1 / 2.0).abs() < 1e-9);
    // rail holes in groups of five: a one-pitch gap after every fifth hole
    let r = |c| hole_xy(s, Hole::new(TP, c)).0;
    assert!((r(5) - r(4) - 2.54).abs() < 1e-12);
    assert!((r(6) - r(5) - 5.08).abs() < 1e-12);
    // board symmetric across its width
    assert!((row_y(0) - (WIDTH - row_y(13))).abs() < 1e-12);
    assert!((row_y(2) + row_y(11) - WIDTH).abs() < 1e-12);
}

#[test]
fn hole_names_parse_and_print() {
    for h in Breadboard::default().holes() {
        assert_eq!(Hole::parse(&h.name()), Some(h), "{}", h.name());
    }
    assert_eq!(Hole::parse("J5"), Some(t('j', 5)));
    assert_eq!(Hole::parse("t−3"), Some(Hole::new(TM, 3)));
    assert_eq!(Hole::parse("B+50"), Some(Hole::new(13, 50)));
    assert_eq!(Hole::parse("k3"), None);
}

#[test]
fn contact_strips_connect_like_a_real_board() {
    let bb2 = Breadboard::default();
    // strip membership straight from the layout
    let strip: HashSet<Hole> = bb2.strip_holes(t('c', 5)).into_iter().collect();
    assert_eq!(strip, (b'a'..=b'e').map(|r| t(r as char, 5)).collect());
    let strip: HashSet<Hole> = bb2.strip_holes(t('h', 5)).into_iter().collect();
    assert_eq!(strip, (b'f'..=b'j').map(|r| t(r as char, 5)).collect());
    assert_eq!(bb2.strip_holes(Hole::new(TP, 1)).len(), 50);
    assert!(bb2.strip_holes(Hole::new(TP, 1)).contains(&Hole::new(TP, 50)));
    assert!(!bb2.strip_holes(Hole::new(TP, 1)).contains(&Hole::new(TM, 1)));
    let mut split = Breadboard::default();
    split.split_rails = true;
    assert_eq!(split.strip_holes(Hole::new(TP, 1)).len(), 25);
    assert!(!split.strip_holes(Hole::new(TP, 25)).contains(&Hole::new(TP, 26)));
}

#[test]
fn netlist_joins_wires_and_board_pins() {
    let mut bb = Breadboard::default();
    bb.add_part(PartKind::Resistor { ohms: 1000.0, watts: 0.25 }, vec![t('a', 1), t('a', 5)]).unwrap();
    bb.add_part(PartKind::Resistor { ohms: 1000.0, watts: 0.25 }, vec![t('j', 10), t('j', 14)]).unwrap();
    assert!(bb.connected(t('a', 1), t('e', 1)));
    assert!(!bb.connected(t('a', 1), t('f', 1)));
    assert!(!bb.connected(t('a', 5), t('j', 10)));
    bb.add_wire(t('c', 5), t('h', 10), WireColor::Green).unwrap();
    assert!(bb.connected(t('a', 5), t('j', 10)));
    // the two GND pins of a Nano are one node
    let foot = bb.footprint(&PartKind::Board { kind: BoardKind::ArduinoNano, usb: true, programs: vec![] }, t('d', 30), 0).unwrap();
    let nano = PartKind::Board { kind: BoardKind::ArduinoNano, usb: true, programs: vec![] };
    let names = nano.pin_names();
    bb.add_part(nano, foot.clone()).unwrap();
    let gnd: Vec<Hole> = names.iter().zip(&foot).filter(|(n, _)| *n == "GND").map(|(_, h)| *h).collect();
    assert_eq!(gnd.len(), 2);
    assert!(bb.connected(gnd[0], gnd[1]));
    // the Nano straddles the channel: rows d and h, 0.6" apart
    assert_eq!(foot[0].row, 2 + 3);
    assert_eq!(foot[1].row, 2 + 7);
    let dy = hole_xy(bb.size, foot[1]).1 - hole_xy(bb.size, foot[0]).1;
    assert!((dy - 15.24).abs() < 1e-9);
}

#[test]
fn occupied_holes_are_refused() {
    let mut bb = Breadboard::default();
    bb.add_wire(t('a', 1), t('a', 9), WireColor::Red).unwrap();
    assert!(bb.add_part(PartKind::Led { color: LedColor::Red }, vec![t('a', 1), t('a', 2)]).is_err());
    assert!(bb.add_wire(t('a', 9), t('b', 9), WireColor::Red).is_err());
    assert!(bb.add_wire(t('a', 64), t('b', 9), WireColor::Red).is_err());
    assert!(bb.add_wire(Hole::new(TP, 51), t('b', 9), WireColor::Red).is_err());
    let mut half = Breadboard::new(BoardSize::Half);
    assert!(half.add_wire(t('a', 31), t('b', 1), WireColor::Red).is_err());
    assert!(half.add_wire(t('a', 30), Hole::new(TP, 25), WireColor::Red).is_ok());
}

// ------------------------------------------------------------------ linear circuits

/// 9 V block on the rails, 1 kΩ and 2 kΩ in series: the divider point.
#[test]
fn voltage_divider_on_rails() {
    let mut bb = Breadboard::default();
    bb.add_part(PartKind::Battery9V, vec![Hole::new(TP, 1), Hole::new(TM, 1)]).unwrap();
    bb.add_wire(Hole::new(TP, 5), t('a', 10), WireColor::Red).unwrap();
    bb.add_part(PartKind::Resistor { ohms: 1000.0, watts: 0.25 }, vec![t('b', 10), t('b', 14)]).unwrap();
    bb.add_part(PartKind::Resistor { ohms: 2000.0, watts: 0.25 }, vec![t('c', 14), t('c', 18)]).unwrap();
    bb.add_wire(t('a', 18), Hole::new(TM, 15), WireColor::Black).unwrap();
    let sol = simulate(&bb, &none());
    assert!(sol.converged);
    let i = 9.0 / (1000.0 + 2000.0 + 1.5);
    let mid = sol.voltage(t('e', 14)).unwrap();
    assert!(close(mid, 2000.0 * i, 1e-9), "{mid}");
    assert!(close(sol.voltage(t('d', 10)).unwrap(), 3000.0 * i, 1e-9));
    assert!(sol.voltage(Hole::new(TM, 30)).unwrap().abs() < 1e-12);
    let r1 = bb.part_by_label("R1").unwrap().id;
    assert!(close(sol.part(r1).unwrap().ma, i * 1000.0, 1e-9));
    assert!(close(sol.part(r1).unwrap().mw, i * i * 1000.0 * 1000.0, 1e-9));
    // nothing plugged at f10: it floats
    assert_eq!(sol.voltage(t('f', 10)), None);
    assert!(sol.warnings.is_empty(), "{:?}", sol.warnings);
}

#[test]
fn potentiometer_wiper() {
    let mut bb = Breadboard::default();
    bb.add_part(PartKind::LabSupply { volts: 5.0, amps: 1.0, on: true }, vec![Hole::new(TP, 1), Hole::new(TM, 1)]).unwrap();
    let pot = PartKind::Potentiometer { ohms: 10_000.0, pos: 0.25 };
    let foot = bb.footprint(&pot, t('e', 20), 0).unwrap();
    assert_eq!(foot, vec![t('e', 20), t('e', 21), t('e', 22)]);
    bb.add_part(pot, foot).unwrap();
    bb.add_wire(Hole::new(TP, 10), t('a', 20), WireColor::Red).unwrap();
    bb.add_wire(Hole::new(TM, 12), t('a', 22), WireColor::Black).unwrap();
    let sol = simulate(&bb, &none());
    // pin 1 at +, W at 25 % of the track from pin 1, pin 3 at ground
    let expect = 5.0 * 7500.0 / (10_000.0 + SUPPLY_R);
    assert!(close(sol.voltage(t('a', 21)).unwrap(), expect, 1e-9));
}

#[test]
fn multimeter_loads_and_reads_like_a_real_one() {
    // V: two 10 MΩ in series; the 10 MΩ meter across the lower one pulls the middle down
    let mut bb = Breadboard::default();
    bb.add_part(PartKind::LabSupply { volts: 10.0, amps: 1.0, on: true }, vec![Hole::new(TP, 1), Hole::new(TM, 1)]).unwrap();
    bb.add_wire(Hole::new(TP, 3), t('a', 1), WireColor::Red).unwrap();
    bb.add_part(PartKind::Resistor { ohms: 10e6, watts: 0.25 }, vec![t('b', 1), t('b', 5)]).unwrap();
    bb.add_part(PartKind::Resistor { ohms: 10e6, watts: 0.25 }, vec![t('c', 5), t('c', 9)]).unwrap();
    bb.add_wire(t('a', 9), Hole::new(TM, 8), WireColor::Black).unwrap();
    let m = bb.add_part(PartKind::Multimeter { mode: MeterMode::Volt }, vec![t('d', 5), Hole::new(TM, 20)]).unwrap();
    let sol = simulate(&bb, &none());
    let lower = 1.0 / (1.0 / 10e6 + 1.0 / METER_RIN);
    let expect = 10.0 * lower / (10e6 + lower + SUPPLY_R);
    assert!(close(sol.part(m).unwrap().volts, expect, 1e-9));
    assert_eq!(sol.part(m).unwrap().reading.as_deref(), Some("3,333 V"));

    // A: in series with 1 kΩ on a 9 V block
    let mut bb = Breadboard::default();
    bb.add_part(PartKind::Battery9V, vec![Hole::new(TP, 1), Hole::new(TM, 1)]).unwrap();
    bb.add_wire(Hole::new(TP, 3), t('a', 1), WireColor::Red).unwrap();
    bb.add_part(PartKind::Resistor { ohms: 1000.0, watts: 0.25 }, vec![t('b', 1), t('b', 5)]).unwrap();
    let m = bb.add_part(PartKind::Multimeter { mode: MeterMode::Ampere }, vec![t('c', 5), Hole::new(TM, 9)]).unwrap();
    let sol = simulate(&bb, &none());
    let i = 9.0 / (1000.0 + 1.5 + METER_SHUNT);
    assert!(close(sol.part(m).unwrap().ma, i * 1000.0, 1e-9));
    assert_eq!(sol.part(m).unwrap().reading.as_deref(), Some("8,986 mA"));

    // Ω: a 4.7 kΩ resistor alone
    let mut bb = Breadboard::default();
    bb.add_part(PartKind::Resistor { ohms: 4700.0, watts: 0.25 }, vec![t('a', 1), t('a', 5)]).unwrap();
    let m = bb.add_part(PartKind::Multimeter { mode: MeterMode::Ohm }, vec![t('b', 1), t('b', 5)]).unwrap();
    let sol = simulate(&bb, &none());
    assert_eq!(sol.part(m).unwrap().reading.as_deref(), Some("4,700 kΩ"));
    assert!(sol.warnings.is_empty(), "{:?}", sol.warnings);
    // open probes: overload
    let mut bb = Breadboard::default();
    let m = bb.add_part(PartKind::Multimeter { mode: MeterMode::Ohm }, vec![t('b', 1), t('b', 5)]).unwrap();
    assert_eq!(simulate(&bb, &none()).part(m).unwrap().reading.as_deref(), Some("OL"));
}

// ------------------------------------------------------------------ LEDs and diodes

fn led_circuit(ohms: Option<f64>, reversed: bool) -> (Breadboard, u64) {
    let mut bb = Breadboard::default();
    bb.add_part(PartKind::Battery9V, vec![Hole::new(TP, 1), Hole::new(TM, 1)]).unwrap();
    bb.add_wire(Hole::new(TP, 4), t('a', 10), WireColor::Red).unwrap();
    match ohms {
        Some(r) => {
            bb.add_part(PartKind::Resistor { ohms: r, watts: 0.25 }, vec![t('b', 10), t('b', 14)]).unwrap();
        }
        None => {
            bb.add_wire(t('b', 10), t('b', 14), WireColor::Yellow).unwrap();
        }
    }
    let pins = if reversed { vec![t('c', 15), t('c', 14)] } else { vec![t('c', 14), t('c', 15)] };
    let led = bb.add_part(PartKind::Led { color: LedColor::Red }, pins).unwrap();
    bb.add_wire(t('a', 15), Hole::new(TM, 12), WireColor::Black).unwrap();
    (bb, led)
}

#[test]
fn led_with_series_resistor_follows_shockley_and_kirchhoff() {
    let (bb, led) = led_circuit(Some(470.0), false);
    let sol = simulate(&bb, &none());
    assert!(sol.converged);
    let d = led_params(LedColor::Red);
    let i = diode_current(9.0, 1.5 + 470.0, d);
    let st = sol.part(led).unwrap();
    assert!(close(st.ma, i * 1000.0, 1e-7), "{} vs {}", st.ma, i * 1000.0);
    // about 14.6 mA, a forward drop near 2 V
    assert!((14.0..15.5).contains(&st.ma), "{}", st.ma);
    assert!((1.9..2.05).contains(&st.volts), "{}", st.volts);
    // the same current in the resistor and out of the battery (KCL)
    let r = sol.part(bb.part_by_label("R1").unwrap().id).unwrap();
    let b = sol.part(bb.part_by_label("BT1").unwrap().id).unwrap();
    assert!(close(r.ma, st.ma, 1e-7));
    assert!(close(b.ma, st.ma, 1e-7));
    // KVL: battery terminal = resistor + LED
    assert!(close(b.volts, r.volts + st.volts, 1e-9));
    assert!(st.glow > 0.8);
    assert!(sol.warnings.is_empty(), "{:?}", sol.warnings);
}

#[test]
fn led_forward_voltage_at_rated_current() {
    // 20 mA through each colour gives its rated forward voltage
    for c in LedColor::ALL {
        let d = led_params(c);
        let v = 0.02 * d.rs + d.n * VT * (0.02 / d.is + 1.0).ln();
        assert!((v - led_rating(c).0).abs() < 1e-12, "{c:?}");
    }
}

#[test]
fn reversed_led_stays_dark() {
    let (bb, led) = led_circuit(Some(470.0), true);
    let sol = simulate(&bb, &none());
    let st = sol.part(led).unwrap();
    assert!(st.ma.abs() < 1e-6, "{}", st.ma);
    assert_eq!(st.glow, 0.0);
    assert!(st.status.contains("Sperrrichtung"));
    // reverse 9 V exceeds the 5 V an LED stands
    assert!(sol.warnings.iter().any(|w| w.contains("Sperrrichtung")), "{:?}", sol.warnings);
}

#[test]
fn led_without_resistor_burns() {
    let (bb, led) = led_circuit(None, false);
    let sol = simulate(&bb, &none());
    let st = sol.part(led).unwrap();
    let i = diode_current(9.0, 1.5, led_params(LedColor::Red));
    assert!(close(st.ma, i * 1000.0, 1e-7));
    assert!(st.ma > LED_BURN_MA);
    assert!(st.damaged);
    assert!(sol.warnings.iter().any(|w| w.contains("brennt durch")), "{:?}", sol.warnings);
}

#[test]
fn diode_1n4148_forward() {
    let mut bb = Breadboard::default();
    bb.add_part(PartKind::LabSupply { volts: 5.0, amps: 1.0, on: true }, vec![Hole::new(TP, 1), Hole::new(TM, 1)]).unwrap();
    bb.add_wire(Hole::new(TP, 2), t('a', 1), WireColor::Red).unwrap();
    bb.add_part(PartKind::Resistor { ohms: 1000.0, watts: 0.25 }, vec![t('b', 1), t('b', 5)]).unwrap();
    let d = bb.add_part(PartKind::Diode { model: DiodeType::N4148 }, vec![t('c', 5), t('c', 8)]).unwrap();
    bb.add_wire(t('a', 8), Hole::new(TM, 5), WireColor::Black).unwrap();
    let sol = simulate(&bb, &none());
    let i = diode_current(5.0, 1000.0 + SUPPLY_R, DiodeType::N4148.params());
    assert!(close(sol.part(d).unwrap().ma, i * 1000.0, 1e-7));
    // a silicon diode at a few mA drops about 0.65 V
    assert!((0.6..0.72).contains(&sol.part(d).unwrap().volts));
}

// ------------------------------------------------------------------ shorts and limits

#[test]
fn battery_short_on_one_strip() {
    let mut bb = Breadboard::default();
    bb.add_part(PartKind::Battery9V, vec![t('a', 1), t('b', 1)]).unwrap();
    let sol = simulate(&bb, &none());
    assert!(sol.warnings.iter().any(|w| w.contains("Kurzschluss")), "{:?}", sol.warnings);
    // a wire across the rails: 9 V / 1.5 Ω = 6 A
    let mut bb = Breadboard::default();
    let b = bb.add_part(PartKind::Battery9V, vec![Hole::new(TP, 1), Hole::new(TM, 1)]).unwrap();
    bb.add_wire(Hole::new(TP, 9), Hole::new(TM, 9), WireColor::Red).unwrap();
    let sol = simulate(&bb, &none());
    assert!(close(sol.part(b).unwrap().ma, 6000.0, 1e-9));
    assert!(sol.warnings.iter().any(|w| w.contains("Kurzschluss")), "{:?}", sol.warnings);
}

#[test]
fn lab_supply_current_limit() {
    // 5 V into 10 Ω would be 500 mA; the limit is 100 mA, so it runs at 100 mA and 1 V
    let mut bb = Breadboard::default();
    let ps = bb.add_part(PartKind::LabSupply { volts: 5.0, amps: 0.1, on: true }, vec![Hole::new(TP, 1), Hole::new(TM, 1)]).unwrap();
    bb.add_wire(Hole::new(TP, 2), t('a', 1), WireColor::Red).unwrap();
    bb.add_part(PartKind::Resistor { ohms: 10.0, watts: 5.0 }, vec![t('b', 1), t('b', 5)]).unwrap();
    bb.add_wire(t('a', 5), Hole::new(TM, 3), WireColor::Black).unwrap();
    let sol = simulate(&bb, &none());
    let st = sol.part(ps).unwrap();
    assert!(close(st.ma, 100.0, 1e-12));
    assert!(close(st.volts, 1.0, 1e-9));
    assert!(st.status.starts_with("CC"));
    // within the limit: constant voltage
    let mut bb2 = bb.clone();
    if let PartKind::LabSupply { amps, .. } = &mut bb2.part_mut(ps).unwrap().kind {
        *amps = 1.0;
    }
    let sol = simulate(&bb2, &none());
    let st = sol.part(ps).unwrap();
    assert!(st.status.starts_with("CV"));
    assert!(close(st.volts, 5.0 * 10.0 / (10.0 + SUPPLY_R), 1e-9));
    // a dead short: the supply delivers its limit and warns
    let mut bb = Breadboard::default();
    let ps = bb.add_part(PartKind::LabSupply { volts: 12.0, amps: 0.5, on: true }, vec![Hole::new(TP, 1), Hole::new(TM, 1)]).unwrap();
    bb.add_wire(Hole::new(TP, 7), Hole::new(TM, 7), WireColor::Red).unwrap();
    let sol = simulate(&bb, &none());
    assert!(close(sol.part(ps).unwrap().ma, 500.0, 1e-12));
    assert!(sol.warnings.iter().any(|w| w.contains("Kurzschluss")), "{:?}", sol.warnings);
}

#[test]
fn resistor_overload_and_bridged_legs() {
    let mut bb = Breadboard::default();
    bb.add_part(PartKind::LabSupply { volts: 12.0, amps: 3.0, on: true }, vec![Hole::new(TP, 1), Hole::new(TM, 1)]).unwrap();
    bb.add_wire(Hole::new(TP, 2), t('a', 1), WireColor::Red).unwrap();
    let r = bb.add_part(PartKind::Resistor { ohms: 100.0, watts: 0.25 }, vec![t('b', 1), t('b', 5)]).unwrap();
    bb.add_wire(t('a', 5), Hole::new(TM, 3), WireColor::Black).unwrap();
    // both legs of a second resistor in one strip
    bb.add_part(PartKind::Resistor { ohms: 100.0, watts: 0.25 }, vec![t('a', 30), t('d', 30)]).unwrap();
    let sol = simulate(&bb, &none());
    // 12² / 100 = 1.44 W in a 0.25 W resistor: it burns
    assert!(sol.part(r).unwrap().damaged);
    assert!(sol.warnings.iter().any(|w| w.contains("verbrennt")), "{:?}", sol.warnings);
    assert!(sol.warnings.iter().any(|w| w.contains("R2") && w.contains("selben Kontaktstreifen")), "{:?}", sol.warnings);
}

// ------------------------------------------------------------------ switches

#[test]
fn button_switches_the_led() {
    let bb = example();
    let led = bb.part_by_label("LED1").unwrap().id;
    let btn = bb.part_by_label("S1").unwrap().id;
    let off = simulate(&bb, &none());
    assert_eq!(off.part(led).unwrap().glow, 0.0);
    let mut pressed = Stimulus::default();
    pressed.pressed.insert(btn);
    let on = simulate(&bb, &pressed);
    let i = diode_current(9.0, 1.5 + 470.0 + 0.03, led_params(LedColor::Red));
    assert!(close(on.part(led).unwrap().ma, i * 1000.0, 1e-7));
    assert!(on.part(led).unwrap().glow > 0.5);
    assert!(on.warnings.is_empty(), "{:?}", on.warnings);
}

#[test]
fn button_turned_the_wrong_way_is_always_closed() {
    let mut bb = Breadboard::default();
    let foot = bb.footprint(&PartKind::Button, t('a', 10), 1).unwrap();
    assert_eq!(foot, vec![t('a', 10), t('a', 9), t('c', 10), t('c', 9)]);
    bb.add_part(PartKind::Button, foot).unwrap();
    let sol = simulate(&bb, &none());
    assert!(sol.warnings.iter().any(|w| w.contains("überbrückt")), "{:?}", sol.warnings);
}

#[test]
fn slide_switch_selects_its_side() {
    let mut bb = Breadboard::default();
    bb.add_part(PartKind::BatteryAA { cells: 2 }, vec![Hole::new(TP, 1), Hole::new(TM, 1)]).unwrap();
    let sw = PartKind::Switch { on: false };
    let foot = bb.footprint(&sw, t('e', 10), 0).unwrap();
    let id = bb.add_part(sw, foot).unwrap();
    bb.add_wire(Hole::new(TP, 4), t('a', 11), WireColor::Red).unwrap();
    bb.add_part(PartKind::Resistor { ohms: 1000.0, watts: 0.25 }, vec![t('a', 10), Hole::new(TM, 10)]).unwrap();
    bb.add_part(PartKind::Resistor { ohms: 1000.0, watts: 0.25 }, vec![t('a', 12), Hole::new(TM, 12)]).unwrap();
    let sol = simulate(&bb, &none());
    let v = 3.0 * 1000.0 / (1000.0 + 0.03 + 0.3);
    assert!(close(sol.voltage(t('b', 10)).unwrap(), v, 1e-9));
    assert!(sol.voltage(t('b', 12)).unwrap().abs() < 1e-9);
    if let PartKind::Switch { on } = &mut bb.part_mut(id).unwrap().kind {
        *on = true;
    }
    let sol = simulate(&bb, &none());
    assert!(close(sol.voltage(t('b', 12)).unwrap(), v, 1e-9));
}

// ------------------------------------------------------------------ capacitors

#[test]
fn rc_charging_steps_backward_euler() {
    let mut bb = Breadboard::default();
    bb.add_part(PartKind::LabSupply { volts: 5.0, amps: 1.0, on: true }, vec![Hole::new(TP, 1), Hole::new(TM, 1)]).unwrap();
    bb.add_wire(Hole::new(TP, 2), t('a', 1), WireColor::Red).unwrap();
    bb.add_part(PartKind::Resistor { ohms: 1000.0, watts: 0.25 }, vec![t('b', 1), t('b', 5)]).unwrap();
    let c = bb.add_part(PartKind::Capacitor { farads: 100e-6, electrolytic: true, volts: 16.0 }, vec![t('c', 5), Hole::new(TM, 5)]).unwrap();
    let mut state = SimState::default();
    let dt = 1e-4;
    let tau = (1000.0 + SUPPLY_R) * 100e-6;
    let a = dt / tau;
    let mut v = 0.0;
    let mut sol = Solution::default();
    for _ in 0..1000 {
        sol = step(&bb, &Stimulus::default(), &mut state, dt);
        v = (v + a * 5.0) / (1.0 + a);
    }
    let vc = sol.part(c).unwrap().volts;
    // exactly the backward-Euler recursion
    assert!(close(vc, v, 1e-9), "{vc} vs {v}");
    // and within the method's error (dt/τ = 1e-3) of the analytic charge curve after 1 τ
    let exact = 5.0 * (1.0 - (-0.1 / tau).exp());
    assert!(close(vc, exact, 1e-3), "{vc} vs {exact}");
    // the DC operating point treats it as open: full supply voltage once charged
    let dc = simulate(&bb, &none());
    assert!(dc.part(c).unwrap().volts > 4.99);
}

#[test]
fn reversed_electrolytic_warns() {
    let mut bb = Breadboard::default();
    bb.add_part(PartKind::Battery9V, vec![Hole::new(TP, 1), Hole::new(TM, 1)]).unwrap();
    bb.add_part(PartKind::Capacitor { farads: 10e-6, electrolytic: true, volts: 16.0 }, vec![Hole::new(TM, 10), Hole::new(TP, 10)]).unwrap();
    let mut st = SimState::default();
    let sol = advance(&bb, &none(), &mut st, 0.05, 1e-3);
    assert!(sol.warnings.iter().any(|w| w.contains("verpolt")), "{:?}", sol.warnings);
}

// ------------------------------------------------------------------ boards

fn nano_led(ohms: Option<f64>) -> (Breadboard, u64) {
    let mut bb = Breadboard::default();
    let kind = PartKind::Board { kind: BoardKind::ArduinoNano, usb: true, programs: vec![PinProgram { pin: "D2".into(), mode: Mode::High }] };
    let foot = bb.footprint(&kind, t('d', 20), 0).unwrap();
    let names = kind.pin_names();
    bb.add_part(kind, foot.clone()).unwrap();
    let at = |n: &str| foot[names.iter().position(|x| x == n).unwrap()];
    let d2 = at("D2");
    let gnd = at("GND");
    assert_eq!(d2, t('d', 30));
    // D2 → resistor → LED → GND rail; board GND → rail
    let r_end = t('a', 40);
    match ohms {
        Some(r) => {
            bb.add_part(PartKind::Resistor { ohms: r, watts: 0.25 }, vec![t('a', 30), r_end]).unwrap();
        }
        None => {
            bb.add_wire(t('a', 30), r_end, WireColor::Yellow).unwrap();
        }
    }
    let led = bb.add_part(PartKind::Led { color: LedColor::Red }, vec![t('b', 40), t('b', 41)]).unwrap();
    bb.add_wire(t('a', 41), Hole::new(TM, 30), WireColor::Black).unwrap();
    let gcol = gnd.col;
    bb.add_wire(t('a', gcol), Hole::new(TM, 20), WireColor::Black).unwrap();
    (bb, led)
}

#[test]
fn nano_gpio_drives_an_led() {
    let (bb, led) = nano_led(Some(220.0));
    let sol = simulate(&bb, &none());
    let i = diode_current(5.0, GPIO_R + 220.0, led_params(LedColor::Red));
    assert!(close(sol.part(led).unwrap().ma, i * 1000.0, 1e-7));
    let u = bb.part_by_label("U1").unwrap().id;
    assert_eq!(sol.part(u).unwrap().status, "läuft über USB");
    assert!(sol.part(u).unwrap().lamps.iter().any(|l| l.0 == "PWR"));
    assert!(sol.warnings.is_empty(), "{:?}", sol.warnings);
    // without a resistor the pin is overloaded
    let (bb, _) = nano_led(None);
    let sol = simulate(&bb, &none());
    assert!(sol.warnings.iter().any(|w| w.contains("D2 liefert")), "{:?}", sol.warnings);
}

#[test]
fn nano_runs_from_the_5v_pin() {
    let mut bb = Breadboard::default();
    let kind = PartKind::Board { kind: BoardKind::ArduinoNano, usb: false, programs: vec![] };
    let foot = bb.footprint(&kind, t('d', 10), 0).unwrap();
    let names = kind.pin_names();
    let u = bb.add_part(kind, foot.clone()).unwrap();
    let at = |n: &str| foot[names.iter().position(|x| x == n).unwrap()];
    let sol = simulate(&bb, &none());
    assert!(sol.part(u).unwrap().status.starts_with("aus"));
    bb.add_part(PartKind::LabSupply { volts: 5.0, amps: 1.0, on: true }, vec![Hole::new(BM + 1, 1), Hole::new(BM, 1)]).unwrap();
    bb.add_wire(t('j', at("5V").col), Hole::new(BM + 1, 20), WireColor::Red).unwrap();
    bb.add_wire(t('a', at("GND").col), Hole::new(BM, 20), WireColor::Black).unwrap();
    let sol = simulate(&bb, &none());
    assert!(sol.part(u).unwrap().status.starts_with("läuft über 5V"), "{}", sol.part(u).unwrap().status);
    // the on-board regulator feeds 3V3
    assert!(close(sol.voltage(at("3V3")).unwrap(), 3.3, 1e-3));
}

#[test]
fn pico_follows_a_button_and_warns_about_5v() {
    let mut bb = Breadboard::default();
    let kind = PartKind::Board {
        kind: BoardKind::PiPico,
        usb: true,
        programs: vec![PinProgram { pin: "GP2".into(), mode: Mode::Pullup }, PinProgram { pin: "GP0".into(), mode: Mode::Follow { input: "GP2".into(), invert: true } }],
    };
    let foot = bb.footprint(&kind, t('c', 10), 0).unwrap();
    let names = kind.pin_names();
    bb.add_part(kind, foot.clone()).unwrap();
    let at = |n: &str| foot[names.iter().position(|x| x == n).unwrap()];
    // 0.7" across the channel
    assert!((hole_xy(bb.size, foot[1]).1 - hole_xy(bb.size, foot[0]).1 - 17.78).abs() < 1e-9);
    // GP2 → button → GND
    let gp2 = at("GP2").col;
    let gnd = at("GND").col;
    let btn = PartKind::Button;
    let f = bb.footprint(&btn, t('e', 40), 0).unwrap();
    let b = bb.add_part(btn, f).unwrap();
    bb.add_wire(t('a', gp2), t('a', 40), WireColor::Green).unwrap();
    bb.add_wire(t('a', 42), t('a', gnd), WireColor::Black).unwrap();
    let gp0 = at("GP0");
    let v = |s: &Solution| s.voltage(gp0).unwrap();
    let up = simulate(&bb, &none());
    assert!(v(&up).abs() < 1e-6, "{}", v(&up));
    let mut st = Stimulus::default();
    st.pressed.insert(b);
    let down = simulate(&bb, &st);
    assert!(close(v(&down), 3.3, 1e-6), "{}", v(&down));
    // 5 V from a lab supply on a GPIO
    let mut bb2 = bb.clone();
    bb2.add_part(PartKind::LabSupply { volts: 5.0, amps: 0.01, on: true }, vec![t('b', at("GP5").col), t('b', gnd)]).unwrap();
    let sol = simulate(&bb2, &none());
    assert!(sol.warnings.iter().any(|w| w.contains("3,6 V")), "{:?}", sol.warnings);
}

// ------------------------------------------------------------------ files and picture

#[test]
fn json_round_trip_and_old_files() {
    let bb = example();
    let back = Breadboard::from_json(&bb.to_json()).unwrap();
    assert_eq!(back, bb);
    // a breadboard written before split rails and ids existed
    let old = r#"{"size":"Half","parts":[{"id":3,"kind":{"Resistor":{"ohms":220.0}},"pins":[{"row":2,"col":1},{"row":2,"col":5}]}]}"#;
    let bb = Breadboard::from_json(old).unwrap();
    assert_eq!(bb.size, BoardSize::Half);
    assert!(!bb.split_rails);
    assert_eq!(bb.parts[0].kind, PartKind::Resistor { ohms: 220.0, watts: 0.25 });
    // a PCB project saved before breadboards existed
    let mut v = serde_json::to_value(freo::pcb::Project::new("X")).unwrap();
    v.as_object_mut().unwrap().remove("breadboard");
    let pr: freo::pcb::Project = serde_json::from_value(v).unwrap();
    assert!(pr.breadboard.is_empty());
}

#[test]
fn parse_values() {
    assert_eq!(parse_ohms("4k7"), Some(4700.0));
    assert_eq!(parse_ohms("220"), Some(220.0));
    assert_eq!(parse_ohms("1M"), Some(1e6));
    assert_eq!(parse_ohms("2,2 kΩ"), Some(2200.0));
    assert!((parse_farads("100n").unwrap() - 100e-9).abs() < 1e-20);
    assert!((parse_farads("10µF").unwrap() - 10e-6).abs() < 1e-18);
    assert!((parse_farads("4u7").unwrap() - 4.7e-6).abs() < 1e-18);
}

#[test]
fn scene_has_board_parts_and_glowing_led() {
    use freo::pcb::breadboard3d::*;
    let bb = example();
    let btn = bb.part_by_label("S1").unwrap().id;
    let mut st = Stimulus::default();
    st.pressed.insert(btn);
    let sol = simulate(&bb, &st);
    let pressed: HashSet<u64> = st.pressed.clone();
    let sc = scene(&bb, &SceneOpts { sol: Some(&sol), selected: None, pressed: &pressed, probes: [None, None] });
    assert_eq!(sc.solid.len() % 27, 0);
    assert!(sc.solid.len() / 9 > 830 * 12);
    // a lit LED: some vertices carry the glow marker (colour channel above 2)
    assert!(sc.solid.chunks(9).any(|v| v[6] >= 2.0));
    assert!(!sc.glass.is_empty());
    assert_eq!(sc.targets.len(), bb.parts.len() + bb.wires.len());
    // hole spacing in the world frame
    let (a, b) = (hole_world(bb.size, t('a', 1)), hole_world(bb.size, t('a', 2)));
    assert!(((b - a).length() - 2.54).abs() < 1e-12);
    assert!((a.y - HEIGHT).abs() < 1e-12);
    // colour code of 470 Ω: yellow, violet, brown
    let bands = resistor_bands(470.0);
    assert!(bands[0][0] > 0.9 && bands[0][1] > 0.8);
    assert!(bands[1][2] > 0.6);
    assert!((bands[2][0] - 0.45).abs() < 1e-6);
    assert!(!labels(&bb).is_empty());
    let dark = simulate(&bb, &none());
    let sc = scene(&bb, &SceneOpts { sol: Some(&dark), selected: None, pressed: &HashSet::new(), probes: [None, None] });
    assert!(!sc.solid.chunks(9).any(|v| v[6] >= 2.0));
}
