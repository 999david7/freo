//! MCP tools for the breadboard simulator: create a breadboard, plug parts, set wires,
//! change parts, simulate and read the results, save and open breadboard files.

use super::bb_models::*;
use super::bb_parts::*;
use super::breadboard::*;
use super::circuit::Mode;
use super::devices::{BoardKind, LedColor};
use serde_json::{json, Map, Value};

fn ann(name: &str, read_only: bool, destructive: bool) -> Value {
    let title = name.replace('_', " ");
    let title = title[..1].to_uppercase() + &title[1..];
    json!({ "title": title, "readOnlyHint": read_only, "destructiveHint": destructive, "idempotentHint": read_only, "openWorldHint": false })
}

fn tool(name: &str, desc: &str, props: Value, required: &[&str], read_only: bool, destructive: bool) -> Value {
    json!({ "name": name, "description": desc, "inputSchema": { "type": "object", "properties": props, "required": required }, "annotations": ann(name, read_only, destructive) })
}

const HOLES: &str = "Holes are named like a real breadboard: terminal rows a–j with column 1–63 (\"a12\", \"j63\"; half size 1–30), supply rails T+ T- (top) and B- B+ (bottom) with hole 1–50 (\"T+3\", \"B-50\"). Rows a–e of a column are one contact strip, f–j another; each rail is one strip.";

