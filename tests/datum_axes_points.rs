//! Bezugsachsen durch zwei Punkte, durch eine Kante (gerade: entlang; kreisförmig: Mittelachse),
//! Zylinderachse; Bezugspunkte auf einer Kante (Verhältnis / Länge, von beiden Enden), Schnitt
//! Achse/Ebene und Versatz-Koordinatensystem kartesisch, zylindrisch, sphärisch.

use freo::kernel::math::V3;
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::{SkKind, Sketch};
use glam::DVec2 as V2;

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

fn block(m: &mut ModelData, depth: f64) {
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(FRONT_ID));
    e.sketch = Sketch::rect(40.0, 30.0, 0.0, 0.0);
    e.depth = Dim::v(depth);
    m.features.push(feat(10, FeatureKind::Extrude(e)));
}

fn cylinder(m: &mut ModelData, id: u64, r: f64, h: f64) {
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(TOP_ID));
    let mut s = Sketch::default();
    let c = s.add_point(V2::new(5.0, 0.0));
    let p = s.add_point(V2::new(5.0 + r, 0.0));
    let _ = p;
    s.add_entity(SkKind::Circle, vec![c], r, false, false);
    e.sketch = s;
    e.depth = Dim::v(h);
    m.features.push(feat(id, FeatureKind::Extrude(e)));
}

fn axis(r: &regen::RegenResult, id: u64) -> (V3, V3) {
    let a = r.axis(id).unwrap_or_else(|| panic!("axis {id}: {:?}", r.errors));
    (a.point, a.dir)
}

fn pt(r: &regen::RegenResult, id: u64) -> V3 {
    r.points.iter().find(|p| p.id == id).unwrap_or_else(|| panic!("point {id}: {:?}", r.errors)).p
}

/// Vertical (Z) edge of the block at x = 20, y = 15, picked with its owners.
fn vertical_edge(r: &regen::RegenResult) -> EdgeRef {
    let t = &r.topo;
    let c = (0..t.chains.len())
        .find(|&c| {
            let p = &t.chains[c].points;
            p.iter().all(|q| (q.x - 20.0).abs() < 1e-9 && (q.y - 15.0).abs() < 1e-9)
        })
        .expect("edge");
    t.edge_ref(c)
}

fn on_line(p: V3, a: V3, u: V3) -> bool {
    (p - a - u * (p - a).dot(u)).length() < 1e-9
}

