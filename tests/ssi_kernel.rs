//! The surface–surface intersection kernel (`kernel::ssi`) through the application: edges where
//! two exact faces meet are exported to STEP on the curve the two surfaces share, and read back
//! onto both surfaces.

use freo::kernel::brep::Surface;
use freo::kernel::math::*;
use freo::kernel::ssi::{self, Field};
use freo::model::features::*;
use freo::model::regen;
use freo::model::step_export;
use freo::model::step_import;
use freo::sketch::sketch::Sketch;

fn feat(id: u64, kind: FeatureKind) -> Feature {
    Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
}

fn extrude(plane: u64, sk: Sketch, depth: f64, remove: bool, sym: bool) -> FeatureKind {
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(plane));
    e.sketch = sk;
    e.depth = Dim::v(depth);
    e.remove = remove;
    if sym {
        e.depth_type = DepthType::Symmetric;
    }
    FeatureKind::Extrude(e)
}

fn polygon(pts: &[(f64, f64)]) -> Sketch {
    let mut s = Sketch::default();
    let ids: Vec<i64> = pts.iter().map(|&(x, y)| s.add_point(V2::new(x, y))).collect();
    for k in 0..ids.len() {
        s.add_line(ids[k], ids[(k + 1) % ids.len()]);
    }
    s
}

/// A vertical boss (radius 10 about Y, 40 high) drilled across by a hole of radius 4 along Z.
fn cross_drilled() -> ModelData {
    let mut m = ModelData::new_part("KREUZ");
    m.features.push(feat(10, extrude(TOP_ID, Sketch::circle(10.0, 0.0, 0.0), 40.0, false, false)));
    m.features.push(feat(11, extrude(FRONT_ID, Sketch::circle(4.0, 0.0, 20.0), 30.0, true, true)));
    m
}

/// The same boss cut off at a slant by a plane.
fn slanted() -> ModelData {
    let mut m = ModelData::new_part("SCHRAEG");
    m.features.push(feat(10, extrude(TOP_ID, Sketch::circle(10.0, 0.0, 0.0), 40.0, false, false)));
    m.features.push(feat(11, extrude(FRONT_ID, polygon(&[(-30.0, 25.0), (30.0, 35.0), (30.0, 60.0), (-30.0, 60.0)]), 60.0, true, true)));
    m
}

fn export(m: &ModelData) -> String {
    let r = regen::run(m);
    assert!(r.errors.is_empty(), "{}: {:?}", m.name, r.errors);
    step_export::step_text(&r, &m.name, "x.stp").expect("exact export")
}

#[test]
fn slanted_cut_exports_a_true_ellipse() {
    let text = export(&slanted());
    assert!(text.contains("ELLIPSE('',#"), "the plane cuts the cylinder in an ellipse");
    let im = step_import::import(&text).expect("reimport");
    assert_eq!(im.solids, 1);
}

/// The cubic B-spline edge curves of a STEP text (control points and knots), parsed directly.
fn bspline_edges(text: &str) -> Vec<freo::kernel::spline::NurbsCurve> {
    use std::collections::HashMap;
    let mut ents: HashMap<u64, String> = HashMap::new();
    for line in text.lines() {
        if let Some((id, body)) = line.strip_prefix('#').and_then(|l| l.split_once('=')) {
            ents.insert(id.parse().unwrap(), body.trim_end_matches(';').to_string());
        }
    }
    let nums = |s: &str| -> Vec<f64> { s.split(',').map(|x| x.trim().parse::<f64>().unwrap()).collect() };
    let point = |id: u64| -> V3 {
        let b = &ents[&id];
        let inner = &b[b.rfind('(').unwrap() + 1..b.find(')').unwrap()];
        let v = nums(inner);
        V3::new(v[0], v[1], v[2])
    };
    let mut out = vec![];
    for b in ents.values() {
        let Some(args) = b.strip_prefix("B_SPLINE_CURVE_WITH_KNOTS('',") else { continue };
        if !args.starts_with("3,") {
            continue;
        }
        // 3,(#..),.FORM.,closed,.F.,(mults),(knots),.UNSPECIFIED.)
        let groups: Vec<&str> = args.split('(').skip(1).map(|g| &g[..g.find(')').unwrap()]).collect();
        let ctrl: Vec<V3> = groups[0].split(',').map(|r| point(r.trim().trim_start_matches('#').parse().unwrap())).collect();
        let mults: Vec<usize> = groups[1].split(',').map(|x| x.trim().parse().unwrap()).collect();
        let knots = nums(groups[2]);
        let mut kv = vec![];
        for (k, m) in knots.iter().zip(&mults) {
            kv.extend(std::iter::repeat_n(*k, *m));
        }
        let basis = freo::kernel::spline::KnotVector::new(3, ctrl.len(), kv).expect("knots");
        out.push(freo::kernel::spline::NurbsCurve::bspline(basis, &ctrl).expect("curve"));
    }
    out
}

