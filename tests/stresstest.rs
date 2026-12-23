//! Belastungstest: verdict against beam theory, removal of idle material, and the window.

use freo::app::App;
use freo::apps::making::{Make, Print};
use freo::apps::stresstest::{self as st, SlimInput, Verdict};
use freo::kernel::math::*;
use freo::kernel::topology::Topology;
use freo::model::features::*;
use freo::model::regen;
use freo::model::sim::*;
use freo::sim::run::{Shared, SimInput};
use freo::sketch::sketch::Sketch;
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::sync::{Arc, Mutex};

fn shared() -> Shared {
    Shared { progress: AtomicU32::new(0), cancel: AtomicBool::new(false), stage: Mutex::new(String::new()), partial: Mutex::new(None), done: Mutex::new(None) }
}

/// 80 long (X), 10 wide (Z), 30 high (Y).
fn beam() -> ModelData {
    let mut m = ModelData::new_part("BALKEN");
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(TOP_ID));
    e.sketch = Sketch::rect(80.0, 10.0, 40.0, 0.0);
    e.depth = Dim::v(30.0);
    m.features.push(Feature { id: 10, name: "Profil 1".into(), suppressed: false, hidden: false, kind: FeatureKind::Extrude(e) });
    m
}

fn face(t: &Topology, n: V3) -> SimFace {
    SimFace::of(t, (0..t.faces.len()).find(|&f| t.faces[f].normal.dot(n) > 0.999).unwrap())
}

fn study(t: &Topology, material: &str, load: f64) -> Study {
    let mut s = Study::new(1, "S".into(), StudyKind::Structural);
    s.material = material.into();
    let mut fix = SimItem::new(1, "Fest".into(), ItemKind::Fixed);
    fix.faces = vec![face(t, V3::NEG_X)];
    let mut f = SimItem::new(2, "Kraft".into(), ItemKind::Force);
    f.faces = vec![face(t, V3::X)];
    f.vec = [0.0, -load, 0.0];
    s.items = vec![fix, f];
    s
}

fn run(topo: &Arc<Topology>, material: &str, load: f64, safety: f64) -> st::TestResult {
    st::test(&SimInput { topo: topo.clone(), study: study(topo, material, load), fidelity: 0.5 }, safety, 0.2, &shared()).unwrap()
}

#[test]
fn the_verdict_follows_load_and_material() {
    let topo = regen::run(&beam()).topo;
    let t = run(&topo, "Stahl", 1000.0, 1.5);
    // bending at the wall: 6·F·L / (b·h²) = 53 MPa; the corner there is somewhat above
    assert!(t.max > 45.0 && t.max < 110.0, "{}", t.max);
    assert!(t.hot.x < 12.0, "hottest at the wall, not {:?}", t.hot);
    assert!((t.volume - 24000.0).abs() < 1.0);
    assert_eq!(t.verdict(), Verdict::Slim);
    assert!(t.idle > 0.25 && t.idle < 1.0);
    assert_eq!(t.out.fields[0].name, st::USE);
    assert!((t.out.fields[0].max as f64 - t.out.fields[1].max as f64 / t.allow * 100.0).abs() < 0.1);
    // the same load on a soft plastic, and far too much of it
    let p = run(&topo, "TPU 95A", 1000.0, 2.0);
    assert_eq!(p.verdict(), Verdict::Breaks);
    assert!(p.umax > 100.0 * t.umax);
    assert!((p.max / t.max - 1.0).abs() < 0.25, "stress hardly depends on the material: {} {}", p.max, t.max);
    assert!(p.suited().contains(&"Stahl") && !p.suited().contains(&"TPU 95A"));
    // judged again with more safety, without solving
    let strict = t.rejudged(t.yield_mpa / t.max * 1.2, 0.2);
    assert_eq!(strict.verdict(), Verdict::Weak);
    assert_eq!(strict.max, t.max);
    assert!(strict.out.fields[0].max > 100.0);
}

#[test]
fn a_test_needs_a_support_and_a_load() {
    let topo = regen::run(&beam()).topo;
    let mut s = study(&topo, "Stahl", 100.0);
    s.items.remove(0);
    let go = |s: &Study| st::test(&SimInput { topo: topo.clone(), study: s.clone(), fidelity: 0.0 }, 1.5, 0.2, &shared()).err().unwrap();
    assert!(go(&s).contains("befestigt"));
    let mut s = study(&topo, "Stahl", 100.0);
    s.items.remove(1);
    assert!(go(&s).contains("Last"));
}