pub fn tools() -> Vec<Value> {
    let hole = json!({ "type": "string", "description": "Hole such as \"a12\" or \"T+3\"" });
    let part = json!({ "type": ["string", "integer"], "description": "Part or wire label (R1, LED1, U1 …) or id" });
    let programs = json!({ "type": "array", "description": "Board pin programs: [{\"pin\": \"D13\", \"mode\": \"high\"|\"low\"|\"input\"|\"pullup\"|\"blink\"|\"follow\", \"ms\": 500, \"input\": \"D2\", \"invert\": false}]", "items": { "type": "object" } });
    vec![
        tool("breadboard_new", &format!("Start an empty solderless breadboard (replaces the current one). {HOLES}"),
            json!({ "size": { "type": "string", "enum": ["full", "half"], "description": "full: 830 contacts (default), half: 400" }, "split_rails": { "type": "boolean", "description": "Supply rails split in the middle" }, "example": { "type": ["boolean", "string"], "description": "Load an example circuit: true for the first one (9 V battery, button, 470 Ω, red LED), or one of led, blinker_555, transistor_switch, night_light, mosfet_motor, regulator, opamp_amplifier, nand_gate, relay, rc_filter, seven_segment, zener" } }), &[], false, true),
        tool("breadboard_add_part", &format!("Plug a part into the breadboard. Give the holes of all pins in `pins` (order: resistor 1,2; led/diode A,K; capacitor/battery/supply +,-; button 1,2,3,4; switch 1,C,2; potentiometer 1,W,3; multimeter V,COM; boards their header pins) or, for fixed parts and default leg spacing, `at` (hole of pin 1) and `rotation`. Buttons go at row e, an Arduino Nano at row d, a Pico at row c, so they straddle the channel. {HOLES}"),
            json!({
                "kind": { "type": "string", "enum": KINDS },
                "pins": { "type": "array", "items": { "type": "string" } }, "at": hole, "rotation": { "type": "integer", "description": "Quarter turns 0–3" },
                "value": { "type": ["number", "string"], "description": "Resistor/potentiometer ohms (\"4k7\"), capacitor farads (\"100n\", \"10µ\")" },
                "watts": { "type": "number" }, "color": { "type": "string", "description": "LED: red, green, blue, yellow, white" },
                "model": { "type": "string", "enum": ["1N4148", "1N4007"] }, "electrolytic": { "type": "boolean" }, "volts": { "type": "number", "description": "Capacitor rating or lab supply voltage" },
                "amps": { "type": "number", "description": "Lab supply current limit" }, "cells": { "type": "integer" }, "position": { "type": "number", "description": "Potentiometer wiper 0–1" },
                "mode": { "type": "string", "enum": ["volt", "ampere", "ohm"], "description": "Multimeter range" }, "usb": { "type": "boolean", "description": "Board: USB cable plugged in (default true)" }, "programs": programs,
                "chip": { "type": "string", "enum": ["74HC00", "74HC02", "74HC04", "74HC08", "74HC32", "74HC86"] }, "heatsink": { "type": "boolean" }, "active": { "type": "boolean", "description": "Buzzer with built-in oscillator (default true)" },
                "lux": { "type": "number", "description": "Photoresistor illuminance" }, "celsius": { "type": "number", "description": "Thermistor temperature" }, "henry": { "type": ["number", "string"] }, "ohms": { "type": "number", "description": "Inductor winding resistance" },
                "wave": { "type": "string", "enum": ["sine", "square", "triangle", "saw"] }, "freq": { "type": ["number", "string"], "description": "Function generator frequency (\"1k\")" }, "amp": { "type": "number", "description": "Function generator amplitude (peak), V" }, "offset": { "type": "number" },
                "time_div": { "type": "number", "description": "Oscilloscope s/div" }, "volts_div": { "type": "array", "items": { "type": "number" } } }), &["kind"], false, false),
        tool("breadboard_add_wire", &format!("Plug a jumper wire from hole to hole. {HOLES}"),
            json!({ "from": hole, "to": hole, "color": { "type": "string", "description": "red, black, blue, green, yellow, orange, white, purple" } }), &["from", "to"], false, false),
        tool("breadboard_edit_part", "Change a plugged part: value, LED colour, switch state, potentiometer position, supply voltage/limit/on, multimeter range, board USB and pin programs, or move it to new holes (`pins`).",
            json!({ "part": part, "pins": { "type": "array", "items": { "type": "string" } }, "value": { "type": ["number", "string"] }, "color": { "type": "string" }, "on": { "type": "boolean" }, "position": { "type": "number" },
                "volts": { "type": "number" }, "amps": { "type": "number" }, "mode": { "type": "string" }, "usb": { "type": "boolean" }, "programs": programs,
                "model": { "type": "string" }, "chip": { "type": "string" }, "heatsink": { "type": "boolean" }, "active": { "type": "boolean" }, "lux": { "type": "number" }, "celsius": { "type": "number" }, "henry": { "type": ["number", "string"] }, "ohms": { "type": "number" },
                "wave": { "type": "string" }, "freq": { "type": ["number", "string"] }, "amp": { "type": "number" }, "offset": { "type": "number" }, "time_div": { "type": "number" }, "volts_div": { "type": "array", "items": { "type": "number" } }, "trigger": { "type": "number" } }), &["part"], false, false),
        tool("breadboard_remove", "Pull a part or a wire out of the breadboard.", json!({ "part": part }), &["part"], false, false),
        tool("breadboard_repair", "Replace parts destroyed by overload (LED burnt, resistor burnt, transistor shorted …) with new ones: one part, or all with \"all\".", json!({ "part": part }), &["part"], false, false),
        tool("breadboard_scope", "Run the circuit for `seconds` in time steps (from discharged capacitors and resting parts) and read the oscilloscopes: per channel Vpp, min, max, mean, RMS, frequency and duty cycle over the last screen (10 divisions), plus up to 200 samples of the screen.",
            json!({ "seconds": { "type": "number", "description": "Simulated time (default 10 divisions of the slowest oscilloscope, at least 20 ms)" }, "step": { "type": "number", "description": "Time step, s (default: from the circuit)" }, "pressed": { "type": "array", "items": { "type": ["string", "integer"] } }, "samples": { "type": "boolean", "description": "Include the screen samples (default true)" } }), &[], true, false),
        tool("breadboard_undo", "Undo the last breadboard change.", json!({}), &[], false, false),
        tool("breadboard_info", "List the breadboard: size, parts with their holes, wires, and which holes are connected (contact strips).", json!({ "connected": { "type": "array", "items": { "type": "string" }, "description": "Optional: holes to test, e.g. [\"a5\", \"e5\", \"f5\"] – reports which of them share a node" } }), &[], true, false),
        tool("breadboard_simulate", "Simulate the circuit: DC operating point (or `seconds` of time steps so capacitors charge). Returns every part's voltage, current, power, status (LED brightness, multimeter display, supply CV/CC) and warnings (short circuit, LED without resistor, overload, reversed electrolytic …). Probe voltages with `probe`.",
            json!({ "pressed": { "type": "array", "items": { "type": ["string", "integer"] }, "description": "Buttons held down" }, "seconds": { "type": "number", "description": "Simulate this long from discharged capacitors and resting parts (time steps chosen from the circuit, at most 1 ms)" },
                "persist_damage": { "type": "boolean", "description": "Parts destroyed by overload stay broken (default true; breadboard_repair replaces them)" },
                "time": { "type": "number", "description": "Time for blinking pins (s)" }, "probe": { "type": "object", "description": "{\"red\": \"a12\", \"black\": \"T-1\"} – black defaults to ground (minus of the first supply)" } }), &[], true, false),
        tool("breadboard_save", "Save the breadboard as JSON (.breadboard.json).", json!({ "path": { "type": "string" } }), &["path"], false, true),
        tool("breadboard_open", "Open a breadboard JSON file.", json!({ "path": { "type": "string" } }), &["path"], false, true),
    ]
}

const KINDS: [&str; 31] = [
    "resistor", "led", "diode", "capacitor", "button", "switch", "potentiometer", "battery_9v", "battery_aa", "lab_supply", "multimeter", "arduino_nano", "pi_pico", "transistor", "mosfet", "zener", "regulator", "opamp", "logic", "timer555", "seven_segment",
    "rgb_led", "relay", "motor", "buzzer", "ldr", "ntc", "inductor", "fuse", "function_generator", "oscilloscope",
];

