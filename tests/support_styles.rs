//! 3D-Druck: every support style and pattern on layer stacks with known geometry.

use freo::slicer::config::*;
use freo::slicer::poly::{self, Shapes};
use freo::slicer::support;

fn circ(cx: f64, cy: f64, r: f64) -> Shapes {
    let n = 48;
    poly::from_loops(&[(0..n)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / n as f64;
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect()])
}

/// 0.2 mm layers up to `top`, the region of each from its mid height.
fn layers(top: f64, f: impl Fn(f64) -> Shapes) -> (Vec<Shapes>, Vec<f64>) {
    let n = (top / 0.2).round() as usize;
    ((0..n).map(|i| f(0.2 * i as f64 + 0.1)).collect(), vec![0.2; n])
}

fn t_part() -> (Vec<Shapes>, Vec<f64>) {
    layers(13.0, |z| if z < 10.0 { poly::rect(-5.0, -5.0, 5.0, 5.0) } else { poly::rect(-20.0, -5.0, 20.0, 5.0) })
}

/// A roof over a lower step: its support has to stand on the step, not on the bed.
fn step_part() -> (Vec<Shapes>, Vec<f64>) {
    layers(18.0, |z| {
        if z < 5.0 {
            poly::rect(-15.0, -5.0, 15.0, 5.0)
        } else if z < 15.0 {
            poly::rect(-15.0, -5.0, -5.0, 5.0)
        } else {
            poly::rect(-15.0, -5.0, 15.0, 5.0)
        }
    })
}

fn sphere() -> (Vec<Shapes>, Vec<f64>) {
    layers(20.0, |z| {
        let r2 = 100.0 - (z - 10.0) * (z - 10.0);
        if r2 > 0.01 { circ(0.0, 0.0, r2.sqrt()) } else { vec![] }
    })
}

fn mushroom() -> (Vec<Shapes>, Vec<f64>) {
    layers(14.0, |z| if z < 10.0 { circ(0.0, 0.0, 2.0) } else { circ(0.0, 0.0, 15.0) })
}

fn process(style: SupportStyle) -> Process {
    Process { support: true, support_style: style, ..Default::default() }
}

fn all(sup: &support::SupportLayers, j: usize) -> Shapes {
    poly::union(&sup.base[j], &sup.interface[j])
}

fn total(sup: &support::SupportLayers) -> f64 {
    (0..sup.base.len()).map(|j| poly::area(&all(sup, j))).sum()
}

#[test]
fn every_style_holds_every_overhang_clear_of_the_part() {
    for style in SupportStyle::ALL {
        for (name, (s, h)) in [("T", t_part()), ("step", step_part()), ("sphere", sphere()), ("mushroom", mushroom())] {
            let q = process(style);
            let w = q.support_width;
            let sup = support::generate(&s, &h, &q, w);
            assert_eq!(sup.tree, style.branched());
            let (need, rep) = support::analyse(&s, &h, &q, w);
            assert!(rep.overhang_area > 0.0, "{:?} {}: {:?}", style, name, rep);
            let mut need_a = 0.0;
            let mut cov_a = 0.0;
            for j in 0..s.len() {
                // never inside the part (nor within the xy distance of it)
                let a = all(&sup, j);
                let inside = poly::area(&poly::inter(&a, &poly::offset(&s[j], q.support_xy * 0.9)));
                assert!(inside < 1e-3, "{:?} {}: {:.3} mm² of support in the part on layer {}", style, name, inside, j);
                if need[j].is_empty() {
                    continue;
                }
                // something holds every overhang from a few layers below
                let mut under: Shapes = vec![];
                for k in j.saturating_sub(6)..j {
                    under = poly::union(&under, &all(&sup, k));
                }
                need_a += poly::area(&need[j]);
                cov_a += poly::area(&poly::inter(&need[j], &poly::offset(&under, 2.0)));
            }
            assert!(cov_a > need_a * 0.97, "{:?} {}: only {:.0} of {:.0} mm² overhang held", style, name, cov_a, need_a);
            if style.branched() {
                assert!(sup.report.tips > 0 && sup.report.stranded == 0, "{:?} {}: {:?}", style, name, sup.report);
            }
        }
    }
}

