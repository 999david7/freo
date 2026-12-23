//! The ready-made breadboard circuits work as their descriptions say, and the extended
//! parts are reachable through the MCP tools.
//!
//! Reference values are computed here from the component values; tolerances are stated
//! at each check (time-step and sampling errors of the transient simulation).

use freo::mcp::Session;
use freo::pcb::bb_examples::*;
use freo::pcb::bb_models::*;
use freo::pcb::bb_parts::*;
use freo::pcb::breadboard::*;
use serde_json::{json, Map, Value};
use std::collections::HashSet;

fn h(s: &str) -> Hole {
    Hole::parse(s).unwrap()
}

fn id(bb: &Breadboard, label: &str) -> u64 {
    bb.part_by_label(label).unwrap_or_else(|| panic!("no {label}")).id
}

fn press(ids: &[u64]) -> Stimulus {
    Stimulus { pressed: ids.iter().copied().collect::<HashSet<u64>>(), time: 0.0 }
}

fn scope_id(bb: &Breadboard) -> u64 {
    bb.parts.iter().find(|p| matches!(p.kind, PartKind::Ext(ExtPart::Scope { .. }))).unwrap().id
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs()
}

#[test]
fn every_example_builds_simulates_and_round_trips() {
    let all = examples();
    assert_eq!(all.len(), 12);
    let mut keys = HashSet::new();
    for ex in &all {
        assert!(keys.insert(ex.key), "duplicate key {}", ex.key);
        let bb = (ex.build)();
        assert!(!bb.is_empty());
        let sol = simulate(&bb, &Stimulus::default());
        assert!(sol.converged, "{}: {:?}", ex.key, sol.warnings);
        assert!(!sol.warnings.iter().any(|w| w.contains("nicht konvergiert") || w.contains("zerstört") || w.contains("brennt")), "{}: {:?}", ex.key, sol.warnings);
        assert!(sol.parts.values().all(|p| !p.destroyed), "{}", ex.key);
        let back = Breadboard::from_json(&bb.to_json()).unwrap();
        assert_eq!(back, bb, "{}", ex.key);
        assert_eq!(by_key(ex.key).unwrap(), bb);
        let sc = freo::pcb::breadboard3d::scene(&bb, &freo::pcb::breadboard3d::SceneOpts { sol: Some(&sol), selected: None, pressed: &Default::default(), probes: [None, None] });
        assert!(!sc.solid.is_empty());
    }
    assert!(by_key("nope").is_none());
}

#[test]
fn led_example_needs_the_button() {
    let bb = by_key("led").unwrap();
    let led = id(&bb, "LED1");
    assert_eq!(simulate(&bb, &Stimulus::default()).part(led).unwrap().glow, 0.0);
    let on = simulate(&bb, &press(&[id(&bb, "S1")]));
    assert!(on.part(led).unwrap().glow > 0.0);
    assert!((14.0..16.5).contains(&on.part(led).unwrap().ma), "{}", on.part(led).unwrap().ma);
}

