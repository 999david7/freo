//! Breadboard simulator, extended parts: transistors, MOSFET, Zener, regulator, op-amp,
//! logic, NE555, relay, motor, sensors, fuse, displays, function generator and
//! oscilloscope, damage that stays.
//!
//! Reference values are computed independently in this file from the published model
//! equations (Ebers–Moll, square law, Shockley, RC and motor ODEs in closed form):
//! * DC circuits with exponential junctions: 1e-7 relative (the simulator's Newton stops
//!   below 1e-10 V on the junctions, its GMIN of 1e-12 S changes µA currents by < 1e-8);
//! * linear circuits: 1e-9 relative;
//! * time-domain results: the backward-Euler error of the chosen step is stated at each
//!   test (it is first order in dt/τ), and switching instants are quantised to one step.

use freo::pcb::bb_models::*;
use freo::pcb::bb_parts::*;
use freo::pcb::bb_sim;
use freo::pcb::breadboard::*;
use freo::pcb::devices::LedColor;

const VT: f64 = 0.025693;

fn h(s: &str) -> Hole {
    Hole::parse(s).unwrap_or_else(|| panic!("hole {s}"))
}

fn add(bb: &mut Breadboard, kind: PartKind, pins: &[&str]) -> u64 {
    let hs = pins.iter().map(|p| h(p)).collect();
    bb.add_part(kind, hs).unwrap_or_else(|e| panic!("{e}"))
}

fn ext(bb: &mut Breadboard, e: ExtPart, pins: &[&str]) -> u64 {
    add(bb, PartKind::Ext(e), pins)
}

fn wire(bb: &mut Breadboard, a: &str, b: &str) {
    bb.add_wire(h(a), h(b), WireColor::Red).unwrap_or_else(|e| panic!("{e}"));
}

fn res(bb: &mut Breadboard, ohms: f64, a: &str, b: &str) -> u64 {
    add(bb, PartKind::Resistor { ohms, watts: 5.0 }, &[a, b])
}

/// Lab supply on the top rails, both rails linked to the bottom rails.
fn supply(bb: &mut Breadboard, volts: f64) -> u64 {
    let id = add(bb, PartKind::LabSupply { volts, amps: 3.0, on: true }, &["T+1", "T-1"]);
    wire(bb, "T+48", "B+48");
    wire(bb, "T-49", "B-49");
    id
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs().max(1e-300)
}

/// Two-variable Newton with a finite-difference Jacobian and step limiting.
fn newton2(f: impl Fn(f64, f64) -> (f64, f64), mut x: f64, mut y: f64) -> (f64, f64) {
    for _ in 0..500 {
        let (f0, g0) = f(x, y);
        let e = 1e-9;
        let (fx, gx) = f(x + e, y);
        let (fy, gy) = f(x, y + e);
        let (a, b, c, d) = ((fx - f0) / e, (fy - f0) / e, (gx - g0) / e, (gy - g0) / e);
        let det = a * d - b * c;
        let mut dx = -(d * f0 - b * g0) / det;
        let mut dy = -(-c * f0 + a * g0) / det;
        let m = dx.abs().max(dy.abs());
        if m > 0.05 {
            dx *= 0.05 / m;
            dy *= 0.05 / m;
        }
        x += dx;
        y += dy;
        if dx.abs() < 1e-15 && dy.abs() < 1e-15 {
            break;
        }
    }
    (x, y)
}

fn bisect(f: impl Fn(f64) -> f64, mut lo: f64, mut hi: f64) -> f64 {
    let flo = f(lo);
    for _ in 0..300 {
        let m = 0.5 * (lo + hi);
        if (f(m) > 0.0) == (flo > 0.0) {
            lo = m;
        } else {
            hi = m;
        }
    }
    0.5 * (lo + hi)
}

/// Ebers–Moll transport model of an NPN with the given junction voltages: (Ic, Ib).
fn em(is: f64, bf: f64, br: f64, vbe: f64, vbc: f64) -> (f64, f64) {
    let ef = (vbe / VT).exp();
    let er = (vbc / VT).exp();
    let ic = is * (ef - er) - is / br * (er - 1.0);
    let ib = is / bf * (ef - 1.0) + is / br * (er - 1.0);
    (ic, ib)
}

#[test]
fn npn_switch_matches_ebers_moll() {
    let mut bb = Breadboard::default();
    supply(&mut bb, 5.0);
    let q = ext(&mut bb, ExtPart::Transistor { model: BjtType::Bc547 }, &["e20", "e21", "e22"]);
    res(&mut bb, 10_000.0, "T+10", "a21");
    res(&mut bb, 1000.0, "T+15", "a20");
    wire(&mut bb, "a22", "T-22");
    let sol = simulate(&bb, &Stimulus::default());
    assert!(sol.converged, "{:?}", sol.warnings);
    // reference: rail voltage behind the supply's 5 mΩ, base and collector by Newton
    let (is, bf, br) = (1.8e-14, 330.0, 8.0);
    let mut vr = 5.0;
    let mut sol_ref = (0.7, 0.1);
    for _ in 0..30 {
        sol_ref = newton2(
            |vb, vc| {
                let (ic, ib) = em(is, bf, br, vb, vb - vc);
                ((vr - vb) / 10_000.0 - ib, (vr - vc) / 1000.0 - ic)
            },
            sol_ref.0,
            sol_ref.1,
        );
        let (ic, ib) = em(is, bf, br, sol_ref.0, sol_ref.0 - sol_ref.1);
        vr = 5.0 - SUPPLY_R * (ic + ib);
    }
    let (vb, vc) = sol_ref;
    let (ic, ib) = em(is, bf, br, vb, vb - vc);
    let st = sol.part(q).unwrap();
    assert!(rel(st.ma, ic * 1000.0) < 1e-7, "{} vs {}", st.ma, ic * 1000.0);
    assert!(rel(st.volts, vc) < 1e-6, "{} vs {vc}", st.volts);
    assert!((sol.voltage(h("b21")).unwrap() - vb).abs() < 1e-9);
    // saturated: forced beta about 11
    assert!(st.status.starts_with("gesättigt"), "{}", st.status);
    assert!(ic / ib < 20.0);
    assert!(sol.warnings.is_empty(), "{:?}", sol.warnings);
}

