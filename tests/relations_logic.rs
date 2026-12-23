//! Beziehungen: Vergleiche, logische Verknüpfungen, IF … ELSE … ENDIF (geschachtelt), neue
//! Funktionen; Fehlermeldungen für unpaarige Blöcke; ein Maß, das über IF umschaltet, steuert
//! die Geometrie.

use freo::model::expr::{eval, Vars};
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::Sketch;

fn vars(pairs: &[(&str, f64)]) -> Vars {
    pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect()
}

#[test]
fn comparisons_and_logic() {
    let v = vars(&[("W", 10.0), ("H", 4.0)]);
    for (e, want) in [
        ("W == 10", 1.0),
        ("W != 10", 0.0),
        ("W <> 9", 1.0),
        ("W ~= 9", 1.0),
        ("H < W", 1.0),
        ("H >= W", 0.0),
        ("W <= 10", 1.0),
        ("W > 2 * H", 1.0),
        ("W > 2 & H > 5", 0.0),
        ("W > 2 | H > 5", 1.0),
        ("!(H > 5)", 1.0),
        ("~(H < 5)", 0.0),
        ("(W > H) * 7", 7.0),
        ("max(W == 10, 0)", 1.0),
        ("-2^2", -4.0),
        ("mod(17, 5)", 2.0),
        ("mod(-7, 3)", -1.0),
        ("ceil(1.231, 2)", 1.24),
        ("floor(1.239, 2)", 1.23),
        ("round(2.345, 1)", 2.3),
        ("sinh(0) + cosh(0) + tanh(0)", 1.0),
    ] {
        let got = eval(e, &v).unwrap_or_else(|x| panic!("{e}: {x}"));
        assert!((got - want).abs() < 1e-12, "{e} = {got}, expected {want}");
    }
    assert!(eval("W = 10", &v).unwrap_err().contains("=="));
    assert!(eval("1 < 2 < 3", &v).unwrap_err().contains("verketten"));
    assert!(eval("mod(1, 0)", &v).is_err());
}

fn model(relations: &str, params: &[(&str, &str)]) -> ModelData {
    let mut m = ModelData::new_part("R");
    m.parameters = params.iter().map(|(n, e)| Parameter { name: n.to_string(), expr: e.to_string(), note: String::new(), kind: Default::default(), unit: String::new() }).collect();
    m.relations = relations.to_string();
    m
}

#[test]
fn if_else_endif_blocks() {
    let rel = "
/* wall thickness follows the size
IF L > 100
  T = 4
  IF L > 200
    T = 6
  ENDIF
ELSE
  T = 2
ENDIF
D = T * 2
";
    for (l, t) in [("50", 2.0), ("150", 4.0), ("250", 6.0)] {
        let (v, e) = model(rel, &[("L", l)]).evaluate_parameters();
        assert!(e.is_empty(), "{e:?}");
        assert_eq!(v["T"], t, "L = {l}");
        assert_eq!(v["D"], t * 2.0);
    }
    // an untaken branch is not evaluated: its errors do not count
    let (v, e) = model("IF 0\n X = UNKNOWN\nELSE\n X = 1\nENDIF", &[]).evaluate_parameters();
    assert!(e.is_empty() && v["X"] == 1.0, "{e:?}");
    // a parameter whose name starts with IF / ELSE is an ordinary assignment
    let (v, e) = model("IFX = 3\nELSEWHERE = IFX + 1", &[]).evaluate_parameters();
    assert!(e.is_empty() && v["ELSEWHERE"] == 4.0, "{e:?}");
    // an assignment with a comparison on the right
    let (v, e) = model("BIG = 5 >= 3", &[]).evaluate_parameters();
    assert!(e.is_empty() && v["BIG"] == 1.0, "{e:?}");
}

#[test]
fn unbalanced_blocks_are_reported() {
    let (_, e) = model("IF 1\nA = 1", &[]).evaluate_parameters();
    assert!(e.iter().any(|x| x.contains("ohne ENDIF")), "{e:?}");
    let (_, e) = model("ELSE\nENDIF", &[]).evaluate_parameters();
    assert!(e.iter().any(|x| x.contains("ELSE ohne IF")) && e.iter().any(|x| x.contains("ENDIF ohne IF")), "{e:?}");
    let (_, e) = model("IF A ==\nENDIF", &[]).evaluate_parameters();
    assert!(e.iter().any(|x| x.contains("Beziehungszeile 1")), "{e:?}");
}

#[test]
fn a_relation_switches_the_geometry() {
    // a block whose depth is 10 below width 50, else 30
    let mut m = model("IF W < 50\n DEPTH = 10\nELSE\n DEPTH = 30\nENDIF", &[("W", "40")]);
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(FRONT_ID));
    e.sketch = Sketch::rect(20.0, 20.0, 0.0, 0.0);
    e.depth = Dim("DEPTH".into());
    m.features.push(Feature { id: 10, name: "BLOCK".into(), suppressed: false, hidden: false, kind: FeatureKind::Extrude(e) });
    let zmax = |m: &ModelData| {
        let r = regen::run(m);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        r.polys.iter().flat_map(|p| p.v.iter().map(|x| x.p.z)).fold(f64::MIN, f64::max)
    };
    assert!((zmax(&m) - 10.0).abs() < 1e-9);
    m.parameters[0].expr = "60".into();
    assert!((zmax(&m) - 30.0).abs() < 1e-9);
    let back: ModelData = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
    assert!((zmax(&back) - 30.0).abs() < 1e-9);
}