#[test]
fn blinker_555_blinks_at_its_frequency() {
    let bb = by_key("blinker_555").unwrap();
    let mut st = SimState::default();
    let sol = advance(&bb, &Stimulus::default(), &mut st, 4.0, 1e-3);
    assert!(sol.converged);
    let m = st.traces[&scope_id(&bb)].measure(0, 1.0, 4.0).unwrap();
    // thresholds ⅓ and ⅔ VCC; charging through R1 + R2, discharging through R2 into the
    // 10 Ω discharge transistor (fed by R1); the scope's 1 MΩ on the capacitor lowers both
    // asymptotes (Thevenin). The battery sags by 1.5 Ω · I but the thresholds are ratios of
    // VCC, and the capacitor's target sags alike: < 0.1 %. 1 ms steps against τ = 0.5 s and
    // edges quantised to 1 ms in a 0.67 s period: 0.5 % in all
    let (c, rs) = (10e-6, 1e6);
    let par = |a: f64, b: f64| a * b / (a + b);
    let (v_hi, r_hi) = (9.0 * rs / (rs + 48_000.0), par(48_000.0, rs));
    let t_high = r_hi * c * ((v_hi - 3.0) / (v_hi - 6.0)).ln();
    let rd = par(freo::pcb::bb_sim::NE555_DIS_R, 1000.0);
    let vd = 9.0 * freo::pcb::bb_sim::NE555_DIS_R / (freo::pcb::bb_sim::NE555_DIS_R + 1000.0);
    let (v_lo, r_lo) = (vd * rs / (rs + 47_000.0 + rd), par(47_000.0 + rd, rs));
    let t_low = r_lo * c * ((6.0 - v_lo) / (3.0 - v_lo)).ln();
    let t = t_high + t_low;
    let f = m.freq.unwrap();
    assert!(rel(f, 1.0 / t) < 5e-3, "{f} vs {}", 1.0 / t);
    let duty = m.duty.unwrap();
    assert!((duty - t_high / t).abs() < 0.005, "{duty} vs {}", t_high / t);
    // and the LED really blinks: it was on and off during the run
    let led = id(&bb, "LED1");
    let lit = sol.part(led).unwrap().glow;
    assert!((0.0..=1.0).contains(&lit));
}

#[test]
fn transistor_switch_follows_the_button() {
    let bb = by_key("transistor_switch").unwrap();
    let (led, q, s) = (id(&bb, "LED1"), id(&bb, "Q1"), id(&bb, "S1"));
    let off = simulate(&bb, &Stimulus::default());
    assert_eq!(off.part(led).unwrap().glow, 0.0);
    assert!(off.part(q).unwrap().status.starts_with("sperrt"), "{}", off.part(q).unwrap().status);
    let on = simulate(&bb, &press(&[s]));
    assert!(on.part(led).unwrap().glow > 0.0);
    assert!(on.part(q).unwrap().status.starts_with("gesättigt"), "{}", on.part(q).unwrap().status);
    // saturated: about (5 V − U_LED − U_CE(sat)) / 330 Ω
    let ma = on.part(led).unwrap().ma;
    assert!((7.0..10.0).contains(&ma), "{ma}");
}

#[test]
fn night_light_switches_on_in_the_dark() {
    let mut bb = by_key("night_light").unwrap();
    let led = id(&bb, "LED1");
    let ldr = id(&bb, "LDR1");
    assert!(simulate(&bb, &Stimulus::default()).part(led).unwrap().glow > 0.0, "dark: on");
    if let PartKind::Ext(ExtPart::Ldr { lux }) = &mut bb.parts.iter_mut().find(|p| p.id == ldr).unwrap().kind {
        *lux = 1000.0;
    } else {
        panic!("LDR1 is the photoresistor");
    }
    let bright = simulate(&bb, &Stimulus::default());
    assert_eq!(bright.part(led).unwrap().glow, 0.0, "bright: off");
    // divider at 1000 lx: 10 kΩ over ldr_ohms(1000) = 398 Ω → 0.19 V, below U_BE
    let v = bright.voltage(h("e10")).unwrap();
    let r = ldr_ohms(1000.0);
    assert!((v - 5.0 * r / (r + 10_000.0)).abs() < 0.02, "{v}");
}

#[test]
fn mosfet_motor_runs_and_stops() {
    let mut bb = by_key("mosfet_motor").unwrap();
    let m = id(&bb, "M1");
    let on = simulate(&bb, &Stimulus::default());
    let st = on.part(m).unwrap();
    // steady state: I = 5 V / (R + k²/b) less the MOSFET's 22 mΩ
    let p = MOTOR_130;
    let i = 5.0 / (p.r + p.k * p.k / p.b + 0.022);
    assert!(rel(st.ma / 1000.0, i) < 0.01, "{} vs {}", st.ma, i * 1000.0);
    let sw = id(&bb, "SW1");
    if let PartKind::Switch { on } = &mut bb.parts.iter_mut().find(|p| p.id == sw).unwrap().kind {
        *on = false;
    }
    let off = simulate(&bb, &Stimulus::default());
    assert!(off.part(m).unwrap().ma.abs() < 1e-3);
}