#[test]
fn pnp_high_side_matches_ebers_moll() {
    let mut bb = Breadboard::default();
    supply(&mut bb, 5.0);
    let q = ext(&mut bb, ExtPart::Transistor { model: BjtType::Bc557 }, &["e30", "e31", "e32"]);
    wire(&mut bb, "a32", "T+32");
    res(&mut bb, 22_000.0, "a31", "T-31");
    res(&mut bb, 1000.0, "a30", "T-30");
    let sol = simulate(&bb, &Stimulus::default());
    assert!(sol.converged);
    let (is, bf, br) = (1.0e-14, 300.0, 8.0);
    let mut ve = 5.0;
    let mut x = (4.3, 4.8);
    for _ in 0..30 {
        // PNP: junction voltages veb, vcb; collector current flows out into the load
        x = newton2(
            |vb, vc| {
                let (ic, ib) = em(is, bf, br, ve - vb, vc - vb);
                (vb / 22_000.0 - ib, vc / 1000.0 - ic)
            },
            x.0,
            x.1,
        );
        let (ic, ib) = em(is, bf, br, ve - x.0, x.1 - x.0);
        ve = 5.0 - SUPPLY_R * (ic + ib);
    }
    let (ic, _) = em(is, bf, br, ve - x.0, x.1 - x.0);
    let st = sol.part(q).unwrap();
    // current into the collector is negative for a PNP
    assert!(rel(-st.ma, ic * 1000.0) < 1e-7, "{} vs {}", st.ma, ic * 1000.0);
    assert!((sol.voltage(h("b30")).unwrap() - x.1).abs() < 1e-8);
}

#[test]
fn mosfet_switch_square_law() {
    let mut bb = Breadboard::default();
    supply(&mut bb, 5.0);
    let m = ext(&mut bb, ExtPart::Mosfet { model: MosType::Irlz44n }, &["e40", "e41", "e42"]);
    res(&mut bb, 100.0, "T+40", "a40"); // gate
    res(&mut bb, 10.0, "T+41", "a41"); // drain load
    wire(&mut bb, "a42", "T-42");
    let sol = simulate(&bb, &Stimulus::default());
    assert!(sol.converged);
    let p = MosType::Irlz44n.params();
    let k = 1.0 / (2.0 * 0.022 * 3.5);
    assert!((p.k - k).abs() < 1e-12);
    let mut vr = 5.0;
    let mut id = 0.0;
    for _ in 0..30 {
        let vov = vr - p.vth;
        let vds = bisect(|vds| (vr - vds) / 10.0 - k * (2.0 * vov * vds - vds * vds) * (1.0 + p.lambda * vds), 0.0, 1.0);
        id = (vr - vds) / 10.0;
        vr = 5.0 - SUPPLY_R * id;
    }
    let st = sol.part(m).unwrap();
    assert!(rel(st.ma, id * 1000.0) < 1e-7, "{} vs {}", st.ma, id * 1000.0);
    assert!(st.status.starts_with("leitet"), "{}", st.status);
    // R_DS(on) at 5 V is 22 mΩ as in the data sheet
    let rds = st.volts / (st.ma / 1000.0);
    assert!((rds - 0.022).abs() < 0.002, "{rds}");
}

#[test]
fn mosfet_gate_open_warns() {
    let mut bb = Breadboard::default();
    supply(&mut bb, 5.0);
    ext(&mut bb, ExtPart::Mosfet { model: MosType::N2n7000 }, &["e40", "e41", "e42"]);
    res(&mut bb, 100.0, "T+42", "a42");
    wire(&mut bb, "a40", "T-40");
    let sol = simulate(&bb, &Stimulus::default());
    assert!(sol.warnings.iter().any(|w| w.contains("Gate offen")), "{:?}", sol.warnings);
}

#[test]
fn zener_regulates_at_its_voltage() {
    let mut bb = Breadboard::default();
    add(&mut bb, PartKind::Battery9V, &["T+1", "T-1"]);
    res(&mut bb, 1000.0, "T+5", "a10");
    let z = ext(&mut bb, ExtPart::Zener { model: ZenerType::Z5v1 }, &["T-10", "c10"]);
    let sol = simulate(&bb, &Stimulus::default());
    assert!(sol.converged);
    let (is, n, off) = ZenerType::Z5v1.breakdown();
    // Vz = off + 2 mΩ·I + n·VT·ln(I/Is + 1) with I = (9 − Vz)/1001.5
    let vz = bisect(
        |vz| {
            let i = (9.0 - vz) / 1001.5;
            off + 2e-3 * i + n * VT * (i / is + 1.0).ln() - vz
        },
        4.0,
        6.0,
    );
    let got = sol.voltage(h("e10")).unwrap();
    assert!(rel(got, vz) < 1e-7, "{got} vs {vz}");
    assert!((5.0..5.15).contains(&got));
    let st = sol.part(z).unwrap();
    assert!(st.status.starts_with("Durchbruch"), "{}", st.status);
    // the series resistor carries the Zener current
    assert!(rel(-st.ma, (9.0 - vz) / 1001.5 * 1000.0) < 1e-6);
}

