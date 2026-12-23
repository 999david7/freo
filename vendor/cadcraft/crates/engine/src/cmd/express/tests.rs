use cadcraft_doc::{EntityKind, Handle};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use super::{format_date, keyword, wild};
use crate::Session;

fn h(r: &Value) -> String {
    r["handle"].as_str().or_else(|| r["handles"][0].as_str()).unwrap().to_string()
}

fn kind(s: &Session, h: &str) -> EntityKind {
    s.doc().unwrap().entity(Handle::parse_hex(h).unwrap()).unwrap().kind.clone()
}

fn text(s: &mut Session, at: [f64; 2], t: &str) -> String {
    h(&s.execute("text", &json!({"at": at, "text": t, "height": 2.5})).unwrap())
}

fn value(s: &Session, h: &str) -> String {
    match kind(s, h) {
        EntityKind::Text(t) => t.value,
        EntityKind::MText(m) => m.contents,
        k => panic!("not text: {k:?}"),
    }
}

fn count(s: &Session, f: impl Fn(&EntityKind) -> bool) -> usize {
    s.doc().unwrap().model.iter().filter(|e| f(&e.kind)).count()
}

fn bounds(s: &Session, h: &str) -> cadcraft_geom::Bounds2 {
    let d = s.doc().unwrap();
    super::bounds_of(d, &kind(s, h))
}

#[test]
fn helpers() {
    assert!(wild("ab*", "ABC"));
    assert!(wild("a?c", "abc"));
    assert!(wild("*", ""));
    assert!(!wild("a*d", "abc"));
    assert!(wild("L#", "l7"));
    assert_eq!(format_date("dd.MM.yyyy HH:mm", (2026, 3, 7, 9, 5, 0)), "07.03.2026 09:05");
    assert_eq!(format_date("d/M/yy", (2026, 3, 7, 9, 5, 0)), "7/3/26");
    assert_eq!(super::civil_from_days(0), (1970, 1, 1));
    assert_eq!(super::civil_from_days(20_000), (2024, 10, 4));
    assert_eq!(keyword(&["Sentence", "Lower", "Upper", "Title", "tOggle"], "o"), Some("tOggle"));
    assert_eq!(keyword(&["Sentence", "Lower", "Upper", "Title", "tOggle"], "ti"), Some("Title"));
}

#[test]
fn tcase_changes_text_but_not_codes() {
    let mut s = Session::new();
    let a = text(&mut s, [0.0, 0.0], "hello world. again %%c10");
    let m = h(&s.execute("mtext", &json!({"at": [0, 10], "text": "{\\fArial;mixed} case"})).unwrap());
    s.execute("tcase", &json!({"handles": [a, m], "case": "upper"})).unwrap();
    assert_eq!(value(&s, &a), "HELLO WORLD. AGAIN %%c10");
    assert!(value(&s, &m).contains("\\fArial;MIXED} CASE"), "{}", value(&s, &m));
    s.execute("tcase", &json!({"handles": [a], "case": "sentence"})).unwrap();
    assert_eq!(value(&s, &a), "Hello world. Again %%c10");
    s.execute("tcase", &json!({"handles": [a], "case": "title"})).unwrap();
    assert_eq!(value(&s, &a), "Hello World. Again %%c10");
    s.execute("tcase", &json!({"handles": [a], "case": "toggle"})).unwrap();
    assert_eq!(value(&s, &a), "hELLO wORLD. aGAIN %%c10");
}

#[test]
fn tcount_numbers_top_to_bottom() {
    let mut s = Session::new();
    let low = text(&mut s, [0.0, 0.0], "Pos");
    let high = text(&mut s, [0.0, 20.0], "Pos");
    s.execute("tcount", &json!({"handles": [low, high], "start": 10, "step": 5, "mode": "prefix"})).unwrap();
    assert_eq!(value(&s, &high), "10 Pos");
    assert_eq!(value(&s, &low), "15 Pos");
    s.execute("tcount", &json!({"handles": [low, high], "mode": "overwrite", "sort": "select"})).unwrap();
    assert_eq!(value(&s, &low), "1");
}

