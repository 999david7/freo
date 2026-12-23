//! The exact STEP writer on the demo parts: whenever it writes a file, that file reads back
//! as one solid of the same size, and round features keep their true surfaces.

use freo::model::regen;
use freo::model::step_export;
use freo::model::step_import;

fn check(m: &freo::model::features::ModelData) -> Option<String> {
    let r = regen::run(m);
    assert!(r.errors.is_empty(), "{}: {:?}", m.name, r.errors);
    let text = step_export::step_text(&r, &m.name, "x.stp")?;
    let im = step_import::import(&text).unwrap_or_else(|e| panic!("{}: reimport failed: {e}", m.name));
    assert!(im.solids >= 1, "{}", m.name);
    let mut lo = glam::DVec3::splat(f64::INFINITY);
    let mut hi = glam::DVec3::splat(f64::NEG_INFINITY);
    for f in &im.faces {
        for v in &f.verts {
            lo = lo.min(v.0);
            hi = hi.max(v.0);
        }
    }
    let want = r.topo.bbox.max - r.topo.bbox.min;
    let got = hi - lo;
    assert!((want - got).length() < 1e-3 * (1.0 + want.length()), "{}: size {got:?} vs {want:?}", m.name);
    Some(text)
}

#[test]
fn bracket_exports_exact() {
    let text = check(&freo::app::demo::bracket()).expect("the bracket is a closed manifold");
    assert!(text.contains("ADVANCED_FACE"));
    assert!(text.contains("CYLINDRICAL_SURFACE"), "the bracket's holes and rounds are cylinders");
}

#[test]
fn heavy_part_exports_or_falls_back() {
    // a big part: exact when possible, never an invalid file
    let _ = check(&freo::app::demo::heavy_part());
}