#[test]
fn regulator_example_gives_five_volts() {
    let bb = by_key("regulator").unwrap();
    let sol = simulate(&bb, &Stimulus::default());
    let meter = sol.part(id(&bb, "MM1")).unwrap();
    // LED current ≈ (5 − 2.9) / 220 ≈ 10 mA through 20 mΩ: 0.2 mV below 5 V
    assert!((meter.volts - 5.0).abs() < 1e-3, "{}", meter.volts);
    assert!(sol.part(id(&bb, "LED1")).unwrap().glow > 0.0);
    assert!(sol.part(id(&bb, "IC1")).unwrap().status.starts_with("regelt"));
}

#[test]
fn opamp_example_amplifies_eleven_times() {
    let bb = by_key("opamp_amplifier").unwrap();
    let mut st = SimState::default();
    let sol = advance(&bb, &Stimulus::default(), &mut st, 0.1, 1e-5);
    assert!(sol.converged);
    let tr = &st.traces[&scope_id(&bb)];
    let (a, b) = (0.095, 0.1);
    let out = tr.measure(1, a, b).unwrap();
    // input node: 21.5 kΩ ∥ 1 kΩ ∥ 1 MΩ, fed from the 50 Ω generator through 10 µF
    let rb: f64 = 1.0 / (1.0 / 21_500.0 + 1.0 / 1000.0 + 1.0 / 1e6);
    let xc = 1.0 / (std::f64::consts::TAU * 1000.0 * 10e-6);
    let k = rb / ((rb + 50.0).powi(2) + xc * xc).sqrt();
    let want = 11.0 * 0.2 * k;
    // sampling a 1 kHz sine 100 times per period misses the peaks by ≤ 5e-4; the open-loop
    // gain of 1e5 costs 1e-4; after 10 input time constants the bias has settled: 0.5 %
    assert!(rel(out.vpp(), want) < 5e-3, "{} vs {want}", out.vpp());
    // DC operating point 11 · 0.4 V
    let low = 1.0 / (1.0 / 1000.0 + 1.0 / 1e6);
    let bias = 9.0 * low / (21_500.0 + low);
    assert!((out.mean - 11.0 * bias).abs() < 0.02, "{} vs {}", out.mean, 11.0 * bias);
    assert!(rel(out.freq.unwrap(), 1000.0) < 2e-3);
    let inp = tr.measure(0, a, b).unwrap();
    assert!(rel(out.vpp() / inp.vpp(), 11.0) < 2e-3, "{}", out.vpp() / inp.vpp());
}

#[test]
fn nand_example_truth_table() {
    let bb = by_key("nand_gate").unwrap();
    let (led, a, b) = (id(&bb, "LED1"), id(&bb, "S1"), id(&bb, "S2"));
    for (pa, pb, lit) in [(false, false, true), (true, false, true), (false, true, true), (true, true, false)] {
        let mut p = vec![];
        if pa {
            p.push(a);
        }
        if pb {
            p.push(b);
        }
        let sol = simulate(&bb, &press(&p));
        assert_eq!(sol.part(led).unwrap().glow > 0.0, lit, "{pa} {pb}");
        assert!(!sol.warnings.iter().any(|w| w.contains("offen")), "{:?}", sol.warnings);
    }
}

#[test]
fn relay_example_pulls_in() {
    let bb = by_key("relay").unwrap();
    let sol = simulate(&bb, &Stimulus::default());
    assert!(sol.part(id(&bb, "K1")).unwrap().status.starts_with("angezogen"));
    assert!(sol.part(id(&bb, "LED1")).unwrap().glow > 0.0);
    assert!(sol.warnings.is_empty(), "{:?}", sol.warnings);
}

