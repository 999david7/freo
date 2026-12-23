//! Schale: Nicht-Standard-Dicke einzelner Flächen (eben und gekrümmt) und Dicke nach außen,
//! geprüft an exakten Volumina eines Quaders; Speichern/Laden und alte Dateien.

use freo::kernel::math::V3;
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::{SkKind, Sketch};
use glam::DVec2 as V2;

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

/// 40 × 30 × 20 block on VORNE: x −20…20, y −15…15, z 0…20.
fn block() -> ModelData {
    let mut m = ModelData::new_part("S");
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(FRONT_ID));
    e.sketch = Sketch::rect(40.0, 30.0, 0.0, 0.0);
    e.depth = Dim::v(20.0);
    m.features.push(feat(10, FeatureKind::Extrude(e)));
    m
}

fn volume(r: &regen::RegenResult) -> f64 {
    r.polys.iter().map(|p| {
        let v: Vec<V3> = p.v.iter().map(|x| x.p).collect();
        (1..v.len() - 1).map(|k| v[0].dot(v[k].cross(v[k + 1]))).sum::<f64>() / 6.0
    }).sum()
}

/// Volumes agree up to the floating-point noise of the polygon booleans (relative 1e-8).
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-8 * b.abs()
}

fn face(r: &regen::RegenResult, n: V3, at: f64) -> FaceRef {
    let t = &r.topo;
    let f = (0..t.faces.len()).find(|&f| t.faces[f].planar && t.faces[f].normal.dot(n) > 0.999 && (t.faces[f].center.dot(n) - at).abs() < 1e-6).expect("face");
    t.face_ref(f)
}

fn shell(m: &mut ModelData, d: ShellDef) {
    m.features.push(feat(20, FeatureKind::Shell(d)));
}

#[test]
fn open_box_and_a_thicker_wall() {
    let mut m = block();
    let r0 = regen::run(&m);
    let top = face(&r0, V3::Z, 20.0);
    let right = face(&r0, V3::X, 20.0);
    shell(&mut m, ShellDef::new(vec![top], Dim::v(2.0)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(volume(&r), 24000.0 - 36.0 * 26.0 * 18.0), "{}", volume(&r));

    // the +X wall 5 mm thick: inner x −18…15
    if let FeatureKind::Shell(d) = &mut m.features.last_mut().unwrap().kind {
        d.other.push(ShellFaceThickness { face: right, thickness: Dim::v(5.0) });
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(volume(&r), 24000.0 - 33.0 * 26.0 * 18.0), "{}", volume(&r));

    // the block gets deeper: the wall keeps its own thickness (inner z 2…40)
    if let FeatureKind::Extrude(x) = &mut m.features.iter_mut().find(|f| f.id == 10).unwrap().kind {
        x.depth = Dim::v(40.0);
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(volume(&r), 48000.0 - 33.0 * 26.0 * 38.0), "{}", volume(&r));
}

#[test]
fn thickness_outward_keeps_the_original_as_the_inside() {
    let mut m = block();
    let r0 = regen::run(&m);
    let top = face(&r0, V3::Z, 20.0);
    let mut d = ShellDef::new(vec![top], Dim::v(2.0));
    d.outward = true;
    shell(&mut m, d);
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    // outer x −22…22, y −17…17, z −2…20 minus the original block
    assert!(close(volume(&r), 44.0 * 34.0 * 22.0 - 24000.0), "{}", volume(&r));
    let (lo, hi) = r.polys.iter().flat_map(|p| p.v.iter().map(|x| x.p)).fold((V3::splat(f64::MAX), V3::splat(f64::MIN)), |(a, b), v| (a.min(v), b.max(v)));
    assert!((lo - V3::new(-22.0, -17.0, -2.0)).length() < 1e-6 && (hi - V3::new(22.0, 17.0, 20.0)).length() < 1e-6);
}

#[test]
fn curved_wall_with_its_own_thickness() {
    // cylinder r = 10 on OBEN, height 30 (y 0…30), open at the top
    let mut m = ModelData::new_part("C");
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(TOP_ID));
    let mut s = Sketch::default();
    let c = s.add_point(V2::ZERO);
    s.add_entity(SkKind::Circle, vec![c], 10.0, false, false);
    e.sketch = s;
    e.depth = Dim::v(30.0);
    m.features.push(feat(10, FeatureKind::Extrude(e)));
    let r0 = regen::run(&m);
    let t = &r0.topo;
    let top = face(&r0, V3::Y, 30.0);
    let side = freo::model::flex::face_ref(t, (0..t.faces.len()).find(|&f| !t.faces[f].planar).unwrap());
    let mut d = ShellDef::new(vec![top], Dim::v(1.0));
    d.other.push(ShellFaceThickness { face: side, thickness: Dim::v(3.0) });
    shell(&mut m, d);
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    // every vertex is on the outside (r = 10) or on the inner wall (7 ≤ r ≤ 7/cos(half facet angle))
    // vertices of the wall facets (horizontal normals)
    let radii: Vec<f64> = r.polys.iter().filter(|p| p.plane.n.y.abs() < 1e-6).flat_map(|p| p.v.iter().map(|x| x.p)).map(|v| (v.x * v.x + v.z * v.z).sqrt()).collect();
    let inner = radii.iter().cloned().fold(f64::MAX, f64::min);
    assert!(inner > 6.95 && inner < 7.05, "inner wall at r = 7: {inner}");
    // outer wall points may sit on a facet chord (sagitta < 0.05 mm at this tessellation)
    assert!(radii.iter().all(|&q| q < 7.2 || q > 9.95), "nothing between the walls: {:?}", radii.iter().find(|&&q| q >= 7.2 && q <= 9.95));
    // the floor is 1 mm: the inner wall starts at y = 1
    let floor = r.polys.iter().filter(|p| p.plane.n.y.abs() < 1e-6).flat_map(|p| p.v.iter().map(|x| x.p)).filter(|v| (v.x * v.x + v.z * v.z).sqrt() < 7.5).map(|v| v.y).fold(f64::MAX, f64::min);
    assert!((floor - 1.0).abs() < 1e-6, "{floor}");
}