#[test]
fn torient_and_scaletext() {
    let mut s = Session::new();
    let t = h(&s.execute("text", &json!({"at": [0, 0], "text": "upside", "height": 2.5, "rotation": 180})).unwrap());
    let before = bounds(&s, &t).center();
    s.execute("torient", &json!({"handles": [t]})).unwrap();
    let EntityKind::Text(x) = kind(&s, &t) else { panic!() };
    assert!(x.rotation.abs() < 1e-9, "{}", x.rotation);
    assert!(bounds(&s, &t).center().near(before, 1e-6));
    s.execute("torient", &json!({"handles": [t], "angle": 90})).unwrap();
    let EntityKind::Text(x) = kind(&s, &t) else { panic!() };
    assert!((x.rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    s.execute("scaletext", &json!({"handles": [t], "height": 5})).unwrap();
    let EntityKind::Text(x) = kind(&s, &t) else { panic!() };
    assert_eq!(x.height, 5.0);
    s.execute("scaletext", &json!({"handles": [t], "factor": 0.5})).unwrap();
    let EntityKind::Text(x) = kind(&s, &t) else { panic!() };
    assert_eq!(x.height, 2.5);
    assert!(s.execute("scaletext", &json!({"handles": [t]})).is_err());
}

#[test]
fn justifytext_keeps_the_text_in_place() {
    let mut s = Session::new();
    let t = h(&s.execute("text", &json!({"at": [5, 5], "text": "Justify me", "height": 2.5, "rotation": 30})).unwrap());
    let m = h(&s.execute("mtext", &json!({"at": [0, 30], "text": "Multi\nline"})).unwrap());
    let (bt, bm) = (bounds(&s, &t), bounds(&s, &m));
    s.execute("justifytext", &json!({"handles": [t, m], "justify": "MC"})).unwrap();
    let EntityKind::Text(x) = kind(&s, &t) else { panic!() };
    assert_eq!((x.halign, x.valign), (cadcraft_doc::HAlign::Center, cadcraft_doc::VAlign::Middle));
    let EntityKind::MText(y) = kind(&s, &m) else { panic!() };
    assert_eq!(y.attach, 5);
    let (at, am) = (bounds(&s, &t), bounds(&s, &m));
    assert!(at.min.near(bt.min, 1e-6) && at.max.near(bt.max, 1e-6), "{bt:?} → {at:?}");
    assert!(am.min.near(bm.min, 1e-6) && am.max.near(bm.max, 1e-6), "{bm:?} → {am:?}");
    assert!(s.execute("justifytext", &json!({"handles": [t], "justify": "nowhere"})).is_err());
}

#[test]
fn textalign_lines_up_left_edges() {
    let mut s = Session::new();
    let a = text(&mut s, [0.0, 20.0], "Reference");
    let b = text(&mut s, [7.0, 10.0], "Other");
    s.execute("textalign", &json!({"handles": [a, b], "align": "left", "spacing": 5})).unwrap();
    let (ba, bb) = (bounds(&s, &a), bounds(&s, &b));
    assert!((ba.min.x - bb.min.x).abs() < 1e-6);
    assert!((bb.min.y - (ba.min.y - 5.0)).abs() < 1e-6);
}

#[test]
fn textmask_and_unmask() {
    let mut s = Session::new();
    let t = text(&mut s, [0.0, 0.0], "Masked");
    let m = h(&s.execute("mtext", &json!({"at": [0, 10], "text": "Masked too"})).unwrap());
    s.execute("textmask", &json!({"handles": [t, m]})).unwrap();
    assert_eq!(count(&s, |k| matches!(k, EntityKind::Wipeout(_))), 1);
    let EntityKind::MText(x) = kind(&s, &m) else { panic!() };
    assert!(x.background.is_some());
    // The wipeout is drawn just before (under) its text.
    let order: Vec<_> = s.doc().unwrap().model.iter().map(|e| (e.handle.hex(), matches!(e.kind, EntityKind::Wipeout(_)))).collect();
    let ti = order.iter().position(|(hh, _)| *hh == t).unwrap();
    assert!(order[ti - 1].1);
    // Masking again replaces the mask; unmasking removes both kinds.
    s.execute("textmask", &json!({"handles": [t]})).unwrap();
    assert_eq!(count(&s, |k| matches!(k, EntityKind::Wipeout(_))), 1);
    s.execute("textunmask", &json!({"handles": [t, m]})).unwrap();
    assert_eq!(count(&s, |k| matches!(k, EntityKind::Wipeout(_))), 0);
    let EntityKind::MText(x) = kind(&s, &m) else { panic!() };
    assert!(x.background.is_none());
}

#[test]
fn tcircle_encloses_text() {
    let mut s = Session::new();
    let t = text(&mut s, [0.0, 0.0], "Enclose");
    let b = bounds(&s, &t);
    let r = s.execute("tcircle", &json!({"handles": [t], "shape": "circle"})).unwrap();
    let EntityKind::Circle(c) = kind(&s, &h(&r)) else { panic!() };
    for p in [b.min, b.max] {
        assert!(c.center.xy().dist(p) < c.radius);
    }
    let r = s.execute("tcircle", &json!({"handles": [t], "shape": "slot"})).unwrap();
    let EntityKind::LwPolyline(p) = kind(&s, &h(&r)) else { panic!() };
    assert!(p.closed && p.vertices.iter().filter(|v| v.bulge == 1.0).count() == 2);
    let r = s.execute("tcircle", &json!({"handles": [t], "shape": "rectangle"})).unwrap();
    assert!(matches!(kind(&s, &h(&r)), EntityKind::LwPolyline(p) if p.vertices.len() == 4));
}

#[test]
fn arctext_places_characters_on_the_arc() {
    let mut s = Session::new();
    let a = h(&s.execute("arc", &json!({"center": [0, 0], "radius": 50, "start": 0, "end": 180})).unwrap());
    let r = s.execute("arctext", &json!({"handle": a, "text": "ABC", "height": 5})).unwrap();
    let hs: Vec<String> = r["handles"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    assert_eq!(hs.len(), 3);
    let pts: Vec<Vec2> = hs
        .iter()
        .map(|hh| match kind(&s, hh) {
            EntityKind::Text(t) => t.justify_point(),
            k => panic!("{k:?}"),
        })
        .collect();
    for p in &pts {
        assert!((p.len() - 50.0).abs() < 1e-6);
    }
    // Outside text reads left to right over the top: A left of B left of C.
    assert!(pts[0].x < pts[1].x && pts[1].x < pts[2].x);
    assert!(s.execute("arctext", &json!({"handle": a, "text": ""})).is_err());
}

#[test]
fn txtexp_turns_text_into_polylines() {
    let mut s = Session::new();
    let t = text(&mut s, [0.0, 0.0], "AB");
    let r = s.execute("txtexp", &json!({"handles": [t]})).unwrap();
    assert!(!r["handles"].as_array().unwrap().is_empty());
    assert_eq!(count(&s, |k| matches!(k, EntityKind::Text(_))), 0);
    assert!(count(&s, |k| matches!(k, EntityKind::LwPolyline(_))) > 0);
}

fn block_with_attribute(s: &mut Session) {
    let c = h(&s.execute("circle", &json!({"center": [0, 0], "radius": 5})).unwrap());
    let a = h(&s.execute("attdef", &json!({"tag": "NR", "default": "0", "at": [0, 0], "height": 2})).unwrap());
    s.execute("block", &json!({"name": "TAG", "base": [0, 0], "handles": [c, a], "keep": "delete"})).unwrap();
}

#[test]
fn attout_attin_gatte_and_bcount() {
    let mut s = Session::new();
    block_with_attribute(&mut s);
    let r1 = h(&s.execute("insert", &json!({"name": "TAG", "at": [0, 0], "attribs": {"NR": "1"}})).unwrap());
    let r2 = h(&s.execute("insert", &json!({"name": "TAG", "at": [20, 0], "attribs": {"NR": "2"}})).unwrap());
    let out = s.execute("attout", &json!({"handles": [r1, r2]})).unwrap();
    let table = out["text"].as_str().unwrap().to_string();
    assert!(table.starts_with("HANDLE\tBLOCKNAME\tNR\r\n"), "{table}");
    assert!(table.contains(&format!("'{r2}\tTAG\t2")));
    let edited = table.replace(&format!("'{r1}\tTAG\t1"), &format!("'{r1}\tTAG\tA-1")).replace(&format!("'{r2}\tTAG\t2"), &format!("'{r2}\tTAG\t<>"));
    let r = s.execute("attin", &json!({"text": edited})).unwrap();
    assert_eq!(r["changed"], 1);
    let att = |s: &Session, hh: &str| match kind(s, hh) {
        EntityKind::Insert(i) => i.attribs[0].text.value.clone(),
        _ => panic!(),
    };
    assert_eq!(att(&s, &r1), "A-1");
    assert_eq!(att(&s, &r2), "2");
    s.execute("gatte", &json!({"block": "tag", "tag": "nr", "value": "X"})).unwrap();
    assert_eq!((att(&s, &r1), att(&s, &r2)), ("X".into(), "X".into()));
    let c = s.execute("bcount", &json!({})).unwrap();
    assert_eq!(c["counts"]["TAG"], 2);
    s.execute("bscale", &json!({"handles": [r1], "factor": 3, "mode": "absolute"})).unwrap();
    s.execute("bscale", &json!({"handles": [r1], "factor": 2})).unwrap();
    let EntityKind::Insert(i) = kind(&s, &r1) else { panic!() };
    assert!((i.scale.x - 6.0).abs() < 1e-9);
}

#[test]
fn layer_tools() {
    let mut s = Session::new();
    let c = h(&s.execute("circle", &json!({"center": [0, 0], "radius": 5})).unwrap());
    let r = s.execute("copytolayer", &json!({"handles": [c], "layer": "Kopie", "offset": [10, 0]})).unwrap();
    let copy = h(&r);
    let d = s.doc().unwrap();
    assert_eq!(d.entity(Handle::parse_hex(&copy).unwrap()).unwrap().common.layer, "Kopie");
    assert!(matches!(kind(&s, &copy), EntityKind::Circle(ci) if (ci.center.x - 10.0).abs() < 1e-9));
    s.execute("laytrans", &json!({"map": {"Kop*": "Neu"}})).unwrap();
    let d = s.doc().unwrap();
    assert!(d.layer("Kopie").is_none());
    assert_eq!(d.entity(Handle::parse_hex(&copy).unwrap()).unwrap().common.layer, "Neu");
    s.execute("laywalk", &json!({"layer": "Neu"})).unwrap();
    let d = s.doc().unwrap();
    assert!(d.layer("Neu").unwrap().on && !d.layer("0").unwrap().on);
    let list = s.execute("laywalk", &json!({})).unwrap();
    assert!(list["layers"].as_array().unwrap().iter().any(|l| l["name"] == "Neu" && l["objects"] == 1));
    s.execute("chprop", &json!({"handles": [c], "color": 1})).unwrap();
    s.execute("setbylayer", &json!({"handles": [c]})).unwrap();
    let d = s.doc().unwrap();
    assert_eq!(d.entity(Handle::parse_hex(&c).unwrap()).unwrap().common.color, cadcraft_color::Color::ByLayer);
}

#[test]
fn laywalk_at_the_command_line_restores_the_layers() {
    let mut s = Session::new();
    s.execute("layer.new", &json!({"name": "Walk"})).unwrap();
    s.cmdline("laywalk").unwrap();
    assert!(s.running.is_some());
    s.cmdline("Walk").unwrap();
    assert!(!s.doc().unwrap().layer("0").unwrap().on);
    s.cmdline("x").unwrap();
    assert!(s.running.is_none());
    assert!(s.doc().unwrap().layer("0").unwrap().on);
}

#[test]
fn fields_hyperlinks_and_filter() {
    let mut s = Session::new();
    let c = h(&s.execute("circle", &json!({"center": [0, 0], "radius": 10})).unwrap());
    let f = s.execute("field", &json!({"at": [20, 0], "field": "objprop", "handle": c, "prop": "radius", "precision": 1, "prefix": "R="})).unwrap();
    let fh = h(&f);
    assert_eq!(value(&s, &fh), "R=10.0");
    s.execute("circle", &json!({"center": [50, 0], "radius": 3})).unwrap();
    s.execute("scale", &json!({"handles": [c], "base": [0, 0], "factor": 2})).unwrap();
    s.execute("updatefield", &json!({})).unwrap();
    assert_eq!(value(&s, &fh), "R=20.0");
    let d = s.execute("field", &json!({"at": [0, 40], "field": "date", "format": "yyyy"})).unwrap();
    assert_eq!(value(&s, &h(&d)).len(), 4);
    assert!(s.execute("field", &json!({"at": [0, 40], "field": "sysvar", "name": "NOPE_NOT_THERE"})).is_err());

    s.execute("hyperlink", &json!({"handles": [c], "url": "https://example.com", "description": "Beispiel"})).unwrap();
    let links = s.execute("showurls", &json!({})).unwrap();
    assert_eq!(links["links"][0]["url"], "https://example.com");
    assert_eq!(links["links"][0]["description"], "Beispiel");

    let r = s.execute("filter", &json!({"expr": "type=circle & radius>5"})).unwrap();
    assert_eq!(r["count"], 1);
    assert_eq!(s.selection().len(), 1);
    let r = s.execute("filter", &json!({"expr": "type=circle | type=mtext"})).unwrap();
    assert_eq!(r["count"], 4);
    assert!(s.execute("filter", &json!({"expr": "nonsense"})).is_err());

    s.execute("hyperlink", &json!({"handles": [c], "url": ""})).unwrap();
    assert_eq!(s.execute("showurls", &json!({})).unwrap()["links"].as_array().unwrap().len(), 0);
}

#[test]
fn gcen_superhatch_dimcenter() {
    let mut s = Session::new();
    let sq = h(&s.execute("pline", &json!({"vertices": [[0, 0], [40, 0], [40, 20], [0, 20]], "closed": true})).unwrap());
    let r = s.execute("gcen", &json!({"handles": [sq]})).unwrap();
    assert!((r["centroid"][0].as_f64().unwrap() - 20.0).abs() < 1e-9 && (r["centroid"][1].as_f64().unwrap() - 10.0).abs() < 1e-9);
    assert_eq!(count(&s, |k| matches!(k, EntityKind::Point(_))), 1);

    let c = h(&s.execute("circle", &json!({"center": [100, 100], "radius": 2})).unwrap());
    s.execute("block", &json!({"name": "DOT", "base": [100, 100], "handles": [c], "keep": "delete"})).unwrap();
    let r = s.execute("superhatch", &json!({"boundary": sq, "block": "DOT", "spacing": [10, 10]})).unwrap();
    let n = r["handles"].as_array().unwrap().len();
    assert!(n >= 8, "{n}");
    let clipped = s.doc().unwrap().model.iter().filter(|e| matches!(&e.kind, EntityKind::Insert(i) if i.clip.is_some())).count();
    assert!(clipped > 0 && clipped < n);

    let ci = h(&s.execute("circle", &json!({"center": [0, 50], "radius": 10})).unwrap());
    let r = s.execute("dimcenter", &json!({"handles": [ci], "size": 2})).unwrap();
    assert_eq!(r["handles"].as_array().unwrap().len(), 2);
    let r = s.execute("dimcenter", &json!({"handles": [ci], "size": -2})).unwrap();
    assert_eq!(r["handles"].as_array().unwrap().len(), 6);
}

#[test]
fn dimupdate_plan_etransmit() {
    let mut s = Session::new();
    let dm = h(&s.execute("dimlinear", &json!({"p1": [0, 0], "p2": [10, 0], "at": [5, 5]})).unwrap());
    s.execute("dimupdate", &json!({"handles": [dm]})).unwrap();
    s.execute("plan", &json!({"ucs": "world"})).unwrap();
    let r = s.execute("etransmit", &json!({})).unwrap();
    assert_eq!(r["files"].as_array().unwrap().len(), 0);
}

#[test]
fn command_line_forms_ask_their_questions() {
    let mut s = Session::new();
    let a = text(&mut s, [0.0, 0.0], "abc");
    s.set_selection(vec![Handle::parse_hex(&a).unwrap()]);
    s.cmdline("tcase").unwrap();
    s.cmdline("t").unwrap();
    assert!(s.running.is_none());
    assert_eq!(value(&s, &a), "Abc");
    s.set_selection(vec![Handle::parse_hex(&a).unwrap()]);
    s.cmdline("scaletext").unwrap();
    s.cmdline("7").unwrap();
    let EntityKind::Text(x) = kind(&s, &a) else { panic!() };
    assert_eq!(x.height, 7.0);
    // Undo takes the whole command back.
    s.undo().unwrap();
    let EntityKind::Text(x) = kind(&s, &a) else { panic!() };
    assert_eq!(x.height, 2.5);
}