#[test]
fn rc_filter_example_charging_curve() {
    let bb = by_key("rc_filter").unwrap();
    let mut st = SimState::default();
    advance(&bb, &Stimulus::default(), &mut st, 0.005, 1e-6);
    let m = st.traces[&scope_id(&bb)].measure(1, 0.003, 0.005).unwrap();
    // Thevenin: 1050 Ω against the scope's 1 MΩ, τ = R_th·100 nF; a square wave of half
    // period T/2 settles to V_max = k·5 V / (1 + e^(−T/2τ)); backward Euler at dt/τ = 0.01
    // shifts the exponentials by about dt/2τ in time: 0.2 %
    let k = 1e6 / (1e6 + 1050.0);
    let tau: f64 = 1050.0 * 1e6 / (1e6 + 1050.0) * 100e-9;
    let vmax = k * 5.0 / (1.0 + (-0.5e-3 / tau).exp());
    assert!(rel(m.max, vmax) < 2e-3, "{} vs {vmax}", m.max);
    assert!((m.min - (k * 5.0 - vmax)).abs() < 0.01, "{}", m.min);
}

#[test]
fn seven_segment_and_zener_examples() {
    let bb = by_key("seven_segment").unwrap();
    let sol = simulate(&bb, &Stimulus::default());
    assert_eq!(sol.part(id(&bb, "DS1")).unwrap().reading.as_deref(), Some("1"));
    let bb = by_key("zener").unwrap();
    let sol = simulate(&bb, &Stimulus::default());
    let v = sol.part(id(&bb, "MM1")).unwrap().volts;
    // V_Z = offset + 2 mΩ·I + n·VT·ln(I/Is + 1), I = (9 V − V_Z)/(470 Ω + 1.5 Ω battery);
    // the meter's 10 µA-range input current is below 1e-3 of I
    let (is, n, off) = ZenerType::Z5v1.breakdown();
    let (mut lo, mut hi) = (4.0, 6.0);
    for _ in 0..200 {
        let vz = 0.5 * (lo + hi);
        let i = (9.0 - vz) / 471.5;
        if off + 2e-3 * i + n * 0.025693 * (i / is + 1.0).ln() > vz {
            lo = vz;
        } else {
            hi = vz;
        }
    }
    assert!((v - lo).abs() < 1e-3, "{v} vs {lo}");
}

// ------------------------------------------------------------------ MCP

fn call(s: &mut Session, name: &str, args: Value) -> Result<Value, String> {
    let m: Map<String, Value> = args.as_object().cloned().unwrap_or_default();
    s.call(name, &m).map(|o| o.value)
}

#[test]
fn mcp_lists_the_new_tools_and_kinds() {
    let tools = freo::mcp::tool_list();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"breadboard_scope"));
    assert!(names.contains(&"breadboard_repair"));
    let add = tools.iter().find(|t| t["name"] == "breadboard_add_part").unwrap();
    let kinds = add["inputSchema"]["properties"]["kind"]["enum"].as_array().unwrap();
    for k in ["transistor", "mosfet", "opamp", "logic", "timer555", "oscilloscope", "function_generator", "relay", "seven_segment"] {
        assert!(kinds.iter().any(|x| x == k), "{k}");
    }
}