#[test]
fn the_underside_of_a_sphere_is_no_bridge() {
    let (s, h) = sphere();
    let q = process(SupportStyle::Tree);
    let (_, rep) = support::analyse(&s, &h, &q, q.support_width);
    assert_eq!(rep.bridges, 0, "{:?}", rep);
    assert!(rep.needs_support(), "{:?}", rep);
    // the ceiling of a hole still is one
    let (s, h) = layers(8.0, |z| {
        let outer = poly::rect(-10.0, -10.0, 10.0, 10.0);
        if z < 5.0 { poly::diff(&outer, &poly::rect(-4.0, -4.0, 4.0, 4.0)) } else { outer }
    });
    let (_, rep) = support::analyse(&s, &h, &q, q.support_width);
    assert_eq!(rep.bridges, 1, "{:?}", rep);
    assert!(!rep.needs_support(), "{:?}", rep);
}

#[test]
fn pillars_stand_straight_and_on_the_part() {
    let (s, h) = step_part();
    let q = process(SupportStyle::Pillars);
    let sup = support::generate(&s, &h, &q, q.support_width);
    // every pillar of the roof over the step stands on the step
    assert!(sup.report.tips > 0 && sup.report.on_part == sup.report.tips && sup.report.on_bed == 0, "{:?}", sup.report);
    // straight: the same footprint on every layer below the roof
    let (s, h) = t_part();
    let sup = support::generate(&s, &h, &q, q.support_width);
    let a: Vec<f64> = (2..40).map(|j| poly::area(&sup.base[j])).collect();
    assert!(a[0] > 0.0 && a.iter().all(|x| (x - a[0]).abs() < 1e-6), "{:?}", a);
    assert_eq!(sup.report.on_bed, sup.report.tips);
}

#[test]
fn styles_differ_in_material() {
    let (s, h) = mushroom();
    let mat = |st: SupportStyle| {
        let q = process(st);
        total(&support::generate(&s, &h, &q, q.support_width))
    };
    let (grid, tree, slim, pillars) = (mat(SupportStyle::Grid), mat(SupportStyle::Tree), mat(SupportStyle::TreeSlim), mat(SupportStyle::Pillars));
    assert!(tree < grid && slim < grid && pillars < grid, "grid {:.0} tree {:.0} slim {:.0} pillars {:.0}", grid, tree, slim, pillars);
    // slim trees have more, thinner branches
    let q = process(SupportStyle::Tree);
    let t = support::generate(&s, &h, &q, q.support_width).report;
    let q = process(SupportStyle::TreeSlim);
    let sl = support::generate(&s, &h, &q, q.support_width).report;
    assert!(sl.tips > t.tips, "slim {:?} tree {:?}", sl, t);
    // normal support closes the gaps of a comb of overhangs, snug support follows the teeth
    let (s, h) = layers(13.0, |z| {
        let post = poly::rect(-2.0, -2.0, 2.0, 2.0);
        if z < 10.0 {
            post
        } else {
            let mut r = post;
            for k in -3..=3 {
                let x = k as f64 * 5.0;
                r = poly::union(&r, &poly::rect(x - 1.5, -20.0, x + 1.5, 2.0));
            }
            poly::union(&r, &poly::rect(-16.5, -2.0, 16.5, 2.0))
        }
    });
    let q = process(SupportStyle::Grid);
    let grid = total(&support::generate(&s, &h, &q, q.support_width));
    let q = process(SupportStyle::Snug);
    let snug = total(&support::generate(&s, &h, &q, q.support_width));
    assert!(snug < grid * 0.9, "snug {:.0} grid {:.0}", snug, grid);
}
