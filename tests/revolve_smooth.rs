//! Drehen ohne Ärger: Achsen, offene Halbschnitte, Querschnitte auf der Achse, Schnitte.
//! Referenzwerte: Guldin/Pappus (V = 2π · Fläche · Schwerpunktabstand) bzw. die
//! Formeln für Zylinder, Kegel, Hohlzylinder.

use freo::kernel::csg::signed_volume;
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::{SkKind, Sketch};
use glam::DVec2 as V2;
use std::f64::consts::PI;

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

/// a sketch with a vertical centerline at x = 0 and the given closed or open polyline
fn sk(pts: &[(f64, f64)], closed: bool, centerline: bool) -> Sketch {
    let mut s = Sketch::default();
    if centerline {
        let (a, b) = (s.add_point(V2::new(0.0, -100.0)), s.add_point(V2::new(0.0, 100.0)));
        s.add_entity(SkKind::Line, vec![a, b], 0.0, false, true);
    }
    let ids: Vec<i64> = pts.iter().map(|p| s.add_point(V2::new(p.0, p.1))).collect();
    let n = ids.len();
    if n < 2 {
        return s;
    }
    for i in 0..if closed { n } else { n - 1 } {
        s.add_line(ids[i], ids[(i + 1) % n]);
    }
    s
}

fn revolve(s: Sketch, f: impl FnOnce(&mut RevolveDef)) -> regen::RegenResult {
    let mut m = ModelData::new_part("R");
    let FeatureKind::Revolve(mut r) = FeatureKind::new_revolve() else { unreachable!() };
    r.plane = Some(PlaneRef::Datum(FRONT_ID));
    r.sketch = s;
    f(&mut r);
    m.features.push(feat(10, FeatureKind::Revolve(r)));
    regen::run(&m)
}

/// Volume of the faceted solid: a revolve is tessellated with 64 steps per turn, so each
/// circle is an inscribed 64-gon and every volume of revolution scales by the 64-gon's area
/// ratio n·sin(2π/n)/(2π) (exact for the polygonal solid, whatever the section).
fn vol(r: &regen::RegenResult) -> f64 {
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let n = 64.0;
    signed_volume(&r.polys) / (n * (2.0 * PI / n).sin() / (2.0 * PI))
}

fn closed(r: &regen::RegenResult) {
    assert_eq!(freo::model::flex::open_edges(&r.polys), 0, "open edges");
}

#[test]
fn washer_and_cylinder() {
    let r = revolve(sk(&[(5.0, 0.0), (10.0, 0.0), (10.0, 20.0), (5.0, 20.0)], true, true), |_| {});
    assert!((vol(&r) - PI * (100.0 - 25.0) * 20.0).abs() < 1e-6 * 4712.0, "{}", vol(&r));
    closed(&r);
    let r = revolve(sk(&[(0.0, 0.0), (10.0, 0.0), (10.0, 20.0), (0.0, 20.0)], true, true), |_| {});
    assert!((vol(&r) - PI * 100.0 * 20.0).abs() < 1e-6 * 6283.0, "{}", vol(&r));
    closed(&r);
}

#[test]
fn cone_with_apex_on_axis() {
    let r = revolve(sk(&[(0.0, 0.0), (10.0, 0.0), (0.0, 30.0)], true, true), |_| {});
    assert!((vol(&r) - PI * 100.0 * 30.0 / 3.0).abs() < 1e-6 * 3141.0, "{}", vol(&r));
    closed(&r);
}

#[test]
fn partial_angle_touching_axis() {
    let r = revolve(sk(&[(0.0, 0.0), (10.0, 0.0), (10.0, 20.0), (0.0, 20.0)], true, true), |d| d.angle = Dim::v(90.0));
    assert!((vol(&r) - PI * 100.0 * 20.0 / 4.0).abs() < 1e-6 * 1570.0, "{}", vol(&r));
    closed(&r);
}

#[test]
fn open_half_section_closes_along_the_axis() {
    // L-shaped half section from the axis out and back to the axis, without the line on the axis
    let r = revolve(sk(&[(0.0, 0.0), (10.0, 0.0), (10.0, 20.0), (0.0, 20.0)], false, true), |_| {});
    assert!((vol(&r) - PI * 100.0 * 20.0).abs() < 1e-6 * 6283.0, "{}", vol(&r));
    closed(&r);
}

