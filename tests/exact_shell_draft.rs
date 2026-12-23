//! Shells and drafts on the exact body (`kernel::brep::offset`) through regeneration: the
//! volumes are the exact ones, the faces stay exact, and the features after them still find an
//! exact body to work on.
//!
//! One test per environment: the comparison with the polygon kernel switches
//! `SW_NO_BREP_BOOL`, so everything runs in a single test.

use freo::kernel::brep::Surface;
use freo::kernel::csg::signed_volume;
use freo::kernel::math::{V2, V3};
use freo::model::features::*;
use freo::model::regen::{self, RegenResult};
use freo::sketch::sketch::{SkKind, Sketch};
use std::f64::consts::PI;

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

fn extrude(plane: PlaneRef, sketch: Sketch, depth: f64, remove: bool) -> FeatureKind {
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(plane);
    e.sketch = sketch;
    e.depth = Dim::v(depth);
    e.remove = remove;
    FeatureKind::Extrude(e)
}

fn circle(c: V2, r: f64) -> Sketch {
    let mut s = Sketch::default();
    let p = s.add_point(c);
    s.add_entity(SkKind::Circle, vec![p], r, false, false);
    s
}

/// 40 × 30 × 20 block on VORNE: x −20…20, y −15…15, z 0…20.
fn block() -> ModelData {
    let mut m = ModelData::new_part("S");
    m.features.push(feat(10, extrude(PlaneRef::Datum(FRONT_ID), Sketch::rect(40.0, 30.0, 0.0, 0.0), 20.0, false)));
    m
}