fn regulator_board(volts: f64, load: f64, heatsink: bool) -> (Breadboard, u64) {
    let mut bb = Breadboard::default();
    supply(&mut bb, volts);
    let u = ext(&mut bb, ExtPart::Regulator { model: RegType::L7805, heatsink }, &["e40", "e41", "e42"]);
    wire(&mut bb, "a40", "T+40");
    wire(&mut bb, "a41", "T-41");
    res(&mut bb, load, "a42", "T-45");
    (bb, u)
}

#[test]
fn regulator_regulates_drops_out_and_overheats() {
    let (bb, u) = regulator_board(9.0, 100.0, false);
    let sol = simulate(&bb, &Stimulus::default());
    let st = sol.part(u).unwrap();
    // 50 mA through the 20 mΩ output resistance: 1 mV below 5 V
    assert!((st.volts - 4.999).abs() < 1e-4, "{}", st.volts);
    assert!(st.status.starts_with("regelt"), "{}", st.status);
    assert!(sol.warnings.is_empty(), "{:?}", sol.warnings);
    // dropout: 6 V in gives 6 − 2 V
    let (bb, u) = regulator_board(6.0, 100.0, false);
    let sol = simulate(&bb, &Stimulus::default());
    let st = sol.part(u).unwrap();
    assert!((st.volts - 4.0).abs() < 2e-3, "{}", st.volts);
    assert!(st.status.starts_with("Dropout"), "{}", st.status);
    // 12 V, 0.5 A: 3.5 W · 65 K/W = 252 °C → thermal shutdown
    let (bb, u) = regulator_board(12.0, 10.0, false);
    let sol = simulate(&bb, &Stimulus::default());
    let st = sol.part(u).unwrap();
    assert!(st.status.starts_with("thermische Abschaltung"), "{}", st.status);
    assert!(st.volts.abs() < 0.05);
    assert!(sol.warnings.iter().any(|w| w.contains("Übertemperatur")));
    // with a heat sink (15 K/W): 25 + 52.5 °C
    let (bb, u) = regulator_board(12.0, 10.0, true);
    let sol = simulate(&bb, &Stimulus::default());
    let st = sol.part(u).unwrap();
    assert!(st.status.starts_with("regelt"), "{}", st.status);
    assert!(st.reading.as_deref() == Some("77 °C") || st.reading.as_deref() == Some("78 °C"), "{:?}", st.reading);
}

#[test]
fn regulator_heats_up_in_time_steps() {
    let (bb, u) = regulator_board(12.0, 10.0, false);
    let mut st = SimState::default();
    // τ = 6 s without heat sink: after 1 s still below the shutdown
    let sol = advance(&bb, &Stimulus::default(), &mut st, 1.0, 0.01);
    let t1 = st.ext.dev(u).temp;
    assert!(t1 > 40.0 && t1 < 150.0, "{t1}");
    assert!(sol.part(u).unwrap().status.starts_with("regelt"));
    // 252 °C target: 150 °C is reached after τ·ln(227/125) = 3.58 s
    advance(&bb, &Stimulus::default(), &mut st, 4.0, 0.01);
    assert!(st.ext.dev(u).latch);
    assert!(st.ext.events.iter().any(|e| e.1.contains("Übertemperatur")));
}

/// LM358 at e50: OUT1 e50, IN1− e51, IN1+ e52, GND e53, IN2+ f53, IN2− f52, OUT2 f51, VCC f50.
fn opamp_board() -> (Breadboard, u64) {
    let mut bb = Breadboard::default();
    supply(&mut bb, 5.0);
    let u = ext(&mut bb, ExtPart::OpAmp, &["e50", "e51", "e52", "e53", "f53", "f52", "f51", "f50"]);
    wire(&mut bb, "a53", "T-47");
    wire(&mut bb, "j50", "B+50");
    (bb, u)
}

#[test]
fn dip_footprint_straddles_the_channel() {
    let bb = Breadboard::default();
    let f = bb.footprint(&PartKind::Ext(ExtPart::OpAmp), h("e50"), 0).unwrap();
    let names: Vec<String> = f.iter().map(|x| x.name()).collect();
    assert_eq!(names, ["e50", "e51", "e52", "e53", "f53", "f52", "f51", "f50"]);
    let f = bb.footprint(&PartKind::Ext(ExtPart::Logic { chip: LogicChip::Hc00 }), h("e10"), 0).unwrap();
    assert_eq!(f[6].name(), "e16");
    assert_eq!(f[13].name(), "f10");
    let mut b2 = Breadboard::default();
    let id = b2.add_part(PartKind::Ext(ExtPart::Timer555), b2.footprint(&PartKind::Ext(ExtPart::Timer555), h("e20"), 0).unwrap()).unwrap();
    let net = b2.netlist();
    let i = b2.parts.iter().position(|p| p.id == id).unwrap();
    let mut nodes = net.pins[i].clone();
    nodes.sort();
    nodes.dedup();
    assert_eq!(nodes.len(), 8, "every pin its own strip");
    // seven-segment: both COM pins are one node inside the display
    let mut b3 = Breadboard::default();
    let f = b3.footprint(&PartKind::Ext(ExtPart::SevenSeg { color: LedColor::Red }), h("d30"), 0).unwrap();
    assert_eq!(f[2].name(), "d32");
    assert_eq!(f[7].name(), "h32");
    b3.add_part(PartKind::Ext(ExtPart::SevenSeg { color: LedColor::Red }), f).unwrap();
    assert!(b3.connected(h("a32"), h("j32")));
}

