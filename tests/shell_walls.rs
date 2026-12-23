//! Schale aus konvexen Wandstücken (`builders::shell_walls`), der Rückfall für Teile, an denen
//! ein reiner Ebenenversatz scheitert. Wo der Ebenenversatz gilt, müssen beide Verfahren dasselbe
//! Volumen liefern; am überstehenden Zapfen (G-007) wird die Wanddicke an jeder Ecke der Höhlung
//! geprüft.

use freo::kernel::{builders, csg, topology::Topology};
use freo::kernel::math::V3;
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::Sketch;

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

fn vol(p: &[freo::kernel::csg::CPolygon]) -> f64 {
    csg::signed_volume(p)
}

fn extrude(plane: PlaneRef, sk: Sketch, depth: f64) -> FeatureKind {
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(plane);
    e.sketch = sk;
    e.depth = Dim::v(depth);
    FeatureKind::Extrude(e)
}

fn polygon(pts: &[(f64, f64)]) -> Sketch {
    let mut s = Sketch::default();
    let ids: Vec<i64> = pts.iter().map(|p| s.add_point(glam::DVec2::new(p.0, p.1))).collect();
    for k in 0..ids.len() {
        s.add_line(ids[k], ids[(k + 1) % ids.len()]);
    }
    s
}

/// Inner shell (top face removed) both ways: plane offset and convex wall pieces.
fn both_ways(polys: &[freo::kernel::csg::CPolygon], th: &dyn Fn(&Topology, usize) -> Option<f64>) -> (f64, f64) {
    let t = Topology::new(polys);
    let thick = |f: usize| th(&t, f);
    let inner = builders::move_planes_checked(&t, &|f, n, w| match thick(f) {
        Some(x) => (n, w - x),
        None => (n, w + 10.0),
    })
    .expect("plane offset valid here");
    let a = vol(&csg::subtract(polys, &inner));
    let walls = builders::shell_walls(&t, &thick, false);
    let b = vol(&csg::intersect(polys, &walls));
    (a, b)
}

fn top_open(t: &Topology, f: usize, ztop: f64, th: f64) -> Option<f64> {
    let face = &t.faces[f];
    (!(face.planar && face.normal.z > 0.999 && (face.center.z - ztop).abs() < 1e-6)).then_some(th)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-7 * b.abs().max(1.0)
}

#[test]
fn same_as_plane_offset_on_a_box_an_l_and_a_chamfered_block() {
    // box 40 × 30 × 20
    let mut m = ModelData::new_part("A");
    m.features.push(feat(10, extrude(PlaneRef::Datum(FRONT_ID), Sketch::rect(40.0, 30.0, 0.0, 0.0), 20.0)));
    let r = regen::run(&m);
    let (a, b) = both_ways(&r.polys, &|t, f| top_open(t, f, 20.0, 2.0));
    assert!(close(a, b) && close(a, 24000.0 - 36.0 * 26.0 * 18.0), "box {a} {b}");
    // L profile (a reflex edge) and a chamfered outline (obtuse convex edges)
    for pts in [vec![(0.0, 0.0), (40.0, 0.0), (40.0, 15.0), (15.0, 15.0), (15.0, 30.0), (0.0, 30.0)], vec![(0.0, 0.0), (40.0, 0.0), (40.0, 20.0), (30.0, 30.0), (0.0, 30.0)]] {
        let mut m = ModelData::new_part("L");
        m.features.push(feat(10, extrude(PlaneRef::Datum(FRONT_ID), polygon(&pts), 20.0)));
        let r = regen::run(&m);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        let (a, b) = both_ways(&r.polys, &|t, f| top_open(t, f, 20.0, 2.0));
        assert!(close(a, b), "{pts:?}: plane offset {a}, wall pieces {b}");
        // closed shell (no face removed) as well
        let (a, b) = both_ways(&r.polys, &|_, _| Some(3.0));
        assert!(close(a, b), "closed {pts:?}: {a} vs {b}");
    }
}

#[test]
fn same_as_plane_offset_with_own_thickness_and_a_cylinder() {
    let mut m = ModelData::new_part("A");
    m.features.push(feat(10, extrude(PlaneRef::Datum(FRONT_ID), Sketch::rect(40.0, 30.0, 0.0, 0.0), 20.0)));
    let r = regen::run(&m);
    let (a, b) = both_ways(&r.polys, &|t, f| {
        let face = &t.faces[f];
        if face.normal.x > 0.999 {
            Some(5.0)
        } else {
            top_open(t, f, 20.0, 2.0)
        }
    });
    assert!(close(a, b) && close(a, 24000.0 - 33.0 * 26.0 * 18.0), "{a} {b}");
    let mut m = ModelData::new_part("C");
    m.features.push(feat(10, extrude(PlaneRef::Datum(FRONT_ID), Sketch::circle(15.0, 0.0, 0.0), 20.0)));
    let r = regen::run(&m);
    let (a, b) = both_ways(&r.polys, &|t, f| top_open(t, f, 20.0, 2.0));
    assert!(close(a, b), "cylinder {a} {b}");
}

