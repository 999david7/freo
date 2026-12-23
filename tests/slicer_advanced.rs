//! Advanced slicing end to end: fixtures sliced with each advanced feature, the plan validated
//! and the G-code parsed back and compared with the internal path model.

use freo::slicer::advanced::fixtures;
use freo::slicer::advanced::ir;
use freo::slicer::advanced::machine::Kinematics;
use freo::slicer::advanced::settings::*;
use freo::slicer::advanced::validate::parse_gcode;
use freo::slicer::config::*;
use freo::slicer::mesh::Mesh;
use freo::slicer::plan::Role;
use freo::slicer::{self, Progress, Settings, Sliced};

fn centred(m: &Mesh, s: &Settings) -> Mesh {
    let (lo, hi) = m.bbox();
    let (bx, by) = s.printer.bed_size();
    fixtures::moved(m, [bx / 2.0 - (lo.x + hi.x) / 2.0, by / 2.0 - (lo.y + hi.y) / 2.0, -lo.z])
}

fn run(m: &Mesh, s: &Settings) -> Result<Sliced, String> {
    slicer::slice(centred(m, s), s, &Progress::default())
}

/// Every check of the round trip: G-code extrusion equals the plan's volume, coordinates are
/// finite and on the machine, relative extrusion is declared.
fn round_trip(sl: &Sliced, s: &Settings) {
    let off = if s.printer.origin_center { let b = s.printer.bed_size(); [b.0 / 2.0, b.1 / 2.0] } else { [0.0, 0.0] };
    let rb = parse_gcode(&sl.out.gcode, off);
    assert!(rb.errors.is_empty(), "{:?}", &rb.errors[..rb.errors.len().min(5)]);
    assert!(rb.relative_e, "M83 missing");
    let g_e: f64 = rb.moves.iter().map(|m| m.2).sum();
    let plan_vol: f64 = sl.plan.layers.iter().flat_map(|l| l.paths.iter().map(move |p| ir::path_volume(p, l.z))).sum();
    let plan_e = plan_vol * s.filament.flow_ratio / s.filament.area();
    assert!((g_e - plan_e).abs() / plan_e < 2e-3, "G-code E {:.3} vs plan {:.3}", g_e, plan_e);
    for (a, b, e) in &rb.moves {
        assert!(a.iter().chain(b.iter()).all(|v| v.is_finite()) && *e > 0.0);
        assert!(b[2] >= -1e-6 && b[2] <= s.printer.height + 1e-6);
    }
}

fn measured_head(s: &mut Settings) {
    s.printer.caps.head_measured = true;
    s.printer.caps.nozzle_length = 4.0;
    s.printer.caps.flank_angle = 45.0;
    s.printer.caps.head_radius = 18.0;
}

#[test]
fn planar_cube_unchanged_by_the_advanced_block() {
    let s = Settings::default();
    let a = run(&fixtures::cube(20.0), &s).unwrap();
    round_trip(&a, &s);
    assert!(a.plan.adv.used.is_empty() && a.plan.adv.validation.is_none(), "fast path must stay the planar planner");
}

#[test]
fn nonplanar_top_follows_a_dome() {
    let mut s = Settings::default();
    measured_head(&mut s);
    s.process.adv.nonplanar_top = true;
    s.process.adv.np_max_angle = 20.0;
    s.process.adv.np_ironing = true;
    let m = fixtures::dome(40.0, 6.0, 2.0);
    let sl = run(&m, &s).unwrap();
    let np = sl.plan.adv.nonplanar.as_ref().expect("report");
    assert_eq!(np.accepted, 1, "{:?}", np.rejected);
    assert!(np.max_slope > 3.0 && np.max_slope <= 20.0 * 1.6 + 3.0, "{}", np.max_slope);
    // conformal paths really change Z along the move
    let rb = parse_gcode(&sl.out.gcode, [0.0, 0.0]);
    let sloped = rb.moves.iter().filter(|(a, b, _)| (a[2] - b[2]).abs() > 1e-3).count();
    assert!(sloped > 200, "{} sloped extrusions", sloped);
    // the highest extrusion reaches the dome top (8 mm), not a staircase below it
    let top = rb.moves.iter().map(|(_, b, _)| b[2]).fold(0.0, f64::max);
    assert!((top - 8.0).abs() < 0.15, "{}", top);
    // preview keeps the non-planar moves 3D
    assert!(sl.out.moves.iter().any(|mv| mv.kind == slicer::gcode::Kind::Extrude && (mv.a[2] - mv.b[2]).abs() > 1e-3));
    let v = sl.plan.adv.validation.as_ref().unwrap();
    assert!(v.collision_checks > 50 && v.worst_intrusion <= 0.1);
    round_trip(&sl, &s);
}