#[test]
fn section_across_the_axis_is_explained() {
    let r = revolve(sk(&[(-5.0, 0.0), (10.0, 0.0), (10.0, 20.0), (-5.0, 20.0)], true, true), |_| {});
    let e = r.errors.get(&10).expect("error");
    assert!(e.contains("Seite der Drehachse"), "{e}");
}

#[test]
fn datum_axis_instead_of_centerline() {
    // no centerline in the sketch: the world Y axis (in the FRONT plane) is the axis
    let r = revolve(sk(&[(5.0, 0.0), (10.0, 0.0), (10.0, 20.0), (5.0, 20.0)], true, false), |d| d.axis = Some(AxisRef::WorldY));
    assert!((vol(&r) - PI * 75.0 * 20.0).abs() < 1e-6 * 4712.0, "{}", vol(&r));
    closed(&r);
}

#[test]
fn axis_not_in_the_sketch_plane_is_explained() {
    let r = revolve(sk(&[(5.0, 0.0), (10.0, 0.0), (10.0, 20.0), (5.0, 20.0)], true, false), |d| d.axis = Some(AxisRef::WorldZ));
    let e = r.errors.get(&10).expect("error");
    assert!(e.contains("Skizzierebene"), "{e}");
}

/// 2π ∫ x dA over a polygon (Guldin/Pappus about the y axis)
fn pappus(p: &[(f64, f64)]) -> f64 {
    let n = p.len();
    let mut s = 0.0;
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        s += (a.0 + b.0) * (a.0 * b.1 - b.0 * a.1);
    }
    (2.0 * PI * s / 6.0).abs()
}

#[test]
fn thin_tube() {
    let r = revolve(sk(&[(10.0, 0.0), (10.0, 20.0)], false, true), |d| {
        d.thin = true;
        d.thickness = Dim::v(2.0);
    });
    assert!((vol(&r) - PI * (121.0 - 81.0) * 20.0).abs() < 1e-6 * 2513.0, "{}", vol(&r));
    closed(&r);
}

#[test]
fn thin_wall_from_the_axis_stops_at_the_axis() {
    // a slanted wall starting on the axis: the half thickness that would reach across the
    // axis is cut off there
    let r = revolve(sk(&[(0.0, 0.0), (10.0, 10.0)], false, true), |d| {
        d.thin = true;
        d.thickness = Dim::v(2.0);
    });
    let a = 1.0 / 2f64.sqrt();
    let exact = pappus(&[(0.0, 0.0), (a, -a), (10.0 + a, 10.0 - a), (10.0 - a, 10.0 + a), (0.0, 2.0 * a)]);
    assert!((vol(&r) - exact).abs() < 1e-6 * exact, "{} vs {exact}", vol(&r));
    closed(&r);
}

#[test]
fn revolve_cut_about_a_datum_axis() {
    // a block, then a groove turned into it with an open half section about a datum axis
    let mut m = ModelData::new_part("G");
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(TOP_ID));
    let mut s = Sketch::default();
    let c = s.add_point(V2::ZERO);
    s.add_circle(c, 20.0);
    e.sketch = s;
    e.depth = Dim::v(40.0);
    m.features.push(feat(10, FeatureKind::Extrude(e)));
    let FeatureKind::Revolve(mut r) = FeatureKind::new_revolve() else { unreachable!() };
    r.plane = Some(PlaneRef::Datum(FRONT_ID));
    // a groove 5 deep and 10 wide at y 10..20, turned about the world Y axis (no centerline)
    r.sketch = sk(&[(15.0, 10.0), (25.0, 10.0), (25.0, 20.0), (15.0, 20.0)], true, false);
    r.axis = Some(AxisRef::WorldY);
    r.remove = true;
    m.features.push(feat(11, FeatureKind::Revolve(r)));
    let res = regen::run(&m);
    let v = vol(&res);
    let cyl = PI * 400.0 * 40.0;
    // the cylinder's faceting: compare against the same part without the groove
    let last = m.features.len() - 1;
    m.features[last].suppressed = true;
    let base = vol(&regen::run(&m));
    let groove = PI * (400.0 - 225.0) * 10.0;
    assert!((base - v - groove).abs() < 2e-3 * groove, "removed {} expected {groove} (cyl {cyl})", base - v);
    closed(&res);
}

