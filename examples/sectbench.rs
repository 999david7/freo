//! Times the Querschnitt analysis: the exact plane section (`model::exact_faces::plane_section`)
//! against the mesh section it replaces, and compares their areas:
//! `cargo run --release --example sectbench`.

use freo::kernel::math::*;
use freo::model::exact_faces::plane_section;
use freo::model::features::*;
use freo::model::regen;
use freo::sketch::sketch::Sketch;
use std::time::Instant;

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

fn rod() -> ModelData {
    let mut m = ModelData::new_part("STAB");
    m.features.push(feat(10, extrude(TOP_ID, Sketch::circle(5.0, 0.0, 0.0), 40.0, false, false)));
    m
}

fn cross_drilled() -> ModelData {
    let mut m = ModelData::new_part("KREUZ");
    m.features.push(feat(10, extrude(TOP_ID, Sketch::circle(10.0, 0.0, 0.0), 40.0, false, false)));
    m.features.push(feat(11, extrude(FRONT_ID, Sketch::circle(4.0, 0.0, 20.0), 30.0, true, true)));
    m
}

fn best_of<T>(runs: usize, mut f: impl FnMut() -> T) -> (f64, T) {
    let mut best = f64::INFINITY;
    let mut out = None;
    for _ in 0..runs {
        let t = Instant::now();
        out = Some(f());
        best = best.min(t.elapsed().as_secs_f64());
    }
    (best * 1e3, out.unwrap())
}

fn main() {
    let cases: Vec<(ModelData, V3, f64, Option<f64>)> = vec![
        (rod(), V3::Y, 20.0, Some(25.0 * std::f64::consts::PI)),
        (cross_drilled(), V3::Y, 20.0, Some(100.0 * std::f64::consts::PI - 2.0 * (4.0 * 84f64.sqrt() + 100.0 * 0.4f64.asin()))),
        (freo::app::demo::bracket(), V3::X, 0.0, None),
        (freo::app::demo::heavy_part(), V3::X, 0.0, None),
    ];
    for (m, n, w0, want) in cases {
        let r = regen::run(&m);
        let w = if m.name == "STAB" || m.name == "KREUZ" { w0 } else { r.topo.bbox.center().dot(n) };
        let (tm, (am, _, _)) = best_of(5, || freo::app::analysis::section(&r.polys, n, w));
        let (te, ex) = best_of(5, || plane_section(&r, n, w));
        let name = format!("{} ({})", m.name, r.topo.faces.len());
        let err = |a: f64| want.map(|x| format!("{:.1e}", (a - x).abs())).unwrap_or("-".into());
        match ex {
            Some(s) => println!(
                "{:<15} mesh {:>7.3} ms area {:>12.6} (err {:>7})   exact {:>7.3} ms area {:>12.6} (err {:>7}) {} curves, {}",
                name,
                tm,
                am,
                err(am),
                te,
                s.area(),
                err(s.area()),
                s.curves.len(),
                if s.exact { "exact" } else { "mixed" }
            ),
            None => println!("{:<15} mesh {:>7.3} ms area {:>12.6}   exact: refused after {:.3} ms (falls back to the mesh)", name, tm, am, te),
        }
    }
}