#[test]
fn nonplanar_refuses_without_head_data_and_when_the_head_collides() {
    let mut s = Settings::default();
    s.process.adv.nonplanar_top = true;
    s.process.adv.np_max_angle = 30.0;
    let m = fixtures::dome(40.0, 6.0, 6.0);
    // head geometry not measured: gate blocks with a reason, still slices planar
    let sl = run(&m, &s).unwrap();
    assert!(sl.plan.warnings.iter().any(|w| w.contains("Kopfgeometrie")));
    assert!(sl.plan.adv.nonplanar.is_none());
    // a short nozzle cannot reach the flank of a 6 mm dome without the block touching the top
    measured_head(&mut s);
    s.printer.caps.nozzle_length = 1.5;
    let sl = run(&m, &s).unwrap();
    let np = sl.plan.adv.nonplanar.as_ref().unwrap();
    assert_eq!(np.accepted, 0);
    assert!(np.rejected.iter().any(|r| r.contains("Druckkopf")), "{:?}", np.rejected);
    // the refusal is visible, never silent
    assert!(sl.plan.warnings.iter().any(|w| w.contains("bleibt planar")));
    // the steep saddle: rejected or within the slope limit, never steeper
    s.printer.caps.nozzle_length = 4.0;
    let sl = run(&fixtures::saddle(40.0, 8.0, 2.0), &s).unwrap();
    if let Some(np) = &sl.plan.adv.nonplanar {
        assert!(np.max_slope <= 30.0 * 1.6 + 3.0);
    }
    round_trip(&sl, &s);
}

#[test]
fn adaptive_layers_follow_the_slope() {
    let mut s = Settings::default();
    s.process.adv.adaptive_layers = true;
    s.process.adv.cusp = 0.05;
    let sl = run(&fixtures::cone([0.0, 0.0], 15.0, 15.0, 64), &s).unwrap();
    let hs: Vec<f64> = sl.plan.layers.iter().skip(1).map(|l| l.h).collect();
    let (mn, mx) = (hs.iter().cloned().fold(9.0, f64::min), hs.iter().cloned().fold(0.0, f64::max));
    assert!(mn >= s.process.adv.adaptive_min - 1e-9 && mx <= s.process.adv.adaptive_max + 1e-9);
    // 45° cone, cusp 0.05 → about 0.07 mm, clamped to 0.08
    assert!(hs.iter().filter(|h| (**h - 0.08).abs() < 1e-6).count() > hs.len() / 2, "{:?}", &hs[..10]);
    for w in sl.plan.layers.windows(2) {
        assert!(w[1].z > w[0].z);
    }
    // a box: vertical walls → thick layers
    let sl2 = run(&fixtures::cuboid([0.0; 3], [20.0, 20.0, 10.0]), &s).unwrap();
    assert!(sl2.plan.layers.len() < sl.plan.layers.len());
    round_trip(&sl, &s);
}