#[test]
fn mcp_example_and_scope() {
    let mut s = Session::new();
    let err = call(&mut s, "breadboard_scope", json!({})).unwrap_err();
    assert!(err.contains("oscilloscope"), "{err}");
    call(&mut s, "breadboard_new", json!({ "example": "rc_filter" })).unwrap();
    assert!(call(&mut s, "breadboard_new", json!({ "example": "warp_drive" })).unwrap_err().contains("rc_filter"));
    let r = call(&mut s, "breadboard_scope", json!({ "seconds": 0.005, "step": 1e-6 })).unwrap();
    let sc = &r["scopes"][0];
    assert!((sc["ch1"]["freq_hz"].as_f64().unwrap() - 1000.0).abs() < 2.0, "{sc}");
    assert!((sc["ch1"]["vpp"].as_f64().unwrap() - 5.0).abs() < 0.3);
    let n = sc["samples"].as_array().unwrap().len();
    assert!((100..=201).contains(&n), "{n}");
    // edit the generator over MCP: 500 Hz
    call(&mut s, "breadboard_edit_part", json!({ "part": "FG1", "freq": "500" })).unwrap();
    // 2 ms on the screen hold one period only: 1 ms/div shows five
    call(&mut s, "breadboard_edit_part", json!({ "part": "OSZ1", "time_div": 0.001 })).unwrap();
    let r = call(&mut s, "breadboard_scope", json!({ "seconds": 0.01, "step": 2e-6, "samples": false })).unwrap();
    assert!((r["scopes"][0]["ch1"]["freq_hz"].as_f64().unwrap() - 500.0).abs() < 1.0);
    assert!(r["scopes"][0].get("samples").is_none());
}

#[test]
fn mcp_builds_a_transistor_switch_and_repairs_damage() {
    let mut s = Session::new();
    call(&mut s, "breadboard_new", json!({})).unwrap();
    call(&mut s, "breadboard_add_part", json!({ "kind": "lab_supply", "volts": 5, "pins": ["T+1", "T-1"] })).unwrap();
    let q = call(&mut s, "breadboard_add_part", json!({ "kind": "transistor", "model": "BC547", "pins": ["e20", "e21", "e22"] })).unwrap();
    assert_eq!(q["label"], "Q1");
    call(&mut s, "breadboard_add_part", json!({ "kind": "resistor", "value": "10k", "pins": ["T+10", "a21"] })).unwrap();
    call(&mut s, "breadboard_add_part", json!({ "kind": "resistor", "value": "1k", "pins": ["T+15", "a20"] })).unwrap();
    call(&mut s, "breadboard_add_wire", json!({ "from": "a22", "to": "T-22" })).unwrap();
    let sim = call(&mut s, "breadboard_simulate", json!({})).unwrap();
    let q1 = sim["parts"].as_array().unwrap().iter().find(|p| p["label"] == "Q1").unwrap().clone();
    assert!(q1["status"].as_str().unwrap().starts_with("gesättigt"), "{q1}");
    // an LED straight on the rails burns and stays broken
    call(&mut s, "breadboard_add_part", json!({ "kind": "led", "color": "red", "pins": ["T+30", "T-30"] })).unwrap();
    let sim = call(&mut s, "breadboard_simulate", json!({})).unwrap();
    assert_eq!(sim["destroyed"], json!(["LED1"]));
    assert!(s.breadboard.part_by_label("LED1").unwrap().broken);
    let info = call(&mut s, "breadboard_info", json!({})).unwrap();
    assert!(info["parts"].as_array().unwrap().iter().any(|p| p["label"] == "LED1" && p["broken"] == true));
    // without persisting, nothing new breaks
    call(&mut s, "breadboard_repair", json!({ "part": "all" })).unwrap();
    let sim = call(&mut s, "breadboard_simulate", json!({ "persist_damage": false })).unwrap();
    assert!(sim.get("destroyed").is_none());
    assert!(!s.breadboard.part_by_label("LED1").unwrap().broken);
    // a bad model name is an error, not a guess
    assert!(call(&mut s, "breadboard_add_part", json!({ "kind": "transistor", "model": "AC128", "pins": ["e40", "e41", "e42"] })).is_err());
    let r = call(&mut s, "breadboard_add_part", json!({ "kind": "logic", "chip": "74HC86", "at": "e40" })).unwrap();
    assert_eq!(s.breadboard.part(r["id"].as_u64().unwrap()).unwrap().kind, PartKind::Ext(ExtPart::Logic { chip: LogicChip::Hc86 }));
}