#[test]
fn cross_hole_edges_are_exported_on_both_cylinders() {
    let text = export(&cross_drilled());
    let im = step_import::import(&text).expect("reimport");
    assert_eq!(im.solids, 1);
    // the boss about Y (radius 10) and the hole about Z through (0, 20, 0) (radius 4)
    let boss = Field::of(&Surface::Cylinder { o: V3::ZERO, x: V3::X, y: V3::NEG_Z, z: V3::Y, r: 10.0 });
    let hole = Field::of(&Surface::Cylinder { o: V3::new(0.0, 20.0, 0.0), x: V3::X, y: V3::Y, z: V3::Z, r: 4.0 });
    let edges = bspline_edges(&text);
    let on_both: Vec<_> = edges.iter().filter(|c| boss.value(c.eval(0.0)).abs() < 1e-3 && hole.value(c.eval(0.0)).abs() < 1e-3).collect();
    assert_eq!(on_both.len(), 2, "the two loops where the hole leaves the boss");
    let mut worst: f64 = 0.0;
    for c in on_both {
        let (d0, d1) = c.domain();
        for i in 0..=2000 {
            let p = c.eval(d0 + (d1 - d0) * i as f64 / 2000.0);
            worst = worst.max(boss.value(p).abs()).max(hole.value(p).abs());
        }
    }
    // the size of the part is about 45, so the edge tolerance is 1e-6 · 46
    assert!(worst <= 4.6e-5, "the exported edges stray {worst:e} from the surfaces");
    eprintln!("cross hole edge deviation {worst:e}");
}

#[test]
fn edge_curve_follows_the_true_intersection_between_mesh_points() {
    // the 64 points a default tessellation puts round a cross-hole loop, and the fitted curve
    let boss = Surface::Cylinder { o: V3::ZERO, x: V3::X, y: V3::NEG_Z, z: V3::Y, r: 10.0 };
    let hole = Surface::Cylinder { o: V3::new(0.0, 20.0, 0.0), x: V3::X, y: V3::Y, z: V3::Z, r: 4.0 };
    let mut pts: Vec<V3> = (0..64)
        .map(|i| {
            let t = i as f64 / 64.0 * std::f64::consts::TAU;
            let (x, y) = (4.0 * t.cos(), 20.0 + 4.0 * t.sin());
            V3::new(x, y, (100.0 - x * x).sqrt())
        })
        .collect();
    pts.push(pts[0]);
    let tol = 1e-6 * 41.0;
    let g = ssi::edge_curve(&boss, &hole, &pts, true, tol).expect("traced");
    assert_eq!(g.kind(), "spline");
    let (fb, fh) = (Field::of(&boss), Field::of(&hole));
    for i in 0..=1000 {
        let p = g.at(i as f64 / 1000.0);
        assert!(fb.value(p).abs() <= tol && fh.value(p).abs() <= tol, "{i}: {p:?}");
    }
}

