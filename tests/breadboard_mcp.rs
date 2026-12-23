//! Breadboard simulator through the MCP tools: build a circuit, simulate, undo, save/open.

use freo::mcp::{tool_list, Session};
use freo::pcb::breadboard::*;
use freo::pcb::devices::LedColor;
use serde_json::{json, Map, Value};

fn call(s: &mut Session, name: &str, args: Value) -> Result<Value, String> {
    let m: Map<String, Value> = args.as_object().cloned().unwrap_or_default();
    s.call(name, &m).map(|o| o.value)
}

#[test]
fn tools_are_listed() {
    let names: Vec<String> = tool_list().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    for n in ["breadboard_new", "breadboard_add_part", "breadboard_add_wire", "breadboard_edit_part", "breadboard_remove", "breadboard_undo", "breadboard_info", "breadboard_simulate", "breadboard_save", "breadboard_open"] {
        assert!(names.iter().any(|x| x == n), "{n}");
    }
}

#[test]
fn led_circuit_over_mcp() {
    let mut s = Session::new();
    call(&mut s, "breadboard_new", json!({})).unwrap();
    call(&mut s, "breadboard_add_part", json!({ "kind": "battery_9v", "pins": ["T+1", "T-1"] })).unwrap();
    call(&mut s, "breadboard_add_wire", json!({ "from": "T+4", "to": "a10", "color": "red" })).unwrap();
    let r = call(&mut s, "breadboard_add_part", json!({ "kind": "resistor", "value": "470", "at": "b10" })).unwrap();
    assert_eq!(r["pins"]["2"], "b14");
    call(&mut s, "breadboard_add_part", json!({ "kind": "led", "color": "red", "pins": ["c14", "c15"] })).unwrap();
    call(&mut s, "breadboard_add_wire", json!({ "from": "a15", "to": "T-12", "color": "black" })).unwrap();
    let sim = call(&mut s, "breadboard_simulate", json!({ "probe": { "red": "e14" } })).unwrap();
    // the same result as the library call
    let direct = simulate(&s.breadboard, &Stimulus::default());
    let led = s.breadboard.part_by_label("LED1").unwrap().id;
    let ma = sim["parts"].as_array().unwrap().iter().find(|p| p["label"] == "LED1").unwrap()["mA"].as_f64().unwrap();
    assert!((ma - direct.part(led).unwrap().ma).abs() < 1e-5);
    assert!((14.0..15.5).contains(&ma));
    assert!(sim["warnings"].as_array().unwrap().is_empty());
    let probe = sim["probe_volts"].as_f64().unwrap();
    assert!((probe - direct.voltage(Hole::t('e', 14)).unwrap()).abs() < 1e-5);

    // a bigger resistor: less current; then undo
    call(&mut s, "breadboard_edit_part", json!({ "part": "R1", "value": "1k" })).unwrap();
    let sim2 = call(&mut s, "breadboard_simulate", json!({})).unwrap();
    let ma2 = sim2["parts"].as_array().unwrap().iter().find(|p| p["label"] == "LED1").unwrap()["mA"].as_f64().unwrap();
    assert!(ma2 < ma * 0.6);
    call(&mut s, "breadboard_undo", json!({})).unwrap();
    assert_eq!(s.breadboard.part_by_label("R1").unwrap().kind, PartKind::Resistor { ohms: 470.0, watts: 0.25 });

    // no resistor: the LED burns
    call(&mut s, "breadboard_remove", json!({ "part": "R1" })).unwrap();
    call(&mut s, "breadboard_add_wire", json!({ "from": "b10", "to": "b14", "color": "yellow" })).unwrap();
    let sim3 = call(&mut s, "breadboard_simulate", json!({})).unwrap();
    assert!(sim3["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().contains("brennt durch")));

    // strips
    let info = call(&mut s, "breadboard_info", json!({ "connected": ["a5", "e5", "f5", "T+1", "T+50"] })).unwrap();
    assert_eq!(info["connected_groups"], json!([["a5", "e5"], ["f5"], ["T+1", "T+50"]]));

    // errors are reported, not panics
    assert!(call(&mut s, "breadboard_add_wire", json!({ "from": "a10", "to": "z3" })).is_err());
    assert!(call(&mut s, "breadboard_add_wire", json!({ "from": "a10", "to": "a11" })).is_err());
}

#[test]
fn example_button_and_files() {
    let mut s = Session::new();
    call(&mut s, "breadboard_new", json!({ "example": true })).unwrap();
    let off = call(&mut s, "breadboard_simulate", json!({})).unwrap();
    let on = call(&mut s, "breadboard_simulate", json!({ "pressed": ["S1"] })).unwrap();
    let b = |v: &Value| v["parts"].as_array().unwrap().iter().find(|p| p["label"] == "LED1").unwrap()["brightness"].as_f64().unwrap();
    assert_eq!(b(&off), 0.0);
    assert!(b(&on) > 0.5);
    let dir = std::env::temp_dir().join(format!("bb_mcp_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("test.breadboard.json");
    call(&mut s, "breadboard_save", json!({ "path": path.to_string_lossy() })).unwrap();
    let saved = s.breadboard.clone();
    call(&mut s, "breadboard_new", json!({ "size": "half" })).unwrap();
    assert!(s.breadboard.is_empty());
    call(&mut s, "breadboard_open", json!({ "path": path.to_string_lossy() })).unwrap();
    assert_eq!(s.breadboard, saved);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nano_and_capacitor_over_mcp() {
    let mut s = Session::new();
    call(&mut s, "breadboard_new", json!({})).unwrap();
    let u = call(&mut s, "breadboard_add_part", json!({ "kind": "arduino_nano", "at": "d20", "programs": [{ "pin": "D2", "mode": "high" }] })).unwrap();
    assert_eq!(u["pins"]["D2"], "d30");
    call(&mut s, "breadboard_add_part", json!({ "kind": "resistor", "value": 220, "pins": ["a30", "a40"] })).unwrap();
    call(&mut s, "breadboard_add_part", json!({ "kind": "led", "color": "green", "pins": ["b40", "b41"] })).unwrap();
    call(&mut s, "breadboard_add_wire", json!({ "from": "a41", "to": "T-30", "color": "black" })).unwrap();
    let gnd = u["pins"]["GND"].as_str().unwrap().to_string();
    // a free hole in the GND pin's own strip
    let g = Hole::parse(&gnd).unwrap();
    let free = if g.row <= 6 { 'a' } else { 'j' };
    call(&mut s, "breadboard_add_wire", json!({ "from": format!("{free}{}", g.col), "to": if g.row <= 6 { "T-20" } else { "B-20" }, "color": "black" })).unwrap();
    call(&mut s, "breadboard_add_wire", json!({ "from": "T-40", "to": "B-40", "color": "black" })).unwrap();
    let sim = call(&mut s, "breadboard_simulate", json!({})).unwrap();
    let led = sim["parts"].as_array().unwrap().iter().find(|p| p["label"] == "LED1").unwrap().clone();
    assert!(led["mA"].as_f64().unwrap() > 5.0, "{led}");
    let _ = LedColor::Green;
    // RC on a lab supply: after 5 τ nearly charged
    let mut s = Session::new();
    call(&mut s, "breadboard_add_part", json!({ "kind": "lab_supply", "volts": 5, "amps": 1, "pins": ["T+1", "T-1"] })).unwrap();
    call(&mut s, "breadboard_add_wire", json!({ "from": "T+2", "to": "a1" })).unwrap();
    call(&mut s, "breadboard_add_part", json!({ "kind": "resistor", "value": "1k", "pins": ["b1", "b5"] })).unwrap();
    call(&mut s, "breadboard_add_part", json!({ "kind": "capacitor", "value": "10µ", "electrolytic": true, "pins": ["c5", "T-5"] })).unwrap();
    let sim = call(&mut s, "breadboard_simulate", json!({ "seconds": 0.05 })).unwrap();
    let c = sim["parts"].as_array().unwrap().iter().find(|p| p["label"] == "C1").unwrap()["volts"].as_f64().unwrap();
    assert!(c > 4.9 && c < 5.0, "{c}");
}