#[test]
fn invalid_thicknesses_are_reported() {
    let mut m = block();
    let r0 = regen::run(&m);
    let top = face(&r0, V3::Z, 20.0);
    let mut d = ShellDef::new(vec![top], Dim::v(2.0));
    d.other.push(ShellFaceThickness { face: top, thickness: Dim::v(3.0) });
    shell(&mut m, d);
    assert!(regen::run(&m).errors.get(&20).is_some_and(|e| e.contains("entfernte Fläche")));
    if let FeatureKind::Shell(d) = &mut m.features.last_mut().unwrap().kind {
        d.other[0] = ShellFaceThickness { face: face(&r0, V3::X, 20.0), thickness: Dim::v(0.0) };
    }
    assert!(regen::run(&m).errors.get(&20).is_some_and(|e| e.contains("positiv")));
}

#[test]
fn shells_save_and_old_files_load() {
    let old: ShellDef = serde_json::from_str(r#"{"faces":[],"thickness":"2"}"#).unwrap();
    assert_eq!(old, ShellDef::new(vec![], Dim::v(2.0)));
    let mut m = block();
    let r0 = regen::run(&m);
    let mut d = ShellDef::new(vec![face(&r0, V3::Z, 20.0)], Dim::v(2.0));
    d.outward = true;
    d.other.push(ShellFaceThickness { face: face(&r0, V3::X, 20.0), thickness: Dim::v(4.0) });
    shell(&mut m, d);
    let back: ModelData = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
    assert_eq!(back, m);
    assert!((volume(&regen::run(&back)) - volume(&regen::run(&m))).abs() < 1e-9);
}

#[test]
fn mcp_shell_with_options() {
    let mut s = freo::mcp::Session::new();
    let call = |s: &mut freo::mcp::Session, n: &str, a: serde_json::Value| s.call(n, a.as_object().unwrap()).map_err(|e| format!("{n}: {e}"));
    call(&mut s, "new_part", serde_json::json!({ "name": "S" })).unwrap();
    call(&mut s, "add_extrude", serde_json::json!({ "plane": "FRONT", "shapes": [{ "type": "rect", "width": 40, "height": 30 }], "depth": 20 })).unwrap();
    call(&mut s, "add_shell", serde_json::json!({ "faces": ["+Z"], "thickness": 2, "other_thickness": [{ "face": "+X", "thickness": 5 }], "outward": false })).unwrap();
    assert!(close(volume(s.result()), 24000.0 - 33.0 * 26.0 * 18.0), "{}", volume(s.result()));
}

/// The block with a 10 × 10 × 10 boss on its +X face (x 20…30, y −5…5, z 5…15).
fn block_with_boss() -> ModelData {
    let mut m = block();
    let mut d = DatumPlaneDef::builtin(PlaneKind::Offset);
    d.reference = Some(PlaneRef::Datum(RIGHT_ID));
    d.offset = Dim::v(20.0);
    m.features.push(feat(11, FeatureKind::DatumPlane(d)));
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(11));
    // on RIGHT sketch x → −Z, y → Y
    e.sketch = Sketch::rect(10.0, 10.0, -10.0, 0.0);
    e.depth = Dim::v(10.0);
    m.features.push(feat(12, FeatureKind::Extrude(e)));
    m
}