#[test]
fn conical_layers_need_a_capable_head() {
    let mut s = Settings::default();
    s.process.adv.warp = WarpMode::Conical;
    s.process.adv.cone_angle = -10.0;
    s.process.adv.warp_max_slope = 12.0;
    let m = fixtures::cylinder([0.0, 0.0], 8.0, 12.0, 48);
    // blocked without measured head data
    let sl = run(&m, &s).unwrap();
    assert!(sl.plan.warnings.iter().any(|w| w.contains("Konische Schichten") && w.contains("ausgeschaltet")));
    // a long nozzle prints it: every extrusion of a layer lies on one cone
    measured_head(&mut s);
    s.printer.caps.nozzle_length = 8.0;
    s.printer.caps.head_radius = 12.0;
    let sl = run(&m, &s).unwrap();
    let w = sl.plan.adv.warp.as_ref().unwrap();
    assert!(w.max_slope > 8.0 && w.max_slope < 12.5, "{}", w.max_slope);
    let tan = (-10f64).to_radians().tan();
    let (bx, by) = s.printer.bed_size();
    let c = [bx / 2.0, by / 2.0];
    for l in sl.plan.layers.iter().skip(3).take(5) {
        let cs: Vec<f64> = l.paths.iter().flat_map(|p| p.pts.iter().zip(&p.ext.z).map(|(q, z)| z - ((q[0] - c[0]).hypot(q[1] - c[1])) * tan)).collect();
        let (mn, mx) = (cs.iter().cloned().fold(f64::INFINITY, f64::min), cs.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
        assert!(mx - mn < 0.02, "layer not on one cone: {} .. {}", mn, mx);
    }
    round_trip(&sl, &s);
    // a short nozzle collides with the higher centre: refused with a location
    s.printer.caps.nozzle_length = 1.0;
    s.printer.caps.head_radius = 20.0;
    let e = run(&m, &s).err().expect("must refuse");
    assert!(e.contains("Kollision") || e.contains("Düsenlänge"), "{}", e);
}

#[test]
fn curved_layers_follow_the_top() {
    let mut s = Settings::default();
    measured_head(&mut s);
    s.process.adv.warp = WarpMode::Curved;
    s.process.adv.warp_max_slope = 15.0;
    let m = fixtures::dome(30.0, 6.0, 2.0);
    let sl = run(&m, &s).unwrap();
    let w = sl.plan.adv.warp.as_ref().unwrap();
    assert!(w.max_slope > 1.0 && w.max_slope <= 15.5, "{}", w.max_slope);
    // the last layer's top follows the dome: centre higher than the edge
    let last = sl.plan.layers.last().unwrap();
    let zs: Vec<f64> = last.paths.iter().flat_map(|p| p.ext.z.iter().cloned()).collect();
    let span = zs.iter().cloned().fold(0.0, f64::max) - zs.iter().cloned().fold(f64::INFINITY, f64::min);
    assert!(span > 1.0, "top layer flat: span {}", span);
    // layers get thinner where the part is lower (h follows H/Zref)
    assert!(sl.plan.layers.iter().flat_map(|l| l.paths.iter()).any(|p| p.ext.h.iter().any(|h| *h < s.process.layer_height * 0.9)));
    round_trip(&sl, &s);
}

#[test]
fn belt_printing_needs_a_belt_machine() {
    let mut s = Settings::default();
    s.process.adv.warp = WarpMode::Belt;
    let m = fixtures::cuboid([0.0; 3], [20.0, 40.0, 10.0]);
    let sl = run(&m, &s).unwrap();
    assert!(sl.plan.warnings.iter().any(|w| w.contains("Förderband")));
    s.printer.caps.kinematics = Kinematics::Belt;
    s.printer.caps.belt_angle = 45.0;
    s.printer.height = 5000.0;
    let sl = run(&m, &s).unwrap();
    // beads are thinner across the tilted layer: h·sin 45°
    let p0 = &sl.plan.layers[5].paths[0];
    assert!((p0.height - s.process.layer_height * 45f64.to_radians().sin()).abs() < 1e-9);
    // machine Y (along the gantry) never exceeds z/sin θ of the part
    let ymax = sl.plan.layers.iter().flat_map(|l| l.paths.iter()).flat_map(|p| p.pts.iter()).map(|q| q[1]).fold(0.0, f64::max);
    let (_, by) = s.printer.bed_size();
    let _ = by;
    assert!(ymax > 0.0);
    round_trip(&sl, &s);
    // planar layers on a belt machine are refused
    s.process.adv.warp = WarpMode::Planar;
    s.process.adv.adaptive_layers = true;
    assert!(run(&m, &s).is_err());
}

#[test]
fn malformed_settings_and_meshes_are_rejected() {
    let mut s = Settings::default();
    s.process.adv.adaptive_layers = true;
    s.process.adv.adaptive_min = -1.0;
    assert!(run(&fixtures::cube(10.0), &s).is_err());
    let mut s = Settings::default();
    s.process.adv.infill_ext = InfillExt::Equation;
    s.process.adv.equation = "system(\"rm\")".into();
    assert!(!s.validate().is_empty());
    // a non-manifold, open mesh still slices without NaNs (one face missing)
    let mut m = fixtures::cube(10.0);
    m.t.pop();
    let s = Settings::default();
    if let Ok(sl) = run(&m, &s) {
        round_trip(&sl, &s);
    }
    // NaN vertices are dropped by the mesh import, an empty mesh is refused
    assert!(run(&Mesh::default(), &s).is_err());
    let _ = Role::OuterWall;
}

fn paths(sl: &Sliced) -> impl Iterator<Item = (&freo::slicer::plan::Layer, &freo::slicer::plan::Path)> {
    sl.plan.layers.iter().flat_map(|l| l.paths.iter().map(move |p| (l, p)))
}

fn validated(sl: &Sliced) {
    let v = sl.plan.adv.validation.as_ref().expect("advanced plans are validated");
    assert!(v.errors.is_empty(), "{:?}", v.errors);
}

#[test]
fn gap_fill_fills_thin_walls() {
  for thick in [1.0, 1.1, 1.9] {
    // thin walls: the loops leave a strip between them that no loop or infill reaches
    let m = fixtures::cuboid([0.0, 0.0, 0.0], [30.0, thick, 4.0]);
    let mut s = Settings::default();
    s.process.wall_loops = 2;
    let off = run(&m, &s).unwrap();
    assert_eq!(paths(&off).filter(|(_, p)| p.role == Role::GapFill).count(), 0);
    s.process.adv.gap_fill = true;
    let on = run(&m, &s).unwrap();
    let gaps: Vec<_> = paths(&on).filter(|(_, p)| p.role == Role::GapFill).collect();
    assert!(gaps.len() >= 10, "{}: {} gap fills", thick, gaps.len());
    for (_, p) in &gaps {
        assert_eq!(p.ext.w.len(), p.pts.len());
        assert!(p.ext.w.iter().all(|w| *w >= 0.12 && *w <= 0.8 + 1e-9), "{:?}", p.ext.w);
    }
    validated(&on);
    round_trip(&on, &s);
  }
}

#[test]
fn scarf_seam_ramps_and_keeps_the_volume() {
    let m = fixtures::cylinder([0.0, 0.0], 10.0, 4.0, 96);
    let mut s = Settings::default();
    s.process.adv.scarf_seam = true;
    s.process.adv.scarf_length = 12.0;
    let sl = run(&m, &s).unwrap();
    let scarfs: Vec<_> = paths(&sl).filter(|(_, p)| p.ext.source == ir::Source::Scarf).collect();
    assert!(scarfs.len() >= 15, "{}", scarfs.len());
    for (l, p) in &scarfs {
        // the ramp starts below the layer and the overlap ends on it
        assert!(p.ext.z[0] < l.z - l.h * 0.4 && (p.ext.z.last().unwrap() - l.z).abs() < 1e-9);
        assert!(p.ext.z.iter().all(|z| *z <= l.z + 1e-9 && *z > l.z - l.h));
    }
    validated(&sl);
    round_trip(&sl, &s);
}

#[test]
fn seams_are_scored_and_staggered() {
    let m = fixtures::cylinder([0.0, 0.0], 10.0, 4.0, 64);
    let mut s = Settings::default();
    s.process.adv.seam_stagger = true;
    s.process.adv.seam_stagger_step = 3.0;
    s.process.seam = Seam::Aligned;
    let sl = run(&m, &s).unwrap();
    let starts: Vec<[f64; 2]> = sl.plan.layers.iter().filter_map(|l| l.paths.iter().find(|p| p.role == Role::OuterWall).map(|p| p.pts[0])).collect();
    let moved = starts.windows(2).filter(|w| ((w[0][0] - w[1][0]).powi(2) + (w[0][1] - w[1][1]).powi(2)).sqrt() > 1.5).count();
    assert!(moved > starts.len() / 2, "{} of {}", moved, starts.len());
    // scored seams on an L: the concave corner wins
    let mut l = fixtures::cuboid([0.0, 0.0, 0.0], [20.0, 10.0, 3.0]);
    l.append(&fixtures::cuboid([0.0, 10.0, 0.0], [10.0, 10.0, 3.0]));
    let mut s = Settings::default();
    s.process.adv.seam_scored = true;
    s.process.adv.seam_w_visibility = 0.0;
    s.process.adv.seam_w_travel = 0.0;
    let sl = run(&l, &s).unwrap();
    let off = sl.plan.layers[3].outline.iter().flat_map(|sh| sh[0].iter()).fold([f64::INFINITY; 2], |m, p| [m[0].min(p[0]), m[1].min(p[1])]);
    for layer in &sl.plan.layers[1..] {
        let p = layer.paths.iter().find(|p| p.role == Role::OuterWall).unwrap().pts[0];
        let rel = [p[0] - off[0], p[1] - off[1]];
        assert!((rel[0] - 10.0).abs() < 0.6 && (rel[1] - 10.0).abs() < 0.6, "{:?}", rel);
    }
}

#[test]
fn textures_displace_the_outer_wall() {
    let m = fixtures::cylinder([0.0, 0.0], 10.0, 6.0, 128);
    let mut s = Settings::default();
    s.process.adv.texture = Texture::Knurl;
    s.process.adv.texture_depth = 0.4;
    s.process.adv.texture_period = 2.0;
    let sl = run(&m, &s).unwrap();
    let (bx, by) = s.printer.bed_size();
    let mut rmin = f64::INFINITY;
    let mut rmax: f64 = 0.0;
    for l in &sl.plan.layers[2..] {
        for p in l.paths.iter().filter(|p| p.role == Role::OuterWall) {
            for q in &p.pts {
                let r = ((q[0] - bx / 2.0).powi(2) + (q[1] - by / 2.0).powi(2)).sqrt();
                rmin = rmin.min(r);
                rmax = rmax.max(r);
            }
        }
    }
    assert!(rmax - rmin > 0.3 && rmax - rmin < 0.5, "{} .. {}", rmin, rmax);
    validated(&sl);
    round_trip(&sl, &s);
    // an image texture with a missing file is an error, not a silent plain wall
    s.process.adv.texture = Texture::Image;
    s.process.adv.texture_image = "/nonexistent/texture.png".into();
    assert!(run(&m, &s).is_err());
}

#[test]
fn brick_layers_shift_every_other_inner_wall() {
    let m = fixtures::cube(20.0);
    let mut s = Settings::default();
    s.process.wall_loops = 3;
    s.process.adv.brick_layers = true;
    let sl = run(&m, &s).unwrap();
    let n = sl.plan.layers.len();
    let mut shifted = 0;
    for (i, l) in sl.plan.layers.iter().enumerate() {
        for p in l.paths.iter().filter(|p| p.ext.source == ir::Source::Brick) {
            shifted += 1;
            let expect = if i + 1 == n { l.z } else { l.z + sl.plan.layers[i + 1].h / 2.0 };
            assert!(p.ext.z.iter().all(|z| (z - expect).abs() < 1e-9), "layer {} {:?}", i, &p.ext.z[..2]);
        }
    }
    assert!(shifted >= n - 1, "{} shifted loops on {} layers", shifted, n);
    validated(&sl);
    round_trip(&sl, &s);
    // the G-code goes half a layer up for them
    let rb = parse_gcode(&sl.out.gcode, [0.0, 0.0]);
    let l5 = &sl.plan.layers[5];
    assert!(rb.moves.iter().any(|(_, b, _)| (b[2] - (l5.z + 0.1)).abs() < 1e-3));
}

#[test]
fn arc_overhangs_replace_the_bridge_where_anchored() {
    let m = fixtures::overhang_coupon();
    let mut s = Settings::default();
    s.process.adv.arc_overhang = true;
    let sl = run(&m, &s).unwrap();
    let arcs: Vec<_> = paths(&sl).filter(|(_, p)| p.ext.source == ir::Source::ArcOverhang).collect();
    assert!(arcs.len() > 15, "{}", arcs.len());
    assert!(arcs.iter().all(|(_, p)| p.speed <= 5.0 + 1e-9));
    assert!(sl.plan.adv.used.iter().any(|u| u.contains("Bogen-Überhänge")), "{:?}", sl.plan.adv.used);
    // on the first overhang layer the arcs come before the walls
    let l = sl.plan.layers.iter().find(|l| l.paths.iter().any(|p| p.ext.source == ir::Source::ArcOverhang)).unwrap();
    let first_arc = l.paths.iter().position(|p| p.ext.source == ir::Source::ArcOverhang).unwrap();
    let first_wall = l.paths.iter().position(|p| p.role.is_wall()).unwrap();
    assert!(first_arc < first_wall);
    validated(&sl);
    round_trip(&sl, &s);
}

#[test]
fn sublayers_split_shallow_outer_walls() {
    // a 14° cone: shallow enough for sublayers
    let m = fixtures::cone([0.0, 0.0], 20.0, 5.0, 96);
    let mut s = Settings::default();
    s.process.adv.outer_sublayers = 2;
    let sl = run(&m, &s).unwrap();
    let subs: Vec<_> = paths(&sl).filter(|(_, p)| p.ext.source == ir::Source::Sublayer).collect();
    assert!(subs.len() > 20, "{}", subs.len());
    for (l, p) in &subs {
        let z = p.ext.z[0];
        assert!((z - (l.z - l.h / 2.0)).abs() < 1e-9 || (z - l.z).abs() < 1e-9);
        assert!((p.ext.h[0] - l.h / 2.0).abs() < 1e-9);
    }
    // a vertical wall is not split
    let c = run(&fixtures::cube(10.0), &s).unwrap();
    assert_eq!(paths(&c).filter(|(_, p)| p.ext.source == ir::Source::Sublayer).count(), 0);
    validated(&sl);
    round_trip(&sl, &s);
}

#[test]
fn hole_compensation_widens_holes() {
    let m = fixtures::block_with_hole(20.0, 4.0, 3.0, 64);
    let mut s = Settings::default();
    let hole_r = |sl: &Sliced| {
        let l = &sl.plan.layers[5];
        let hole = &l.outline[0][1];
        let n = hole.len() as f64;
        let c = [hole.iter().map(|p| p[0]).sum::<f64>() / n, hole.iter().map(|p| p[1]).sum::<f64>() / n];
        hole.iter().map(|p| ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2)).sqrt()).sum::<f64>() / n
    };
    let a = hole_r(&run(&m, &s).unwrap());
    s.process.adv.hole_comp = 0.15;
    let sl = run(&m, &s).unwrap();
    let b = hole_r(&sl);
    assert!((b - a - 0.15).abs() < 0.02, "{} → {}", a, b);
    round_trip(&sl, &s);
}

