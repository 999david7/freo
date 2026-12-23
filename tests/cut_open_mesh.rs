//! Material entfernen an einem Körper mit offenen Splittern (z. B. aus einem STL-Import): der
//! BSP-Baum ordnete Werkzeugstücke außerhalb des Körpers als „innen“ ein, so dass vom Schnitt
//! ein Stab des Werkzeugs stehen blieb. Die Werkzeugstücke werden jetzt über die verallgemeinerte
//! Windungszahl des Körpers bestätigt. Referenz: dasselbe Ergebnis wie am sauberen Körper.

use freo::kernel::csg::{bbox, signed_volume, subtract_local, union_local, CPolygon, CVertex};
use freo::kernel::math::V3;

fn poly(pts: &[V3], tag: u32) -> CPolygon {
    let n = (pts[1] - pts[0]).cross(pts[2] - pts[0]).normalize();
    CPolygon::new(pts.iter().map(|p| CVertex { p: *p, n }).collect(), tag).unwrap()
}

/// Prism over a convex counter-clockwise outline in the plane (u, v), from w0 to w1 along `w`.
fn prism(outline: &[(f64, f64)], o: V3, u: V3, v: V3, w: V3, w0: f64, w1: f64, tag: u32) -> Vec<CPolygon> {
    let at = |p: (f64, f64), h: f64| o + u * p.0 + v * p.1 + w * h;
    let mut out = vec![];
    let top: Vec<V3> = outline.iter().map(|p| at(*p, w1)).collect();
    let bot: Vec<V3> = outline.iter().rev().map(|p| at(*p, w0)).collect();
    out.push(poly(&top, tag));
    out.push(poly(&bot, tag));
    for i in 0..outline.len() {
        let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
        out.push(poly(&[at(a, w0), at(b, w0), at(b, w1), at(a, w1)], tag));
    }
    out
}

/// Block x, y 0…20, z 0…10.
fn block() -> Vec<CPolygon> {
    prism(&[(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)], V3::ZERO, V3::X, V3::Y, V3::Z, 0.0, 10.0, 1)
}

/// Cylinder r 0.75 along −Y through (10, ·, 10): its axis lies in the top face.
fn rod() -> Vec<CPolygon> {
    let ring: Vec<(f64, f64)> = (0..48).map(|k| {
        let a = k as f64 / 48.0 * std::f64::consts::TAU;
        (0.75 * a.cos(), 0.75 * a.sin())
    }).collect();
    // u = X, v = Z, w = −Y keeps the outline counter-clockwise seen from the far end
    prism(&ring, V3::new(10.0, 25.0, 10.0), V3::X, V3::Z, -V3::Y, 0.0, 20.0, 2)
}

/// A stray sliver facing down just above the top face, like the one Profil 3 left in the
/// imported snowflake (area 0.0015 mm², z = 10.001).
fn sliver() -> CPolygon {
    poly(&[V3::new(9.8, 19.0, 10.001), V3::new(9.9, 19.5, 10.001), V3::new(10.2, 19.0, 10.001)], 3)
}

#[test]
fn a_cut_leaves_no_rod_on_a_solid_with_a_sliver() {
    let clean = subtract_local(&block(), &rod());
    let mut dirty_solid = block();
    dirty_solid.push(sliver());
    let dirty = subtract_local(&dirty_solid, &rod());
    let (vc, vd) = (signed_volume(&clean), signed_volume(&dirty));
    // the clean cut removes half the faceted cylinder over the block's 20 mm (y 5…25 ∩ 0…20 = 15 mm)
    let half = 0.5 * 48.0 * 0.5 * 0.75f64.powi(2) * (std::f64::consts::TAU / 48.0).sin() * 15.0;
    assert!((4000.0 - vc - half).abs() < 1e-9 * 4000.0, "{vc}");
    // the sliver encloses no volume: the same result, nothing of the tool above the top face
    assert!((vd - vc).abs() < 1e-9 * 4000.0, "clean {vc} with sliver {vd}");
    let top = dirty.iter().filter(|p| p.tag == 2).flat_map(|p| p.v.iter().map(|v| v.p.z)).fold(f64::MIN, f64::max);
    assert!(top <= 10.0 + 1e-9, "tool surface above the solid: z {top}");
    assert!(bbox(&dirty).max.z <= 10.001 + 1e-12);
}

#[test]
fn adding_on_a_solid_with_a_sliver_is_unchanged() {
    // a boss 4 × 4 × 5 on the top face: union keeps the same result with the sliver present
    let boss = prism(&[(2.0, 2.0), (6.0, 2.0), (6.0, 6.0), (2.0, 6.0)], V3::ZERO, V3::X, V3::Y, V3::Z, 10.0, 15.0, 4);
    let clean = union_local(&block(), &boss);
    let mut dirty_solid = block();
    dirty_solid.push(sliver());
    let dirty = union_local(&dirty_solid, &boss);
    assert!((signed_volume(&clean) - 4080.0).abs() < 1e-9 * 4080.0);
    // the sliver (outside the boss) stays as it was; everything else is the clean result
    let rest: Vec<CPolygon> = dirty.iter().filter(|p| p.tag != 3).cloned().collect();
    assert_eq!(dirty.len() - rest.len(), 1);
    assert!((signed_volume(&rest) - signed_volume(&clean)).abs() < 1e-9 * 4080.0);
    // the boss keeps all its faces (the sliver's plane only splits them into more pieces)
    let area = |ps: &[CPolygon]| -> f64 {
        ps.iter().filter(|p| p.tag == 4).map(|p| (1..p.v.len() - 1).map(|k| (p.v[k].p - p.v[0].p).cross(p.v[k + 1].p - p.v[0].p).length() * 0.5).sum::<f64>()).sum()
    };
    // sides 4 × 4 × 5 and the top 4 × 4 (the bottom lies on the block and goes)
    assert!((area(&clean) - 96.0).abs() < 1e-9 && (area(&rest) - 96.0).abs() < 1e-9, "{} {}", area(&clean), area(&rest));
}