#[test]
fn old_files_without_axis_or_thin_read_as_before() {
    let FeatureKind::Revolve(r) = FeatureKind::new_revolve() else { unreachable!() };
    let json = serde_json::to_string(&r).unwrap();
    assert!(!json.contains("axis") && !json.contains("thin") && !json.contains("thickness"), "{json}");
    let back: RevolveDef = serde_json::from_str(&json).unwrap();
    assert_eq!(back, r);
    let mut t = r.clone();
    t.axis = Some(AxisRef::WorldY);
    t.thin = true;
    t.thickness = Dim::v(3.0);
    let back: RevolveDef = serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
    assert_eq!(back, t);
}

#[test]
fn mcp_revolve_about_an_axis_and_thin() {
    let mut s = freo::mcp::Session::new();
    let mut call = |n: &str, a: serde_json::Value| s.call(n, a.as_object().unwrap()).map(|o| o.value).map_err(|e| format!("{n}: {e}"));
    call("new_part", serde_json::json!({ "name": "M" })).unwrap();
    // no centerline: the axis argument is the Y axis; a rectangle 5..10 × 0..20
    call("add_revolve", serde_json::json!({ "plane": "FRONT", "axis": "Y", "shapes": [{ "type": "rect", "cx": 7.5, "cy": 10, "width": 5, "height": 20 }] })).unwrap();
    let m = call("mass_properties", serde_json::json!({})).unwrap();
    // mass properties integrate the exact cylinders by Gauss quadrature (relative error far
    // below 1e-6); volume_mm3 is rounded to 1e-4 mm³
    let v = m["volume_mm3"].as_f64().unwrap();
    assert!((v - PI * 75.0 * 20.0).abs() < 1e-6 * 4712.0, "{m}");
    let err = call("add_revolve", serde_json::json!({ "plane": "FRONT", "shapes": [{ "type": "rect", "cx": 30, "cy": 10, "width": 5, "height": 20 }] })).unwrap_err();
    assert!(err.contains("axis"), "{err}");
}

/// exact volume of the B-rep (Gauss quadrature on the true surfaces, as `mass_properties`)
fn exact_vol(r: &regen::RegenResult) -> f64 {
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    freo::app::export::mass_properties(r, 1e-6).volume
}

fn circle_sk(cx: f64, rad: f64) -> Sketch {
    let mut s = sk(&[], false, true);
    let c = s.add_point(V2::new(cx, 0.0));
    s.add_circle(c, rad);
    s
}

#[test]
fn torus_and_torus_touching_the_axis() {
    let r = revolve(circle_sk(15.0, 5.0), |_| {});
    let want = 2.0 * PI * PI * 15.0 * 25.0;
    assert!((exact_vol(&r) - want).abs() < 1e-6 * want, "{} vs {want}", exact_vol(&r));
    closed(&r);
    let r = revolve(circle_sk(5.0, 5.0), |_| {});
    let want = 2.0 * PI * PI * 5.0 * 25.0;
    assert!((exact_vol(&r) - want).abs() < 1e-6 * want, "{} vs {want}", exact_vol(&r));
    closed(&r);
}

#[test]
fn sphere_from_an_open_half_circle() {
    // only the arc from (0, −10) over (10, 0) to (0, 10): closed along the axis
    let mut s = sk(&[], false, true);
    let (c, a, b) = (s.add_point(V2::ZERO), s.add_point(V2::new(0.0, -10.0)), s.add_point(V2::new(0.0, 10.0)));
    s.add_arc(c, a, b);
    let r = revolve(s, |_| {});
    let want = 4.0 / 3.0 * PI * 1000.0;
    assert!((exact_vol(&r) - want).abs() < 1e-6 * want, "{} vs {want}", exact_vol(&r));
    closed(&r);
}