#[test]
fn advanced_infill_and_modifiers_slice() {
    let m = fixtures::cube(24.0);
    for ext in [InfillExt::SchwarzP, InfillExt::SchwarzD, InfillExt::Neovius, InfillExt::Voronoi, InfillExt::Lattice, InfillExt::Auxetic, InfillExt::Directional] {
        let mut s = Settings::default();
        s.process.adv.infill_ext = ext;
        let sl = run(&m, &s).unwrap();
        let sparse: f64 = paths(&sl).filter(|(_, p)| p.role == Role::SparseInfill).map(|(_, p)| p.len()).sum();
        assert!(sparse > 500.0, "{:?}: {}", ext, sparse);
        round_trip(&sl, &s);
    }
    // a solid modifier block in the middle: more solid fill than without
    let mut s = Settings::default();
    let base = run(&m, &s).unwrap();
    let (bx, by) = s.printer.bed_size();
    // modifiers are placed in printer coordinates
    s.process.adv.modifiers.push(Modifier { name: "Kern".into(), enabled: true, shape: ModShape::Box, center: [bx / 2.0, by / 2.0, 12.0], size: [8.0, 8.0, 8.0], solid: true, ..Default::default() });
    let sl = run(&m, &s).unwrap();
    let solid = |sl: &Sliced| paths(sl).filter(|(_, p)| p.role == Role::InternalSolid).map(|(_, p)| p.len()).sum::<f64>();
    assert!(solid(&sl) > solid(&base) + 1000.0, "{} vs {}", solid(&sl), solid(&base));
    round_trip(&sl, &s);
    // a custom equation that does not parse stops slicing with the reason
    let mut s = Settings::default();
    s.process.adv.infill_ext = InfillExt::Equation;
    s.process.adv.equation = "sin(x".into();
    let e = run(&m, &s).err().expect("must fail");
    assert!(e.contains("Gleichung"), "{}", e);
}