fn hole(v: &Value, what: &str) -> Result<Hole, String> {
    let s = v.as_str().ok_or(format!("{what}: hole name expected"))?;
    Hole::parse(s).ok_or(format!("{what}: unknown hole \"{s}\" (e.g. a12, j63, T+3, B-50)"))
}

fn holes(v: Option<&Value>) -> Result<Option<Vec<Hole>>, String> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(a)) => a.iter().map(|x| hole(x, "pins")).collect::<Result<Vec<_>, _>>().map(Some),
        _ => Err("pins must be an array of hole names".into()),
    }
}

fn ohms(v: &Value) -> Result<f64, String> {
    v.as_f64().or_else(|| v.as_str().and_then(parse_ohms)).filter(|x| *x > 0.0).ok_or("value: resistance in ohms expected (220, \"4k7\")".into())
}

fn farads(v: &Value) -> Result<f64, String> {
    v.as_f64().or_else(|| v.as_str().and_then(parse_farads)).filter(|x| *x > 0.0).ok_or("value: capacitance expected (1e-6, \"100n\", \"10µ\")".into())
}

fn led_color(s: &str) -> Result<LedColor, String> {
    let s = s.to_lowercase();
    LedColor::ALL.into_iter().find(|c| c.name() == s || format!("{c:?}").to_lowercase() == s).ok_or(format!("unknown LED colour {s}"))
}

fn meter(s: &str) -> Result<MeterMode, String> {
    match s.to_lowercase().as_str() {
        "v" | "volt" | "voltage" => Ok(MeterMode::Volt),
        "a" | "ampere" | "amp" | "current" => Ok(MeterMode::Ampere),
        "ohm" | "ω" | "r" | "resistance" => Ok(MeterMode::Ohm),
        _ => Err(format!("unknown multimeter mode {s}")),
    }
}

fn programs(v: &Value) -> Result<Vec<PinProgram>, String> {
    let a = v.as_array().ok_or("programs must be an array")?;
    a.iter()
        .map(|p| {
            let pin = p["pin"].as_str().ok_or("program: pin missing")?.trim().to_uppercase();
            let mode = match p["mode"].as_str().unwrap_or("high").to_lowercase().as_str() {
                "high" => Mode::High,
                "low" => Mode::Low,
                "input" => Mode::Input,
                "pullup" | "input_pullup" => Mode::Pullup,
                "blink" => Mode::Blink(p["ms"].as_u64().unwrap_or(500) as u32),
                "follow" => Mode::Follow { input: p["input"].as_str().unwrap_or("").trim().to_uppercase(), invert: p["invert"].as_bool().unwrap_or(false) },
                m => return Err(format!("unknown pin mode {m}")),
            };
            Ok(PinProgram { pin, mode })
        })
        .collect()
}

fn kind_of(a: &Map<String, Value>) -> Result<PartKind, String> {
    let k = a.get("kind").and_then(Value::as_str).ok_or("kind missing")?;
    let num = |key: &str| a.get(key).and_then(Value::as_f64);
    Ok(match k {
        "resistor" => PartKind::Resistor { ohms: ohms(a.get("value").ok_or("value (ohms) missing")?)?, watts: num("watts").unwrap_or(0.25) },
        "led" => PartKind::Led { color: led_color(a.get("color").and_then(Value::as_str).unwrap_or("red"))? },
        "diode" => PartKind::Diode { model: if a.get("model").and_then(Value::as_str).is_some_and(|m| m.contains("4007")) { DiodeType::N4007 } else { DiodeType::N4148 } },
        "capacitor" => {
            let electrolytic = a.get("electrolytic").and_then(Value::as_bool).unwrap_or(false);
            PartKind::Capacitor { farads: farads(a.get("value").ok_or("value (farads) missing")?)?, electrolytic, volts: num("volts").unwrap_or(if electrolytic { 16.0 } else { 50.0 }) }
        }
        "button" => PartKind::Button,
        "switch" => PartKind::Switch { on: a.get("on").and_then(Value::as_bool).unwrap_or(false) },
        "potentiometer" => PartKind::Potentiometer { ohms: a.get("value").map(ohms).transpose()?.unwrap_or(10_000.0), pos: num("position").unwrap_or(0.5) },
        "battery_9v" => PartKind::Battery9V,
        "battery_aa" => PartKind::BatteryAA { cells: a.get("cells").and_then(Value::as_u64).unwrap_or(2) as u8 },
        "lab_supply" => PartKind::LabSupply { volts: num("volts").unwrap_or(5.0), amps: num("amps").unwrap_or(1.0), on: true },
        "multimeter" => PartKind::Multimeter { mode: meter(a.get("mode").and_then(Value::as_str).unwrap_or("volt"))? },
        "arduino_nano" | "pi_pico" => PartKind::Board {
            kind: if k == "pi_pico" { BoardKind::PiPico } else { BoardKind::ArduinoNano },
            usb: a.get("usb").and_then(Value::as_bool).unwrap_or(true),
            programs: a.get("programs").map(programs).transpose()?.unwrap_or_default(),
        },
        _ => PartKind::Ext(ext_kind(k, a)?),
    })
}

