//! Engineering workspace: calculations against independent reference values and the
//! component generators against exact geometric volumes.

use freo::eng::generators::{generate, rebuild, GeneratorSpec};
use freo::eng::gears::{Internal, Spur};
use freo::eng::{run, Args};
use freo::kernel::csg::signed_volume;
use freo::kernel::math::V2;
use freo::model::features::*;
use freo::model::regen;
use std::f64::consts::PI;

fn calc(name: &str, args: &[&str]) -> freo::eng::Report {
    run(name, &Args::parse(args.iter().copied()).unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1e-12)
}

fn shoelace(p: &[V2]) -> f64 {
    (0..p.len()).map(|i| {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        a.x * b.y - b.x * a.y
    }).sum::<f64>() / 2.0
}

fn volume(m: &ModelData) -> f64 {
    let r = regen::run(m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    // on the exact surfaces where known (circles, cylinders), else the facet volume
    freo::model::massprops::exact_integrals(&r).map_or_else(|| signed_volume(&r.polys), |i| i.volume)
}

#[test]
fn bolt_m10_matches_vdi_2230_table() {
    // VDI 2230-1 Table A1: M10, 8.8, μG = 0.12 → FMzul = 29.6 kN; MA = 51 N·m with μK = 0.12
    let r = calc("bolt", &["d=10", "class=8.8", "mu_g=0.12", "dw=16", "dh=11"]);
    let fm = r.get("fm").unwrap();
    assert!(close(fm, 29_600.0, 0.01), "FM {fm}");
    let ma = r.get("ma").unwrap() / 1000.0;
    assert!(ma > 48.0 && ma < 53.0, "MA {ma}");
    assert!(r.results.iter().all(|i| !i.estimate), "dw and dh given: no estimate");
    // without dw/dh the torque is flagged as an estimate
    let r = calc("bolt", &["d=10"]);
    assert!(r.results.iter().any(|i| i.key == "ma" && i.estimate));
    // imperial input: 0.5 in is not in the coarse table, so a pitch is required
    assert!(run("bolt", &Args::parse(["d=0.5 in"]).unwrap()).is_err());
    assert!(run("bolt", &Args::parse(["d=10", "class=7.7"]).unwrap()).is_err());
}

#[test]
fn bearing_life_iso_281() {
    let r = calc("bearing", &["c=10 kN", "fr=1000", "rpm=1000"]);
    assert!(close(r.get("l10").unwrap(), 1000.0, 1e-12));
    assert!(close(r.get("l10h").unwrap(), 1e9 / 60_000.0, 1e-12));
    let r = calc("bearing", &["c=10000", "fr=1000", "type=roller", "reliability=99"]);
    assert!(close(r.get("lna").unwrap(), 0.25 * 10f64.powf(10.0 / 3.0), 1e-12));
    assert!(run("bearing", &Args::parse(["c=10000", "fr=1000", "fa=500"]).unwrap()).is_err(), "axial load needs X/Y");
}

#[test]
fn springs_en_13906() {
    let r = calc("compression-spring", &["d=2", "dm=20", "n=10", "l0=60", "force=20"]);
    assert!(close(r.get("rate").unwrap(), 2.0375, 1e-12));
    assert!(close(r.get("s").unwrap(), 20.0 / 2.0375, 1e-12));
    assert!(close(r.get("tau").unwrap(), 8.0 * 20.0 * 20.0 / (PI * 8.0), 1e-12));
    assert!(close(r.get("lc").unwrap(), 24.0, 1e-12), "nt = n + 2, ground");
    assert!(r.assumptions.iter().any(|a| a.contains("EN 10270-1")), "modulus assumption is stated");
    // torsion spring: RMT = d⁴E/(3667 D n)
    let r = calc("torsion-spring", &["d=2", "dm=16", "n=5", "moment=100"]);
    assert!(close(r.get("rate").unwrap(), 16.0 * 206_000.0 / (3667.0 * 16.0 * 5.0), 1e-12));
    // extension spring below its initial tension does not open
    let r = calc("extension-spring", &["d=1", "dm=8", "n=20", "f0=5", "force=4"]);
    assert_eq!(r.get("s").unwrap(), 0.0);
    assert!(!r.warnings.is_empty());
}

#[test]
fn gear_pair_and_planetary() {
    let r = calc("gear", &["module=2", "z1=20", "z2=40"]);
    assert!(close(r.get("eps_alpha").unwrap(), 1.63519, 2e-5));
    assert!(close(r.get("a").unwrap(), 60.0, 1e-12));
    assert!(close(r.get("da1").unwrap(), 44.0, 1e-12));
    assert!(close(r.get("df1").unwrap(), 35.0, 1e-12));
    // z = 12 without profile shift undercuts
    let r = calc("gear", &["module=1", "z1=12", "z2=30"]);
    assert!(r.warnings.iter().any(|w| w.contains("Unterschnitt")));
    let r = calc("planetary", &["zs=12", "zp=18", "planets=3"]);
    assert!(close(r.get("ratio").unwrap(), 5.0, 1e-12));
    assert!(r.warnings.is_empty());
    assert!(run("planetary", &Args::parse(["zs=12", "zp=18", "zr=50"]).unwrap()).is_err());
    let r = calc("gear-strength", &["module=2", "z=20", "width=20", "torque=20 Nm"]);
    assert!(close(r.get("sigma").unwrap(), 1000.0 / (20.0 * 2.0 * 0.322), 1e-9));
}

#[test]
fn drives_and_sheet_metal() {
    let r = calc("torque", &["torque=10 Nm", "rpm=1500"]);
    assert!(close(r.get("power").unwrap(), 10.0 * 2.0 * PI * 25.0, 1e-12));
    let r = calc("belt", &["d1=100", "d2=100", "center=300"]);
    assert!(close(r.get("length").unwrap(), 600.0 + 100.0 * PI, 1e-12));
    let r = calc("chain", &["pitch=12.7", "z1=20", "z2=20", "center=500"]);
    assert_eq!(r.get("links_even").unwrap(), 100.0);
    assert!(close(r.get("center_new").unwrap(), 12.7 / 4.0 * 160.0, 1e-12));
    let r = calc("bend", &["t=2", "r=2", "angle=90", "k=0.5", "leg1=50", "leg2=30"]);
    assert!(close(r.get("ba").unwrap(), PI / 2.0 * 3.0, 1e-12));
    assert!(close(r.get("ossb").unwrap(), 4.0, 1e-12));
    assert!(close(r.get("flat").unwrap(), 80.0 - (8.0 - 1.5 * PI), 1e-12));
    // the measured allowance gives back the K-factor
    let r = calc("bend", &["t=2", "r=2", "angle=90", "ba_measured=4.712389"]);
    assert!(close(r.get("k").unwrap(), 0.5, 1e-6));
    let r = calc("shaft", &["d=20", "torque=100 Nm", "allowable=200"]);
    assert!(close(r.get("tau").unwrap(), 100_000.0 * 16.0 / (PI * 8000.0), 1e-12));
}

#[test]
fn units_are_checked_and_converted() {
    assert!(run("shaft", &Args::parse(["d=20 lbf"]).unwrap()).is_err());
    let a = calc("shaft", &["d=1 in", "torque=100 lbf*in"]);
    let b = calc("shaft", &["d=25.4", "torque=11298.48290276167"]);
    assert!(close(a.get("tau").unwrap(), b.get("tau").unwrap(), 1e-9));
    let j = a.to_json(true);
    let tau = j["results"].as_array().unwrap().iter().find(|r| r["key"] == "tau").unwrap();
    assert_eq!(tau["unit"], "psi");
}

#[test]
fn spur_gear_generator_is_exact_geometry() {
    let spec = GeneratorSpec::SpurGear { module: 2.0, teeth: 24, pressure_angle: 20.0, shift: 0.0, width: 10.0, bore: 12.0, backlash: 0.0 };
    let m = generate(&spec).unwrap();
    let g = Spur::new(2.0, 24, 20.0, 0.0).unwrap();
    let area = shoelace(&g.outline(8));
    let expect = 10.0 * area - PI * 36.0 * 10.0;
    let v = volume(&m);
    assert!(close(v, expect, 1e-3), "gear volume {v} vs {expect}");
    // the outline area is close to the gear's annulus between root and tip
    assert!(area > PI * g.rf().powi(2) && area < PI * g.ra().powi(2));
    let b = freo::kernel::csg::bbox(&regen::run(&m).polys);
    assert!((b.max.y - 10.0).abs() < 1e-6 && b.min.y.abs() < 1e-6, "{b:?}");
    assert!(b.max.x <= g.ra() + 1e-6 && b.max.x > g.ra() - 0.5);

    // parametric: change the tooth count and width, keep a user feature
    let mut m2 = m.clone();
    m2.parameters.iter_mut().find(|p| p.name == "ZAEHNE").unwrap().expr = "30".into();
    m2.parameters.iter_mut().find(|p| p.name == "BREITE").unwrap().expr = "8".into();
    let FeatureKind::Extrude(mut cut) = FeatureKind::new_extrude() else { unreachable!() };
    cut.plane = Some(PlaneRef::Datum(TOP_ID));
    cut.sketch = freo::sketch::sketch::Sketch::circle(3.0, 20.0, 0.0);
    cut.depth_type = DepthType::ThroughAll;
    cut.remove = true;
    let id = m2.next_id;
    m2.features.push(Feature { id, name: "Erleichterung".into(), kind: FeatureKind::Extrude(cut), suppressed: false, hidden: false });
    m2.next_id += 1;
    let m3 = rebuild(&m2).unwrap();
    assert!(m3.feature(id).is_some(), "user feature kept");
    let g30 = Spur::new(2.0, 30, 20.0, 0.0).unwrap();
    let expect = 8.0 * (shoelace(&g30.outline(8)) - PI * 36.0 - PI * 9.0);
    let v = volume(&m3);
    assert!(close(v, expect, 1e-3), "rebuilt gear {v} vs {expect}");
    // the generator spec round-trips through the part file
    let text = serde_json::to_string(&m3).unwrap();
    let back: ModelData = serde_json::from_str(&text).unwrap();
    assert_eq!(back.apps.generator, m3.apps.generator);
    // invalid input is refused, not silently clamped
    assert!(generate(&GeneratorSpec::SpurGear { module: 2.0, teeth: 24, pressure_angle: 20.0, shift: 0.0, width: 10.0, bore: 60.0, backlash: 0.0 }).is_err());
    assert!(generate(&GeneratorSpec::SpurGear { module: 1.0, teeth: 8, pressure_angle: 20.0, shift: 1.4, width: 5.0, bore: 0.0, backlash: 0.0 }).is_err(), "pointed teeth");
}

#[test]
fn internal_gear_rack_spring_and_shaft_generators() {
    let ring = Internal::new(1.5, 60, 20.0).unwrap();
    let m = generate(&GeneratorSpec::InternalGear { module: 1.5, teeth: 60, pressure_angle: 20.0, width: 12.0, outer_diameter: 110.0, backlash: 0.0 }).unwrap();
    let expect = 12.0 * (PI * 55.0 * 55.0 - shoelace(&ring.outline(8)));
    let v = volume(&m);
    assert!(close(v, expect, 1e-3), "ring {v} vs {expect}");

    let pts = freo::eng::gears::rack_outline(2.0, 20.0, 10, 5.0).unwrap();
    let m = generate(&GeneratorSpec::Rack { module: 2.0, pressure_angle: 20.0, teeth: 10, width: 15.0, back: 5.0 }).unwrap();
    let v = volume(&m);
    let expect = 15.0 * shoelace(&pts).abs();
    assert!(close(v, expect, 1e-6), "rack {v} vs {expect}");

    // spring: Pappus, wire cross-section swept along the coil centre line
    let (d, dm, l0, nt) = (2.0, 20.0, 40.0, 8.0);
    let spec = GeneratorSpec::CompressionSpring { wire: d, mean_diameter: dm, free_length: l0, coils: nt, left_handed: false };
    let m = generate(&spec).unwrap();
    let v = volume(&m);
    let expect = PI * d * d / 4.0 * PI * dm * nt;
    assert!(close(v, expect, 0.01), "spring {v} vs {expect}");
    let b = freo::kernel::csg::bbox(&regen::run(&m).polys);
    assert!(b.min.y > -0.05 && (b.max.y - l0).abs() < 0.1, "spring ends at 0 and L0: {b:?}");
    assert!(freo::eng::generators::spring_rate(&spec).unwrap() > 0.0);
    assert!(generate(&GeneratorSpec::CompressionSpring { wire: 2.0, mean_diameter: 20.0, free_length: 15.0, coils: 8.0, left_handed: false }).is_err(), "coils would touch");

    // stepped shaft with 1 mm chamfers at both ends
    let m = generate(&GeneratorSpec::Shaft { sections: vec![(20.0, 30.0), (30.0, 40.0), (20.0, 30.0)], chamfer: 1.0 }).unwrap();
    let cyl = |dd: f64, l: f64| PI * dd * dd / 4.0 * l;
    // a 45° chamfer removes the ring (r−c … r) × c minus its triangle: V = π c (r² − (r−c)² )/... computed exactly as a frustum
    let frustum = |r1: f64, r2: f64, h: f64| PI * h / 3.0 * (r1 * r1 + r1 * r2 + r2 * r2);
    let end = frustum(9.0, 10.0, 1.0) + cyl(20.0, 29.0);
    let expect = 2.0 * end + cyl(30.0, 40.0);
    let v = volume(&m);
    assert!(close(v, expect, 2e-3), "shaft {v} vs {expect}");
}

#[test]
fn engineering_window_and_generator_in_the_app() {
    use freo::app::App;
    let mut app = App::new(None);
    let ctx = eframe::egui::Context::default();
    app.apps.eng.open = true;
    let frame = |app: &mut App| {
        let _ = ctx.run(Default::default(), |ctx| {
            eframe::egui::CentralPanel::default().show(ctx, |ui| app.apps_ribbon_ui(ui));
            app.apps_windows(ctx);
        });
    };
    // every calculation's default inputs are valid and compute
    for (i, (name, _)) in freo::eng::CALCULATIONS.iter().enumerate() {
        let fields = freo::eng::inputs(name);
        assert!(!fields.is_empty(), "{name} has a form");
        let a = Args(fields.iter().map(|f| (f.0.to_string(), f.1.to_string())).collect());
        run(name, &a).unwrap_or_else(|e| panic!("{name} defaults: {e}"));
        app.apps.eng.calc = i;
        frame(&mut app);
    }
    // every generator's default form builds a valid part
    app.apps.eng.page = 1;
    for (i, (kind, _, fields)) in freo::eng::generators::KINDS.iter().enumerate() {
        let a = Args(fields.iter().map(|f| (f.0.to_string(), f.1.to_string())).collect());
        let spec = freo::eng::generators::spec_from_args(kind, &a).unwrap();
        app.apps.eng.gen_kind = i;
        frame(&mut app);
        app.eng_generate(&spec);
        assert!(app.result.errors.is_empty(), "{kind}: {:?}", app.result.errors);
        assert!(!app.result.polys.is_empty(), "{kind} has a solid");
        assert!(app.dirty, "a generated part is unsaved");
    }
    // parameter change → rebuild through the app, undoable
    let spec = GeneratorSpec::SpurGear { module: 1.0, teeth: 20, pressure_angle: 20.0, shift: 0.0, width: 5.0, bore: 0.0, backlash: 0.0 };
    app.eng_generate(&spec);
    let v20 = signed_volume(&app.result.polys);
    app.data.parameters.iter_mut().find(|p| p.name == "ZAEHNE").unwrap().expr = "40".into();
    app.eng_rebuild();
    let v40 = signed_volume(&app.result.polys);
    assert!(v40 > 3.5 * v20, "{v20} → {v40}");
    app.do_undo();
    assert!(app.data.parameters.iter().any(|p| p.name == "ZAEHNE"));
    frame(&mut app);
}

#[test]
fn helical_gear_is_a_twisted_involute() {
    let spec = GeneratorSpec::HelicalGear { module: 2.0, teeth: 20, pressure_angle: 20.0, helix_angle: 20.0, shift: 0.0, width: 16.0, bore: 0.0, backlash: 0.0 };
    let m = generate(&spec).unwrap();
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(freo::model::flex::open_edges(&r.polys), 0, "watertight");
    let g = Spur::helical(2.0, 20, 20.0, 20.0, 0.0).unwrap();
    // transverse module 2/cos 20° and the tip diameter d + 2 mn
    assert!(close(2.0 * g.r(), 40.0 / 20f64.to_radians().cos(), 1e-12));
    assert!(close(g.ra() - g.r(), 2.0, 1e-12));
    // a twist keeps every section's area: V = A·b (facets between 1° rings)
    let expect = shoelace(&g.outline(8)) * 16.0;
    let v = signed_volume(&r.polys);
    assert!(close(v, expect, 2e-3), "helical {v} vs {expect}");
    // the top section is turned by b·360°·tan β/(π d) about the axis
    let turn = 16.0 * 360.0 * 20f64.to_radians().tan() / (PI * 2.0 * g.r());
    assert!(close(g.twist_per_width() * 16.0, turn, 1e-12));
    let ext = |f: &dyn Fn(&freo::kernel::math::V3) -> bool| r.polys.iter().flat_map(|p| p.v.iter()).filter(|v| f(&v.p)).count();
    assert!(ext(&|p| (p.y - 16.0).abs() < 1e-9) > 0 && ext(&|p| p.y.abs() < 1e-9) > 0);

    // the pair calculation: overlap ratio εβ = b sin β/(π mn)
    let rep = calc("gear", &["module=2", "z1=20", "z2=40", "beta=20", "width=16"]);
    assert!(close(rep.get("eps_beta").unwrap(), 16.0 * 20f64.to_radians().sin() / (PI * 2.0), 1e-12));
    assert!(close(rep.get("a").unwrap(), 60.0 / 20f64.to_radians().cos(), 1e-12));

    // twisted extrude: flipped direction and symmetric depth keep the volume and stay solid
    for (flip, sym) in [(true, false), (false, true)] {
        let mut mm = m.clone();
        if let FeatureKind::Extrude(e) = &mut mm.features.iter_mut().find(|f| f.name == "Schrägverzahnung").unwrap().kind {
            e.flip = flip;
            if sym {
                e.depth_type = DepthType::Symmetric;
            }
        }
        let rr = regen::run(&mm);
        assert!(rr.errors.is_empty(), "{:?}", rr.errors);
        assert!(close(signed_volume(&rr.polys), expect, 2e-3), "flip {flip} sym {sym}: {}", signed_volume(&rr.polys));
    }
    // a taper and a twist together are refused
    let mut mm = m.clone();
    if let FeatureKind::Extrude(e) = &mut mm.features.iter_mut().find(|f| f.name == "Schrägverzahnung").unwrap().kind {
        e.taper = Dim::v(2.0);
    }
    assert!(!regen::run(&mm).errors.is_empty());
}

#[test]
fn ball_bearing_from_catalogue_envelope() {
    let (d, dd, b) = (20.0, 47.0, 14.0);
    let m = generate(&GeneratorSpec::BallBearing { bore: d, outer: dd, width: b }).unwrap();
    let r = regen::run(&m);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let (dw, z) = freo::eng::generators::bearing_balls(d, dd);
    let rm = (d + dd) / 4.0;
    let (a, h) = (0.515 * dw, 0.3 * dw);
    let rings = PI * b * ((dd / 2.0).powi(2) - (rm + h).powi(2)) + PI * b * ((rm - h).powi(2) - (d / 2.0).powi(2));
    // the torus groove removes its cross-section outside the gap band |u| < h (Pappus)
    let band = 2.0 * (h * (a * a - h * h).sqrt() + a * a * (h / a).asin());
    let groove = 2.0 * PI * rm * (PI * a * a - band);
    let balls = z as f64 * 4.0 / 3.0 * PI * (dw / 2.0).powi(3);
    let expect = rings - groove + balls;
    let v = volume(&m);
    assert!(close(v, expect, 5e-3), "bearing {v} vs {expect}");
    // envelope exactly as entered
    let bb = freo::kernel::csg::bbox(&r.polys);
    assert!((bb.max.x - dd / 2.0).abs() < 1e-6 && (bb.max.y - b / 2.0).abs() < 1e-6, "{bb:?}");
    assert!(generate(&GeneratorSpec::BallBearing { bore: 20.0, outer: 21.0, width: 5.0 }).is_err());
    // rebuild after a parameter change keeps the pattern pointing at the ball
    let mut m2 = m.clone();
    m2.parameters.iter_mut().find(|p| p.name == "AUSSEN_D").unwrap().expr = "52".into();
    let m3 = rebuild(&m2).unwrap();
    assert!(regen::run(&m3).errors.is_empty());
}

#[test]
fn planetary_assembly_meshes_without_interference() {
    use freo::eng::planetary::*;
    use freo::model::assembly as am;
    let s = PlanetarySpec { module: 1.0, sun: 12, planet: 18, planets: 3, pressure_angle: 20.0, width: 5.0, sun_bore: 4.0, planet_bore: 4.0, backlash: 0.0 };
    let asm = assembly(&s).unwrap();
    assert_eq!(asm.components.len(), 5);
    let mut cache = am::PartCache::default();
    let res = am::regen(&asm, &mut cache, &am::RegenOpts::default());
    let hits = am::interference(&asm, &res);
    assert!(hits.is_empty(), "teeth mesh: {hits:?}");
    // without backlash the flanks touch: the meshing pairs are at distance 0 and overlap only by
    // rounding (≪ 1e-3 mm³), the planets stay clear of each other
    let comps: Vec<_> = asm.components.iter().collect();
    let tree = |i: usize| freo::kernel::bvh::TriangleTree::from_polygons(&am::world_polys(comps[i], &res));
    for (i, j) in [(0, 1), (0, 2), (0, 3), (1, 4), (2, 4), (3, 4)] {
        assert_eq!(tree(i).min_distance(&tree(j)).unwrap().0, 0.0, "{i}–{j} in mesh");
        let v = freo::kernel::csg::signed_volume(&freo::kernel::csg::intersect(&am::world_polys(comps[i], &res), &am::world_polys(comps[j], &res)));
        assert!(v < 1e-3, "{i}–{j} overlap {v}");
    }
    assert!(tree(1).min_distance(&tree(2)).unwrap().0 > 1.0);
    // half a tooth off, the planet collides with the sun
    let mut bad = asm.clone();
    let p = &mut bad.components[1];
    p.placement.rot *= glam::DQuat::from_rotation_y(std::f64::consts::PI / 18.0);
    let res = am::regen(&bad, &mut cache, &am::RegenOpts::default());
    assert!(!am::interference(&bad, &res).is_empty(), "a mis-phased planet must interfere");
    assert!(assembly(&PlanetarySpec { planets: 4, ..s.clone() }).is_ok(), "30·sin 45° = 21.2 > zp + 2");
    assert!(assembly(&PlanetarySpec { planets: 5, ..s.clone() }).is_err(), "(12 + 48)/5 is integral but 30·sin 36° < zp + 2: the planets collide");
    assert!(assembly(&PlanetarySpec { planets: 7, ..s }).is_err());
}

#[test]
fn planetary_assembly_and_material_page_in_the_app() {
    use freo::app::App;
    let mut app = App::new(None);
    let s = freo::eng::planetary::PlanetarySpec { module: 1.0, sun: 12, planet: 18, planets: 3, pressure_angle: 20.0, width: 5.0, sun_bore: 0.0, planet_bore: 0.0, backlash: 0.0 };
    app.eng_open_assembly(freo::eng::planetary::assembly(&s).unwrap());
    assert!(app.in_asm());
    app.run_interference();
    app.run_clearance(2.0);
    let info = app.creo.tools.info.as_ref().unwrap().1.clone();
    assert!(info.contains("SPIELANALYSE"), "{info}");
    // the material page assigns a sourced density to a part
    let mut app = App::new(None);
    app.eng_generate(&GeneratorSpec::SpurGear { module: 1.0, teeth: 20, pressure_angle: 20.0, shift: 0.0, width: 5.0, bore: 0.0, backlash: 0.0 });
    let ctx = eframe::egui::Context::default();
    app.apps.eng.open = true;
    app.apps.eng.page = 2;
    for _ in 0..2 {
        let _ = ctx.run(Default::default(), |ctx| app.apps_windows(ctx));
    }
    assert!(app.apps.eng.mats.as_ref().is_some_and(|m| m.0.len() >= 13));
}

#[test]
fn backlash_opens_the_flanks_by_the_expected_gap() {
    use freo::eng::planetary::*;
    use freo::model::assembly as am;
    // js = 0.1 per gear: each meshing pair has jt = 0.2 on the reference circle; with the
    // teeth centred in the spaces each flank side gets half the normal backlash,
    // jn/2 = jt·cos α/2 = 0.0940 mm
    let s = PlanetarySpec { module: 1.0, sun: 12, planet: 18, planets: 3, pressure_angle: 20.0, width: 5.0, sun_bore: 0.0, planet_bore: 0.0, backlash: 0.1 };
    let asm = assembly(&s).unwrap();
    let mut cache = am::PartCache::default();
    let res = am::regen(&asm, &mut cache, &am::RegenOpts::default());
    assert!(am::interference(&asm, &res).is_empty());
    let gaps = am::clearance(&asm, &res, 0.5);
    let expect = 0.2 * 20f64.to_radians().cos() / 2.0;
    for (a, b) in [(100, 101), (100, 102), (100, 103), (101, 104), (102, 104), (103, 104)] {
        let (a, b) = (asm.components[a - 100].id, asm.components[b - 100].id);
        let g = gaps.iter().find(|g| (g.a, g.b) == (a, b)).unwrap_or_else(|| panic!("{a}–{b} missing: {gaps:?}"));
        // the flanks are polygons (chords of the involute): a few hundredths
        assert!((g.gap - expect).abs() < 0.015, "{a}–{b}: gap {} instead of {expect}", g.gap);
    }
    // the tooth gets thinner by js on the reference circle
    let g0 = freo::eng::gears::Spur::new(2.0, 20, 20.0, 0.0).unwrap();
    let g1 = g0.with_backlash(0.1).unwrap();
    assert!((g0.s() - g1.s() - 0.1).abs() < 1e-12);
    assert!(g0.with_backlash(0.6).is_err(), "more than m/4");
    // a parameter of the generated part, and a smaller volume
    let spec = GeneratorSpec::SpurGear { module: 2.0, teeth: 20, pressure_angle: 20.0, shift: 0.0, width: 10.0, bore: 0.0, backlash: 0.0 };
    let m0 = generate(&spec).unwrap();
    let mut m1 = m0.clone();
    m1.parameters.iter_mut().find(|p| p.name == "FLANKENSPIEL").expect("parameter").expr = "0.1".into();
    let m1 = rebuild(&m1).unwrap();
    let (v0, v1) = (volume(&m0), volume(&m1));
    // 20 teeth lose about js · b · h each (h = tooth height 2.25 m, tapering): a few mm³
    assert!(v0 - v1 > 20.0 * 0.1 * 10.0 * 2.0 && v0 - v1 < 20.0 * 0.1 * 10.0 * 4.5, "{v0} → {v1}");
}

#[test]
fn sprocket_generator_is_the_iso_606_profile() {
    use freo::eng::sprockets::Sprocket;
    let spec = GeneratorSpec::Sprocket { pitch: 12.7, roller: 8.51, teeth: 20, width: 7.2, bore: 10.0 };
    let m = generate(&spec).unwrap();
    let s = Sprocket::new(12.7, 8.51, 20).unwrap();
    let expect = 7.2 * (shoelace(&s.outline(10).unwrap()) - PI * 25.0);
    let v = volume(&m);
    assert!(close(v, expect, 2e-3), "{v} vs {expect}");
    let r = calc("sprocket", &["pitch=12.7", "roller=8.51", "z=20"]);
    assert!((r.get("d").unwrap() - 81.1839).abs() < 1e-3);
    assert!((r.get("df").unwrap() - (81.1839 - 8.51)).abs() < 1e-3);
    // rebuild from the part parameters: more teeth, larger pitch circle
    let mut m2 = m.clone();
    m2.parameters.iter_mut().find(|p| p.name == "ZAEHNE").unwrap().expr = "30".into();
    let m3 = rebuild(&m2).unwrap();
    assert!(volume(&m3) > v * 1.8);
    assert!(generate(&GeneratorSpec::Sprocket { pitch: 12.7, roller: 12.0, teeth: 20, width: 7.2, bore: 0.0 }).is_err());
}