#[test]
fn axis_through_two_points_and_along_an_edge() {
    let mut m = ModelData::new_part("A");
    block(&mut m, 20.0);
    m.features.push(feat(20, FeatureKind::DatumPoint(DatumPointDef::xyz(0.0, 0.0, 0.0))));
    m.features.push(feat(21, FeatureKind::DatumPoint(DatumPointDef::xyz(3.0, 4.0, 0.0))));
    m.features.push(feat(22, FeatureKind::DatumAxis(DatumAxisDef { points: vec![20, 21], ..DatumAxisDef::new(AxisKind::TwoPoints) })));
    let r = regen::run(&m);
    let e = vertical_edge(&r);
    m.features.push(feat(23, FeatureKind::DatumAxis(DatumAxisDef { edge: Some(e), ..DatumAxisDef::new(AxisKind::Edge) })));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let (a, u) = axis(&r, 22);
    assert!((u - V3::new(0.6, 0.8, 0.0)).length() < 1e-12 && a.length() < 1e-12);
    let (a, u) = axis(&r, 23);
    assert!((u.dot(V3::Z).abs() - 1.0).abs() < 1e-12 && on_line(V3::new(20.0, 15.0, 7.0), a, u), "{a:?} {u:?}");

    // the block grows: the edge axis is still the same line
    if let FeatureKind::Extrude(x) = &mut m.features.iter_mut().find(|f| f.id == 10).unwrap().kind {
        x.depth = Dim::v(50.0);
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let (a, u) = axis(&r, 23);
    assert!(on_line(V3::new(20.0, 15.0, 40.0), a, u));

    // coincident points are refused
    if let FeatureKind::DatumPoint(p) = &mut m.features.iter_mut().find(|f| f.id == 21).unwrap().kind {
        *p = DatumPointDef::xyz(0.0, 0.0, 0.0);
    }
    assert!(regen::run(&m).errors.get(&22).is_some_and(|e| e.contains("zusammen")));
}

#[test]
fn axis_of_a_cylinder_face_and_of_a_circular_edge() {
    let mut m = ModelData::new_part("C");
    cylinder(&mut m, 10, 6.0, 25.0);
    let r = regen::run(&m);
    let t = &r.topo;
    let f = (0..t.faces.len()).find(|&f| !t.faces[f].planar).expect("cylinder face");
    let face = freo::model::flex::face_ref(t, f);
    let c = (0..t.chains.len()).find(|&c| t.chains[c].closed).expect("rim");
    let rim = t.edge_ref(c);
    m.features.push(feat(20, FeatureKind::DatumAxis(DatumAxisDef { face: Some(face), ..DatumAxisDef::new(AxisKind::Surface) })));
    m.features.push(feat(21, FeatureKind::DatumAxis(DatumAxisDef { edge: Some(rim), ..DatumAxisDef::new(AxisKind::Edge) })));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    // sketch on OBEN (x → X, y → −Z): centre at x = 5, axis along Y
    for id in [20, 21] {
        let (a, u) = axis(&r, id);
        assert!((u.dot(V3::Y).abs() - 1.0).abs() < 1e-6, "axis {id} along Y: {u:?}");
        assert!(on_line(V3::new(5.0, 3.0, 0.0), a, u) || (a - V3::new(5.0, a.y, 0.0)).length() < 1e-6, "axis {id} through x = 5: {a:?}");
    }
    // a planar face has no axis
    let top = t.face_ref((0..t.faces.len()).find(|&f| t.faces[f].planar).unwrap());
    let mut bad = m.clone();
    bad.features.push(feat(22, FeatureKind::DatumAxis(DatumAxisDef { face: Some(top), ..DatumAxisDef::new(AxisKind::Surface) })));
    assert!(regen::run(&bad).errors.contains_key(&22));
}

#[test]
fn points_on_an_edge_by_ratio_and_length() {
    let mut m = ModelData::new_part("P");
    block(&mut m, 20.0);
    let r = regen::run(&m);
    let e = vertical_edge(&r);
    // the edge's own start (as stored) decides "from start"; use both ends and compare
    let on = |ratio: f64, by_length: bool, from_end: bool| {
        let mut d = DatumPointDef::xyz(0.0, 0.0, 0.0);
        d.kind = PointKind::OnEdge;
        d.edge = Some(e);
        d.ratio = Dim::v(ratio);
        d.by_length = by_length;
        d.from_end = from_end;
        FeatureKind::DatumPoint(d)
    };
    m.features.push(feat(20, on(0.25, false, false)));
    m.features.push(feat(21, on(0.25, false, true)));
    m.features.push(feat(22, on(5.0, true, false)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let (p0, p1, p2) = (pt(&r, 20), pt(&r, 21), pt(&r, 22));
    for p in [p0, p1, p2] {
        assert!((p.x - 20.0).abs() < 1e-9 && (p.y - 15.0).abs() < 1e-9);
    }
    // ratio 0.25 from either end: z = 5 and z = 15 (in some order)
    let mut zs = [p0.z, p1.z];
    zs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert!((zs[0] - 5.0).abs() < 1e-9 && (zs[1] - 15.0).abs() < 1e-9, "{zs:?}");
    // 5 mm from the start is where ratio 0.25 from the start is
    assert!((p2.z - p0.z).abs() < 1e-9);

    // the edge gets longer: the ratio point follows (20 → 40: z = 10 or 30)
    if let FeatureKind::Extrude(x) = &mut m.features.iter_mut().find(|f| f.id == 10).unwrap().kind {
        x.depth = Dim::v(40.0);
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(((pt(&r, 20).z - 10.0).abs() < 1e-9) || ((pt(&r, 20).z - 30.0).abs() < 1e-9));

    // out of range
    let mut bad = m.clone();
    bad.features.push(feat(23, on(1.5, false, false)));
    bad.features.push(feat(24, on(100.0, true, false)));
    let r = regen::run(&bad);
    assert!(r.errors.get(&23).is_some_and(|e| e.contains("Verhältnis")));
    assert!(r.errors.get(&24).is_some_and(|e| e.contains("Länge")));
}

#[test]
fn point_on_a_circular_edge_lies_on_the_circle() {
    let mut m = ModelData::new_part("C");
    cylinder(&mut m, 10, 6.0, 25.0);
    let r = regen::run(&m);
    let t = &r.topo;
    let c = (0..t.chains.len()).find(|&c| t.chains[c].closed).unwrap();
    let mut d = DatumPointDef::xyz(0.0, 0.0, 0.0);
    d.kind = PointKind::OnEdge;
    d.edge = Some(t.edge_ref(c));
    d.ratio = Dim::v(0.37);
    m.features.push(feat(20, FeatureKind::DatumPoint(d)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let p = pt(&r, 20);
    let radial = ((p.x - 5.0).powi(2) + p.z.powi(2)).sqrt();
    assert!((radial - 6.0).abs() < 1e-9, "exactly on the radius, not on a facet chord: {radial}");
}

#[test]
fn point_where_an_axis_meets_a_plane() {
    let mut m = ModelData::new_part("P");
    m.features.push(feat(20, FeatureKind::DatumPoint(DatumPointDef::xyz(1.0, 2.0, 3.0))));
    m.features.push(feat(21, FeatureKind::DatumPoint(DatumPointDef::xyz(2.0, 4.0, 5.0))));
    m.features.push(feat(22, FeatureKind::DatumAxis(DatumAxisDef { points: vec![20, 21], ..DatumAxisDef::new(AxisKind::TwoPoints) })));
    let mut d = DatumPointDef::xyz(0.0, 0.0, 0.0);
    d.kind = PointKind::AxisPlane;
    d.axis = Some(AxisRef::Axis(22));
    d.plane = Some(PlaneRef::Datum(FRONT_ID));
    m.features.push(feat(23, FeatureKind::DatumPoint(d.clone())));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    // line (1,2,3) + t(1,2,2) meets z = 0 at t = −1.5
    assert!((pt(&r, 23) - V3::new(-0.5, -1.0, 0.0)).length() < 1e-12, "{:?}", pt(&r, 23));
    // parallel: axis along X, plane RECHTS (x = const)… use TOP (normal Y) with an X axis
    let mut par = m.clone();
    d.axis = Some(AxisRef::WorldX);
    d.plane = Some(PlaneRef::Datum(TOP_ID));
    par.features.push(feat(24, FeatureKind::DatumPoint(d)));
    assert!(regen::run(&par).errors.get(&24).is_some_and(|e| e.contains("parallel")));
}

#[test]
fn offset_points_in_cartesian_cylindrical_and_spherical_coordinates() {
    let mut m = ModelData::new_part("P");
    // CS0: moved to (10, 0, 0), turned 90° about Z (x → Y)
    m.features.push(feat(20, FeatureKind::DatumCsys(CsysDef { x: Dim::v(10.0), y: Dim::v(0.0), z: Dim::v(0.0), rx: Dim::v(0.0), ry: Dim::v(0.0), rz: Dim::v(90.0) })));
    let mk = |coord: CoordType, v: [f64; 3], csys: Option<u64>| {
        let mut d = DatumPointDef::xyz(v[0], v[1], v[2]);
        d.coord = coord;
        d.csys = csys;
        FeatureKind::DatumPoint(d)
    };
    m.features.push(feat(21, mk(CoordType::Cylindrical, [2.0, 90.0, 5.0], None)));
    m.features.push(feat(22, mk(CoordType::Spherical, [3.0, 0.0, 90.0], None)));
    m.features.push(feat(23, mk(CoordType::Spherical, [3.0, 45.0, 0.0], None)));
    m.features.push(feat(24, mk(CoordType::Cartesian, [1.0, 0.0, 0.0], Some(20))));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!((pt(&r, 21) - V3::new(0.0, 2.0, 5.0)).length() < 1e-12);
    assert!((pt(&r, 22) - V3::new(3.0, 0.0, 0.0)).length() < 1e-12);
    assert!((pt(&r, 23) - V3::new(0.0, 0.0, 3.0)).length() < 1e-12);
    let cs = r.csys.iter().find(|c| c.id == 20).unwrap().frame;
    assert!((pt(&r, 24) - (cs.origin + cs.x)).length() < 1e-12, "x of CS0");
    // CS0 suppressed → the point reports it
    m.features.iter_mut().find(|f| f.id == 20).unwrap().suppressed = true;
    assert!(regen::run(&m).errors.get(&24).is_some_and(|e| e.contains("unterdrückt")));
}

#[test]
fn old_datum_points_and_axes_still_load() {
    let p: DatumPointDef = serde_json::from_str(r#"{"x":"1","y":"2","z":"3"}"#).unwrap();
    assert_eq!(p, DatumPointDef::xyz(1.0, 2.0, 3.0));
    let a: DatumAxisDef = serde_json::from_str(r#"{"kind":"World","p1":null,"p2":null,"world":2,"x":"0","y":"0"}"#).unwrap();
    assert!(a.points.is_empty() && a.edge.is_none() && a.face.is_none());
    let mut m = ModelData::new_part("P");
    m.features.push(feat(20, FeatureKind::DatumPoint(DatumPointDef::xyz(0.0, 0.0, 0.0))));
    let back: ModelData = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
    assert_eq!(back, m);
}

#[test]
fn plane_tangent_to_a_cylinder_parallel_to_a_reference() {
    let mut m = ModelData::new_part("T");
    cylinder(&mut m, 10, 6.0, 25.0);
    let r = regen::run(&m);
    let t = &r.topo;
    let f = (0..t.faces.len()).find(|&f| !t.faces[f].planar).unwrap();
    let face = freo::model::flex::face_ref(t, f);
    let mk = |reference: u64, flip: bool| {
        let mut d = DatumPlaneDef::builtin(PlaneKind::Offset);
        d.kind = PlaneKind::Tangent;
        d.face = Some(face);
        d.reference = Some(PlaneRef::Datum(reference));
        d.flip = flip;
        FeatureKind::DatumPlane(d)
    };
    // axis along Y through (5, ·, 0), r = 6: parallel to RECHTS → x = 11, flipped x = −1
    m.features.push(feat(20, mk(RIGHT_ID, false)));
    m.features.push(feat(21, mk(RIGHT_ID, true)));
    // parallel to VORNE → z = 6
    m.features.push(feat(22, mk(FRONT_ID, false)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let pl = |id: u64| r.plane(id).unwrap().frame;
    let (a, b, c) = (pl(20), pl(21), pl(22));
    assert!((a.z().dot(V3::X) - 1.0).abs() < 1e-12 && (a.origin.x - 11.0).abs() < 1e-9, "{a:?}");
    assert!((b.z().dot(V3::X) + 1.0).abs() < 1e-12 && (b.origin.x + 1.0).abs() < 1e-9, "{b:?}");
    assert!((c.origin.dot(c.z()) - 6.0).abs() < 1e-9, "{c:?}");
    // the cylinder grows: the plane follows (r = 9 → x = 14)
    if let FeatureKind::Extrude(x) = &mut m.features.iter_mut().find(|f| f.id == 10).unwrap().kind {
        if let Some(e) = x.sketch.entities.first_mut() {
            e.r = 9.0;
        }
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!((r.plane(20).unwrap().frame.origin.x - 14.0).abs() < 1e-9);
    // a reference across the axis (OBEN, normal along the axis) is refused
    let mut bad = m.clone();
    bad.features.push(feat(23, mk(TOP_ID, false)));
    assert!(regen::run(&bad).errors.get(&23).is_some_and(|e| e.contains("parallel")));
}

#[test]
fn thread_follows_its_hole_when_the_diameter_grows() {
    // a cylinder (boss) with a cosmetic thread on its face: the boss radius 6 → 9
    let mut m = ModelData::new_part("T");
    cylinder(&mut m, 10, 6.0, 25.0);
    let r = regen::run(&m);
    let t = &r.topo;
    let f = (0..t.faces.len()).find(|&f| !t.faces[f].planar).unwrap();
    let FeatureKind::Thread(mut th) = FeatureKind::new_thread() else { unreachable!() };
    th.face = Some(freo::model::flex::face_ref(t, f));
    th.diameter = Dim::v(12.0);
    th.pitch = Dim::v(1.75);
    m.features.push(feat(20, FeatureKind::Thread(th)));
    assert!(regen::run(&m).errors.is_empty());
    if let FeatureKind::Extrude(x) = &mut m.features.iter_mut().find(|f| f.id == 10).unwrap().kind {
        x.sketch.entities[0].r = 9.0;
    }
    if let FeatureKind::Thread(x) = &mut m.features.iter_mut().find(|f| f.id == 20).unwrap().kind {
        x.diameter = Dim::v(18.0);
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "the thread finds the grown boss: {:?}", r.errors);
}