fn bjt_model(s: &str) -> Result<BjtType, String> {
    let s = s.to_uppercase();
    if s.contains("547") {
        Ok(BjtType::Bc547)
    } else if s.contains("557") {
        Ok(BjtType::Bc557)
    } else if s.contains("2222") {
        Ok(BjtType::N2222)
    } else {
        Err(format!("unknown transistor {s} (BC547, BC557, 2N2222)"))
    }
}

fn mos_model(s: &str) -> Result<MosType, String> {
    let s = s.to_uppercase();
    if s.contains("7000") {
        Ok(MosType::N2n7000)
    } else if s.contains("44") {
        Ok(MosType::Irlz44n)
    } else {
        Err(format!("unknown MOSFET {s} (2N7000, IRLZ44N)"))
    }
}

fn reg_model(s: &str) -> Result<RegType, String> {
    let s = s.to_uppercase();
    if s.contains("7805") {
        Ok(RegType::L7805)
    } else if s.contains("1117") || s.contains("3.3") || s.contains("3V3") {
        Ok(RegType::Ams1117)
    } else {
        Err(format!("unknown regulator {s} (7805, AMS1117)"))
    }
}

fn zener_model(v: Option<f64>, s: Option<&str>) -> Result<ZenerType, String> {
    let volts = v.or_else(|| s.and_then(|s| s.to_uppercase().replace("V", ".").trim_end_matches('.').parse().ok())).unwrap_or(5.1);
    ZenerType::ALL.into_iter().min_by(|a, b| (a.volts() - volts).abs().partial_cmp(&(b.volts() - volts).abs()).unwrap()).ok_or("no zener".into())
}

fn chip_of(s: &str) -> Result<LogicChip, String> {
    let s = s.to_uppercase();
    LogicChip::ALL.into_iter().find(|c| s.contains(&c.short()[4..])).ok_or(format!("unknown logic chip {s} (74HC00, 74HC02, 74HC04, 74HC08, 74HC32, 74HC86)"))
}

fn wave_of(s: &str) -> Result<Wave, String> {
    match s.to_lowercase().as_str() {
        "sine" | "sinus" | "sin" => Ok(Wave::Sine),
        "square" | "rechteck" | "rect" => Ok(Wave::Square),
        "triangle" | "dreieck" | "tri" => Ok(Wave::Triangle),
        "saw" | "sawtooth" | "sägezahn" | "ramp" => Ok(Wave::Saw),
        _ => Err(format!("unknown waveform {s}")),
    }
}

fn hertz(v: &Value) -> Result<f64, String> {
    v.as_f64().or_else(|| v.as_str().and_then(parse_hertz)).filter(|x| *x > 0.0).ok_or("freq: frequency in Hz expected (1000, \"1k\")".into())
}

fn henry(v: &Value) -> Result<f64, String> {
    v.as_f64().or_else(|| v.as_str().and_then(parse_henry)).filter(|x| *x > 0.0).ok_or("henry: inductance expected (0.01, \"10m\")".into())
}