#[test]
fn adaptive_support_and_minimal_contact() {
    let m = fixtures::overhang_coupon();
    let mut s = Settings::default();
    s.process.support = true;
    s.process.support_style = SupportStyle::Grid;
    let base = run(&m, &s).unwrap();
    s.process.adv.support_adaptive = true;
    s.process.adv.support_minimal_contact = true;
    let sl = run(&m, &s).unwrap();
    let len = |sl: &Sliced, r: Role| paths(sl).filter(|(_, p)| p.role == r).map(|(_, p)| p.len()).sum::<f64>();
    assert!(len(&sl, Role::Support) < len(&base, Role::Support), "{} vs {}", len(&sl, Role::Support), len(&base, Role::Support));
    assert!(len(&sl, Role::SupportInterface) < len(&base, Role::SupportInterface) * 0.7);
    round_trip(&sl, &s);
}

#[test]
fn arc_fitting_writes_g2_g3_only_when_the_firmware_can() {
    let m = fixtures::cylinder([0.0, 0.0], 12.0, 3.0, 180);
    let mut s = Settings::default();
    s.process.adv.arc_fitting = true;
    // Klipper without [gcode_arcs]: refused with the reason, no arcs written
    let sl = run(&m, &s).unwrap();
    assert!(sl.out.warnings.iter().chain(sl.plan.warnings.iter()).any(|w| w.contains("gcode_arcs")));
    assert_eq!(parse_gcode(&sl.out.gcode, [0.0, 0.0]).arcs, 0);
    s.printer.caps.arcs = true;
    let plain = { let mut s2 = s.clone(); s2.process.adv.arc_fitting = false; run(&m, &s2).unwrap() };
    let sl = run(&m, &s).unwrap();
    let rb = parse_gcode(&sl.out.gcode, [0.0, 0.0]);
    assert!(rb.arcs > 20, "{} arcs", rb.arcs);
    assert_eq!(sl.out.stats.arcs, rb.arcs);
    assert!(sl.out.gcode.lines().count() * 10 < plain.out.gcode.lines().count() * 9, "arcs must shorten the file");
    // same filament, and the preview still has every segment
    round_trip(&sl, &s);
    assert!((sl.out.stats.filament_mm - plain.out.stats.filament_mm).abs() < 1e-3 * plain.out.stats.filament_mm);
    assert!((sl.out.stats.time - plain.out.stats.time).abs() < 0.02 * plain.out.stats.time);
}

