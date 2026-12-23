//! The exact B-rep boolean (`kernel::brep::boolean`) through regeneration: features whose tool
//! and solid both have an exact body are combined on the true surfaces, and the result is the
//! solid the polygon kernel gives, with exact faces and edges.
//!
//! One test: it switches `SW_NO_BREP_BOOL`, which other tests in this binary would see.

use freo::kernel::csg::signed_volume;
use freo::kernel::math::V3;
use freo::model::features::*;
use freo::model::regen;

fn feat(id: u64, name: &str, kind: FeatureKind) -> Feature {
    Feature { id, name: name.into(), suppressed: false, hidden: false, kind }
}

/// The bracket without its pattern, the first hole mirrored across RECHTS instead.
fn bracket_with_mirrored_hole() -> ModelData {
    let mut m = freo::app::demo::bracket();
    m.name = "MIRROR-HOLE".into();
    m.features.retain(|f| f.id != 13);
    m.features.push(feat(15, "Spiegeln 1", FeatureKind::Mirror(MirrorDef { plane: Some(PlaneRef::Datum(RIGHT_ID)), features: vec![12] })));
    m.next_id = 20;
    m
}

/// The bracket mirrored whole across its right side face: two brackets sharing that face.
fn bracket_mirrored_whole() -> ModelData {
    let mut m = freo::app::demo::bracket();
    m.name = "MIRROR-ALL".into();
    let face = PlaneRef::Face(FaceRef { point: V3::new(60.0, 10.0, 0.0), normal: V3::X, owner: None, key: None });
    m.features.push(feat(15, "Spiegeln 1", FeatureKind::Mirror(MirrorDef { plane: Some(face), features: vec![] })));
    m.next_id = 20;
    m
}

/// The closed edge chain whose points all lie at height y, with the radius about the y axis
/// closest to `r`.
fn rim(m: &ModelData, y: f64, r: f64) -> freo::kernel::topology::EdgeRef {
    let res = regen::run(m);
    let t = &res.topo;
    let radius = |i: usize| t.chains[i].points.iter().map(|p| (p.x * p.x + p.z * p.z).sqrt()).sum::<f64>() / t.chains[i].points.len() as f64;
    let i = (0..t.chains.len())
        .filter(|&i| t.chains[i].closed && t.chains[i].points.iter().all(|p| (p.y - y).abs() < 1e-6))
        .min_by(|&a, &b| (radius(a) - r).abs().total_cmp(&(radius(b) - r).abs()))
        .expect("rim");
    t.edge_ref(i)
}

/// The straight edge chain nearest `near`.
fn straight(m: &ModelData, near: V3) -> freo::kernel::topology::EdgeRef {
    let res = regen::run(m);
    let t = &res.topo;
    let i = (0..t.chains.len()).filter(|&i| !t.chains[i].closed).min_by(|&a, &b| t.chains[a].distance_to(near).total_cmp(&t.chains[b].distance_to(near))).expect("edge");
    t.edge_ref(i)
}

/// The bracket with its boss rounded at the top (convex circle) and at its foot (concave
/// circle), and the plate's front top edge chamfered (straight).
fn bracket_rounded_and_chamfered() -> ModelData {
    let mut m = freo::app::demo::bracket();
    m.name = "BLENDS".into();
    let res = regen::run(&m);
    // the boss's radius: the largest closed chain at its top
    let top = res.topo.chains.iter().filter(|c| c.closed && c.points.iter().all(|p| (p.y - 50.0).abs() < 1e-6)).map(|c| c.points.iter().map(|p| (p.x * p.x + p.z * p.z).sqrt()).fold(0.0, f64::max)).fold(0.0, f64::max);
    let FeatureKind::Round(mut rd) = FeatureKind::new_round() else { unreachable!() };
    rd.sets[0].edges = vec![rim(&m, 50.0, top)];
    rd.sets[0].radius = Dim::v(2.0);
    let mut foot = RoundSet::new(3.0);
    foot.edges = vec![rim(&m, 20.0, top)];
    rd.sets.push(foot);
    m.features.push(feat(15, "Rundung 1", FeatureKind::Round(rd)));
    let FeatureKind::Chamfer(mut ch) = FeatureKind::new_chamfer() else { unreachable!() };
    ch.primary.edges = vec![straight(&m, V3::new(0.0, 20.0, 40.0))];
    ch.primary.d1 = Dim::v(4.0);
    m.features.push(feat(16, "Fase 1", FeatureKind::Chamfer(ch)));
    m.next_id = 20;
    m
}

#[test]
fn demo_parts_are_built_on_exact_bodies_and_match_the_polygon_kernel() {
    for m in [freo::app::demo::bracket(), freo::app::demo::heavy_part(), bracket_with_mirrored_hole(), bracket_mirrored_whole(), bracket_rounded_and_chamfered()] {
        std::env::remove_var("SW_NO_BREP_BOOL");
        let r = regen::run(&m);
        assert!(r.errors.is_empty(), "{}: {:?}", m.name, r.errors);
        // every solid feature: the 60-hole pattern of the heavy part and the mirrors included
        let solids: Vec<u64> = m.features.iter().filter(|f| !matches!(f.kind, FeatureKind::DatumPlane(_) | FeatureKind::Csys)).map(|f| f.id).collect();
        assert_eq!(r.exact_booleans, solids, "{}: every solid feature on the exact path", m.name);
        let mask = (1u32 << freo::kernel::topology::BODY_SHIFT) - 1;
        let exact = r.topo.faces.iter().filter(|f| f.polys.first().is_some_and(|&p| r.exact_surfaces.contains_key(&(r.topo.tags[p] & mask)))).count();
        assert_eq!(exact, r.topo.faces.len(), "{}: every face exact", m.name);

        std::env::set_var("SW_NO_BREP_BOOL", "1");
        let p = regen::run(&m);
        std::env::remove_var("SW_NO_BREP_BOOL");
        assert!(p.exact_booleans.is_empty());
        let (ve, vp) = (signed_volume(&r.polys), signed_volume(&p.polys));
        println!("{}: exact {ve}, polygon {vp}, {} faces", m.name, r.topo.faces.len());
        if m.name == "BLENDS" {
            // the polygon kernel loses the concave round at the boss's foot (its faces stay
            // plate and boss): check against the volumes worked out by hand instead
            let base = signed_volume(&regen::run(&freo::app::demo::bracket()).polys);
            let big_r = 18.0;
            // square of side r less the quarter disc, its centroid q from the corner
            let corner = |r: f64| {
                let area = r * r * (1.0 - std::f64::consts::PI / 4.0);
                let q = (r * r * r / 2.0 - std::f64::consts::PI * r * r / 4.0 * (r - 4.0 * r / (3.0 * std::f64::consts::PI))) / area;
                (area, q)
            };
            let (a2, q2) = corner(2.0);
            let (a3, q3) = corner(3.0);
            let tau = std::f64::consts::TAU;
            let want = base - a2 * tau * (big_r - q2) + a3 * tau * (big_r + q3) - 0.5 * 4.0 * 4.0 * 120.0;
            assert!((ve - want).abs() < 1e-3 * want, "BLENDS: exact {ve} vs worked out {want}");
            println!("BLENDS: worked out {want}");
            continue;
        }
        assert!((ve - vp).abs() < 2e-3 * vp, "{}: exact path {ve} vs polygon kernel {vp}", m.name);
        assert_eq!(r.topo.faces.len(), p.topo.faces.len(), "{}: same faces", m.name);
    }
}