#[test]
fn excluded_faces_keep_a_boss_solid() {
    let mut m = block_with_boss();
    let r0 = regen::run(&m);
    assert!(r0.errors.is_empty(), "{:?}", r0.errors);
    assert!(close(volume(&r0), 24000.0 + 1000.0));
    let top = face(&r0, V3::Z, 20.0);
    let boss_end = face(&r0, V3::X, 30.0);
    // plain shell: the boss is hollowed too
    shell(&mut m, ShellDef::new(vec![top], Dim::v(2.0)));
    let hollow = volume(&regen::run(&m));
    let open_box = 24000.0 - 36.0 * 26.0 * 18.0;
    assert!(hollow < open_box + 1000.0 - 100.0, "boss hollowed: {hollow}");
    // excluded: the boss stays solid, the box wall behind it stays 2 mm
    if let FeatureKind::Shell(d) = &mut m.features.last_mut().unwrap().kind {
        d.excluded = vec![boss_end];
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(volume(&r), open_box + 1000.0), "{} vs {}", volume(&r), open_box + 1000.0);
    // follows a change of the boss length (10 → 15)
    if let FeatureKind::Extrude(e) = &mut m.features.iter_mut().find(|f| f.id == 12).unwrap().kind {
        e.depth = Dim::v(15.0);
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(volume(&r), open_box + 1500.0), "{}", volume(&r));
}

#[test]
fn excluded_faces_errors_and_saving() {
    let mut m = block_with_boss();
    let r0 = regen::run(&m);
    let top = face(&r0, V3::Z, 20.0);
    let base_side = face(&r0, V3::Y, 15.0);
    // a face of the base block: the block stays solid and only the boss is hollowed, its
    // 6 × 6 × 6 interior (x 22…28) a wall away from the grown block
    shell(&mut m, ShellDef { excluded: vec![base_side], ..ShellDef::new(vec![top], Dim::v(2.0)) });
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(close(volume(&r), 25000.0 - 216.0), "{}", volume(&r));
    // on the plain block the same leaves no cavity at all
    let mut b = block();
    let rb = regen::run(&b);
    let (bt, bs) = (face(&rb, V3::Z, 20.0), face(&rb, V3::Y, 15.0));
    shell(&mut b, ShellDef { excluded: vec![bs], ..ShellDef::new(vec![bt], Dim::v(2.0)) });
    assert!(regen::run(&b).errors.get(&20).is_some_and(|e| e.contains("ganze Teil")), "{:?}", regen::run(&b).errors);
    // a removed face cannot be excluded
    if let FeatureKind::Shell(d) = &mut m.features.last_mut().unwrap().kind {
        d.excluded = vec![top];
    }
    assert!(regen::run(&m).errors.get(&20).is_some_and(|e| e.contains("entfernte")));
    // not with outward thickness
    let boss_end = face(&r0, V3::X, 30.0);
    if let FeatureKind::Shell(d) = &mut m.features.last_mut().unwrap().kind {
        d.excluded = vec![boss_end];
        d.outward = true;
    }
    assert!(regen::run(&m).errors.get(&20).is_some_and(|e| e.contains("Nach außen")));
    // saved and loaded; files without the field still load
    let back: ModelData = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
    assert_eq!(back, m);
    let old: ShellDef = serde_json::from_str(&serde_json::to_string(&ShellDef::new(vec![top], Dim::v(2.0))).unwrap()).unwrap();
    assert!(old.excluded.is_empty());
    assert!(!serde_json::to_string(&old).unwrap().contains("excluded"));
}