fn run(m: &ModelData) -> RegenResult {
    let r = regen::run(m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    r
}

fn face(r: &RegenResult, n: V3, at: f64) -> FaceRef {
    let t = &r.topo;
    let f = (0..t.faces.len()).find(|&f| t.faces[f].planar && t.faces[f].normal.dot(n) > 0.999 && (t.faces[f].center.dot(n) - at).abs() < 1e-6).expect("face");
    t.face_ref(f)
}

fn draft(r: &RegenResult, dirs: &[(V3, f64)], deg: f64) -> FeatureKind {
    let FeatureKind::Draft(mut d) = FeatureKind::new_draft() else { unreachable!() };
    d.faces = dirs.iter().map(|(n, at)| face(r, *n, *at)).collect();
    d.hinge = Some(PlaneRef::Datum(FRONT_ID));
    d.angle = Dim::v(deg);
    FeatureKind::Draft(d)
}

/// Volume within `rel` of `exact`, and the features `ids` done on the exact body.
fn check(what: &str, r: &RegenResult, exact: f64, rel: f64, ids: &[u64]) {
    let v = signed_volume(&r.polys);
    assert!((v - exact).abs() <= rel * exact, "{what}: {v} vs {exact}");
    for id in ids {
        assert!(r.exact_booleans.contains(id), "{what}: feature {id} left the exact body ({:?})", r.exact_booleans);
    }
}

#[test]
fn shells_and_drafts_stay_exact() {
    std::env::set_var("SW_BREP_CHECK", "1");

    // an open box, and a bore through its wall afterwards
    let mut m = block();
    let top = face(&run(&m), V3::Z, 20.0);
    m.features.push(feat(20, FeatureKind::Shell(ShellDef::new(vec![top], Dim::v(2.0)))));
    let open = 24000.0 - 36.0 * 26.0 * 18.0;
    check("open box", &run(&m), open, 1e-9, &[10, 20]);
    m.features.push(feat(30, extrude(PlaneRef::Datum(TOP_ID), circle(V2::new(0.0, -10.0), 3.0), 40.0, true)));
    let r = run(&m);
    check("bored box", &r, open - PI * 9.0 * 2.0, 1e-3, &[10, 20, 30]);
    // the inner walls belong to the shell, keyed by the wall they came from
    let inner = face(&r, -V3::X, -18.0);
    assert_eq!(inner.owner, Some(20));

    // a cup: cylinder r = 10, h = 30, wall 1, side 3
    let mut m = ModelData::new_part("C");
    m.features.push(feat(10, extrude(PlaneRef::Datum(TOP_ID), circle(V2::ZERO, 10.0), 30.0, false)));
    let r = run(&m);
    let side = freo::model::flex::face_ref(&r.topo, (0..r.topo.faces.len()).find(|&f| !r.topo.faces[f].planar).unwrap());
    let mut d = ShellDef::new(vec![face(&r, V3::Y, 30.0)], Dim::v(1.0));
    d.other.push(ShellFaceThickness { face: side, thickness: Dim::v(3.0) });
    m.features.push(feat(20, FeatureKind::Shell(d)));
    let r = run(&m);
    check("cup", &r, PI * (100.0 * 30.0 - 49.0 * 29.0), 3e-3, &[20]);
    // the inner wall is a true cylinder of radius 7
    let radii: Vec<f64> = r.exact_surfaces.values().filter_map(|s| if let Surface::Cylinder { r, .. } = s { Some(*r) } else { None }).collect();
    assert!(radii.iter().any(|q| (q - 7.0).abs() < 1e-9), "{radii:?}");

    // drafted all round, then shelled: the cavity follows the tilted walls
    let mut m = block();
    let r = run(&m);
    let sides = [(V3::X, 20.0), (-V3::X, 20.0), (V3::Y, 15.0), (-V3::Y, 15.0)];
    m.features.push(feat(20, draft(&r, &sides, 5.0)));
    let r = run(&m);
    let v = signed_volume(&r.polys);
    let tan = 5.0_f64.to_radians().tan();
    let frustum = |a: f64, b: f64, h: f64, s: f64| (a * b * h) + s * (a + b) * h * h + 4.0 / 3.0 * s * s * h * h * h;
    // the angle's sign says whether the sides lean in or out; both are valid drafts
    let s = if v < 24000.0 { -tan } else { tan };
    check("drafted", &r, frustum(40.0, 30.0, 20.0, s), 1e-9, &[10, 20]);
    let top = face(&r, V3::Z, 20.0);
    m.features.push(feat(30, FeatureKind::Shell(ShellDef::new(vec![top], Dim::v(2.0)))));
    // the wall is 2 mm square to the tilted side: 2/cos measured along x, at height z = 2
    let inset = 2.0 * (2.0 / 5.0_f64.to_radians().cos() - s * 2.0);
    check("drafted and shelled", &run(&m), frustum(40.0, 30.0, 20.0, s) - frustum(40.0 - inset, 30.0 - inset, 18.0, s), 1e-9, &[10, 20, 30]);

    // the demo bracket shelled from below: as the polygon kernel does it
    let mut m = freo::app::demo::bracket();
    let r = run(&m);
    let low = r.polys.iter().flat_map(|p| p.v.iter().map(|v| v.p.y)).fold(f64::MAX, f64::min);
    m.features.push(feat(40, FeatureKind::Shell(ShellDef::new(vec![face(&r, -V3::Y, -low)], Dim::v(1.5)))));
    let exact = regen::run(&m);
    std::env::set_var("SW_NO_BREP_BOOL", "1");
    let poly = regen::run(&m);
    std::env::remove_var("SW_NO_BREP_BOOL");
    assert_eq!(exact.errors.is_empty(), poly.errors.is_empty(), "{:?} / {:?}", exact.errors, poly.errors);
    println!("bracket: exact features {:?}, volume {} (polygons {})", exact.exact_booleans, signed_volume(&exact.polys), signed_volume(&poly.polys));
    check("bracket", &exact, signed_volume(&poly.polys), 3e-3, &[40]);

    // walls thicker than the box: no exact body, and no wrong one either
    let mut m = block();
    let top = face(&run(&m), V3::Z, 20.0);
    m.features.push(feat(20, FeatureKind::Shell(ShellDef::new(vec![top], Dim::v(16.0)))));
    assert!(!regen::run(&m).exact_booleans.contains(&20));
}
