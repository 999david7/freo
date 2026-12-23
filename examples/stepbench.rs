//! Times the exact STEP writer with and without exact edge curves from the surface intersection
//! kernel: `cargo run --release --example stepbench [-- <part files…>]`.
//! Without arguments it uses the demo parts and two parts with curved-face edges.

use freo::model::features::*;
use freo::model::{regen, step_export};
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

fn cross_drilled() -> ModelData {
    let mut m = ModelData::new_part("KREUZ");
    m.features.push(feat(10, extrude(TOP_ID, Sketch::circle(10.0, 0.0, 0.0), 40.0, false, false)));
    m.features.push(feat(11, extrude(FRONT_ID, Sketch::circle(4.0, 0.0, 20.0), 30.0, true, true)));
    m.features.push(feat(12, extrude(RIGHT_ID, Sketch::circle(3.0, 0.0, 10.0), 30.0, true, true)));
    m.features.push(feat(13, extrude(RIGHT_ID, Sketch::circle(3.0, 0.0, 30.0), 30.0, true, true)));
    m
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut parts: Vec<ModelData> = vec![];
    for a in &args {
        let s = std::fs::read_to_string(a).expect("read");
        parts.push(serde_json::from_str(&s).expect("part json"));
    }
    if parts.is_empty() {
        parts = vec![freo::app::demo::bracket(), freo::app::demo::heavy_part(), cross_drilled()];
    }
    for m in &parts {
        let r = regen::run(m);
        let runs = 5;
        let mut line = format!("{:<12}", m.name);
        for (label, off) in [("mesh-points", true), ("ssi", false)] {
            if off {
                std::env::set_var("SW_STEP_NO_SSI", "1");
            } else {
                std::env::remove_var("SW_STEP_NO_SSI");
            }
            let mut best = f64::INFINITY;
            let mut text = None;
            for _ in 0..runs {
                let t = Instant::now();
                text = step_export::step_text(&r, &m.name, "x.stp");
                best = best.min(t.elapsed().as_secs_f64());
            }
            let kinds = text.as_deref().map(|t| format!("ellipse {} bspline {} circle {}", t.matches("ELLIPSE(").count(), t.matches("B_SPLINE_CURVE_WITH_KNOTS(").count(), t.matches("CIRCLE(").count())).unwrap_or_else(|| "no exact export".into());
            line += &format!("  {label}: {:>8.2} ms ({kinds})", best * 1e3);
        }
        println!("{line}");
    }
}
