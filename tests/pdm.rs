//! Project vault: revisions, check-out / check-in, release, concurrent access and damage.

use freo::pdm::*;
use std::fs;
use std::sync::{Arc, Barrier};

fn write(p: &std::path::Path, s: &str) {
    if p.exists() {
        let mut perm = fs::metadata(p).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        fs::set_permissions(p, perm).unwrap();
    }
    fs::write(p, s).unwrap();
}

#[test]
fn check_out_change_check_in_release_revise() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let p = Project::init(root, "GETRIEBE").unwrap();
    assert!(Project::init(root, "X").is_err(), "only one project per directory");
    fs::create_dir(root.join("teile")).unwrap();
    let part = root.join("teile").join("welle.swprt");
    fs::write(&part, "{\"v\":1}").unwrap();
    assert_eq!(p.add(std::slice::from_ref(&part), "anna", "").unwrap(), vec!["teile/welle.swprt".to_string()]);
    assert!(p.add(std::slice::from_ref(&part), "anna", "").is_err(), "added twice");
    assert!(fs::metadata(&part).unwrap().permissions().readonly(), "read-only until checked out");
    // found from a subdirectory
    assert_eq!(Project::find(&root.join("teile")).unwrap().manifest().unwrap().name, "GETRIEBE");

    // check in without a check-out is refused; a second user cannot check out
    assert!(p.check_in(&part, "anna", "x", false).is_err());
    p.check_out(&part, "anna").unwrap();
    assert!(p.check_out(&part, "ben").unwrap_err().contains("anna"));
    assert!(p.check_in(&part, "ben", "", false).is_err());
    write(&part, "{\"v\":2}");
    let st = &p.status().unwrap()[0];
    assert!(st.modified && st.locked_by.as_deref() == Some("anna"));
    assert_eq!(p.check_in(&part, "anna", "Länge geändert", false).unwrap(), 2);
    assert!(fs::metadata(&part).unwrap().permissions().readonly());
    assert!(!p.status().unwrap()[0].modified);

    // undo check-out throws local changes away
    p.check_out(&part, "ben").unwrap();
    write(&part, "kaputt");
    p.undo_check_out(&part, "ben").unwrap();
    assert_eq!(fs::read_to_string(&part).unwrap(), "{\"v\":2}");

    // restore revision 1 and check it in as revision 3
    p.check_out(&part, "ben").unwrap();
    p.restore(&part, 1, "ben").unwrap();
    assert_eq!(fs::read_to_string(&part).unwrap(), "{\"v\":1}");
    assert_eq!(p.check_in(&part, "ben", "zurück auf Rev. 1", false).unwrap(), 3);
    // unchanged check-in makes no revision
    p.check_out(&part, "ben").unwrap();
    assert_eq!(p.check_in(&part, "ben", "", false).unwrap(), 3);
    let h = p.history(&part).unwrap();
    assert_eq!(h.iter().map(|r| r.n).collect::<Vec<_>>(), vec![1, 2, 3]);
    assert_eq!(h[0].hash, h[2].hash, "same content, same object");
    assert_eq!(h[1].user, "anna");

    // release freezes, revise reopens
    assert_eq!(p.release(&part, "chef").unwrap(), 3);
    assert!(p.check_out(&part, "anna").unwrap_err().contains("freigegeben"));
    p.revise(&part).unwrap();
    p.check_out(&part, "anna").unwrap();
    assert!(p.release(&part, "chef").is_err(), "checked out");
    p.undo_check_out(&part, "anna").unwrap();
    assert!(p.history(&part).unwrap()[2].released);

    // files outside the project and the vault itself are refused
    let other = tempfile::NamedTempFile::new().unwrap();
    assert!(p.add(&[other.path().to_path_buf()], "anna", "").is_err());
    assert!(p.add(&[root.join(MANIFEST)], "anna", "").is_err());
    assert!(p.verify().unwrap().is_empty());
}