#[test]
fn outward_walls_match_the_plane_offset() {
    let mut m = ModelData::new_part("A");
    m.features.push(feat(10, extrude(PlaneRef::Datum(FRONT_ID), polygon(&[(0.0, 0.0), (40.0, 0.0), (40.0, 15.0), (15.0, 15.0), (15.0, 30.0), (0.0, 30.0)]), 20.0)));
    let r = regen::run(&m);
    let t = Topology::new(&r.polys);
    let outer = builders::move_planes_checked(&t, &|_, n, w| (n, w + 2.0)).unwrap();
    let a = vol(&outer) - vol(&r.polys);
    let walls = builders::shell_walls(&t, &|_| Some(2.0), true);
    let b = vol(&csg::subtract(&walls, &r.polys));
    assert!(close(a, b), "outward {a} {b}");
}

/// Distance from p to a convex polygon.
fn poly_dist(p: V3, poly: &[V3], n: V3) -> f64 {
    let d = (p - poly[0]).dot(n);
    let q = p - n * d;
    let inside = (0..poly.len()).all(|k| (poly[(k + 1) % poly.len()] - poly[k]).cross(q - poly[k]).dot(n) >= -1e-9);
    if inside {
        return d.abs();
    }
    (0..poly.len())
        .map(|k| {
            let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
            let ab = b - a;
            let t = ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
            (a + ab * t - p).length()
        })
        .fold(f64::MAX, f64::min)
}

#[test]
fn overhanging_boss_is_shelled() {
    // block x −20…20, y −15…15, z 0…20; boss x 20…30, y −5…5, z −5…5 (flush corner at z = 0)
    let mut m = ModelData::new_part("S");
    m.features.push(feat(10, extrude(PlaneRef::Datum(FRONT_ID), Sketch::rect(40.0, 30.0, 0.0, 0.0), 20.0)));
    let mut d = DatumPlaneDef::builtin(PlaneKind::Offset);
    d.reference = Some(PlaneRef::Datum(RIGHT_ID));
    d.offset = Dim::v(20.0);
    m.features.push(feat(11, FeatureKind::DatumPlane(d)));
    m.features.push(feat(12, extrude(PlaneRef::Datum(11), Sketch::rect(10.0, 10.0, 0.0, 0.0), 10.0)));
    let r0 = regen::run(&m);
    assert!(r0.errors.is_empty());
    let solid = vol(&r0.polys);
    assert!(close(solid, 25000.0));
    let t = Topology::new(&r0.polys);
    let top = (0..t.faces.len()).find(|&f| t.faces[f].planar && t.faces[f].normal.z > 0.999 && (t.faces[f].center.z - 20.0).abs() < 1e-6).unwrap();
    m.features.push(feat(20, FeatureKind::Shell(ShellDef::new(vec![t.face_ref(top)], Dim::v(2.0)))));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(r.shell_fallback, vec![20], "built from wall pieces");
    let shelled = vol(&r.polys);
    let cavity = &r.tools[&20].polys;
    assert!(close(shelled + vol(cavity), solid), "shelled {shelled} + cavity {} = {solid}", vol(cavity));
    // the open box alone would leave 24000 − 36·26·18; the boss adds material but is hollowed too
    assert!(shelled > 24000.0 - 36.0 * 26.0 * 18.0 && shelled < 24000.0 - 36.0 * 26.0 * 18.0 + 1000.0, "{shelled}");
    // every corner of the cavity is at least a wall away from every kept face of the part
    let kept: Vec<(Vec<V3>, V3)> = t.polys.iter().enumerate().filter(|(pi, _)| t.poly_face[*pi] != top).map(|(pi, p)| (p.iter().map(|&v| t.positions[v]).collect(), t.planes[pi].n)).collect();
    let mut worst = f64::MAX;
    for p in cavity.iter().flat_map(|p| p.v.iter()) {
        if p.p.z > 20.0 - 1e-6 {
            continue; // the open top
        }
        for (poly, n) in &kept {
            worst = worst.min(poly_dist(p.p, poly, *n));
        }
    }
    assert!(worst > 2.0 - 1e-6, "thinnest wall {worst}");
    // the shell no longer fails, and stays a valid solid after saving and reloading
    let back: ModelData = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
    assert!(close(vol(&regen::run(&back).polys), shelled));
}

#[test]
fn draft_through_the_checked_plane_offset() {
    // box 40 × 30 × 20; the +X face drafted 5° about VORNE (z = 0): a wedge of 20·20·tan5°/2
    // across the 30 mm depth leaves or joins the part
    let mut m = ModelData::new_part("D");
    m.features.push(feat(10, extrude(PlaneRef::Datum(FRONT_ID), Sketch::rect(40.0, 30.0, 0.0, 0.0), 20.0)));
    let r = regen::run(&m);
    let t = &r.topo;
    let f = (0..t.faces.len()).find(|&f| t.faces[f].planar && t.faces[f].normal.x > 0.999).unwrap();
    let FeatureKind::Draft(mut d) = FeatureKind::new_draft() else { unreachable!() };
    d.faces = vec![t.face_ref(f)];
    d.hinge = Some(PlaneRef::Datum(FRONT_ID));
    m.features.push(feat(20, FeatureKind::Draft(d)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let wedge = 0.5 * 20.0 * 20.0 * 5f64.to_radians().tan() * 30.0;
    let v = vol(&r.polys);
    assert!(close((v - 24000.0).abs(), wedge), "{v}: change {} vs wedge {wedge}", v - 24000.0);
}
