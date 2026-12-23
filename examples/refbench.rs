//! Cost of reference owners: regeneration time with and without owners, and the one-off
//! `anchor_references` pass when an old file is opened. `cargo run --release --example refbench`

use freo::model::regen;
use std::time::Instant;

fn strip(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Object(o) => {
            o.remove("owner");
            o.remove("owners");
            o.values_mut().for_each(strip);
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(strip),
        _ => {}
    }
}

fn best(n: usize, mut f: impl FnMut()) -> f64 {
    (0..n).map(|_| {
        let t = Instant::now();
        f();
        t.elapsed().as_secs_f64() * 1e3
    }).fold(f64::MAX, f64::min)
}

fn main() {
    let part = freo::app::demo::bracket();
    let mut v = serde_json::to_value(&part).unwrap();
    strip(&mut v);
    let old: freo::model::features::ModelData = serde_json::from_value(v).unwrap();
    let (anchored, n) = regen::anchor_references(&old);
    println!("bracket: {} features, {} references anchored", old.features.len(), n);
    println!("regen (old file, no owners): {:.2} ms", best(10, || drop(regen::run(&old))));
    println!("regen (with owners):         {:.2} ms", best(10, || drop(regen::run(&anchored))));
    println!("anchor_references (once):    {:.2} ms", best(10, || drop(regen::anchor_references(&old))));
}
