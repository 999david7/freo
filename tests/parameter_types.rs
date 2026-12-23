//! Parametertypen (Reelle Zahl, Ganzzahl, Zeichenkette, Ja/Nein), Textausdrücke und
//! -funktionen in Beziehungen, Auswertung in Abhängigkeitsreihenfolge, Zykluserkennung.

use freo::model::expr::{eval_value, identifiers, Strs, Val, Vars};
use freo::model::features::*;
use freo::model::regen;

fn p(name: &str, expr: &str, kind: ParamType) -> Parameter {
    Parameter { kind, ..Parameter::new(name, expr) }
}

fn model(params: Vec<Parameter>, rel: &str) -> ModelData {
    let mut m = ModelData::new_part("P");
    m.parameters = params;
    m.relations = rel.into();
    m
}

#[test]
fn string_expressions_and_functions() {
    let v = Vars::from([("N".to_string(), 7.0)]);
    let s = Strs::from([("MAT".to_string(), "Stahl".to_string())]);
    let e = |t: &str| eval_value(t, &v, &s).unwrap_or_else(|x| panic!("{t}: {x}"));
    assert_eq!(e("\"S235 \" + MAT"), Val::Str("S235 Stahl".into()));
    assert_eq!(e("MAT == \"Stahl\""), Val::Num(1.0));
    assert_eq!(e("MAT != \"Alu\" & N > 5"), Val::Num(1.0));
    assert_eq!(e("\"M\" + itos(N)"), Val::Str("M7".into()));
    assert_eq!(e("rtos(2.50)"), Val::Str("2.5".into()));
    assert_eq!(e("string_length(MAT)"), Val::Num(5.0));
    assert_eq!(e("search(MAT, \"ah\")"), Val::Num(3.0));
    assert_eq!(e("search(MAT, \"x\")"), Val::Num(0.0));
    assert_eq!(e("extract(MAT, 2, 3)"), Val::Str("tah".into()));
    assert_eq!(e("upper(MAT)"), Val::Str("STAHL".into()));
    assert_eq!(e("YES + NO"), Val::Num(1.0));
    assert!(eval_value("MAT + 1", &v, &s).unwrap_err().contains("itos"));
    assert!(eval_value("MAT == 1", &v, &s).is_err());
    assert!(eval_value("MAT * 2", &v, &s).is_err());
    assert!(freo::model::expr::eval("MAT", &v).is_err(), "numeric contexts refuse strings");
    assert_eq!(identifiers("A + sin(B) * \"C\" + pi + 2e3 + yes"), vec!["A", "B"]);
}

#[test]
fn typed_parameters() {
    let m = model(
        vec![
            p("BENENNUNG", "Halter", ParamType::String),
            p("ALT", "\"Altdatei\"", ParamType::Real),
            p("ANZAHL", "4", ParamType::Integer),
            p("BOHREN", "JA", ParamType::YesNo),
            p("GEWICHTET", "0.0", ParamType::YesNo),
            p("L", "ANZAHL * 12.5", ParamType::Real),
        ],
        "",
    );
    let e = m.evaluate_all();
    assert!(e.errors.is_empty(), "{:?}", e.errors);
    assert_eq!(e.strings["BENENNUNG"], "Halter");
    assert_eq!(e.strings["ALT"], "Altdatei", "quoted text in an older Real parameter is a string");
    assert_eq!((e.vars["ANZAHL"], e.vars["BOHREN"], e.vars["GEWICHTET"], e.vars["L"]), (4.0, 1.0, 0.0, 50.0));

    let bad = model(vec![p("N", "2.5", ParamType::Integer), p("S", "\"a\" + 1", ParamType::String)], "");
    let errs = bad.evaluate_all().errors;
    assert!(errs.iter().any(|x| x.starts_with("N:") && x.contains("Ganzzahl")), "{errs:?}");
    assert!(errs.iter().any(|x| x.starts_with("S:")), "{errs:?}");
}