#[test]
fn opamp_non_inverting_gain() {
    let (mut bb, u) = opamp_board();
    // 0.2 V input from a divider, gain 1 + 10k/1k = 11
    res(&mut bb, 24_000.0, "T+30", "a30");
    res(&mut bb, 1000.0, "b30", "T-31");
    wire(&mut bb, "c30", "a52");
    res(&mut bb, 10_000.0, "b50", "b51");
    res(&mut bb, 1000.0, "c51", "T-35");
    let sol = simulate(&bb, &Stimulus::default());
    assert!(sol.converged);
    let vin = sol.voltage(h("d52")).unwrap();
    let vout = sol.voltage(h("d50")).unwrap();
    // 100 dB open-loop gain: closed-loop error ≤ 11/1e5; the output stage's swing centre
    // (1.75 V) adds 1.75 V/1e5 · 1/β
    assert!(rel(vout, 11.0 * vin) < 2e-4, "{vout} vs {}", 11.0 * vin);
    assert!(sol.part(u).unwrap().status.contains("OP1"), "{}", sol.part(u).unwrap().status);
    // comparator: IN1+ below IN1− → output at the lower limit
    let (mut bb, _) = opamp_board();
    res(&mut bb, 24_000.0, "T+30", "a30");
    res(&mut bb, 1000.0, "b30", "T-31");
    wire(&mut bb, "c30", "a52");
    wire(&mut bb, "a51", "T+45");
    let sol = simulate(&bb, &Stimulus::default());
    let vout = sol.voltage(h("d50")).unwrap();
    assert!(vout.abs() < 0.01, "{vout}");
    assert!(sol.warnings.iter().any(|w| w.contains("Gleichtaktbereich")), "IN1− at 5 V is above VCC − 1.5 V: {:?}", sol.warnings);
}

#[test]
fn opamp_without_supply_does_nothing() {
    let mut bb = Breadboard::default();
    supply(&mut bb, 5.0);
    let u = ext(&mut bb, ExtPart::OpAmp, &["e50", "e51", "e52", "e53", "f53", "f52", "f51", "f50"]);
    wire(&mut bb, "a52", "T+46");
    let sol = simulate(&bb, &Stimulus::default());
    assert!(sol.part(u).unwrap().status.starts_with("keine Versorgung"));
}

/// 74HC00 at e10 on 5 V.
fn nand_board() -> (Breadboard, u64) {
    let mut bb = Breadboard::default();
    supply(&mut bb, 5.0);
    let u = ext(&mut bb, ExtPart::Logic { chip: LogicChip::Hc00 }, &["e10", "e11", "e12", "e13", "e14", "e15", "e16", "f16", "f15", "f14", "f13", "f12", "f11", "f10"]);
    wire(&mut bb, "a16", "T-16");
    wire(&mut bb, "j10", "B+10");
    (bb, u)
}

#[test]
fn nand_truth_table_and_open_inputs() {
    for (a, b, y) in [(false, false, true), (false, true, true), (true, false, true), (true, true, false)] {
        let (mut bb, u) = nand_board();
        wire(&mut bb, "a10", if a { "T+10" } else { "T-10" });
        wire(&mut bb, "a11", if b { "T+11" } else { "T-11" });
        // 1Y drives a red LED through 330 Ω
        res(&mut bb, 330.0, "a12", "a25");
        let led = add(&mut bb, PartKind::Led { color: LedColor::Red }, &["b25", "b26"]);
        wire(&mut bb, "a26", "T-26");
        let sol = simulate(&bb, &Stimulus::default());
        let vy = sol.voltage(h("b12")).unwrap();
        assert_eq!(vy > 2.5, y, "{a} {b}: {vy}");
        let lit = sol.part(led).unwrap().glow > 0.0;
        assert_eq!(lit, y);
        let st = sol.part(u).unwrap();
        assert!(st.status.contains(&format!("1Y={}", y as u8)), "{}", st.status);
        // gates 3 and 4 are driven but their inputs hang in the air
        assert!(sol.warnings.iter().any(|w| w.contains("3A offen")), "{:?}", sol.warnings);
    }
}

#[test]
fn logic_outputs_follow_one_step_later() {
    let (mut bb, u) = nand_board();
    wire(&mut bb, "a10", "T+10");
    wire(&mut bb, "a11", "T+11");
    let mut st = SimState::default();
    let s1 = step(&bb, &Stimulus::default(), &mut st, 1e-6);
    // first step: outputs still at their power-on level (low)
    assert!(s1.voltage(h("b12")).unwrap() < 0.1);
    assert_eq!(st.ext.dev(u).gates[0], false);
    assert_eq!(st.ext.dev(u).gates[1], true);
    let s2 = step(&bb, &Stimulus::default(), &mut st, 1e-6);
    assert!(s2.voltage(h("b15")).unwrap() > 4.9);
}