#[test]
fn intersect_finds_both_loops_of_a_cross_hole() {
    let boss = Surface::Cylinder { o: V3::ZERO, x: V3::X, y: V3::NEG_Z, z: V3::Y, r: 10.0 };
    let hole = Surface::Cylinder { o: V3::new(0.0, 20.0, 0.0), x: V3::X, y: V3::Y, z: V3::Z, r: 4.0 };
    let bx = BBox { min: V3::new(-12.0, 0.0, -12.0), max: V3::new(12.0, 40.0, 12.0) };
    let r = ssi::intersect(&boss, &hole, &bx, 10);
    let closed = r.branches().iter().filter(|b| matches!(b, ssi::Branch::Traced { closed: true, .. })).count();
    assert_eq!(closed, 2);
}

// ---------------------------------------------------------------- face–face intersection in assemblies

mod assembly {
    use super::*;
    use freo::model::assembly::{self as am, AsmCType, AsmConstraint, AssemblyData, Component, PartCache, Placement, RegenOpts};
    use glam::DQuat;
    use std::f64::consts::PI;

    fn plate() -> ModelData {
        let mut m = ModelData::new_part("PLATE");
        m.features.push(feat(10, extrude(TOP_ID, Sketch::rect(40.0, 40.0, 0.0, 0.0), 10.0, false, false)));
        m
    }

    fn pin(name: &str, r: f64) -> ModelData {
        let mut m = ModelData::new_part(name);
        m.features.push(feat(10, extrude(TOP_ID, Sketch::circle(r, 0.0, 0.0), 30.0, false, false)));
        m
    }

    /// The plate fixed at the origin and the given parts placed by `pl`.
    fn asm_of(parts: Vec<(ModelData, Placement)>) -> (AssemblyData, am::AsmResult) {
        let mut asm = AssemblyData::new("ASM0001");
        for (k, (m, pl)) in parts.into_iter().enumerate() {
            let name = asm.add_part(m, None);
            let mut c = Component::new(100 + k as u64, &name, pl);
            c.constraints.push(AsmConstraint::new(if k == 0 { AsmCType::Default } else { AsmCType::Fix }));
            asm.components.push(c);
        }
        let res = am::regen(&asm, &mut PartCache::default(), &RegenOpts::default());
        (asm, res)
    }