#[test]
fn relations_with_strings_and_types() {
    let m = model(
        vec![p("MAT", "Stahl", ParamType::String), p("N", "3", ParamType::Integer), p("T", "2", ParamType::Real), p("TEXT", "", ParamType::String)],
        "IF MAT == \"Stahl\"\n T = 1.5\nELSE\n T = 3\nENDIF\nTEXT = MAT + \" \" + rtos(T) + \" mm\"\nN = 5",
    );
    let e = m.evaluate_all();
    assert!(e.errors.is_empty(), "{:?}", e.errors);
    assert_eq!(e.vars["T"], 1.5);
    assert_eq!(e.strings["TEXT"], "Stahl 1.5 mm");
    assert_eq!(e.vars["N"], 5.0);
    // a relation must respect the declared type
    let bad = model(vec![p("N", "3", ParamType::Integer), p("S", "x", ParamType::String)], "N = 2.5\nS = 4");
    let errs = bad.evaluate_all().errors;
    assert_eq!(errs.len(), 2, "{errs:?}");
    // strings reach the regeneration result
    let r = regen::run(&m);
    assert_eq!(r.strings["TEXT"], "Stahl 1.5 mm");
    assert!(r.param_errors.is_empty());
}

#[test]
fn parameters_in_any_order_and_cycles() {
    let m = model(vec![p("A", "B * 2", ParamType::Real), p("B", "C + 1", ParamType::Real), p("C", "4", ParamType::Real)], "");
    let e = m.evaluate_all();
    assert!(e.errors.is_empty(), "{:?}", e.errors);
    assert_eq!((e.vars["A"], e.vars["B"]), (10.0, 5.0));

    let cyc = model(vec![p("A", "B + 1", ParamType::Real), p("B", "A + 1", ParamType::Real), p("D", "A * 2", ParamType::Real), p("E", "7", ParamType::Real)], "");
    let e = cyc.evaluate_all();
    assert!(e.errors.iter().any(|x| x.contains("Zyklische") && x.contains("A → B → A")), "{:?}", e.errors);
    assert!(e.errors.iter().any(|x| x.starts_with("D:")), "{:?}", e.errors);
    assert_eq!(e.vars["E"], 7.0, "independent parameters still work");
    let selfref = model(vec![p("X", "X + 1", ParamType::Real)], "");
    assert!(selfref.evaluate_all().errors.iter().any(|x| x.contains("X → X")));
}

#[test]
fn types_save_and_old_files_load() {
    let old: Parameter = serde_json::from_str(r#"{"name":"W","expr":"10","note":""}"#).unwrap();
    assert_eq!(old.kind, ParamType::Real);
    assert!(serde_json::to_string(&old).unwrap().find("kind").is_none(), "Real is not written");
    let m = model(vec![p("S", "abc", ParamType::String), p("Y", "NO", ParamType::YesNo)], "");
    let back: ModelData = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
    assert_eq!(back, m);
}

#[test]
fn mcp_parameter_types() {
    let mut s = freo::mcp::Session::new();
    let call = |s: &mut freo::mcp::Session, n: &str, a: serde_json::Value| s.call(n, a.as_object().unwrap()).map(|_| ()).map_err(|e| format!("{n}: {e}"));
    call(&mut s, "new_part", serde_json::json!({ "name": "P" })).unwrap();
    call(&mut s, "set_parameters", serde_json::json!({ "parameters": { "MAT": "Messing", "N": 4, "OK": true }, "types": { "MAT": "string", "N": "integer", "OK": "yes_no" } })).unwrap();
    assert_eq!(s.result().strings["MAT"], "Messing");
    assert_eq!(s.result().vars["OK"], 1.0);
    let e = call(&mut s, "set_parameters", serde_json::json!({ "parameters": { "A": "B + 1", "B": "A + 1" } })).unwrap_err();
    assert!(e.contains("Zyklische"), "{e}");
    assert!(s.data().parameters.iter().all(|p| p.name != "A"), "rolled back");
}