/// NE555 astable at e20 on 9 V: R1 = 1 kΩ, R2 = 10 kΩ, C = 10 µF, 10 nF on CTRL,
/// oscilloscope CH1 on OUT, CH2 on the capacitor.
fn astable() -> Breadboard {
    let mut bb = Breadboard::default();
    supply(&mut bb, 9.0);
    ext(&mut bb, ExtPart::Timer555, &["e20", "e21", "e22", "e23", "f23", "f22", "f21", "f20"]);
    wire(&mut bb, "a20", "T-20");
    wire(&mut bb, "j20", "B+20");
    wire(&mut bb, "a23", "T+23");
    res(&mut bb, 1000.0, "B+21", "j21");
    res(&mut bb, 10_000.0, "i21", "i22");
    wire(&mut bb, "b21", "h22");
    add(&mut bb, PartKind::Capacitor { farads: 10e-6, electrolytic: true, volts: 16.0 }, &["j22", "B-22"]);
    add(&mut bb, PartKind::Capacitor { farads: 10e-9, electrolytic: false, volts: 50.0 }, &["g23", "B-24"]);
    ext(&mut bb, ExtPart::Scope { scope: ScopeSettings { volts_div: [2.0, 2.0], time_div: 0.05, trigger: 4.0, ch2: true } }, &["c22", "g22", "T-40"]);
    bb
}

#[test]
fn ne555_astable_frequency_and_duty() {
    let bb = astable();
    let mut st = SimState::default();
    let sol = advance(&bb, &Stimulus::default(), &mut st, 1.0, 1e-4);
    assert!(sol.converged);
    let scope = bb.parts.iter().find(|p| matches!(p.kind, PartKind::Ext(ExtPart::Scope { .. }))).unwrap().id;
    let tr = &st.traces[&scope];
    let m = tr.measure(0, 0.5, 1.0).unwrap();
    // thresholds ⅓ and ⅔ VCC; the capacitor charges through R1 + R2 and discharges through
    // R2 into the discharge pin (10 Ω, fed by R1), both loaded by the scope's 1 MΩ on CH2
    let (c, rs) = (10e-6, bb_sim::SCOPE_R);
    let par = |a: f64, b: f64| a * b / (a + b);
    let (v_hi, r_hi) = (9.0 * rs / (rs + 11_000.0), par(11_000.0, rs));
    let t_high = r_hi * c * ((v_hi - 3.0) / (v_hi - 6.0)).ln();
    let rd = par(bb_sim::NE555_DIS_R, 1000.0);
    let vd = 9.0 * bb_sim::NE555_DIS_R / (bb_sim::NE555_DIS_R + 1000.0);
    let (v_lo, r_lo) = (vd * rs / (rs + 10_000.0 + rd), par(10_000.0 + rd, rs));
    let t_low = r_lo * c * ((6.0 - v_lo) / (3.0 - v_lo)).ln();
    let period = t_high + t_low;
    let f = m.freq.unwrap();
    // backward Euler with dt/τ ≤ 1e-3 and edges quantised to 0.1 ms: within 0.3 %
    assert!(rel(f, 1.0 / period) < 3e-3, "{f} vs {}", 1.0 / period);
    let duty = m.duty.unwrap();
    assert!((duty - t_high / period).abs() < 0.005, "{duty} vs {}", t_high / period);
    // output high ≈ VCC − 1.7 V
    assert!((m.max - 7.3).abs() < 0.01, "{}", m.max);
    // the capacitor swings between 3 V and 6 V
    let c = tr.measure(1, 0.5, 1.0).unwrap();
    assert!((c.min - 3.0).abs() < 0.05 && (c.max - 6.0).abs() < 0.05, "{} {}", c.min, c.max);
}

#[test]
fn ne555_reset_open_and_dc_hint() {
    let mut bb = astable();
    let w = bb.wires.iter().find(|w| w.a == h("a23")).unwrap().id;
    bb.remove(w);
    let sol = simulate(&bb, &Stimulus::default());
    assert!(sol.warnings.iter().any(|w| w.contains("RESET (Pin 4) offen")), "{:?}", sol.warnings);
}

/// Relay K1 switched by a BC547, LED on the NO contact; optional flyback diode.
fn relay_board(diode: bool, base: bool) -> (Breadboard, u64, u64) {
    let mut bb = Breadboard::default();
    supply(&mut bb, 5.0);
    let k = ext(&mut bb, ExtPart::Relay, &["e5", "e7", "e9", "f5", "f9"]);
    wire(&mut bb, "a5", "T+5");
    wire(&mut bb, "a7", "T+7");
    ext(&mut bb, ExtPart::Transistor { model: BjtType::Bc547 }, &["a9", "a10", "a11"]);
    if base {
        res(&mut bb, 1000.0, "T+12", "b10");
    } else {
        res(&mut bb, 1000.0, "T-12", "b10");
    }
    wire(&mut bb, "b11", "T-11");
    if diode {
        add(&mut bb, PartKind::Diode { model: DiodeType::N4007 }, &["b9", "b5"]);
    }
    res(&mut bb, 330.0, "j9", "j14");
    let led = add(&mut bb, PartKind::Led { color: LedColor::Green }, &["i14", "i15"]);
    wire(&mut bb, "j15", "B-15");
    (bb, k, led)
}