fn slim_input(topo: &Arc<Topology>, t: &st::TestResult, load: f64) -> SlimInput {
    SlimInput {
        topo: topo.clone(),
        study: study(topo, "Stahl", load),
        elements: 4000,
        max: t.max,
        allow: t.allow,
        umax: t.umax,
        idle_below: 0.2,
        give: 2.0,
        keep_holes: true,
        symmetry: None,
        make: Default::default(),
        auto: false,
    }
}

#[test]
fn idle_material_goes_and_the_part_still_holds() {
    let topo = regen::run(&beam()).topo;
    let t = run(&topo, "Stahl", 1000.0, 1.5);
    let r = st::slim(&slim_input(&topo, &t, 1000.0), &shared()).unwrap();
    println!("kept {} max {} → {} u {} → {}: {}", r.kept, t.max, r.max, t.umax, r.umax, r.reason);
    assert!(r.kept < 0.8 && r.kept > 0.05, "{}", r.kept);
    assert!(r.max <= t.allow * 1.001);
    assert!(r.umax <= 2.0 * t.umax * 1.001 && r.umax >= t.umax * 0.999);
    let n = u32::from_le_bytes(r.stl[80..84].try_into().unwrap()) as usize;
    assert_eq!(r.stl.len(), 84 + 50 * n);
    // the volume of the shape is the share that is claimed (corners are smoothed a little)
    let f = |o: usize| f32::from_le_bytes(r.stl[o..o + 4].try_into().unwrap()) as f64;
    let p = |k: usize, c: usize| V3::new(f(84 + 50 * k + 12 + 12 * c), f(88 + 50 * k + 12 + 12 * c), f(92 + 50 * k + 12 + 12 * c));
    let vol: f64 = (0..n).map(|k| p(k, 0).dot(p(k, 1).cross(p(k, 2))) / 6.0).sum();
    assert!((vol / t.volume - r.kept).abs() < 0.08, "{} against {}", vol / t.volume, r.kept);
}

/// Held at both ends and pressed in the middle: what is left is one piece.
#[test]
fn the_part_stays_in_one_piece() {
    let topo = regen::run(&beam()).topo;
    let mut s = study(&topo, "Stahl", 500.0);
    s.items[0].faces.push(face(&topo, V3::X));
    s.items[1].faces = vec![face(&topo, V3::Y)];
    let t = st::test(&SimInput { topo: topo.clone(), study: s.clone(), fidelity: 0.3 }, 1.5, 0.2, &shared()).unwrap();
    let r = st::slim(&SlimInput { study: s, give: 20.0, ..slim_input(&topo, &t, 500.0) }, &shared()).unwrap();
    println!("kept {}: {}", r.kept, r.reason);
    // connected triangles, by their corners
    let n = (r.stl.len() - 84) / 50;
    let corner = |k: usize, c: usize| r.stl[84 + 50 * k + 12 + 12 * c..][..12].to_vec();
    let mut at = std::collections::HashMap::<Vec<u8>, Vec<usize>>::new();
    (0..n).for_each(|k| (0..3).for_each(|c| at.entry(corner(k, c)).or_default().push(k)));
    let (mut seen, mut todo) = (vec![false; n], vec![0]);
    seen[0] = true;
    while let Some(k) = todo.pop() {
        for c in 0..3 {
            for &o in &at[&corner(k, c)] {
                if !std::mem::replace(&mut seen[o], true) {
                    todo.push(o);
                }
            }
        }
    }
    // (an enclosed cavity has a surface of its own; pieces would leave an end unreached)
    let ends = |x: f32| (0..n).any(|k| seen[k] && (0..3).any(|c| (f32::from_le_bytes(corner(k, c)[..4].try_into().unwrap()) - x).abs() < 1.0));
    assert!(r.kept < 0.8 && ends(0.0) && ends(80.0));
}

