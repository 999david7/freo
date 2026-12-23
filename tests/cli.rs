//! The headless command line: exit codes, machine-readable output, generators and workflows.

use std::process::Command;

fn cli(args: &[&str], dir: &std::path::Path) -> (i32, serde_json::Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_solidwork-cli")).args(["--json"]).args(args).current_dir(dir).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stdout)));
    (out.status.code().unwrap(), v)
}

#[test]
fn calculations_generators_and_exit_codes() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let (c, v) = cli(&["calc", "bearing", "c=10 kN", "fr=1 kN", "rpm=1000"], p);
    assert_eq!(c, 0);
    let l10 = v["result"]["results"].as_array().unwrap().iter().find(|r| r["key"] == "l10").unwrap();
    assert_eq!(l10["value"], 1000.0);
    assert_eq!(cli(&["calc", "shaft", "d=20 lbf"], p).0, 3, "unit mismatch is an input error");
    assert_eq!(cli(&["calc", "nope"], p).0, 3);
    assert_eq!(cli(&["frobnicate"], p).0, 2);

    let (c, v) = cli(&["generate", "spur-gear", "module=1.5", "teeth=20", "width=6", "bore=5", "-o", "g.swprt", "--export", "g.stl"], p);
    assert_eq!(c, 0, "{v}");
    assert!(p.join("g.swprt").exists() && std::fs::metadata(p.join("g.stl")).unwrap().len() > 84);
    let (c, v) = cli(&["validate", "g.swprt"], p);
    assert_eq!(c, 0, "{v}");
    assert_eq!(v["result"]["open_edges"], 0);
    let v0 = v["result"]["volume_mm3"].as_f64().unwrap();
    let (c, _) = cli(&["rebuild", "g.swprt", "BREITE=12", "-o", "g12.swprt"], p);
    assert_eq!(c, 0);
    let (_, v) = cli(&["validate", "g12.swprt"], p);
    let v1 = v["result"]["volume_mm3"].as_f64().unwrap();
    assert!((v1 / v0 - 2.0).abs() < 1e-6, "double width doubles the volume: {v0} {v1}");
    assert_eq!(cli(&["rebuild", "g.swprt", "GIBTSNICHT=3"], p).0, 3);
    assert_eq!(cli(&["generate", "spur-gear", "module=1", "teeth=20", "width=5", "bore=30", "-o", "x.swprt"], p).0, 3, "bore larger than the root circle");

    // a broken part file is reported, not a crash
    std::fs::write(p.join("kaputt.swprt"), "{ nicht json").unwrap();
    let (c, _) = cli(&["validate", "kaputt.swprt"], p);
    assert_eq!(c, 3);

    // workflow script: generate, compute, export; stops at the first failing step
    let script = serde_json::json!([
        { "tool": "generate_component", "args": { "spec": { "kind": "compression_spring", "wire": 1.5, "mean_diameter": 12, "free_length": 30, "coils": 8, "left_handed": false } } },
        { "calc": "compression-spring", "inputs": { "d": 1.5, "dm": 12, "n": 6, "l0": 30 } },
        { "tool": "export_model", "args": { "path": "feder.step" } },
        { "tool": "open_model", "args": { "path": "fehlt.step" } },
        { "tool": "regenerate" }
    ]);
    std::fs::write(p.join("ablauf.json"), script.to_string()).unwrap();
    let (c, v) = cli(&["run", "ablauf.json"], p);
    assert_ne!(c, 0);
    assert_eq!(v["result"]["completed"], 3);
    assert!(std::fs::read_to_string(p.join("feder.step")).unwrap().contains("ISO-10303-21"));
}

#[test]
fn project_vault_from_the_command_line() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    assert_eq!(cli(&["project", "status"], p).0, 3, "no project yet");
    assert_eq!(cli(&["project", "init", "DEMO"], p).0, 0);
    let (c, v) = cli(&["generate", "sprocket", "pitch=12.7", "roller=8.51", "teeth=17", "width=7.2", "-o", "kr.swprt"], p);
    assert_eq!(c, 0, "{v}");
    assert_eq!(cli(&["project", "add", "kr.swprt", "--user", "anna"], p).0, 0);
    assert_eq!(cli(&["project", "checkout", "kr.swprt", "--user", "anna"], p).0, 0);
    let (c, v) = cli(&["project", "checkout", "kr.swprt", "--user", "ben"], p);
    assert_eq!(c, 3, "{v}");
    // change the part through the CLI and check it in
    assert_eq!(cli(&["rebuild", "kr.swprt", "ZAEHNE=19", "-o", "kr.swprt"], p).0, 0);
    let (c, v) = cli(&["project", "checkin", "kr.swprt", "-m", "19 Zähne", "--user", "anna"], p);
    assert_eq!((c, v["result"]["revision"].as_u64()), (0, Some(2)), "{v}");
    let (_, v) = cli(&["project", "history", "kr.swprt"], p);
    assert_eq!(v["result"].as_array().unwrap().len(), 2);
    assert_eq!(cli(&["project", "release", "kr.swprt", "--user", "chef"], p).0, 0);
    assert_eq!(cli(&["project", "verify"], p).0, 0);
    let (_, v) = cli(&["project", "status"], p);
    assert_eq!(v["result"][0]["state"], "Released");
}