    #[test]
    fn a_pin_through_a_plate_crosses_it_in_two_circles() {
        let (asm, res) = asm_of(vec![(plate(), Placement::default()), (pin("PIN", 5.0), Placement::translation(V3::new(5.0, -10.0, 3.0)))]);
        assert_eq!(am::interference(&asm, &res).len(), 1);
        let cs = am::interference_curves(&asm, &res, 100, 101);
        assert_eq!(cs.len(), 2, "{cs:?}");
        for c in &cs {
            assert_eq!(c.kind, "circle");
            assert!(c.closed);
            assert!((c.length - 10.0 * PI).abs() < 1e-3, "{}", c.length);
            for p in &c.pts {
                assert!((((p.x - 5.0).powi(2) + (p.z - 3.0).powi(2)).sqrt() - 5.0).abs() < 1e-9);
                assert!(p.y.abs() < 1e-9 || (p.y - 10.0).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn a_tilted_pin_crosses_the_plate_faces_in_ellipses() {
        let tilt = 0.3;
        let rot = DQuat::from_rotation_z(tilt);
        // the pin's point 10 along its axis sits at the origin, so it passes right through
        let moved = Placement { rot, pos: -(rot * V3::new(0.0, 10.0, 0.0)) };
        let (asm, res) = asm_of(vec![(plate(), Placement::default()), (pin("PIN", 5.0), moved)]);
        let cs = am::interference_curves(&asm, &res, 100, 101);
        assert_eq!(cs.len(), 2, "{cs:?}");
        // semi-axes 5 / cos(tilt) and 5
        let (a, b) = (5.0 / tilt.cos(), 5.0);
        let h = ((a - b) / (a + b)).powi(2);
        let perimeter = PI * (a + b) * (1.0 + 3.0 * h / (10.0 + (4.0 - 3.0 * h).sqrt()));
        for c in &cs {
            assert_eq!(c.kind, "ellipse", "{c:?}");
            assert!((c.length - perimeter).abs() < 1e-3 * perimeter, "{} vs {perimeter}", c.length);
        }
    }

    #[test]
    fn crossing_pins_meet_in_two_saddle_loops() {
        // a vertical pin of radius 5 and a horizontal one of radius 3 right through it at y = 5
        let across = Placement { rot: DQuat::from_rotation_z(-std::f64::consts::FRAC_PI_2), pos: V3::new(-5.0, 5.0, 0.0) };
        let (asm, res) = asm_of(vec![(pin("PIN", 5.0), Placement::translation(V3::new(0.0, -10.0, 0.0))), (pin("PIN3", 3.0), across)]);
        let cs = am::interference_curves(&asm, &res, 100, 101);
        assert_eq!(cs.len(), 2, "{cs:?}");
        let big = Field::of(&Surface::Cylinder { o: V3::ZERO, x: V3::X, y: V3::NEG_Z, z: V3::Y, r: 5.0 });
        let small = Field::of(&Surface::Cylinder { o: V3::new(0.0, 5.0, 0.0), x: V3::Y, y: V3::Z, z: V3::X, r: 3.0 });
        for c in &cs {
            assert_eq!(c.kind, "spline");
            assert!(c.closed);
            for p in &c.pts {
                assert!(big.value(*p).abs() < 1e-8 && small.value(*p).abs() < 1e-8, "{p:?}");
            }
        }
    }

    #[test]
    fn the_app_reports_and_draws_the_curves() {
        let (asm, _) = asm_of(vec![(plate(), Placement::default()), (pin("PIN", 5.0), Placement::translation(V3::new(5.0, -10.0, 3.0)))]);
        let mut app = freo::app::App::new(None);
        app.eng_open_assembly(asm);
        app.run_interference();
        let a = app.asm.as_ref().unwrap();
        assert_eq!(a.interference.as_ref().map(|h| h.len()), Some(1));
        assert_eq!(a.interference_curves.len(), 2);
        let total: f64 = a.interference_curves.iter().map(|c| c.length).sum();
        assert!((total - 20.0 * PI).abs() < 1e-6, "{total}");
        // the result window shows the curve columns
        let ctx = eframe::egui::Context::default();
        for _ in 0..2 {
            let _ = ctx.run(Default::default(), |ctx| app.asm_windows(ctx));
        }
        assert!(app.asm.as_ref().unwrap().interference.is_some(), "the window stays open");
    }

    #[test]
    fn touching_parts_have_no_interference_curves() {
        let (asm, res) = asm_of(vec![(plate(), Placement::default()), (plate(), Placement::translation(V3::new(40.0, 0.0, 0.0)))]);
        assert!(am::interference_curves(&asm, &res, 100, 101).is_empty());
    }
}

/// Plane sections from the exact surfaces (`model::exact_faces::plane_section`), as the
/// Querschnitt analysis uses them.
mod section {
    use super::*;
    use freo::model::exact_faces::plane_section;
    use std::f64::consts::PI;

    fn rod() -> ModelData {
        let mut m = ModelData::new_part("STAB");
        m.features.push(feat(10, extrude(TOP_ID, Sketch::circle(5.0, 0.0, 0.0), 40.0, false, false)));
        m
    }

    fn run(m: &ModelData) -> regen::RegenResult {
        let r = regen::run(m);
        assert!(r.errors.is_empty(), "{}: {:?}", m.name, r.errors);
        r
    }

    #[test]
    fn a_rod_cut_across_is_an_exact_disc() {
        let r = run(&rod());
        let s = plane_section(&r, V3::Y, 20.0).expect("section");
        assert!(s.exact);
        assert_eq!(s.loops, 1);
        assert!((s.area() - 25.0 * PI).abs() < 1e-9, "{}", s.area());
        assert!((s.perimeter() - 10.0 * PI).abs() < 1e-9);
        assert!((s.centroid() - V3::new(0.0, 20.0, 0.0)).length() < 1e-9);
        let (a, b, ab) = s.moments.central();
        assert!((a - PI * 625.0 / 4.0).abs() < 1e-7 && (b - PI * 625.0 / 4.0).abs() < 1e-7 && ab.abs() < 1e-7);
        // the mesh gives the area of the inscribed polygon
        let (am, _, _) = freo::app::analysis::section(&r.polys, V3::Y, 20.0);
        assert!(25.0 * PI - am > 1e-3, "mesh {am} vs exact {}", s.area());
    }

    #[test]
    fn a_slanted_cut_through_a_rod_is_an_ellipse() {
        let r = run(&rod());
        // 30° from the axis' normal plane: the ellipse's long half axis is 5 / cos 30°
        let n = V3::new(0.0, 30f64.to_radians().cos(), 30f64.to_radians().sin());
        let s = plane_section(&r, n, n.dot(V3::new(0.0, 20.0, 0.0))).expect("section");
        assert!(s.exact);
        assert!(s.curves.iter().all(|c| c.geom.as_ref().is_some_and(|g| g.kind() == "ellipse")), "{:?}", s.curves.iter().map(|c| c.geom.as_ref().map(|g| g.kind())).collect::<Vec<_>>());
        assert!((s.area() - 25.0 * PI / 30f64.to_radians().cos()).abs() < 1e-8, "{}", s.area());
    }

    #[test]
    fn the_cross_drilled_boss_cut_along_the_hole() {
        // boss r = 10, 40 high about Y, hole r = 4 along Z at y = 20; cut by z = 0 (the hole's
        // axis plane is FRONT, so cut by a plane parallel to TOP instead: y = 20 through the hole)
        let r = run(&cross_drilled());
        let s = plane_section(&r, V3::Y, 20.0).expect("section through the hole");
        // the disc r = 10 less the strip the hole leaves (|x| < 4 across the whole disc)
        let strip = 2.0 * (4.0 * (100.0f64 - 16.0).sqrt() + 100.0 * (4.0f64 / 10.0).asin());
        assert!(s.exact, "lines on the hole, arcs on the boss");
        assert_eq!(s.loops, 2);
        assert!((s.area() - (100.0 * PI - strip)).abs() < 1e-9, "{} vs {}", s.area(), 100.0 * PI - strip);
        // and across the boss below the hole: a full disc
        let s = plane_section(&r, V3::Y, 5.0).expect("below the hole");
        assert!((s.area() - 100.0 * PI).abs() < 1e-8);
    }

    #[test]
    fn misses_and_cuts_along_a_face_are_refused() {
        let r = run(&rod());
        assert!(plane_section(&r, V3::Y, 50.0).is_none(), "above the rod");
        assert!(plane_section(&r, V3::Y, 40.0).is_none(), "on the top face");
    }

    #[test]
    fn the_querschnitt_analysis_reports_the_exact_values() {
        let mut m = ModelData::new_part("STAB");
        // a rod along X: the default cut (through the middle, across X) is a disc
        m.features.push(feat(10, extrude(RIGHT_ID, Sketch::circle(5.0, 0.0, 0.0), 40.0, false, false)));
        let mut app = freo::app::App::new(None);
        app.data = m;
        app.regenerate(false);
        app.creo.tools.info = None;
        app.selection.clear();
        app.run_analysis("Querschnitt-Masseneigenschaften");
        let text = app.creo.tools.info.clone().expect("report").1;
        assert!(text.contains("78.539816"), "{text}");
        assert!(text.contains("31.415927"), "{text}");
        assert!(text.contains("jede Achse"), "a disc has no preferred axis: {text}");
        assert!(text.contains("exakt"), "{text}");
        assert!(text.contains("490.87"), "Iu = π r⁴ / 4: {text}");
        assert!(text.contains("1 Kreis"), "{text}");
    }
}