#[test]
fn a_heavier_load_leaves_more_material_and_an_overloaded_part_is_refused() {
    let topo = regen::run(&beam()).topo;
    let light = run(&topo, "Stahl", 500.0, 1.5);
    let heavy = run(&topo, "Stahl", 1600.0, 1.5);
    assert!(heavy.max < heavy.allow, "{} {}", heavy.max, heavy.allow);
    let mut a = slim_input(&topo, &light, 500.0);
    let mut b = slim_input(&topo, &heavy, 1600.0);
    (a.give, b.give) = (5.0, 5.0);
    let (a, b) = (st::slim(&a, &shared()).unwrap(), st::slim(&b, &shared()).unwrap());
    println!("light {} ({}), heavy {} ({})", a.kept, a.reason, b.kept, b.reason);
    assert!(a.kept < b.kept);
    let broken = run(&topo, "Stahl", 20000.0, 1.5);
    assert!(st::slim(&slim_input(&topo, &broken, 20000.0), &shared()).err().unwrap().contains("überlastet"));
}

/// Everything by itself: test, search and check.
#[test]
fn automatic_optimisation_finds_a_lighter_shape_that_passes_the_check() {
    let topo = regen::run(&beam()).topo;
    let input = SimInput { topo: topo.clone(), study: study(&topo, "Stahl", 500.0), fidelity: 0.5 };
    let t0 = std::time::Instant::now();
    let a = st::auto(&input, 1.5, true, Make::default(), &shared()).unwrap();
    let r = a.slim.unwrap().unwrap();
    println!("auto: kept {} max {} of {} u {} → {} in {:?}: {}", r.kept, r.max, a.test.allow, a.test.umax, r.umax, t0.elapsed(), r.reason);
    assert!(r.checked && r.smooth && r.max <= a.test.allow);
    assert!(r.umax <= (2.0 * a.test.umax).max(topo.bbox.diagonal() * 1e-3));
    let plain = st::slim(&SlimInput { allow: a.test.allow, elements: 8000, ..slim_input(&topo, &a.test, 500.0) }, &shared()).unwrap();
    println!("plain {}", plain.kept);
    assert!(r.kept < 0.5 && r.kept < plain.kept + 0.05, "{} {}", r.kept, plain.kept);
    // the same on both sides in Z, as part and load are
    let z = |k: usize, c: usize| f32::from_le_bytes(r.stl[84 + 50 * k + 12 + 12 * c + 8..][..4].try_into().unwrap()) as f64;
    let n = (r.stl.len() - 84) / 50;
    let mean = (0..n).flat_map(|k| (0..3).map(move |c| (k, c))).map(|(k, c)| z(k, c)).sum::<f64>() / (3 * n) as f64;
    assert!(mean.abs() < 0.05, "{mean}");
    // overloaded: only the verdict
    let input = SimInput { study: study(&topo, "Stahl", 20000.0), ..input };
    assert!(st::auto(&input, 1.5, true, Make::default(), &shared()).unwrap().slim.is_none());
}

#[test]
fn holes_are_told_from_outer_rounds() {
    let mut m = beam();
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(TOP_ID));
    e.sketch = Sketch::circle(20.0, 0.0, 0.0);
    e.depth = Dim::v(10.0);
    let round = |e: ExtrudeDef| {
        let mut m = ModelData::new_part("RUND");
        m.features.push(Feature { id: 10, name: "P".into(), suppressed: false, hidden: false, kind: FeatureKind::Extrude(e) });
        regen::run(&m).topo
    };
    assert!(st::holes(&round(e.clone())).is_empty(), "a disc has no hole");
    e.sketch = Sketch::circle(2.5, 40.0, 0.0);
    e.depth = Dim::v(30.0);
    e.remove = true;
    m.features.push(Feature { id: 11, name: "B".into(), suppressed: false, hidden: false, kind: FeatureKind::Extrude(e) });
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(!st::holes(&r.topo).is_empty());
}

fn frame(app: &mut App, ctx: &eframe::egui::Context) {
    let _ = ctx.run(Default::default(), |ctx| {
        eframe::egui::CentralPanel::default().show(ctx, |ui| app.apps_ribbon_ui(ui));
        app.apps_windows(ctx);
    });
}

fn wait(app: &mut App, ctx: &eframe::egui::Context) {
    let t0 = std::time::Instant::now();
    while app.stress_busy() {
        frame(app, ctx);
        std::thread::sleep(std::time::Duration::from_millis(20));
        // (only against hanging: a busy computer takes several minutes)
        assert!(t0.elapsed().as_secs() < 1200);
    }
    frame(app, ctx);
}

