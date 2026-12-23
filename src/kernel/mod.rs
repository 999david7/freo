pub mod brep;
pub mod builders;
pub mod bvh;
pub mod cdt;
pub mod corner;
pub mod csg;
pub mod fasthash;
pub mod hlr;
pub mod hull;
pub mod intersect;
pub mod linalg;
pub mod math;
pub mod mesh;
pub mod polygon2d;
pub mod predicates;
pub mod quadrature;
pub mod roots;
pub mod spline;
pub mod ssi;
pub mod topology;
pub mod triangulate;

/// `items.iter().map(f)` on scoped threads (one chunk per core); short lists stay on this one.
pub fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(16);
    if items.len() < 32 || threads < 2 {
        return items.iter().map(f).collect();
    }
    let chunk = items.len().div_ceil(threads);
    std::thread::scope(|s| {
        let handles: Vec<_> = items.chunks(chunk).map(|c| s.spawn(|| c.iter().map(&f).collect::<Vec<R>>())).collect();
        handles.into_iter().flat_map(|h| h.join().expect("worker")).collect()
    })
}