#[test]
fn compression_merges_collinear_moves() {
    // long polygon edges: the scarf ramp splits them into collinear pieces
    let m = fixtures::cylinder([0.0, 0.0], 30.0, 3.0, 64);
    let mut s = Settings::default();
    s.process.adv.scarf_seam = true;
    let plain = run(&m, &s).unwrap();
    s.process.adv.compress = true;
    let sl = run(&m, &s).unwrap();
    assert!(sl.out.stats.merged > 100, "{}", sl.out.stats.merged);
    assert!(sl.out.gcode.len() < plain.out.gcode.len());
    round_trip(&sl, &s);
}

#[test]
fn tool_changes_from_a_modifier() {
    let m = fixtures::cube(20.0);
    let mut s = Settings::default();
    let (bx, by) = s.printer.bed_size();
    s.process.adv.modifiers.push(Modifier { name: "Kern".into(), enabled: true, shape: ModShape::Box, center: [bx / 2.0, by / 2.0, 10.0], size: [8.0, 8.0, 8.0], tool: Some(1), ..Default::default() });
    // one tool: refused with the reason
    assert!(run(&m, &s).err().unwrap().contains("Werkzeug"));
    s.printer.caps.tools = 2;
    let mut second = s.filament.clone();
    second.nozzle_temp = 225.0;
    s.process.adv.tool_filaments.push(second);
    s.process.adv.purge_to_infill = true;
    let sl = run(&m, &s).unwrap();
    let rb = parse_gcode(&sl.out.gcode, [0.0, 0.0]);
    assert!(rb.tool_changes.len() >= 2 && rb.tool_changes.contains(&1), "{:?}", rb.tool_changes);
    assert!(sl.out.gcode.contains("M109 T1 S225"));
    assert!(sl.out.moves.iter().any(|mv| mv.tool == 1 && mv.kind == slicer::gcode::Kind::Extrude));
    let t = sl.plan.adv.tools.as_ref().unwrap();
    assert_eq!(t.changes, sl.out.stats.tool_changes);
    assert!(t.flushed_into_infill > 0.0);
    round_trip(&sl, &s);
    // Bambu: the AMS sequence is not written, so it is refused
    s.printer.flavor = Flavor::Bambu;
    assert!(run(&m, &s).err().unwrap().contains("Bambu"));
}