#[test]
fn through_the_window_from_suggestion_to_new_file() {
    std::env::set_var("SOLIDWORK_NO_DIALOGS", "1");
    let mut app = App::new(None);
    app.data = beam();
    app.regenerate(false);
    let ctx = eframe::egui::Context::default();
    app.stress_open();
    app.stress_suggest();
    assert_eq!(app.data.sims[0].items.len(), 2);
    app.stress_material("POM");
    assert_eq!(app.data.sims[0].material, "POM");
    assert_eq!(app.apps.stress.safety, Group::Plastic.safety());
    app.stress_start();
    wait(&mut app, &ctx);
    let t = app.apps.stress.test.as_ref().expect("a result").1.clone();
    assert_eq!(app.sim.probes.len(), 1, "the hottest spot is marked");
    assert!(app.sim_showing());
    assert_eq!(t.verdict(), Verdict::Slim);
    app.apps.stress.resolution = 0;
    app.slim_start();
    wait(&mut app, &ctx);
    let s = app.apps.stress.slim.as_ref().expect("a slimmer shape").clone();
    assert!(s.kept < 0.9);
    // written next to the part, never over an older one, and readable as a part
    let dir = tempfile::tempdir().unwrap();
    app.work_dir = dir.path().into();
    app.path = Some(dir.path().join("balken.swprt"));
    app.slim_open();
    let stl = dir.path().join("balken_optimiert.stl");
    assert_eq!(std::fs::read(&stl).unwrap(), s.stl);
    let mut other = App::new(None);
    other.load_now(stl);
    assert!(!other.result.topo.polys.is_empty(), "{:?}", other.messages.last().map(|m| &m.text));
    // another material: the result is no longer about this part
    app.stress_material("Stahl");
    frame(&mut app, &ctx);
    assert!(app.apps.stress.test.is_none() && app.apps.stress.slim.is_none());
}

#[test]
fn one_click_from_a_bare_part_to_a_checked_shape() {
    let mut app = App::new(None);
    app.data = beam();
    app.regenerate(false);
    let ctx = eframe::egui::Context::default();
    app.auto_start();
    assert_eq!(app.data.sims[0].items.len(), 2, "support and load assumed");
    wait(&mut app, &ctx);
    assert!(app.apps.stress.test.is_some());
    let s = app.apps.stress.slim.as_ref().expect("a lighter shape").clone();
    println!("one click: {} {}", s.kept, s.reason);
    assert!(s.checked && s.smooth && s.kept < 0.6);
    assert!(app.sim_showing() && app.sim.probes.len() == 1);
}

#[test]
fn every_material_is_complete_and_named_once() {
    let mut names: Vec<_> = all_materials().map(|m| m.name).collect();
    let n = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), n);
    for m in all_materials() {
        assert_eq!(material(m.name).name, m.name);
        assert!(m.e > 0.0 && m.nu > 0.0 && m.nu < 0.5 && m.rho > 0.0 && m.yield_mpa > 0.0, "{}", m.name);
    }
    assert!(Group::ALL.iter().all(|g| all_materials().filter(|m| m.group() == *g).count() >= 4));
}