#[test]
fn relay_switches_the_led() {
    let (bb, k, led) = relay_board(true, true);
    let sol = simulate(&bb, &Stimulus::default());
    let st = sol.part(k).unwrap();
    assert!(st.status.starts_with("angezogen"), "{}", st.status);
    assert!(st.ma > 60.0 && st.ma < 72.0, "{}", st.ma);
    assert!(sol.part(led).unwrap().glow > 0.0);
    let (bb, k, led) = relay_board(true, false);
    let sol = simulate(&bb, &Stimulus::default());
    assert!(sol.part(k).unwrap().status.starts_with("abgefallen"));
    assert_eq!(sol.part(led).unwrap().glow, 0.0);
}

#[test]
fn relay_kick_without_flyback_diode() {
    for diode in [true, false] {
        let (on, k, _) = relay_board(diode, true);
        let (off, _, _) = relay_board(diode, false);
        let mut st = SimState::default();
        // pull in (operate time 10 ms), then switch the base off
        advance(&on, &Stimulus::default(), &mut st, 0.03, 1e-4);
        assert!(st.ext.dev(k).latch, "pulled in");
        // the kick decays within L·I/54 V ≈ 26 µs: 5 µs steps resolve it; release time 5 ms
        advance(&off, &Stimulus::default(), &mut st, 0.008, 5e-6);
        let spike = st.ext.events.iter().any(|e| e.1.contains("Freilaufdiode"));
        assert_eq!(spike, !diode, "{:?}", st.ext.events);
        assert!(!st.ext.dev(k).latch, "released after the release time");
    }
}

#[test]
fn motor_dc_and_spin_up() {
    let mut bb = Breadboard::default();
    add(&mut bb, PartKind::LabSupply { volts: 3.0, amps: 2.0, on: true }, &["T+1", "T-1"]);
    let m = ext(&mut bb, ExtPart::Motor, &["T+3", "T-3"]);
    let sol = simulate(&bb, &Stimulus::default());
    let p = MOTOR_130;
    let rs = p.r + p.k * p.k / p.b;
    let i = 3.0 / (rs + SUPPLY_R);
    let st = sol.part(m).unwrap();
    assert!(rel(st.ma, i * 1000.0) < 1e-9);
    let rpm = p.k * i / p.b * 60.0 / std::f64::consts::TAU;
    assert_eq!(st.reading.as_deref(), Some(format!("{:.0} U/min", rpm).as_str()));
    // time steps: the mechanical time constant J/(b + k²/R) is 29 ms
    let mut s = SimState::default();
    let early = advance(&bb, &Stimulus::default(), &mut s, 0.01, 1e-4);
    assert!(early.part(m).unwrap().ma > st.ma * 1.5, "inrush current");
    advance(&bb, &Stimulus::default(), &mut s, 0.5, 1e-4);
    let w = s.ext.dev(m).omega;
    // the semi-implicit step reaches the exact steady state; the rail is 5 mΩ low
    assert!(rel(w, p.k * i / p.b) < 1e-6, "{w}");
}

#[test]
fn ldr_and_ntc_dividers() {
    for (e, r) in [(ExtPart::Ldr { lux: 10.0 }, 10_000.0), (ExtPart::Ldr { lux: 1000.0 }, ldr_ohms(1000.0)), (ExtPart::Ntc { celsius: 25.0 }, 10_000.0), (ExtPart::Ntc { celsius: 60.0 }, ntc_ohms(60.0))] {
        let mut bb = Breadboard::default();
        supply(&mut bb, 5.0);
        ext(&mut bb, e, &["T+20", "a20"]);
        res(&mut bb, 10_000.0, "b20", "T-20");
        let sol = simulate(&bb, &Stimulus::default());
        let i = 5.0 / (r + 10_000.0 + SUPPLY_R);
        assert!(rel(sol.voltage(h("c20")).unwrap(), i * 10_000.0) < 1e-9);
    }
    assert!((ldr_ohms(1000.0) - 10_000.0 * 100f64.powf(-0.7)).abs() < 1e-9);
    let b: f64 = 3950.0;
    assert!(rel(ntc_ohms(60.0), 10_000.0 * (b * (1.0 / 333.15 - 1.0 / 298.15)).exp()) < 1e-12);
}

#[test]
fn polyfuse_trips_on_a_short() {
    let mut bb = Breadboard::default();
    add(&mut bb, PartKind::Battery9V, &["T+1", "T-1"]);
    let f = ext(&mut bb, ExtPart::Fuse { amps: 0.5 }, &["T+10", "T-10"]);
    let sol = simulate(&bb, &Stimulus::default());
    let st = sol.part(f).unwrap();
    assert!(st.status.starts_with("ausgelöst"), "{}", st.status);
    assert!(rel(st.ma, 9.0 / (1.5 + bb_sim::FUSE_TRIPPED_R) * 1000.0) < 1e-9);
    assert!(sol.warnings.iter().any(|w| w.contains("Sicherung hat ausgelöst")));
    // a fuse is not destroyed by tripping
    let mut b2 = bb.clone();
    assert!(b2.apply_damage(&sol).is_empty());
    // 0.4 A through it: stays closed
    let mut bb = Breadboard::default();
    add(&mut bb, PartKind::LabSupply { volts: 4.0, amps: 2.0, on: true }, &["T+1", "T-1"]);
    let f = ext(&mut bb, ExtPart::Fuse { amps: 0.5 }, &["T+10", "a10"]);
    res(&mut bb, 10.0, "b10", "T-10");
    let sol = simulate(&bb, &Stimulus::default());
    assert!(sol.part(f).unwrap().status.starts_with("leitet"));
}