fn ext_kind(k: &str, a: &Map<String, Value>) -> Result<ExtPart, String> {
    let num = |key: &str| a.get(key).and_then(Value::as_f64);
    let text = |key: &str| a.get(key).and_then(Value::as_str);
    Ok(match k {
        "transistor" => ExtPart::Transistor { model: text("model").map(bjt_model).transpose()?.unwrap_or_default() },
        "mosfet" => ExtPart::Mosfet { model: text("model").map(mos_model).transpose()?.unwrap_or_default() },
        "zener" => ExtPart::Zener { model: zener_model(num("volts"), text("model"))? },
        "regulator" => ExtPart::Regulator { model: text("model").map(reg_model).transpose()?.unwrap_or_default(), heatsink: a.get("heatsink").and_then(Value::as_bool).unwrap_or(false) },
        "opamp" => ExtPart::OpAmp,
        "logic" => ExtPart::Logic { chip: text("chip").or(text("model")).map(chip_of).transpose()?.unwrap_or_default() },
        "timer555" => ExtPart::Timer555,
        "seven_segment" => ExtPart::SevenSeg { color: led_color(text("color").unwrap_or("red"))? },
        "rgb_led" => ExtPart::RgbLed,
        "relay" => ExtPart::Relay,
        "motor" => ExtPart::Motor,
        "buzzer" => ExtPart::Buzzer { active: a.get("active").and_then(Value::as_bool).unwrap_or(true) },
        "ldr" => ExtPart::Ldr { lux: num("lux").unwrap_or(300.0) },
        "ntc" => ExtPart::Ntc { celsius: num("celsius").unwrap_or(25.0) },
        "inductor" => ExtPart::Inductor { henry: a.get("henry").or(a.get("value")).map(henry).transpose()?.unwrap_or(0.01), ohms: num("ohms").unwrap_or(0.5) },
        "fuse" => ExtPart::Fuse { amps: num("amps").unwrap_or(0.5) },
        "function_generator" => {
            let mut g = GenSettings::default();
            if let Some(w) = text("wave") {
                g.wave = wave_of(w)?;
            }
            if let Some(f) = a.get("freq") {
                g.freq = hertz(f)?;
            }
            g.amp = num("amp").unwrap_or(g.amp);
            g.offset = num("offset").unwrap_or(g.offset);
            g.on = a.get("on").and_then(Value::as_bool).unwrap_or(true);
            ExtPart::FunctionGen { gen: g }
        }
        "oscilloscope" => {
            let mut sc = ScopeSettings::default();
            sc.time_div = num("time_div").unwrap_or(sc.time_div);
            if let Some(Value::Array(v)) = a.get("volts_div") {
                for (k, x) in v.iter().take(2).enumerate() {
                    sc.volts_div[k] = x.as_f64().unwrap_or(1.0);
                }
            }
            sc.trigger = num("trigger").unwrap_or(0.0);
            ExtPart::Scope { scope: sc }
        }
        _ => return Err(format!("unknown part kind {k} (one of {})", KINDS.join(", "))),
    })
}

/// Applies edit arguments to an extended part.
fn edit_ext(e: &mut ExtPart, a: &Map<String, Value>) -> Result<(), String> {
    let num = |k: &str| a.get(k).and_then(Value::as_f64);
    let text = |k: &str| a.get(k).and_then(Value::as_str);
    match e {
        ExtPart::Transistor { model } => {
            if let Some(m) = text("model") {
                *model = bjt_model(m)?;
            }
        }
        ExtPart::Mosfet { model } => {
            if let Some(m) = text("model") {
                *model = mos_model(m)?;
            }
        }
        ExtPart::Zener { model } => {
            if num("volts").is_some() || text("model").is_some() {
                *model = zener_model(num("volts"), text("model"))?;
            }
        }
        ExtPart::Regulator { model, heatsink } => {
            if let Some(m) = text("model") {
                *model = reg_model(m)?;
            }
            if let Some(h) = a.get("heatsink").and_then(Value::as_bool) {
                *heatsink = h;
            }
        }
        ExtPart::Logic { chip } => {
            if let Some(c) = text("chip").or(text("model")) {
                *chip = chip_of(c)?;
            }
        }
        ExtPart::SevenSeg { color } => {
            if let Some(c) = text("color") {
                *color = led_color(c)?;
            }
        }
        ExtPart::Buzzer { active } => {
            if let Some(v) = a.get("active").and_then(Value::as_bool) {
                *active = v;
            }
        }
        ExtPart::Ldr { lux } => {
            if let Some(v) = num("lux") {
                *lux = v;
            }
        }
        ExtPart::Ntc { celsius } => {
            if let Some(v) = num("celsius") {
                *celsius = v;
            }
        }
        ExtPart::Inductor { henry: h, ohms } => {
            if let Some(v) = a.get("henry").or(a.get("value")) {
                *h = henry(v)?;
            }
            if let Some(v) = num("ohms") {
                *ohms = v;
            }
        }
        ExtPart::Fuse { amps } => {
            if let Some(v) = num("amps") {
                *amps = v;
            }
        }
        ExtPart::FunctionGen { gen } => {
            if let Some(w) = text("wave") {
                gen.wave = wave_of(w)?;
            }
            if let Some(f) = a.get("freq") {
                gen.freq = hertz(f)?;
            }
            if let Some(v) = num("amp") {
                gen.amp = v;
            }
            if let Some(v) = num("offset") {
                gen.offset = v;
            }
            if let Some(v) = a.get("on").and_then(Value::as_bool) {
                gen.on = v;
            }
        }
        ExtPart::Scope { scope } => {
            if let Some(v) = num("time_div") {
                scope.time_div = v;
            }
            if let Some(Value::Array(v)) = a.get("volts_div") {
                for (k, x) in v.iter().take(2).enumerate() {
                    scope.volts_div[k] = x.as_f64().unwrap_or(scope.volts_div[k]);
                }
            }
            if let Some(v) = num("trigger") {
                scope.trigger = v;
            }
        }
        ExtPart::OpAmp | ExtPart::Timer555 | ExtPart::RgbLed | ExtPart::Relay | ExtPart::Motor => {}
    }
    e.validate()
}