/// the washer section x 5..10, y 0..20 with a centerline, revolved with `f`, on a part that
/// also holds the datum point (−1, 0, −1)
fn washer_with_point(f: impl FnOnce(&mut RevolveDef)) -> regen::RegenResult {
    let mut m = ModelData::new_part("P");
    m.features.push(feat(20, FeatureKind::DatumPoint(DatumPointDef::xyz(-1.0, 0.0, -1.0))));
    let FeatureKind::Revolve(mut r) = FeatureKind::new_revolve() else { unreachable!() };
    r.plane = Some(PlaneRef::Datum(FRONT_ID));
    r.sketch = sk(&[(5.0, 0.0), (10.0, 0.0), (10.0, 20.0), (5.0, 20.0)], true, true);
    f(&mut r);
    m.features.push(feat(21, FeatureKind::Revolve(r)));
    regen::run(&m)
}

#[test]
fn up_to_a_plane_through_the_axis() {
    // the section starts at +X; RECHTS (the YZ plane) is met after a quarter turn either way
    let full = PI * 75.0 * 20.0;
    for flip in [false, true] {
        let r = washer_with_point(|d| {
            d.to_ref = Some(PlaneRef::Datum(RIGHT_ID));
            d.flip = flip;
            d.symmetric = true; // ignored with Bis ausgewählt
        });
        assert!((exact_vol(&r) - full / 4.0).abs() < 1e-6 * full, "flip {flip}: {}", exact_vol(&r));
        closed(&r);
    }
}

#[test]
fn up_to_a_datum_point_both_ways() {
    // the point (−1, 0, −1) lies 135° from +X turning about +Y (X → −Z), 225° the other way
    let full = PI * 75.0 * 20.0;
    let r = washer_with_point(|d| d.to_point = Some(20));
    assert!((exact_vol(&r) - full * 135.0 / 360.0).abs() < 1e-6 * full, "{}", exact_vol(&r));
    let r = washer_with_point(|d| {
        d.to_point = Some(20);
        d.flip = true;
    });
    assert!((exact_vol(&r) - full * 225.0 / 360.0).abs() < 1e-6 * full, "{}", exact_vol(&r));
    // side 2 up to the same point, side 1 a fixed 90°: 90° + 225° (side 2 turns the other way)
    let r = washer_with_point(|d| {
        d.angle = Dim::v(90.0);
        d.to_point2 = Some(20);
    });
    assert!((exact_vol(&r) - full * 315.0 / 360.0).abs() < 1e-6 * full, "{}", exact_vol(&r));
    closed(&r);
}

#[test]
fn end_plane_must_contain_the_axis() {
    let r = washer_with_point(|d| d.to_ref = Some(PlaneRef::Datum(TOP_ID)));
    let e = r.errors.get(&21).expect("error");
    assert!(e.contains("Drehachse enthalten"), "{e}");
}

#[test]
fn thin_on_one_side() {
    // the line x = 10 drawn upwards: side 1 (left) is towards the axis
    for (side, want) in [(ThinSide::Side1, PI * (100.0 - 64.0) * 20.0), (ThinSide::Side2, PI * (144.0 - 100.0) * 20.0), (ThinSide::Both, PI * (121.0 - 81.0) * 20.0)] {
        let r = revolve(sk(&[(10.0, 0.0), (10.0, 20.0)], false, true), |d| {
            d.thin = true;
            d.thickness = Dim::v(2.0);
            d.thin_side = side;
        });
        // thin sections are polygons (no exact surfaces): faceted reference, see `vol`
        assert!((vol(&r) - want).abs() < 1e-6 * want, "{side:?}: {} vs {want}", vol(&r));
        closed(&r);
    }
}

#[test]
fn thin_polyline_is_one_mitred_wall() {
    // L-shaped wall: up at x = 10, then out at y = 20; centred thickness 2 with a mitred corner
    let r = revolve(sk(&[(10.0, 0.0), (10.0, 20.0), (20.0, 20.0)], false, true), |d| {
        d.thin = true;
        d.thickness = Dim::v(2.0);
    });
    let exact = pappus(&[(11.0, 0.0), (11.0, 19.0), (20.0, 19.0), (20.0, 21.0), (9.0, 21.0), (9.0, 0.0)]);
    assert!((vol(&r) - exact).abs() < 1e-6 * exact, "{} vs {exact}", vol(&r));
    closed(&r);
}