#[test]
fn mcp_shell_exclude() {
    let mut s = freo::mcp::Session::new();
    let call = |s: &mut freo::mcp::Session, n: &str, a: serde_json::Value| s.call(n, a.as_object().unwrap()).map(|_| ()).map_err(|e| format!("{n}: {e}"));
    call(&mut s, "new_part", serde_json::json!({ "name": "S" })).unwrap();
    call(&mut s, "add_extrude", serde_json::json!({ "plane": "FRONT", "shapes": [{ "type": "rect", "width": 40, "height": 30 }], "depth": 20 })).unwrap();
    call(&mut s, "add_extrude", serde_json::json!({ "plane": "+X", "shapes": [{ "type": "rect", "width": 10, "height": 10, "cx": -10 }], "depth": 10 })).unwrap();
    call(&mut s, "add_shell", serde_json::json!({ "faces": "+Z", "thickness": 2, "exclude": "+X" })).unwrap();
    let v = volume(s.result());
    assert!(close(v, 24000.0 - 36.0 * 26.0 * 18.0 + 1000.0), "{v}");
}

/// A boss sticking out below the block (z −5…5): the plane offset of the shell is contradictory
/// at the corner where the boss's back face and the block's +X face meet with opposite normals.
/// This used to make the polygon boolean grow without bound (all memory, G-007); the boolean now
/// always terminates, and the shell is built from convex wall pieces instead.
#[test]
fn overhanging_boss_shells_without_a_hang() {
    let mut s = freo::mcp::Session::new();
    let call = |s: &mut freo::mcp::Session, n: &str, a: serde_json::Value| s.call(n, a.as_object().unwrap()).map(|_| ()).map_err(|e| format!("{n}: {e}"));
    call(&mut s, "new_part", serde_json::json!({ "name": "S" })).unwrap();
    call(&mut s, "add_extrude", serde_json::json!({ "plane": "FRONT", "shapes": [{ "type": "rect", "width": 40, "height": 30 }], "depth": 20 })).unwrap();
    call(&mut s, "add_extrude", serde_json::json!({ "plane": "+X", "shapes": [{ "type": "rect", "width": 10, "height": 10 }], "depth": 10 })).unwrap();
    let solid = volume(s.result());
    let polys = s.result().polys.clone();

    // the boolean itself terminates on the contradictory plane-offset body
    let t = freo::kernel::topology::Topology::new(&polys);
    let top = (0..t.faces.len()).find(|&f| t.faces[f].planar && t.faces[f].normal.z > 0.999 && (t.faces[f].center.z - 20.0).abs() < 1e-6).unwrap();
    assert!(freo::kernel::builders::move_planes_checked(&t, &|f, n, w| if f == top { (n, w + 3.0) } else { (n, w - 2.0) }).is_err());
    let bad = freo::kernel::builders::move_planes(&t, &|f, n, w| if f == top { (n, w + 3.0) } else { (n, w - 2.0) });
    let out = freo::kernel::csg::subtract(&polys, &bad);
    assert!(!out.is_empty() && out.len() < 10_000, "{}", out.len());

    // and the shell is built
    call(&mut s, "add_shell", serde_json::json!({ "faces": "+Z", "thickness": 2 })).unwrap();
    let id = s.data().features.last().unwrap().id;
    let r = s.result();
    assert_eq!(r.shell_fallback, vec![id]);
    let v = volume(r);
    assert!(v > 24000.0 - 36.0 * 26.0 * 18.0 && v < solid, "{v}");
}
