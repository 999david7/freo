//! Times regeneration with the exact B-rep boolean against the polygon kernel alone
//! (`SW_NO_BREP_BOOL`): `cargo run --release --example boolbench`.

use freo::model::regen;
use std::time::Instant;

fn main() {
    for m in [freo::app::demo::bracket(), freo::app::demo::heavy_part()] {
        let mut line = format!("{:<10}", m.name);
        for (label, off) in [("polygon", true), ("exact", false)] {
            if off {
                std::env::set_var("SW_NO_BREP_BOOL", "1");
            } else {
                std::env::remove_var("SW_NO_BREP_BOOL");
            }
            let mut best = f64::INFINITY;
            let mut r = None;
            for _ in 0..5 {
                let t = Instant::now();
                r = Some(regen::run(&m));
                best = best.min(t.elapsed().as_secs_f64());
            }
            let r = r.unwrap();
            let mask = (1u32 << freo::kernel::topology::BODY_SHIFT) - 1;
            let exact = r.topo.faces.iter().filter(|f| f.polys.first().is_some_and(|&p| r.exact_surfaces.contains_key(&(r.topo.tags[p] & mask)))).count();
            line += &format!("  {label}: {:>7.2} ms, {} polys, {}/{} faces exact, {} exact booleans", best * 1e3, r.polys.len(), exact, r.topo.faces.len(), r.exact_booleans.len());
        }
        println!("{line}");
    }
}
