//! Erzeugerschlüssel für Rundungs-, Fasen- und Schalenflächen (AP-1e): eine Rundungsfläche
//! merkt sich die beiden Flächen ihrer Kante, eine Schalenwand die Fläche, von der sie versetzt
//! ist. Referenzen darauf finden nach Maßänderungen dieselbe Fläche wieder, auch wenn eine
//! gleich orientierte Fläche desselben KE näher liegt; Referenzwerte sind Achslagen und Höhen
//! aus den Skizzenmaßen (exakt).

use freo::kernel::builders::{KEY_CHAMFER, KEY_ROUND, KEY_SHELL};
use freo::kernel::math::V3;
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::Sketch;
use glam::DVec2 as V2;

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

fn family(k: u64) -> u64 {
    k & !0xFFFF_FFFF_FFFF
}

/// Stepped profile on VORNE, 20 deep: high step x 0…20 up to y 30, low step x 20…`x_out` up
/// to y 10. Returns the model and the ids of the low step's outer corner points.
fn stepped(x_out: f64) -> (ModelData, [i64; 2]) {
    let mut s = Sketch::default();
    let pts = [V2::new(0.0, 0.0), V2::new(x_out, 0.0), V2::new(x_out, 10.0), V2::new(20.0, 10.0), V2::new(20.0, 30.0), V2::new(0.0, 30.0)];
    let ids: Vec<i64> = pts.iter().map(|p| s.add_point(*p)).collect();
    for i in 0..ids.len() {
        s.add_line(ids[i], ids[(i + 1) % ids.len()]);
    }
    let mut m = ModelData::new_part("K");
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(FRONT_ID));
    e.sketch = s;
    e.depth = Dim::v(20.0);
    m.features.push(feat(10, FeatureKind::Extrude(e)));
    (m, [ids[1], ids[2]])
}

fn set_x_out(m: &mut ModelData, ids: [i64; 2], x: f64) {
    if let FeatureKind::Extrude(e) = &mut m.features.iter_mut().find(|f| f.id == 10).unwrap().kind {
        for p in e.sketch.points.iter_mut() {
            if ids.contains(&p.id) {
                p.p.x = x;
            }
        }
    }
}

/// The two convex edges along Z between a +Y and a +X face: (40, 10) and (20, 30).
fn step_edges(r: &regen::RegenResult) -> Vec<freo::kernel::topology::EdgeRef> {
    let t = &r.topo;
    let mut v: Vec<usize> = (0..t.chains.len())
        .filter(|&i| {
            let c = &t.chains[i];
            let along_z = !c.closed && (c.points[0] - *c.points.last().unwrap()).normalize().z.abs() > 0.999;
            let m = c.mid();
            along_z && c.convex && ((m.x - 40.0).abs() < 1e-9 && (m.y - 10.0).abs() < 1e-9 || (m.x - 20.0).abs() < 1e-9 && (m.y - 30.0).abs() < 1e-9)
        })
        .collect();
    v.sort_by(|a, b| t.chains[*b].mid().x.partial_cmp(&t.chains[*a].mid().x).unwrap());
    v.iter().map(|&i| t.edge_ref(i)).collect()
}

fn curved_faces_of(r: &regen::RegenResult, owner: u64) -> Vec<usize> {
    let t = &r.topo;
    (0..t.faces.len()).filter(|&f| !t.faces[f].planar && t.face_owner(f) == Some(owner)).collect()
}

fn axis_of(r: &regen::RegenResult, id: u64) -> (V3, V3) {
    let a = r.axes.iter().find(|a| a.feature == id).unwrap_or_else(|| panic!("no axis; errors {:?}", r.errors));
    (a.point, a.dir)
}