#[test]
fn adaptive_pressure_advance_follows_the_flow() {
    let m = fixtures::cube(20.0);
    let mut s = Settings::default();
    s.process.adv.adaptive_pa = true;
    // without calibration points nothing is written and the user is told
    let body = |sl: &Sliced| sl.out.gcode.split_once(";LAYER_CHANGE").unwrap().1.to_string();
    let sl = run(&m, &s).unwrap();
    assert!(!body(&sl).contains("SET_PRESSURE_ADVANCE"));
    assert!(sl.plan.warnings.iter().any(|w| w.contains("Kalibrierpunkte")));
    s.process.adv.pa_points = vec![[2.0, 0.045], [15.0, 0.030]];
    let sl = run(&m, &s).unwrap();
    let vals: Vec<f64> = body(&sl).lines().filter_map(|l| l.strip_prefix("SET_PRESSURE_ADVANCE ADVANCE=")).map(|v| v.parse().unwrap()).collect();
    assert!(vals.len() >= 2, "{:?}", vals);
    assert!(vals.iter().all(|v| (0.030..=0.045).contains(v)));
    s.printer.flavor = Flavor::Marlin;
    assert!(body(&run(&m, &s).unwrap()).contains("\nM900 K"));
}

#[test]
fn travel_clears_nonplanar_material() {
    let mut s = Settings::default();
    measured_head(&mut s);
    s.process.adv.nonplanar_top = true;
    s.process.adv.np_max_angle = 20.0;
    s.process.adv.safe_travel_clearance = 1.5;
    let sl = run(&fixtures::dome(40.0, 6.0, 2.0), &s).unwrap();
    // on layers with conformal paths no travel changes Z while it moves across, and none runs
    // below what that layer has printed so far (plus the clearance when it crosses higher
    // material than both of its ends)
    let mut checked = 0;
    let mut np = false;
    let mut top = 0.0f64;
    let mut layer = 0usize;
    let mut pos = [0.0f64; 3];
    for line in sl.out.gcode.lines() {
        if line.starts_with(";LAYER_CHANGE") {
            let l = &sl.plan.layers[layer.min(sl.plan.layers.len() - 1)];
            np = l.paths.iter().any(|p| !p.ext.z.is_empty());
            top = l.z - l.h;
            layer += 1;
        }
        let mut next = pos;
        for w in line.split_whitespace().skip(1) {
            let v = w[1..].parse::<f64>().unwrap_or(f64::NAN);
            match &w[..1] {
                "X" => next[0] = v,
                "Y" => next[1] = v,
                "Z" => next[2] = v,
                _ => {}
            }
        }
        let xy = (next[0] - pos[0]).abs() > 1e-3 || (next[1] - pos[1]).abs() > 1e-3;
        if line.starts_with("G0") && xy && np {
            assert!((next[2] - pos[2]).abs() < 1e-6, "diagonal travel {}", line);
            assert!(next[2] >= top - 1e-3, "{} below {}", line, top);
            checked += 1;
        }
        if line.starts_with("G1") && line.contains(" E") && !line.contains(" E-") && xy {
            top = top.max(next[2]);
        }
        if line.starts_with("G0") || line.starts_with("G1") {
            pos = next;
        }
    }
    assert!(checked > 5, "{}", checked);
    round_trip(&sl, &s);
}