#[test]
fn edge_of_the_part_as_axis() {
    // a block 10 × 10 × 10 on FRONT; a ring x −20…−15, y 0…10 turned about its edge x = 0, z = 0
    let mut m = ModelData::new_part("E");
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(FRONT_ID));
    e.sketch = sk(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)], true, false);
    e.depth = Dim::v(10.0);
    m.features.push(feat(10, FeatureKind::Extrude(e)));
    let r0 = regen::run(&m);
    let t = &r0.topo;
    let c = (0..t.chains.len())
        .find(|&i| t.chains[i].points.iter().all(|p| p.x.abs() < 1e-9 && p.z.abs() < 1e-9))
        .expect("edge x = 0, z = 0");
    let FeatureKind::Revolve(mut r) = FeatureKind::new_revolve() else { unreachable!() };
    r.plane = Some(PlaneRef::Datum(FRONT_ID));
    r.sketch = sk(&[(-20.0, 0.0), (-15.0, 0.0), (-15.0, 10.0), (-20.0, 10.0)], true, false);
    r.axis_edge = Some(t.edge_ref(c));
    m.features.push(feat(11, FeatureKind::Revolve(r)));
    let res = regen::run(&m);
    let want = 1000.0 + PI * (400.0 - 225.0) * 10.0;
    assert!((exact_vol(&res) - want).abs() < 1e-6 * want, "{} vs {want}", exact_vol(&res));
}

#[test]
fn mcp_up_to_and_thin_side() {
    let mut s = freo::mcp::Session::new();
    let mut call = |n: &str, a: serde_json::Value| s.call(n, a.as_object().unwrap()).map(|o| o.value).map_err(|e| format!("{n}: {e}"));
    call("new_part", serde_json::json!({ "name": "M" })).unwrap();
    call("add_revolve", serde_json::json!({ "plane": "FRONT", "axis": "Y", "to": "RIGHT", "shapes": [{ "type": "rect", "cx": 7.5, "cy": 10, "width": 5, "height": 20 }] })).unwrap();
    let v = call("mass_properties", serde_json::json!({})).unwrap()["volume_mm3"].as_f64().unwrap();
    assert!((v - PI * 75.0 * 20.0 / 4.0).abs() < 1e-6 * 4712.0, "{v}");
    call("add_revolve", serde_json::json!({ "plane": "FRONT", "axis": "Y", "thin": true, "thickness": 2, "thin_side": "side2",
        "shapes": [{ "type": "line", "from": [30, 0], "to": [30, 20] }] })).unwrap();
    let v2 = call("mass_properties", serde_json::json!({})).unwrap()["volume_mm3"].as_f64().unwrap();
    // the thin wall is faceted (64-gon), see `vol`
    let wall = PI * (32.0 * 32.0 - 900.0) * 20.0 * (64.0 * (2.0 * PI / 64.0).sin() / (2.0 * PI));
    assert!((v2 - v - wall).abs() < 1e-6 * wall, "{} vs {wall}", v2 - v);
}

#[test]
fn open_contour_beside_the_axis_is_led_to_it() {
    // one slanted line next to the axis: a truncated cone, radii 10 and 20, height 30
    let r = revolve(sk(&[(10.0, 0.0), (20.0, 30.0)], false, true), |_| {});
    let want = PI * 30.0 / 3.0 * (100.0 + 200.0 + 400.0);
    assert!((vol(&r) - want).abs() < 1e-3 * want, "{} {want}", vol(&r));
    // the other side of the axis gives the same body
    let l = revolve(sk(&[(-10.0, 0.0), (-20.0, 30.0)], false, true), |_| {});
    assert!((vol(&l) - want).abs() < 1e-3 * want);
    // one end on the axis, the other beside it: a cylinder
    let c = revolve(sk(&[(0.0, 0.0), (10.0, 0.0), (10.0, 20.0)], false, true), |_| {});
    let want = PI * 100.0 * 20.0;
    assert!((vol(&c) - want).abs() < 1e-3 * want);
}

#[test]
fn contour_that_cannot_be_led_to_the_axis_is_refused() {
    // the way from the upper end to the axis runs through the contour itself
    let r = revolve(sk(&[(5.0, 0.0), (5.0, 30.0), (20.0, 30.0), (20.0, 15.0)], false, true), |_| {});
    assert!(!r.errors.is_empty());
    // both ends at the same height: nothing between them to close
    let r = revolve(sk(&[(10.0, 10.0), (20.0, 0.0), (30.0, 10.0)], false, true), |_| {});
    assert!(!r.errors.is_empty());
}
