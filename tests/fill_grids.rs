//! Füllmuster mit Kreis- und Spiralraster (zusätzlich zu Quadrat/Raute/Dreieck).

use freo::kernel::math::V2;
use freo::model::features::FillGrid;

#[test]
fn circle_grid_rings() {
    let p = FillGrid::Circle.points(10.0, 0.0, 35.0);
    // rings at r = 10, 20, 30, 40 with round(2πk) points: 6, 13, 19, 25
    assert_eq!(p.len(), 6 + 13 + 19 + 25);
    for (k, n) in [(1, 6), (2, 13), (3, 19)] {
        let ring: Vec<&V2> = p.iter().filter(|x| (x.length() - 10.0 * k as f64).abs() < 1e-9).collect();
        assert_eq!(ring.len(), n);
        // equal spacing along the ring, never closer than the radial spacing allows
        let chord = 2.0 * 10.0 * k as f64 * (std::f64::consts::PI / n as f64).sin();
        assert!((ring[0].distance(*ring[1]) - chord).abs() < 1e-9);
        assert!(chord > 9.0 && chord < 10.5, "{chord}");
    }
    // rotation turns the first point
    let r = FillGrid::Circle.points(10.0, 30f64.to_radians(), 10.0);
    assert!((r[0].y.atan2(r[0].x).to_degrees() - 30.0).abs() < 1e-9);
}

#[test]
fn spiral_grid() {
    let s = 5.0;
    let p = FillGrid::Spiral.points(s, 0.0, 50.0);
    assert!(p.len() > 50);
    // the radius grows by s per turn: r = s·θ/2π, first point one turn out at r = s
    assert!((p[0].length() - s).abs() < 1e-9 && p[0].y.abs() < 1e-9);
    for w in p.windows(2) {
        assert!(w[1].length() > w[0].length());
        let d = w[0].distance(w[1]);
        assert!(d > 0.9 * s && d <= s + 1e-9, "points about s apart along the spiral: {d}");
    }
    assert!(p.last().unwrap().length() <= 55.0 + 1e-9);
    // every point lies on the spiral: θ (unwrapped) = 2π r / s
    let mut turns = 0.0;
    let mut prev = 0.0;
    for x in &p {
        let mut a = x.y.atan2(x.x);
        if a < -1e-9 {
            a += std::f64::consts::TAU;
        }
        a = a.max(0.0);
        if a + 1e-9 < prev {
            turns += 1.0;
        }
        prev = a;
        let th = a + std::f64::consts::TAU * (turns + 1.0);
        assert!((x.length() - s * th / std::f64::consts::TAU).abs() < 1e-6, "{x:?}");
    }
}

#[test]
fn mcp_fill_with_circle_grid() {
    let mut s = freo::mcp::Session::new();
    let call = |s: &mut freo::mcp::Session, n: &str, a: serde_json::Value| s.call(n, a.as_object().unwrap()).map(|_| ()).map_err(|e| format!("{n}: {e}"));
    call(&mut s, "new_part", serde_json::json!({ "name": "F" })).unwrap();
    call(&mut s, "add_extrude", serde_json::json!({ "plane": "FRONT", "shapes": [{ "type": "circle", "radius": 50 }], "depth": 5 })).unwrap();
    call(&mut s, "add_hole", serde_json::json!({ "plane": "+Z", "x": 0, "y": 0, "diameter": 3, "through_all": true })).unwrap();
    let hole = s.data().features.last().unwrap().name.clone();
    call(&mut s, "add_pattern", serde_json::json!({ "features": [hole], "kind": "fill", "grid": "circle", "spacing": 10, "plane": "+Z", "shapes": [{ "type": "circle", "radius": 35 }] })).unwrap();
    let r = s.result();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let id = s.data().features.last().unwrap().id;
    assert_eq!(r.pattern_instances[&id].len(), 6 + 13 + 19, "three rings inside r = 35");
    // volume: disc minus 39 holes of r = 1.5 (faceted polygons are exact in BSP, so compare with
    // the leader's hole area times 39)
    let vol = |r: &freo::model::regen::RegenResult| -> f64 {
        r.polys.iter().map(|p| {
            let v: Vec<_> = p.v.iter().map(|x| x.p).collect();
            (1..v.len() - 1).map(|k| v[0].dot(v[k].cross(v[k + 1]))).sum::<f64>() / 6.0
        }).sum()
    };
    let with = vol(r);
    call(&mut s, "suppress_features", serde_json::json!({ "features": [id] })).unwrap();
    let one = vol(s.result());
    let hole_id = s.data().features[s.data().features.len() - 2].id;
    call(&mut s, "suppress_features", serde_json::json!({ "features": [hole_id] })).unwrap();
    let none = vol(s.result());
    let hole_v = none - one;
    assert!(((none - with) - 39.0 * hole_v).abs() < 1e-6 * none, "{} vs {}", none - with, 39.0 * hole_v);
    call(&mut s, "undo", serde_json::json!({})).unwrap();
    call(&mut s, "undo", serde_json::json!({})).unwrap();
    let hole = s.data().features[1].name.clone();
    assert!(call(&mut s, "add_pattern", serde_json::json!({ "features": [hole], "kind": "fill", "grid": "hexagon", "plane": "+Z", "shapes": [{ "type": "circle", "radius": 35 }] })).unwrap_err().contains("grid"));
}