/// Time step for an MCP time simulation.
fn mcp_step(bb: &Breadboard) -> f64 {
    let caps = bb.parts.iter().any(|p| matches!(p.kind, PartKind::Capacitor { .. }));
    let ext = bb.parts.iter().filter_map(|p| match &p.kind {
        PartKind::Ext(e) => super::bb_sim::time_scale(e),
        _ => None,
    });
    let m = ext.fold(if caps { 1e-3 } else { f64::INFINITY }, f64::min);
    if m.is_finite() {
        m.clamp(1e-7, 1e-3)
    } else {
        1e-3
    }
}

fn measure_json(m: &super::bb_sim::Measure) -> Value {
    json!({ "vpp": r(m.vpp()), "min": r(m.min), "max": r(m.max), "mean": r(m.mean), "rms": r(m.rms), "freq_hz": m.freq.map(r), "duty": m.duty.map(r) })
}

fn find_id(bb: &Breadboard, v: &Value) -> Result<u64, String> {
    if let Some(id) = v.as_u64() {
        return Ok(id);
    }
    let s = v.as_str().ok_or("part: label or id expected")?.trim();
    if let Some(p) = bb.part_by_label(s) {
        return Ok(p.id);
    }
    if let Ok(id) = s.trim_start_matches("Draht").trim_start_matches("wire").trim().parse::<u64>() {
        return Ok(id);
    }
    Err(format!("no part {s} on the breadboard"))
}

fn r(x: f64) -> f64 {
    if x.is_finite() {
        (x * 1e6).round() / 1e6
    } else {
        x
    }
}

pub fn part_json(p: &Part) -> Value {
    let pins: Map<String, Value> = p.kind.pin_names().iter().zip(&p.pins).map(|(n, h)| (n.clone(), json!(h.name()))).collect();
    let mut v = json!({ "id": p.id, "label": p.label, "name": p.kind.name(), "pins": pins });
    if p.broken {
        v["broken"] = json!(true);
    }
    v
}

pub fn info(bb: &Breadboard) -> Value {
    json!({
        "size": if bb.size == BoardSize::Full { "full (830 contacts)" } else { "half (400 contacts)" },
        "split_rails": bb.split_rails,
        "parts": bb.parts.iter().map(part_json).collect::<Vec<_>>(),
        "wires": bb.wires.iter().map(|w| json!({ "id": w.id, "from": w.a.name(), "to": w.b.name(), "color": w.color.name() })).collect::<Vec<_>>(),
    })
}

