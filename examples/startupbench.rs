//! Startup time, memory and generator/export timings:
//! `cargo run --release --example startupbench [-- --json]`
//!
//! Memory is the process's resident set (current, and the peak from getrusage). Numbers go into
//! docs/IMPLEMENTATION_PROGRESS.md before and after significant changes.

use freo::eng::generators::{generate, GeneratorSpec};
use freo::model::regen;
use std::time::Instant;

#[cfg(target_os = "macos")]
fn rss_now() -> Option<f64> {
    // task_info(MACH_TASK_BASIC_INFO): resident_size
    #[repr(C)]
    #[derive(Default)]
    struct Info {
        virtual_size: u64,
        resident_size: u64,
        resident_size_max: u64,
        user_time: [i32; 2],
        system_time: [i32; 2],
        policy: i32,
        suspend_count: i32,
    }
    extern "C" {
        fn mach_task_self() -> u32;
        fn task_info(task: u32, flavor: u32, info: *mut Info, count: *mut u32) -> i32;
    }
    let mut info = Info::default();
    let mut count = (std::mem::size_of::<Info>() / 4) as u32;
    // MACH_TASK_BASIC_INFO = 20
    let r = unsafe { task_info(mach_task_self(), 20, &mut info, &mut count) };
    (r == 0).then(|| info.resident_size as f64 / 1048576.0)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn rss_now() -> Option<f64> {
    let s = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: f64 = s.split_whitespace().nth(1)?.parse().ok()?;
    Some(pages * 4096.0 / 1048576.0)
}

#[cfg(not(unix))]
fn rss_now() -> Option<f64> {
    None
}

#[cfg(unix)]
fn rss_peak() -> Option<f64> {
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) } != 0 {
        return None;
    }
    // bytes on macOS, KiB on Linux
    let div = if cfg!(target_os = "macos") { 1048576.0 } else { 1024.0 };
    Some(u.ru_maxrss as f64 / div)
}

#[cfg(not(unix))]
fn rss_peak() -> Option<f64> {
    None
}

fn main() {
    let json = std::env::args().any(|a| a == "--json");
    let mut rows: Vec<(String, f64, String)> = vec![];
    let mut row = |name: &str, v: f64, unit: &str| rows.push((name.to_string(), v, unit.to_string()));
    let start = Instant::now();
    row("rss_at_start", rss_now().unwrap_or(f64::NAN), "MiB");

    let t = Instant::now();
    let app = freo::app::App::new(None);
    row("app_new", t.elapsed().as_secs_f64() * 1e3, "ms");
    row("rss_after_app_new", rss_now().unwrap_or(f64::NAN), "MiB");
    drop(app);

    let t = Instant::now();
    let cat = freo::model::library::catalog();
    row("library_catalog_items", cat.len() as f64, "1");
    row("library_catalog", t.elapsed().as_secs_f64() * 1e3, "ms");
    let t = Instant::now();
    let (mats, _) = freo::eng::materials::all();
    row("materials_load", t.elapsed().as_secs_f64() * 1e3, "ms");
    row("materials", mats.len() as f64, "1");

    let specs = [
        ("gen_spur_gear_z24", GeneratorSpec::SpurGear { module: 2.0, teeth: 24, pressure_angle: 20.0, shift: 0.0, width: 10.0, bore: 8.0, backlash: 0.0 }),
        ("gen_helical_gear_z40", GeneratorSpec::HelicalGear { module: 2.0, teeth: 40, pressure_angle: 20.0, helix_angle: 15.0, shift: 0.0, width: 20.0, bore: 12.0, backlash: 0.0 }),
        ("gen_internal_gear_z60", GeneratorSpec::InternalGear { module: 1.5, teeth: 60, pressure_angle: 20.0, width: 12.0, outer_diameter: 110.0, backlash: 0.0 }),
        ("gen_spring_8_coils", GeneratorSpec::CompressionSpring { wire: 2.0, mean_diameter: 20.0, free_length: 40.0, coils: 8.0, left_handed: false }),
        ("gen_ball_bearing_6204", GeneratorSpec::BallBearing { bore: 20.0, outer: 47.0, width: 14.0 }),
    ];
    let dir = tempfile::tempdir().expect("temp dir");
    for (name, spec) in specs {
        let m = generate(&spec).expect("generator");
        let t = Instant::now();
        let r = regen::run(&m);
        row(name, t.elapsed().as_secs_f64() * 1e3, "ms");
        row(&format!("{name}_polygons"), r.polys.len() as f64, "1");
        let t = Instant::now();
        let p = dir.path().join(format!("{name}.step"));
        freo::app::export::write(&r, &m, freo::app::export::Format::Step, &p).expect("step");
        row(&format!("{name}_step_export"), t.elapsed().as_secs_f64() * 1e3, "ms");
    }
    row("rss_now", rss_now().unwrap_or(f64::NAN), "MiB");
    row("rss_peak", rss_peak().unwrap_or(f64::NAN), "MiB");
    row("total", start.elapsed().as_secs_f64() * 1e3, "ms");
    if json {
        let v: Vec<_> = rows.iter().map(|(n, v, u)| serde_json::json!({ "name": n, "value": v, "unit": u })).collect();
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
    } else {
        for (n, v, u) in &rows {
            println!("{n:<34} {v:>12.2} {u}");
        }
    }
}