#[test]
fn seven_segment_shows_a_one() {
    let mut bb = Breadboard::default();
    supply(&mut bb, 5.0);
    let d = ext(&mut bb, ExtPart::SevenSeg { color: LedColor::Red }, &["d30", "d31", "d32", "d33", "d34", "h34", "h33", "h32", "h31", "h30"]);
    res(&mut bb, 330.0, "T+33", "a33"); // c
    res(&mut bb, 330.0, "B+34", "j34"); // b
    wire(&mut bb, "a32", "T-32");
    let sol = simulate(&bb, &Stimulus::default());
    let st = sol.part(d).unwrap();
    assert_eq!(st.reading.as_deref(), Some("1"), "{}", st.status);
    assert_eq!(st.lamps.len(), 2);
    // each segment: 330 Ω and a red LED junction ≈ 9 mA
    assert!(st.ma > 16.0 && st.ma < 20.0, "{}", st.ma);
}

#[test]
fn rgb_led_mixes_channels() {
    let mut bb = Breadboard::default();
    supply(&mut bb, 5.0);
    let l = ext(&mut bb, ExtPart::RgbLed, &["e10", "e11", "e12", "e13"]);
    wire(&mut bb, "a11", "T-11");
    res(&mut bb, 220.0, "T+10", "a10");
    res(&mut bb, 100.0, "T+13", "a13");
    let sol = simulate(&bb, &Stimulus::default());
    let st = sol.part(l).unwrap();
    let names: Vec<&str> = st.lamps.iter().map(|x| x.0.as_str()).collect();
    assert_eq!(names, ["R", "B"]);
    // the red channel: 220 Ω and the red junction, compared with the plain red LED model
    let lp = led_params(LedColor::Red);
    let i = bisect(|i| 5.0 - 220.0 * i - (lp.rs * i + lp.n * VT * (i / lp.is + 1.0).ln()), 1e-6, 0.03);
    let red = st.status.split(" · ").find(|s| s.starts_with('R')).unwrap().to_string();
    assert!(red.contains(&fmt_ma(i * 1000.0)), "{red} vs {}", fmt_ma(i * 1000.0));
}

#[test]
fn function_generator_into_rc_lowpass() {
    let mut bb = Breadboard::default();
    let fg = ext(&mut bb, ExtPart::FunctionGen { gen: GenSettings { wave: Wave::Sine, freq: 1000.0, amp: 2.0, offset: 0.0, on: true } }, &["a5", "T-5"]);
    res(&mut bb, 1000.0, "b5", "b10");
    let c = 159e-9;
    add(&mut bb, PartKind::Capacitor { farads: c, electrolytic: false, volts: 50.0 }, &["c10", "T-10"]);
    let sc = ext(&mut bb, ExtPart::Scope { scope: ScopeSettings { volts_div: [1.0, 1.0], time_div: 1e-3, trigger: 0.0, ch2: true } }, &["c5", "d10", "T-12"]);
    let mut st = SimState::default();
    advance(&bb, &Stimulus::default(), &mut st, 0.02, 1e-6);
    let tr = &st.traces[&sc];
    let m2 = tr.measure(1, 0.01, 0.02).unwrap();
    let w = std::f64::consts::TAU * 1000.0;
    // Thevenin of generator (50 Ω) + 1 kΩ against the scope's 1 MΩ
    let r_th = 1050.0 * 1e6 / (1050.0 + 1e6);
    let k = 1e6 / (1e6 + 1050.0);
    let gain = k / (1.0 + (w * r_th * c).powi(2)).sqrt();
    // backward Euler at ω·dt = 6.3e-3 damps the amplitude by ≈ ω·dt·ωRC/2 relative
    assert!(rel(m2.vpp(), 4.0 * gain) < 5e-3, "{} vs {}", m2.vpp(), 4.0 * gain);
    assert!(rel(m2.freq.unwrap(), 1000.0) < 2e-3);
    // CH1 at the generator terminals: the 50 Ω drop is small
    let m1 = tr.measure(0, 0.01, 0.02).unwrap();
    assert!(m1.vpp() < 4.0 && m1.vpp() > 3.85, "{}", m1.vpp());
    let sol = simulate(&bb, &Stimulus { pressed: Default::default(), time: 0.25e-3 });
    assert_eq!(sol.part(fg).unwrap().reading.as_deref(), Some("1 kHz"));
}

#[test]
fn passive_buzzer_needs_a_signal() {
    let mut bb = Breadboard::default();
    let gen = GenSettings { wave: Wave::Square, freq: 1000.0, amp: 2.5, offset: 2.5, on: true };
    ext(&mut bb, ExtPart::FunctionGen { gen }, &["a5", "T-5"]);
    let bz = ext(&mut bb, ExtPart::Buzzer { active: false }, &["b5", "T-8"]);
    let mut st = SimState::default();
    let sol = advance(&bb, &Stimulus::default(), &mut st, 0.1, 2e-5);
    let s = sol.part(bz).unwrap();
    assert!(s.status.starts_with("Ton ≈ 1 kHz"), "{}", s.status);
    // DC only: it just clicks
    let mut bb = Breadboard::default();
    add(&mut bb, PartKind::LabSupply { volts: 3.0, amps: 1.0, on: true }, &["T+1", "T-1"]);
    let bz = ext(&mut bb, ExtPart::Buzzer { active: false }, &["T+5", "T-5"]);
    let sol = simulate(&bb, &Stimulus::default());
    assert!(sol.part(bz).unwrap().status.starts_with("klickt nur"));
    // an active buzzer beeps on DC, reversed it stays silent
    let mut bb = Breadboard::default();
    add(&mut bb, PartKind::LabSupply { volts: 5.0, amps: 1.0, on: true }, &["T+1", "T-1"]);
    let a = ext(&mut bb, ExtPart::Buzzer { active: true }, &["T+5", "T-5"]);
    let b = ext(&mut bb, ExtPart::Buzzer { active: true }, &["T-8", "T+8"]);
    let sol = simulate(&bb, &Stimulus::default());
    assert!(sol.part(a).unwrap().status.starts_with("piept"));
    assert!(sol.part(b).unwrap().status.contains("falsch gepolt"));
}

