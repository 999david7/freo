//! Einheiten an Parametern (mmNs-Modelleinheiten, Grad), Einheitenprüfung in Formeln und
//! Beziehungen, &NAME in Zeichnungsnotizen. Referenzwerte: exakte Umrechnungsfaktoren
//! (1 in = 25,4 mm per Definition, 1 rad = 180/π °).

use freo::eng::units::to_model;
use freo::model::drawing::{expand_note, NoteValues};
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::Sketch;

fn p(name: &str, expr: &str, unit: &str) -> Parameter {
    Parameter { unit: unit.into(), ..Parameter::new(name, expr) }
}

fn model(params: Vec<Parameter>, rel: &str) -> ModelData {
    let mut m = ModelData::new_part("U");
    m.parameters = params;
    m.relations = rel.into();
    m
}

#[test]
fn factors_to_model_units() {
    assert_eq!(to_model("in").unwrap().0, 25.4);
    assert_eq!(to_model("m").unwrap().0, 1000.0);
    assert_eq!(to_model("mm").unwrap().0, 1.0);
    assert!((to_model("rad").unwrap().0 - 180.0 / std::f64::consts::PI).abs() < 1e-12);
    assert_eq!(to_model("deg").unwrap().0, 1.0);
    assert_eq!(to_model("kg").unwrap().0, 1e-3); // mass in tonnes
    assert_eq!(to_model("N").unwrap().0, 1.0);
    assert!((to_model("MPa").unwrap().0 - 1.0).abs() < 1e-12);
    assert!(to_model("furlong").is_err());
}

#[test]
fn values_in_their_unit_drive_the_model() {
    // depth 2 in = 50.8 mm
    let mut m = model(vec![p("L", "2", "in")], "");
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(FRONT_ID));
    e.sketch = Sketch::rect(10.0, 10.0, 0.0, 0.0);
    e.depth = Dim("L".into());
    m.features.push(Feature { id: 10, name: "E".into(), suppressed: false, hidden: false, kind: FeatureKind::Extrude(e) });
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(r.vars["L"], 50.8);
    assert!((r.topo.bbox.max.z - r.topo.bbox.min.z - 50.8).abs() < 1e-9);
    // a formula of parameters with units is already in model units: not converted again
    let ev = model(vec![p("L", "2", "in"), p("M", "L * 2", "mm"), p("A", "0.5", "rad")], "").evaluate_all();
    assert!(ev.errors.is_empty(), "{:?}", ev.errors);
    assert_eq!(ev.vars["M"], 101.6);
    assert!((ev.vars["A"] - 90.0 / std::f64::consts::PI).abs() < 1e-12);
}

#[test]
fn unit_check() {
    let errs = |ps: Vec<Parameter>, rel: &str| model(ps, rel).evaluate_all().errors;
    let base = || vec![p("L", "20", "mm"), p("ANG", "30", "deg"), p("AR", "400", "mm^2"), p("K", "3", "")];
    // relations
    assert!(errs(base(), "L = 2 * L + K").is_empty());
    assert!(errs(base(), "L = sqrt(AR)").is_empty());
    assert!(errs(base(), "K = sin(ANG) * 2").is_empty());
    assert!(errs(base(), "L = ANG").iter().any(|e| e.contains("Länge") && e.contains("Winkel")), "{:?}", errs(base(), "L = ANG"));
    assert!(errs(base(), "K = L + ANG").iter().any(|e| e.contains("passen nicht")));
    assert!(errs(base(), "K = sin(L)").iter().any(|e| e.contains("Winkel")));
    assert!(errs(base(), "IF L > ANG\nK = 1\nENDIF").iter().any(|e| e.contains("passen nicht")));
    // a parameter's own formula
    let mut ps = base();
    ps.push(p("B", "L + 1", ""));
    assert!(errs(ps, "").iter().any(|e| e.starts_with("B:") && e.contains("passende Einheit")));
    let mut ps = base();
    ps.push(p("C", "ANG * 2", "mm"));
    assert!(errs(ps, "").iter().any(|e| e.starts_with("C:") && e.contains("Winkel")));
    // units only on real parameters, and known ones
    let mut ps = base();
    ps.push(Parameter { kind: ParamType::Integer, ..p("N", "4", "mm") });
    ps.push(p("Q", "1", "parsec"));
    let e = errs(ps, "");
    assert!(e.iter().any(|x| x.starts_with("N:")) && e.iter().any(|x| x.starts_with("Q:")), "{e:?}");
}

#[test]
fn notes_show_parameters() {
    let ev = model(vec![p("L", "2", "in"), p("D", "12.5", ""), Parameter { kind: ParamType::String, ..p("WERK", "Stahl", "") }], "").evaluate_all();
    let uf = [("L".to_string(), 25.4)].into_iter().collect();
    let nv = NoteValues { vars: &ev.vars, strs: &ev.strings, unit_factor: uf, decimals: 2, system: vec![("model_name", "HALTER".into()), ("scale", "1:2".into())] };
    assert_eq!(expand_note("Länge &L in, Ø &d, &Werk", &nv), "Länge 2 in, Ø 12.5, Stahl");
    assert_eq!(expand_note("&MODEL_NAME M &scale", &nv), "HALTER M 1:2");
    assert_eq!(expand_note("A \\&B und &UNBEKANNT & Co", &nv), "A &B und &UNBEKANNT & Co");
}

#[test]
fn saving_and_mcp() {
    assert!(!serde_json::to_string(&Parameter::new("A", "1")).unwrap().contains("unit"));
    let back: Parameter = serde_json::from_str(&serde_json::to_string(&p("A", "1", "in")).unwrap()).unwrap();
    assert_eq!(back.unit, "in");
    let mut s = freo::mcp::Session::new();
    let mut call = |n: &str, a: serde_json::Value| s.call(n, a.as_object().unwrap()).map(|o| o.value).map_err(|e| format!("{n}: {e}"));
    call("new_part", serde_json::json!({ "name": "U" })).unwrap();
    call("set_parameters", serde_json::json!({ "parameters": { "L": 2, "ANG": 30 }, "units": { "L": "in", "ANG": "deg" } })).unwrap();
    call("add_extrude", serde_json::json!({ "plane": "FRONT", "shapes": [{ "type": "rect", "width": 10, "height": 10 }], "depth": "L" })).unwrap();
    let v = call("mass_properties", serde_json::json!({})).unwrap()["volume_mm3"].as_f64().unwrap();
    assert!((v - 5080.0).abs() < 1e-3, "{v}");
    // a unit mismatch is refused
    let e = call("set_relations", serde_json::json!({ "relations": "L = ANG" }));
    let e2 = call("set_parameters", serde_json::json!({ "parameters": { "X": "L + ANG" } }));
    assert!(e2.is_err(), "{e2:?}");
    let _ = e;
    assert!(call("set_parameters", serde_json::json!({ "parameters": { "Y": 1 }, "units": { "Y": "furlong" } })).is_err());
}
