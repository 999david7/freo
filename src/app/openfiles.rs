//! Which window has which file open.
//!
//! Every window is a program of its own (`windows`), so they tell each other through a folder:
//! `<pid>.json` lists the files open in that window, `<pid>.lock` is held as long as it lives
//! (the system frees it after a crash too), and a `<pid>.<n>.ask` file asks it to come to the
//! front with a file.

use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

/// One spelling per file, whatever way it was reached.
fn canon(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

fn list_file(dir: &Path, pid: u32) -> PathBuf {
    dir.join(format!("{pid}.json"))
}

fn lock_file(dir: &Path, pid: u32) -> PathBuf {
    dir.join(format!("{pid}.lock"))
}

fn asks(dir: &Path, pid: u32) -> Vec<PathBuf> {
    let start = format!("{pid}.");
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with(&start) && n.ends_with(".ask")))
        .map(|e| e.path())
        .collect();
    v.sort();
    v
}

fn forget(dir: &Path, pid: u32) {
    let _ = std::fs::remove_file(list_file(dir, pid));
    let _ = std::fs::remove_file(lock_file(dir, pid));
    for a in asks(dir, pid) {
        let _ = std::fs::remove_file(a);
    }
}

fn alive(dir: &Path, pid: u32) -> bool {
    match File::open(lock_file(dir, pid)) {
        Ok(f) => matches!(f.try_lock(), Err(TryLockError::WouldBlock)),
        Err(_) => false,
    }
}

/// The folder of the running windows.
pub fn dir() -> Option<PathBuf> {
    eframe::storage_dir("SolidWork").map(|d| d.join("windows"))
}

/// The window other than `me` that has `p` open. Leftovers of ended windows are removed.
pub fn find(dir: &Path, me: u32, p: &Path) -> Option<u32> {
    let p = canon(p);
    let mut found = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let name = e.file_name();
        let Some(pid) = name.to_str().and_then(|n| n.strip_suffix(".json")).and_then(|n| n.parse::<u32>().ok()) else { continue };
        if pid == me {
            continue;
        }
        if !alive(dir, pid) {
            forget(dir, pid);
            continue;
        }
        let files: Vec<PathBuf> = std::fs::read_to_string(e.path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        if files.contains(&p) {
            found = Some(pid);
        }
    }
    found
}

/// Asks window `pid` to come to the front and show `p`.
pub fn ask(dir: &Path, pid: u32, p: &Path) -> io::Result<()> {
    static N: AtomicU32 = AtomicU32::new(0);
    let f = dir.join(format!("{pid}.{}-{:06}.ask", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    crate::model::fileio::write_atomic(f, serde_json::to_string(&canon(p)).map_err(io::Error::other)?)
}

/// This window's entry.
pub struct Registry {
    pub dir: PathBuf,
    pub me: u32,
    shown: Vec<PathBuf>,
    _lock: File,
}

impl Registry {
    /// `on_ask` runs on a thread of its own for each file another window sends here.
    pub fn start(dir: PathBuf, me: u32, on_ask: impl Fn(PathBuf) + Send + 'static) -> io::Result<Registry> {
        std::fs::create_dir_all(&dir)?;
        // a number used before by a window that crashed
        forget(&dir, me);
        let lock = File::create(lock_file(&dir, me))?;
        lock.lock()?;
        std::fs::write(list_file(&dir, me), "[]")?;
        let d = dir.clone();
        std::thread::spawn(move || {
            // ends with the entry (see `drop`)
            while list_file(&d, me).exists() {
                for a in asks(&d, me) {
                    let p = std::fs::read_to_string(&a).ok().and_then(|s| serde_json::from_str::<PathBuf>(&s).ok());
                    let _ = std::fs::remove_file(&a);
                    if let Some(p) = p {
                        on_ask(p);
                    }
                }
                std::thread::sleep(Duration::from_millis(120));
            }
        });
        Ok(Registry { dir, me, shown: vec![], _lock: lock })
    }

    /// Tells the other windows what is open here (called every frame, writes only changes).
    pub fn set(&mut self, files: Vec<PathBuf>) {
        if files == self.shown {
            return;
        }
        let list: Vec<PathBuf> = files.iter().map(|p| canon(p)).collect();
        if let Ok(s) = serde_json::to_string(&list) {
            if crate::model::fileio::write_atomic(list_file(&self.dir, self.me), s).is_ok() {
                self.shown = files;
            }
        }
    }
}

impl Drop for Registry {
    fn drop(&mut self) {
        forget(&self.dir, self.me);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_find_each_other_by_file() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("windows");
        let part = t.path().join("teil.swprt");
        std::fs::write(&part, "x").unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let mut a = Registry::start(d.clone(), 1, move |p| tx.send(p).unwrap()).unwrap();
        let _b = Registry::start(d.clone(), 2, |_| {}).unwrap();
        assert_eq!(find(&d, 2, &part), None);
        a.set(vec![part.clone()]);
        // also by another spelling of the path, and never the asking window itself
        assert_eq!(find(&d, 2, &t.path().join("windows/../teil.swprt")), Some(1));
        assert_eq!(find(&d, 1, &part), None);
        ask(&d, 1, &part).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap(), part.canonicalize().unwrap());
        a.set(vec![]);
        assert_eq!(find(&d, 2, &part), None);
        // a crashed window leaves its files behind but not its lock
        std::fs::write(list_file(&d, 9), serde_json::to_string(&vec![part.canonicalize().unwrap()]).unwrap()).unwrap();
        std::fs::write(lock_file(&d, 9), "").unwrap();
        assert_eq!(find(&d, 2, &part), None);
        assert!(!list_file(&d, 9).exists());
        drop(a);
        assert!(!list_file(&d, 1).exists());
    }
}