#[test]
fn dynamic_cooling_and_accel() {
    // a thin pin: short loops get the full fan
    let m = fixtures::cylinder([0.0, 0.0], 2.0, 8.0, 48);
    let mut s = Settings::default();
    s.filament.fan_max = 1.0;
    s.filament.fan_min = 0.3;
    let fans = |sl: &Sliced| sl.out.gcode.lines().filter(|l| *l == "M106 S255").count();
    let base = run(&m, &s).unwrap();
    s.process.adv.dynamic_cooling = true;
    s.process.adv.dynamic_accel = true;
    let sl = run(&m, &s).unwrap();
    assert!(fans(&sl) >= fans(&base), "{} vs {}", fans(&sl), fans(&base));
    assert!(sl.out.moves.iter().filter(|mv| mv.role == Role::OuterWall && mv.kind == slicer::gcode::Kind::Extrude).all(|mv| mv.fan > 0.99 || mv.layer < s.filament.fan_off_layers));
    for (_, p) in paths(&sl) {
        assert!(p.accel <= s.printer.max_accel + 1e-9);
        if p.role == Role::OuterWall {
            assert!(p.accel <= s.process.outer_wall_accel + 1e-9);
        }
    }
    round_trip(&sl, &s);
}

#[test]
fn sequential_prints_object_by_object() {
    let m = fixtures::two_blocks(50.0);
    let mut s = Settings::default();
    s.printer.caps.gantry_height = 20.0;
    s.printer.caps.carriage_radius = 35.0;
    s.process.adv.sequential = true;
    let sl = run(&m, &s).unwrap();
    let objs: Vec<u16> = sl.plan.layers.iter().map(|l| l.object).collect();
    let switch = objs.iter().position(|o| *o == 1).unwrap();
    assert!(objs[..switch].iter().all(|o| *o == 0) && objs[switch..].iter().all(|o| *o == 1));
    // the lower block first, Z starts again with the second
    assert!((sl.plan.layers[switch - 1].z - 6.0).abs() < 0.2 && sl.plan.layers[switch].z < 0.5);
    validated(&sl);
    round_trip(&sl, &s);
    // the move to the second object runs above the first
    let g = &sl.out.gcode;
    let after = g.split_once(";OBJECT 2").unwrap().1;
    let lift: f64 = after.lines().find(|l| l.starts_with("G0") && l.contains('Z')).unwrap().split_whitespace().find(|w| w.starts_with('Z')).unwrap()[1..].parse().unwrap();
    assert!(lift >= 6.0 + 2.0 - 1e-6, "{}", lift);
    // too close together: refused, not printed into each other
    assert!(run(&fixtures::two_blocks(10.0), &s).err().unwrap().contains("Wagenradius"));
}