#[test]
fn round_faces_keep_their_edge() {
    let (mut m, outer) = stepped(40.0);
    let edges = step_edges(&regen::run(&m));
    assert_eq!(edges.len(), 2);
    let FeatureKind::Round(mut rd) = FeatureKind::new_round() else { unreachable!() };
    rd.sets[0].edges = edges.clone();
    rd.sets[0].radius = Dim::v(2.0);
    m.features.push(feat(11, FeatureKind::Round(rd)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let t = &r.topo;
    let faces = curved_faces_of(&r, 11);
    assert_eq!(faces.len(), 2);
    let keys: Vec<u64> = faces.iter().map(|&f| t.face_key(f).expect("round faces carry a key")).collect();
    assert!(keys.iter().all(|k| family(*k) == KEY_ROUND));
    assert_ne!(keys[0], keys[1], "two rounds of one feature are told apart");
    // the axis of the low step's round: centre (38, 8)
    let low = *faces.iter().find(|&&f| t.faces[f].center.x > 30.0).unwrap();
    let fr = t.surface_ref(low);
    let mut ax = DatumAxisDef::new(AxisKind::Surface);
    ax.face = Some(fr);
    m.features.push(feat(12, FeatureKind::DatumAxis(ax)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let (p, d) = axis_of(&r, 12);
    assert!(d.z.abs() > 1.0 - 1e-9 && (p.x - 38.0).abs() < 1e-6 && (p.y - 8.0).abs() < 1e-6, "{p:?}");

    // the low step grows to x = 80: its round (78, 8) is now farther from the stored point than
    // the high step's round (18, 28), which faces the same way
    set_x_out(&mut m, outer, 80.0);
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let (p, _) = axis_of(&r, 12);
    assert!((p.x - 78.0).abs() < 1e-6 && (p.y - 8.0).abs() < 1e-6, "axis follows its round: {p:?}");

    // control: without the key the nearer round of the high step is taken
    let mut nokey = m.clone();
    if let FeatureKind::DatumAxis(a) = &mut nokey.features.iter_mut().find(|f| f.id == 12).unwrap().kind {
        a.face.as_mut().unwrap().key = None;
    }
    let (p, _) = axis_of(&regen::run(&nokey), 12);
    assert!((p.x - 18.0).abs() < 1e-6 && (p.y - 28.0).abs() < 1e-6, "positional match takes the other round: {p:?}");
}

#[test]
fn chamfer_faces_carry_keys() {
    let (mut m, _) = stepped(40.0);
    let edges = step_edges(&regen::run(&m));
    let FeatureKind::Chamfer(mut c) = FeatureKind::new_chamfer() else { unreachable!() };
    c.primary.edges = edges;
    m.features.push(feat(11, FeatureKind::Chamfer(c)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let t = &r.topo;
    let mut keys: Vec<u64> = (0..t.faces.len()).filter(|&f| t.face_owner(f) == Some(11)).filter_map(|f| t.face_key(f)).collect();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert!(keys.iter().all(|k| family(*k) == KEY_CHAMFER));
}

/// The polygon booleans place offset walls to within the topology's weld tolerance
/// (max(2e-8 · diagonal, 1e-6) = 1e-6 mm for this part), not exactly.
const WELD: f64 = 1e-6;

/// Box 40 × 40 × 20 (z 0…20) shelled 2 thick, open at the top; a 6 × 6 × 3 block on the floor.
fn shelled() -> ModelData {
    let mut m = ModelData::new_part("S");
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(FRONT_ID));
    e.sketch = Sketch::rect(40.0, 40.0, 0.0, 0.0);
    e.depth = Dim::v(20.0);
    m.features.push(feat(10, FeatureKind::Extrude(e)));
    let r = regen::run(&m);
    let t = &r.topo;
    let top = (0..t.faces.len()).find(|&f| t.faces[f].planar && t.faces[f].normal.z > 0.999).unwrap();
    m.features.push(feat(11, FeatureKind::Shell(ShellDef::new(vec![t.face_ref(top)], Dim::v(2.0)))));
    m
}

#[test]
fn shell_walls_belong_to_the_shell() {
    let mut m = shelled();
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let t = &r.topo;
    let face_at = |n: V3, along: f64| (0..t.faces.len()).find(|&f| t.faces[f].planar && t.faces[f].normal.dot(n) > 0.999 && (t.faces[f].center.dot(n) - along).abs() < WELD).unwrap();
    // outer +X face (x = 20) belongs to the extrusion, the inner wall facing −X (x = 18) to the shell
    let outer = face_at(V3::X, 20.0);
    let inner = face_at(-V3::X, -18.0);
    assert_eq!(t.face_owner(outer), Some(10));
    assert_eq!(t.face_owner(inner), Some(11));
    assert_eq!(family(t.face_key(inner).unwrap()), KEY_SHELL);
    // the floor (z = 2, facing +Z), offset from the bottom cap
    let floor = face_at(V3::Z, 2.0);
    assert_eq!(t.face_owner(floor), Some(11));
    let fr = t.face_ref(floor);
    let FeatureKind::Extrude(mut b) = FeatureKind::new_extrude() else { unreachable!() };
    b.plane = Some(PlaneRef::Face(fr));
    b.sketch = Sketch::rect(6.0, 6.0, 0.0, 0.0);
    b.depth = Dim::v(3.0);
    m.features.push(feat(12, FeatureKind::Extrude(b)));
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!((r.frames[&12].origin.z - 2.0).abs() < WELD);
    // thicker shell: the block follows the floor to z = 4
    if let FeatureKind::Shell(s) = &mut m.features.iter_mut().find(|f| f.id == 11).unwrap().kind {
        s.thickness = Dim::v(4.0);
    }
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!((r.frames[&12].origin.z - 4.0).abs() < WELD, "{:?}", r.frames[&12].origin);
    // shell suppressed: the floor is gone and the block says so instead of moving elsewhere
    m.features.iter_mut().find(|f| f.id == 11).unwrap().suppressed = true;
    let r = regen::run(&m);
    assert!(r.errors.contains_key(&12), "missing floor reported; frames {:?}", r.frames.get(&12).map(|f| f.origin));
}

