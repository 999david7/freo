//! Object-by-object printing (B10): every separate object is printed to its full height
//! before the next one starts. The print head must not hit the objects already printed, so
//! the plan is refused unless
//! * all objects but the last are lower than the gantry (`MachineCaps::gantry_height`), and
//! * the footprints (convex hulls) of any two objects are at least the carriage radius
//!   (`MachineCaps::carriage_radius`) apart.
//!
//! Both values describe the user's machine; the defaults are conservative guesses, so the
//! printer dialog asks for them. The travel between objects lifts above everything printed.

use super::machine::MachineCaps;
use crate::slicer::mesh::Mesh;
use crate::slicer::poly::{self, Contour, Pt, Shapes};
use std::collections::HashMap;

/// Splits a mesh into its connected parts (triangles that share a vertex position).
pub fn split(m: &Mesh) -> Vec<Mesh> {
    let q = |v: f64| (v * 1e5).round() as i64;
    let mut id: HashMap<(i64, i64, i64), usize> = HashMap::new();
    let vid: Vec<usize> = m
        .v
        .iter()
        .map(|v| {
            let n = id.len();
            *id.entry((q(v.x), q(v.y), q(v.z))).or_insert(n)
        })
        .collect();
    let mut parent: Vec<usize> = (0..id.len()).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    for t in &m.t {
        let a = find(&mut parent, vid[t[0] as usize]);
        for k in 1..3 {
            let b = find(&mut parent, vid[t[k] as usize]);
            if a != b {
                parent[b] = a;
            }
        }
    }
    let mut groups: HashMap<usize, Mesh> = HashMap::new();
    let mut order = vec![];
    for t in &m.t {
        let r = find(&mut parent, vid[t[0] as usize]);
        let g = groups.entry(r).or_insert_with(|| {
            order.push(r);
            Mesh::default()
        });
        let base = g.v.len() as u32;
        for k in 0..3 {
            g.v.push(m.v[t[k] as usize]);
        }
        g.t.push([base, base + 1, base + 2]);
    }
    order.into_iter().map(|r| groups.remove(&r).unwrap()).collect()
}

/// Convex hull (counter-clockwise) of points, Andrew's monotone chain.
pub fn hull(mut pts: Vec<Pt>) -> Contour {
    pts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let cross = |o: Pt, a: Pt, b: Pt| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut h: Vec<Pt> = vec![];
    for pass in 0..2 {
        let start = h.len();
        let it: Box<dyn Iterator<Item = &Pt>> = if pass == 0 { Box::new(pts.iter()) } else { Box::new(pts.iter().rev()) };
        for &p in it {
            while h.len() >= start + 2 && cross(h[h.len() - 2], h[h.len() - 1], p) <= 0.0 {
                h.pop();
            }
            h.push(p);
        }
        h.pop();
    }
    h
}

#[derive(Clone, Debug)]
pub struct Object {
    pub mesh: Mesh,
    pub footprint: Contour,
    pub height: f64,
}

/// The objects in print order (lowest first), or why they cannot be printed one by one.
pub fn arrange(m: &Mesh, caps: &MachineCaps) -> Result<Vec<Object>, String> {
    let mut objs: Vec<Object> = split(m)
        .into_iter()
        .map(|mesh| {
            let (lo, hi) = mesh.bbox();
            let footprint = hull(mesh.v.iter().map(|v| [v.x, v.y]).collect());
            Object { mesh, footprint, height: hi.z - lo.z.min(0.0) }
        })
        .collect();
    objs.sort_by(|a, b| a.height.partial_cmp(&b.height).unwrap().then(a.footprint[0][1].partial_cmp(&b.footprint[0][1]).unwrap()));
    let n = objs.len();
    for (k, o) in objs.iter().enumerate() {
        if k + 1 < n && o.height > caps.gantry_height {
            return Err(format!(
                "Objekt für Objekt: Objekt {} ist {:.1} mm hoch, die Brücke des Druckers liegt bei {:.1} mm – nur das letzte Objekt darf höher sein.",
                k + 1,
                o.height,
                caps.gantry_height
            ));
        }
    }
    for i in 0..n {
        let a: Shapes = vec![vec![objs[i].footprint.clone()]];
        let grown = poly::offset_join(&a, caps.carriage_radius, true);
        for j in i + 1..n {
            let b: Shapes = vec![vec![objs[j].footprint.clone()]];
            if poly::area(&poly::inter(&grown, &b)) > 1e-6 {
                return Err(format!(
                    "Objekt für Objekt: die Objekte {} und {} stehen näher als der Wagenradius ({:.0} mm) – der Druckkopf würde das fertige Objekt treffen. Weiter auseinander stellen.",
                    i + 1,
                    j + 1,
                    caps.carriage_radius
                ));
            }
        }
    }
    Ok(objs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slicer::advanced::fixtures;

    #[test]
    fn split_and_arrange() {
        let m = fixtures::two_blocks(40.0);
        let parts = split(&m);
        assert_eq!(parts.len(), 2);
        let caps = MachineCaps { gantry_height: 25.0, carriage_radius: 30.0, ..Default::default() };
        let objs = arrange(&m, &caps).unwrap();
        // the lower block (6 mm) first
        assert!((objs[0].height - 6.0).abs() < 1e-9 && (objs[1].height - 10.0).abs() < 1e-9);
        // too close for the carriage
        assert!(arrange(&fixtures::two_blocks(10.0), &caps).unwrap_err().contains("Wagenradius"));
        // a first object taller than the gantry
        let low = MachineCaps { gantry_height: 5.0, carriage_radius: 30.0, ..Default::default() };
        assert!(arrange(&m, &low).unwrap_err().contains("Brücke"));
        let h = hull(vec![[0.0, 0.0], [1.0, 0.0], [0.5, 0.2], [1.0, 1.0], [0.0, 1.0]]);
        assert_eq!(h.len(), 4);
    }
}