#[test]
fn burnt_parts_stay_broken_until_replaced() {
    let mut bb = Breadboard::default();
    supply(&mut bb, 5.0);
    let led = add(&mut bb, PartKind::Led { color: LedColor::Red }, &["T+10", "T-10"]);
    let sol = simulate(&bb, &Stimulus::default());
    assert!(sol.part(led).unwrap().destroyed);
    assert_eq!(bb.apply_damage(&sol), vec!["LED1".to_string()]);
    let sol = simulate(&bb, &Stimulus::default());
    let st = sol.part(led).unwrap();
    assert!(st.status.contains("durchgebrannt"), "{}", st.status);
    assert_eq!(st.ma, 0.0);
    // saved and loaded broken
    let back = Breadboard::from_json(&bb.to_json()).unwrap();
    assert!(back.part(led).unwrap().broken);
    assert!(bb.repair(led));
    assert!(!bb.part(led).unwrap().broken);
    // a transistor whose base hangs on the rail without a resistor
    let mut bb = Breadboard::default();
    supply(&mut bb, 5.0);
    let q = ext(&mut bb, ExtPart::Transistor { model: BjtType::Bc547 }, &["e20", "e21", "e22"]);
    wire(&mut bb, "a21", "T+21");
    wire(&mut bb, "a22", "T-22");
    res(&mut bb, 1000.0, "T+20", "a20");
    let sol = simulate(&bb, &Stimulus::default());
    assert!(sol.warnings.iter().any(|w| w.contains("Basiswiderstand fehlt")), "{:?}", sol.warnings);
    bb.apply_damage(&sol);
    let sol = simulate(&bb, &Stimulus::default());
    assert!(sol.part(q).unwrap().status.contains("durchlegiert"));
    // the shorted transistor now pulls the collector to ground through 1 Ω
    assert!(sol.voltage(h("b20")).unwrap() < 0.01);
}

#[test]
fn ext_parts_round_trip_and_old_files() {
    let mut bb = astable();
    ext(&mut bb, ExtPart::Logic { chip: LogicChip::Hc86 }, &["e40", "e41", "e42", "e43", "e44", "e45", "e46", "f46", "f45", "f44", "f43", "f42", "f41", "f40"]);
    let back = Breadboard::from_json(&bb.to_json()).unwrap();
    assert_eq!(back, bb);
    // a breadboard saved before the extended parts (no "broken" field)
    let old = r#"{"size":"Full","split_rails":false,"parts":[{"id":1,"kind":{"Resistor":{"ohms":220.0}},"pins":[{"row":2,"col":1},{"row":2,"col":5}],"label":"R1"}],"wires":[],"next_id":2}"#;
    let b = Breadboard::from_json(old).unwrap();
    assert!(!b.parts[0].broken);
    // defaults of an extended part written by hand
    let j = r#"{"size":"Full","parts":[{"id":1,"kind":{"Ext":{"FunctionGen":{}}},"pins":[{"row":2,"col":1},{"row":0,"col":1}]}],"next_id":2}"#;
    let b = Breadboard::from_json(j).unwrap();
    assert_eq!(b.parts[0].kind, PartKind::Ext(ExtPart::FunctionGen { gen: GenSettings::default() }));
}

#[test]
fn every_catalogue_part_simulates_and_draws() {
    for e in catalogue() {
        let mut bb = Breadboard::default();
        supply(&mut bb, 5.0);
        let kind = PartKind::Ext(e.clone());
        let at = match kind.anchor_row() {
            Some(r) => Hole::t(r, 20),
            None => h("a20"),
        };
        let pins = if kind.leads() { vec![h("a20"), h("T-20"), h("b25")].into_iter().take(kind.pin_names().len()).collect() } else { bb.footprint(&kind, at, 0).unwrap() };
        let id = bb.add_part(kind, pins).unwrap_or_else(|err| panic!("{}: {err}", e.name()));
        let sol = simulate(&bb, &Stimulus::default());
        assert!(sol.converged, "{}", e.name());
        assert!(sol.part(id).is_some());
        let mut st = SimState::default();
        let sol = advance(&bb, &Stimulus::default(), &mut st, 2e-3, 1e-4);
        assert!(sol.converged, "{} time steps", e.name());
        let sc = freo::pcb::breadboard3d::scene(&bb, &freo::pcb::breadboard3d::SceneOpts { sol: Some(&sol), selected: Some(id), pressed: &Default::default(), probes: [None, None] });
        assert!(sc.solid.len() > 9 * 3 * 100, "{} draws", e.name());
        assert_eq!(sc.solid.len() % 9, 0);
    }
}