/// Runs a breadboard tool. `undo` holds earlier states for `breadboard_undo`.
pub fn call(bb: &mut Breadboard, undo: &mut Vec<Breadboard>, name: &str, a: &Map<String, Value>) -> Result<Value, String> {
    let before = bb.clone();
    let out = match name {
        "breadboard_new" => {
            let size = if a.get("size").and_then(Value::as_str) == Some("half") { BoardSize::Half } else { BoardSize::Full };
            *bb = match a.get("example") {
                Some(Value::Bool(true)) => example(),
                Some(Value::String(k)) => super::bb_examples::by_key(k).ok_or_else(|| {
                    let keys: Vec<&str> = super::bb_examples::examples().iter().map(|e| e.key).collect();
                    format!("unknown example {k} (one of {})", keys.join(", "))
                })?,
                _ => Breadboard::new(size),
            };
            bb.split_rails = a.get("split_rails").and_then(Value::as_bool).unwrap_or(false);
            info(bb)
        }
        "breadboard_add_part" => {
            let kind = kind_of(a)?;
            let pins = match holes(a.get("pins"))? {
                Some(p) => p,
                None => {
                    let at = hole(a.get("at").ok_or("give pins or at")?, "at")?;
                    let rot = a.get("rotation").and_then(Value::as_u64).unwrap_or(0) as u8;
                    bb.footprint(&kind, at, rot)?
                }
            };
            let id = bb.add_part(kind, pins)?;
            part_json(bb.part(id).unwrap())
        }
        "breadboard_add_wire" => {
            let from = hole(a.get("from").ok_or("from missing")?, "from")?;
            let to = hole(a.get("to").ok_or("to missing")?, "to")?;
            let color = match a.get("color").and_then(Value::as_str) {
                Some(c) => WireColor::parse(c).ok_or(format!("unknown wire colour {c}"))?,
                None => WireColor::Red,
            };
            let id = bb.add_wire(from, to, color)?;
            json!({ "id": id, "from": from.name(), "to": to.name(), "color": color.name() })
        }
        "breadboard_edit_part" => {
            let id = find_id(bb, a.get("part").ok_or("part missing")?)?;
            if let Some(pins) = holes(a.get("pins"))? {
                bb.move_part(id, pins)?;
            }
            let p = bb.part_mut(id).ok_or("no such part")?;
            let num = |k: &str| a.get(k).and_then(Value::as_f64);
            let flag = |k: &str| a.get(k).and_then(Value::as_bool);
            match &mut p.kind {
                PartKind::Resistor { ohms: o, .. } => {
                    if let Some(v) = a.get("value") {
                        *o = ohms(v)?;
                    }
                }
                PartKind::Led { color } => {
                    if let Some(c) = a.get("color").and_then(Value::as_str) {
                        *color = led_color(c)?;
                    }
                }
                PartKind::Capacitor { farads: f, volts, .. } => {
                    if let Some(v) = a.get("value") {
                        *f = farads(v)?;
                    }
                    if let Some(v) = num("volts") {
                        *volts = v;
                    }
                }
                PartKind::Switch { on } => {
                    if let Some(v) = flag("on") {
                        *on = v;
                    }
                }
                PartKind::Potentiometer { ohms: o, pos } => {
                    if let Some(v) = a.get("value") {
                        *o = ohms(v)?;
                    }
                    if let Some(v) = num("position") {
                        *pos = v.clamp(0.0, 1.0);
                    }
                }
                PartKind::LabSupply { volts, amps, on } => {
                    if let Some(v) = num("volts") {
                        *volts = v.clamp(0.0, 30.0);
                    }
                    if let Some(v) = num("amps") {
                        *amps = v.clamp(0.001, 5.0);
                    }
                    if let Some(v) = flag("on") {
                        *on = v;
                    }
                }
                PartKind::Multimeter { mode } => {
                    if let Some(m) = a.get("mode").and_then(Value::as_str) {
                        *mode = meter(m)?;
                    }
                }
                PartKind::Board { usb, programs: pr, .. } => {
                    if let Some(v) = flag("usb") {
                        *usb = v;
                    }
                    if let Some(v) = a.get("programs") {
                        *pr = programs(v)?;
                    }
                }
                PartKind::Ext(e) => edit_ext(e, a)?,
                _ => {}
            }
            part_json(bb.part(id).unwrap())
        }
        "breadboard_repair" => {
            let which = a.get("part").ok_or("part missing")?;
            let ids: Vec<u64> = if which.as_str().is_some_and(|s| s.eq_ignore_ascii_case("all")) { bb.broken_parts().iter().map(|p| p.id).collect() } else { vec![find_id(bb, which)?] };
            let mut done = vec![];
            for id in ids {
                if bb.repair(id) {
                    done.push(bb.part(id).map(|p| p.label.clone()).unwrap_or_default());
                }
            }
            json!({ "replaced": done })
        }
        "breadboard_scope" => {
            let mut stim = Stimulus::default();
            if let Some(Value::Array(list)) = a.get("pressed") {
                for x in list {
                    stim.pressed.insert(find_id(bb, x)?);
                }
            }
            let slowest = bb.parts.iter().filter_map(|p| match &p.kind {
                PartKind::Ext(ExtPart::Scope { scope }) => Some(scope.time_div * 10.0),
                _ => None,
            });
            let screen = slowest.fold(0.0, f64::max);
            if screen == 0.0 {
                return Err("No oscilloscope on the breadboard – add one with breadboard_add_part kind=oscilloscope.".into());
            }
            let secs = a.get("seconds").and_then(Value::as_f64).unwrap_or(screen.max(0.02)).clamp(1e-6, 30.0);
            let h = a.get("step").and_then(Value::as_f64).unwrap_or_else(|| mcp_step(bb)).clamp(1e-8, 1e-2);
            if secs / h > 2.0e6 {
                return Err(format!("{secs} s in steps of {h} s are too many steps – shorten seconds or enlarge step."));
            }
            let mut st = SimState::default();
            let sol = advance(bb, &stim, &mut st, secs, h);
            let with_samples = a.get("samples").and_then(Value::as_bool).unwrap_or(true);
            let mut scopes = vec![];
            for p in &bb.parts {
                let PartKind::Ext(ExtPart::Scope { scope }) = &p.kind else { continue };
                let Some(tr) = st.traces.get(&p.id) else { continue };
                let span = scope.time_div * 10.0;
                let t1 = tr.t.last().copied().unwrap_or(0.0);
                let mut o = json!({ "label": p.label, "time_div": scope.time_div, "window": [r(t1 - span), r(t1)] });
                for ch in 0..2 {
                    if let Some(m) = tr.measure(ch, t1 - span, t1) {
                        o[format!("ch{}", ch + 1)] = measure_json(&m);
                    }
                }
                if with_samples {
                    let rg = tr.range(t1 - span, t1);
                    let n = rg.len().max(1);
                    let stride = n.div_ceil(200).max(1);
                    let pts: Vec<Value> = rg.clone().step_by(stride).map(|k| json!([r(tr.t[k]), r(tr.ch[0][k]), r(tr.ch[1][k])])).collect();
                    o["samples"] = json!(pts);
                }
                scopes.push(o);
            }
            return Ok(json!({ "seconds": r(secs), "step": h, "scopes": scopes, "warnings": sol.warnings, "events": st.ext.events.iter().map(|(t, e)| json!({ "t": r(*t), "event": e })).collect::<Vec<_>>() }));
        }
        "breadboard_remove" => {
            let id = find_id(bb, a.get("part").ok_or("part missing")?)?;
            if !bb.remove(id) {
                return Err(format!("nothing with id {id} on the breadboard"));
            }
            json!({ "removed": id })
        }
        "breadboard_undo" => {
            let prev = undo.pop().ok_or("Nothing to undo.")?;
            *bb = prev;
            return Ok(json!({ "undone": true, "breadboard": info(bb) }));
        }
        "breadboard_info" => {
            let mut v = info(bb);
            if let Some(Value::Array(list)) = a.get("connected") {
                let hs: Vec<Hole> = list.iter().map(|x| hole(x, "connected")).collect::<Result<_, _>>()?;
                let groups: Vec<Vec<String>> = {
                    let mut g: Vec<Vec<Hole>> = vec![];
                    for h in hs {
                        match g.iter_mut().find(|grp| bb.strip(grp[0]) == bb.strip(h) || bb.connected(grp[0], h)) {
                            Some(grp) => grp.push(h),
                            None => g.push(vec![h]),
                        }
                    }
                    g.into_iter().map(|grp| grp.into_iter().map(|h| h.name()).collect()).collect()
                };
                v["connected_groups"] = json!(groups);
            }
            return Ok(v);
        }
        "breadboard_simulate" => {
            let mut stim = Stimulus::default();
            if let Some(Value::Array(list)) = a.get("pressed") {
                for x in list {
                    stim.pressed.insert(find_id(bb, x)?);
                }
            }
            stim.time = a.get("time").and_then(Value::as_f64).unwrap_or(0.0);
            let mut events = vec![];
            let sol = match a.get("seconds").and_then(Value::as_f64) {
                Some(s) if s > 0.0 => {
                    let mut st = SimState::default();
                    let h = mcp_step(bb);
                    let s = s.min(60.0).min(h * 2.0e6);
                    let sol = advance(bb, &stim, &mut st, s, h);
                    events = st.ext.events.iter().map(|(t, e)| json!({ "t": r(*t), "event": e })).collect();
                    sol
                }
                _ => simulate(bb, &stim),
            };
            let persist = a.get("persist_damage").and_then(Value::as_bool).unwrap_or(true);
            let parts: Vec<Value> = bb
                .parts
                .iter()
                .map(|p| {
                    let s = sol.part(p.id).cloned().unwrap_or_default();
                    let mut v = json!({ "label": p.label, "name": p.kind.name(), "volts": r(s.volts), "mA": r(s.ma), "mW": r(s.mw), "status": s.status });
                    if matches!(p.kind, PartKind::Led { .. } | PartKind::Ext(ExtPart::Buzzer { .. })) {
                        v["brightness"] = json!(r(s.glow as f64));
                    }
                    if let Some(d) = &s.reading {
                        v["display"] = json!(d);
                    }
                    if !s.lamps.is_empty() {
                        v["lamps_lit"] = json!(s.lamps.iter().map(|l| l.0.clone()).collect::<Vec<_>>());
                    }
                    if s.damaged {
                        v["damaged"] = json!(true);
                    }
                    if p.broken {
                        v["broken"] = json!(true);
                    }
                    v
                })
                .collect();
            let mut out = json!({ "converged": sol.converged, "parts": parts, "warnings": sol.warnings });
            if !events.is_empty() {
                out["events"] = json!(events);
            }
            if persist {
                let broken = bb.apply_damage(&sol);
                if !broken.is_empty() {
                    out["destroyed"] = json!(broken);
                    undo.push(before);
                }
            }
            if let Some(p) = a.get("probe") {
                let red = hole(p.get("red").ok_or("probe.red missing")?, "probe.red")?;
                let v = match p.get("black") {
                    Some(b) => sol.between(red, hole(b, "probe.black")?),
                    None => sol.voltage(red),
                };
                out["probe_volts"] = v.map_or(json!("open"), |x| json!(r(x)));
            }
            return Ok(out);
        }
        "breadboard_save" => {
            let path = a.get("path").and_then(Value::as_str).ok_or("path missing")?;
            std::fs::write(path, bb.to_json()).map_err(|e| format!("{path}: {e}"))?;
            return Ok(json!({ "saved": path }));
        }
        "breadboard_open" => {
            let path = a.get("path").and_then(Value::as_str).ok_or("path missing")?;
            let s = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
            *bb = Breadboard::from_json(&s)?;
            info(bb)
        }
        _ => return Err(format!("unknown breadboard tool {name}")),
    };
    if *bb != before {
        undo.push(before);
        if undo.len() > 100 {
            undo.remove(0);
        }
    }
    Ok(out)
}