/// The finished surface: closed, exact where it is the part's own, and one piece.
#[test]
fn the_smooth_shape_keeps_flat_faces_and_round_holes() {
    let mut m = beam();
    let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
    e.plane = Some(PlaneRef::Datum(TOP_ID));
    e.sketch = Sketch::circle(2.5, 60.0, 0.0);
    e.depth = Dim::v(30.0);
    e.remove = true;
    m.features.push(Feature { id: 11, name: "B".into(), suppressed: false, hidden: false, kind: FeatureKind::Extrude(e) });
    let topo = regen::run(&m).topo;
    let t = run(&topo, "Stahl", 1000.0, 1.5);
    let t0 = std::time::Instant::now();
    let r = st::slim(&slim_input(&topo, &t, 1000.0), &shared()).unwrap();
    let n = (r.stl.len() - 84) / 50;
    println!("kept {} in {:?}, {n} triangles in the file, {} shown", r.kept, t0.elapsed(), r.out.surface.pos.len() / 3);
    assert!(r.checked && r.smooth && r.kept < 0.8);
    let f = |o: usize| f32::from_le_bytes(r.stl[o..o + 4].try_into().unwrap()) as f64;
    let p = |k: usize, c: usize| V3::new(f(84 + 50 * k + 12 + 12 * c), f(88 + 50 * k + 12 + 12 * c), f(92 + 50 * k + 12 + 12 * c));
    // each edge belongs to two triangles, once in each direction
    let key = |v: V3| v.to_array().map(|x| (x as f32).to_bits());
    let mut edges = std::collections::HashMap::<_, i32>::new();
    (0..n).for_each(|k| (0..3).for_each(|c| *edges.entry((key(p(k, c)), key(p(k, (c + 1) % 3)))).or_default() += 1));
    assert!(edges.iter().all(|((a, b), n)| *n == 1 && edges.get(&(*b, *a)) == Some(&1)), "the surface is closed");
    let all: Vec<V3> = (0..n).flat_map(|k| (0..3).map(move |c| (k, c))).map(|(k, c)| p(k, c)).collect();
    // the bore: 2.5 mm, as exact as the part itself draws it
    let bore: Vec<f64> = all.iter().map(|q| (q.x - 60.0).hypot(q.z)).filter(|d| *d < 3.0).collect();
    let (lo, hi) = bore.iter().fold((9.0f64, 0.0f64), |a, d| (a.0.min(*d), a.1.max(*d)));
    println!("bore {lo} … {hi} ({} points)", bore.len());
    assert!(bore.len() > 30 && lo > 2.45 && hi < 2.55);
    // the held and the loaded end are flat, right to their corners
    for (x, y, z) in [(0.0, 0.0, 5.0), (0.0, 30.0, -5.0), (80.0, 0.0, 5.0), (80.0, 30.0, -5.0)] {
        let d = all.iter().map(|q| (*q - V3::new(x, y, z)).length()).fold(9.0, f64::min);
        assert!(d < 0.05, "corner {x} {y} {z}: {d}");
    }
    assert!(all.iter().all(|q| q.x > -0.01 && q.x < 80.01 && q.z.abs() < 5.01 && q.y > -0.01 && q.y < 30.01));
}

/// Overhang that needs support with the Y axis up, by the measure of the app's own slicer.
fn hangs(stl: &[u8]) -> f64 {
    let m = freo::slicer::mesh::Mesh::from_stl(stl).unwrap();
    freo::apps::making::hangs(m.t.iter().map(|t| t.map(|v| m.v[v as usize])), (1, true))
}

#[test]
fn a_shape_for_printing_needs_no_support_and_has_no_thin_struts() {
    let topo = regen::run(&beam()).topo;
    let t = run(&topo, "Stahl", 1000.0, 1.5);
    let go = |make: Make| {
        let r = st::slim(&SlimInput { make, ..slim_input(&topo, &t, 1000.0) }, &shared()).unwrap();
        println!("{make:?}: kept {:.3} max {:.1} thin {:?} steep {:.1} own {:.1} slicer {:.1} mm², {}", r.kept, r.max, r.thin, r.steep, r.own_steep, hangs(&r.stl), r.reason);
        r
    };
    let (free, print, thick) = std::thread::scope(|s| {
        let a = s.spawn(|| go(Make::default()));
        let b = s.spawn(|| go(Make { thick: 3.0, print: Print::Up(1, true) }));
        let c = s.spawn(|| go(Make { thick: 5.0, print: Print::Free }));
        (a.join().unwrap(), b.join().unwrap(), c.join().unwrap())
    });
    assert!(print.smooth && print.kept < 0.85 && print.max <= t.allow);
    assert_eq!(print.up, Some((1, true)));
    assert!(hangs(&print.stl) < 0.15 * hangs(&free.stl), "the slicer agrees");
    assert!(thick.smooth && thick.thin.is_none() && print.thin.is_none());
}

#[test]
fn the_automatic_search_respects_printing() {
    let topo = regen::run(&beam()).topo;
    let input = SimInput { topo: topo.clone(), study: study(&topo, "Stahl", 1000.0), fidelity: 0.5 };
    let t0 = std::time::Instant::now();
    let a = st::auto(&input, 1.5, true, Make { thick: 3.0, print: Print::Up(1, true) }, &shared()).unwrap();
    let r = a.slim.unwrap().unwrap();
    println!("auto print: kept {:.3} max {:.1} thin {:?} steep {:.1} slicer {:.1} mm² in {:?}: {}", r.kept, r.max, r.thin, r.steep, hangs(&r.stl), t0.elapsed(), r.reason);
    assert!(r.checked && r.smooth && r.kept < 0.8 && r.max <= a.test.allow);
}