#[test]
fn concurrent_check_outs_have_one_winner_and_the_manifest_survives() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let p = Project::init(&root, "P").unwrap();
    let files: Vec<_> = (0..8).map(|i| {
        let f = root.join(format!("teil{i}.swprt"));
        fs::write(&f, format!("{i}")).unwrap();
        f
    }).collect();
    p.add(&files, "init", "").unwrap();
    // eight users race for the same item
    let barrier = Arc::new(Barrier::new(8));
    let target = files[0].clone();
    let winners: Vec<bool> = (0..8)
        .map(|u| {
            let (b, r, t) = (barrier.clone(), root.clone(), target.clone());
            std::thread::spawn(move || {
                b.wait();
                Project::find(&r).unwrap().check_out(&t, &format!("user{u}")).is_ok()
            })
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|h| h.join().unwrap())
        .collect();
    assert_eq!(winners.iter().filter(|w| **w).count(), 1);
    // eight users check in different items at the same time: no revision gets lost
    let barrier = Arc::new(Barrier::new(7));
    let hs: Vec<_> = (1..8)
        .map(|i| {
            let (b, r, f) = (barrier.clone(), root.clone(), files[i].clone());
            std::thread::spawn(move || {
                let p = Project::find(&r).unwrap();
                p.check_out(&f, "u").unwrap();
                write(&f, &format!("neu {i}"));
                b.wait();
                p.check_in(&f, "u", "parallel", false).unwrap()
            })
        })
        .collect();
    for h in hs {
        assert_eq!(h.join().unwrap(), 2);
    }
    let m = p.manifest().unwrap();
    assert_eq!(m.items.len(), 8);
    assert!(m.items.iter().filter(|i| i.revisions.len() == 2).count() == 7);
}

#[test]
fn damaged_revisions_are_detected() {
    let dir = tempfile::tempdir().unwrap();
    let p = Project::init(dir.path(), "P").unwrap();
    let f = dir.path().join("a.swprt");
    fs::write(&f, "inhalt").unwrap();
    p.add(std::slice::from_ref(&f), "u", "").unwrap();
    let hash = p.history(&f).unwrap()[0].hash.clone();
    let obj = dir.path().join(".vault/objects").join(&hash[..2]).join(&hash[2..]);
    fs::write(&obj, miniz_oxide::deflate::compress_to_vec(b"anders", 6)).unwrap();
    assert_eq!(p.verify().unwrap(), vec!["a.swprt Rev. 1".to_string()]);
    p.check_out(&f, "u").unwrap();
    assert!(p.restore(&f, 1, "u").unwrap_err().contains("beschädigt"));
    // a broken manifest is reported, not overwritten
    fs::write(dir.path().join(MANIFEST), "{").unwrap();
    assert!(p.status().unwrap_err().contains("beschädigt"));
}

#[test]
fn saving_a_file_that_is_not_checked_out_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let p = Project::init(dir.path(), "P").unwrap();
    let f = dir.path().join("a.swprt");
    fs::write(&f, "v1").unwrap();
    p.add(std::slice::from_ref(&f), "u", "").unwrap();
    assert!(freo::model::fileio::write_atomic(&f, "v2").is_err());
    assert_eq!(fs::read_to_string(&f).unwrap(), "v1");
    p.check_out(&f, "u").unwrap();
    freo::model::fileio::write_atomic(&f, "v2").unwrap();
    assert_eq!(p.check_in(&f, "u", "", false).unwrap(), 2);
    // the app's save path: a part saved after check-out, then checked in through the UI action
    let mut app = freo::app::App::new(None);
    app.new_part_named("TEIL");
    let part = dir.path().join("teil.swprt");
    app.save_part_to(part.clone());
    app.path = Some(part.clone());
    app.eng_pdm(freo::app::engineering::PdmAction::Add);
    assert_eq!(p.history(&part).unwrap().len(), 1);
    app.data.parameters.push(freo::model::features::Parameter { name: "L".into(), expr: "5".into(), note: String::new(), kind: Default::default(), unit: String::new() });
    app.dirty = true;
    app.save(false);
    assert_eq!(p.history(&part).unwrap().len(), 1, "save without check-out does not change the file");
    app.eng_pdm(freo::app::engineering::PdmAction::CheckOut);
    app.eng_pdm(freo::app::engineering::PdmAction::CheckIn("Parameter L".into()));
    let h = p.history(&part).unwrap();
    assert_eq!(h.len(), 2, "{h:?}");
    assert_eq!(h[1].comment, "Parameter L");
}
