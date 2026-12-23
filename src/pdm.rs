//! Project container with a local vault: revisions, check-out / check-in and release states.
//!
//! Layout of a project directory:
//!
//! ```text
//! solidwork-project.json        manifest: items, their revisions and lifecycle state
//! .vault/objects/ab/cdef…       revision contents, deflated, named by the SHA-256 of the raw bytes
//! .vault/locks/<item>.lock      check-out of an item (user, time)
//! .vault/manifest.lock          held while the manifest is rewritten
//! ```
//!
//! Every write goes through `fileio::write_atomic` (temporary file, fsync, rename), and the
//! manifest is only rewritten while `manifest.lock` is held (created with O_EXCL), so a crash or
//! a second process never leaves a half-written manifest. Objects are written before the
//! manifest that refers to them. Files that are not checked out are made read-only.

use crate::model::fileio::write_atomic;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const MANIFEST: &str = "solidwork-project.json";
const VAULT: &str = ".vault";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    /// In Arbeit: may be checked out and changed
    InWork,
    /// Freigegeben: frozen until revised
    Released,
    /// Ungültig: kept for history only
    Obsolete,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::InWork => "In Arbeit",
            State::Released => "Freigegeben",
            State::Obsolete => "Ungültig",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Revision {
    /// running number from 1
    pub n: u32,
    /// SHA-256 of the content (hex)
    pub hash: String,
    pub size: u64,
    pub user: String,
    /// seconds since 1970 (UTC)
    pub time: u64,
    pub comment: String,
    /// this revision was released
    #[serde(default)]
    pub released: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// path relative to the project directory, with '/' separators
    pub path: String,
    pub state: State,
    pub revisions: Vec<Revision>,
}

impl Item {
    pub fn latest(&self) -> Option<&Revision> {
        self.revisions.last()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    pub name: String,
    pub created: u64,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lock {
    pub user: String,
    pub time: u64,
}

/// State of one item's working file against the vault.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Status {
    pub path: String,
    pub state: State,
    pub revision: u32,
    /// working file differs from the latest revision
    pub modified: bool,
    pub missing: bool,
    pub locked_by: Option<String>,
}

pub struct Project {
    pub root: PathBuf,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn sha256_hex(data: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, data).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// The user name for check-outs: $SOLIDWORK_USER, else the login name.
pub fn current_user() -> String {
    ["SOLIDWORK_USER", "USER", "USERNAME"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.trim().is_empty())).unwrap_or_else(|| "unbekannt".into())
}

fn set_readonly(p: &Path, ro: bool) {
    if let Ok(meta) = fs::metadata(p) {
        let mut perm = meta.permissions();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = perm.mode();
            perm.set_mode(if ro { mode & !0o222 } else { mode | 0o200 });
        }
        #[cfg(not(unix))]
        perm.set_readonly(ro);
        let _ = fs::set_permissions(p, perm);
    }
}

/// Held while the manifest is read, changed and written.
struct ManifestLock(PathBuf);

impl Drop for ManifestLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

impl Project {
    /// Creates a project in `dir` (which may already hold files).
    pub fn init(dir: &Path, name: &str) -> Result<Project, String> {
        if name.trim().is_empty() {
            return Err("Das Projekt braucht einen Namen.".into());
        }
        fs::create_dir_all(dir.join(VAULT).join("objects")).map_err(|e| e.to_string())?;
        fs::create_dir_all(dir.join(VAULT).join("locks")).map_err(|e| e.to_string())?;
        if dir.join(MANIFEST).exists() {
            return Err(format!("{} ist bereits ein Projekt.", dir.display()));
        }
        let m = Manifest { format: 1, name: name.trim().into(), created: now(), items: vec![] };
        let p = Project { root: dir.to_path_buf() };
        p.write_manifest(&m)?;
        Ok(p)
    }

    /// Opens the project in `dir` or the nearest parent directory that holds one.
    pub fn find(dir: &Path) -> Result<Project, String> {
        let mut cur = Some(dir);
        while let Some(d) = cur {
            if d.join(MANIFEST).is_file() {
                return Ok(Project { root: d.to_path_buf() });
            }
            cur = d.parent();
        }
        Err(format!("Kein Projekt in {} oder darüber (solidwork-project.json fehlt).", dir.display()))
    }

    pub fn manifest(&self) -> Result<Manifest, String> {
        let text = fs::read_to_string(self.root.join(MANIFEST)).map_err(|e| format!("Manifest: {e}"))?;
        let m: Manifest = serde_json::from_str(&text).map_err(|e| format!("Manifest beschädigt: {e}"))?;
        if m.format != 1 {
            return Err(format!("Unbekanntes Projektformat {}.", m.format));
        }
        Ok(m)
    }

    fn write_manifest(&self, m: &Manifest) -> Result<(), String> {
        let text = serde_json::to_string_pretty(m).map_err(|e| e.to_string())?;
        write_atomic(self.root.join(MANIFEST), text).map_err(|e| format!("Manifest schreiben: {e}"))
    }

    fn lock_manifest(&self) -> Result<ManifestLock, String> {
        let p = self.root.join(VAULT).join("manifest.lock");
        for _ in 0..200 {
            match fs::OpenOptions::new().write(true).create_new(true).open(&p) {
                Ok(_) => return Ok(ManifestLock(p)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    // a lock older than a minute is left over from a crashed process
                    let stale = fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > Duration::from_secs(60));
                    if stale {
                        let _ = fs::remove_file(&p);
                        continue;
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(e) => return Err(format!("Projektsperre: {e}")),
            }
        }
        Err("Das Projekt wird gerade von einem anderen Prozess geändert.".into())
    }

    /// Reads the manifest, applies `f` and writes it back, all under the manifest lock.
    fn transact<T>(&self, f: impl FnOnce(&mut Manifest) -> Result<T, String>) -> Result<T, String> {
        let _g = self.lock_manifest()?;
        let mut m = self.manifest()?;
        let out = f(&mut m)?;
        self.write_manifest(&m)?;
        Ok(out)
    }

    /// Normalised item path of a file inside the project ('/' separated, no '..').
    pub fn item_path(&self, file: &Path) -> Result<String, String> {
        let abs = if file.is_absolute() { file.to_path_buf() } else { std::env::current_dir().map_err(|e| e.to_string())?.join(file) };
        let root = self.root.canonicalize().map_err(|e| e.to_string())?;
        let abs = match abs.canonicalize() {
            Ok(p) => p,
            // a missing file: canonicalise its directory
            Err(_) => abs.parent().and_then(|d| d.canonicalize().ok()).map(|d| d.join(abs.file_name().unwrap_or_default())).ok_or(format!("{}: Pfad nicht gefunden.", file.display()))?,
        };
        let rel = abs.strip_prefix(&root).map_err(|_| format!("{} liegt nicht im Projekt {}.", file.display(), self.root.display()))?;
        let mut parts = vec![];
        for c in rel.components() {
            match c {
                Component::Normal(s) => parts.push(s.to_string_lossy().to_string()),
                _ => return Err(format!("Ungültiger Pfad {}.", file.display())),
            }
        }
        if parts.is_empty() || parts[0] == VAULT || (parts.len() == 1 && parts[0] == MANIFEST) {
            return Err(format!("{} kann nicht verwaltet werden.", file.display()));
        }
        Ok(parts.join("/"))
    }

    fn working(&self, item: &str) -> PathBuf {
        item.split('/').fold(self.root.clone(), |p, s| p.join(s))
    }

    fn lock_file(&self, item: &str) -> PathBuf {
        self.root.join(VAULT).join("locks").join(format!("{}.lock", item.replace('%', "%25").replace('/', "%2F")))
    }

    fn object(&self, hash: &str) -> PathBuf {
        self.root.join(VAULT).join("objects").join(&hash[..2]).join(&hash[2..])
    }

    fn store(&self, data: &[u8]) -> Result<String, String> {
        let hash = sha256_hex(data);
        let p = self.object(&hash);
        if !p.exists() {
            fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
            write_atomic(&p, miniz_oxide::deflate::compress_to_vec(data, 6)).map_err(|e| format!("Tresor: {e}"))?;
        }
        Ok(hash)
    }

    /// Content of a stored revision, checked against its hash.
    pub fn load(&self, hash: &str) -> Result<Vec<u8>, String> {
        let raw = fs::read(self.object(hash)).map_err(|e| format!("Revision {hash}: {e}"))?;
        let data = miniz_oxide::inflate::decompress_to_vec(&raw).map_err(|_| format!("Revision {hash} ist beschädigt."))?;
        if sha256_hex(&data) != hash {
            return Err(format!("Revision {hash} ist beschädigt (Prüfsumme)."));
        }
        Ok(data)
    }

    pub fn lock_of(&self, item: &str) -> Option<Lock> {
        fs::read_to_string(self.lock_file(item)).ok().and_then(|s| serde_json::from_str(&s).ok())
    }

    /// Adds files as new items with a first revision; they become read-only.
    pub fn add(&self, files: &[PathBuf], user: &str, comment: &str) -> Result<Vec<String>, String> {
        let mut new = vec![];
        for f in files {
            let item = self.item_path(f)?;
            let data = fs::read(self.working(&item)).map_err(|e| format!("{item}: {e}"))?;
            let hash = self.store(&data)?;
            new.push((item, hash, data.len() as u64));
        }
        let names: Vec<String> = new.iter().map(|n| n.0.clone()).collect();
        self.transact(|m| {
            for (item, hash, size) in &new {
                if m.items.iter().any(|i| &i.path == item) {
                    return Err(format!("{item} gehört bereits zum Projekt."));
                }
                let rev = Revision { n: 1, hash: hash.clone(), size: *size, user: user.into(), time: now(), comment: if comment.is_empty() { "Erstversion".into() } else { comment.into() }, released: false };
                m.items.push(Item { path: item.clone(), state: State::InWork, revisions: vec![rev] });
            }
            m.items.sort_by(|a, b| a.path.cmp(&b.path));
            Ok(())
        })?;
        for n in &names {
            set_readonly(&self.working(n), true);
        }
        Ok(names)
    }

    fn item(&self, m: &Manifest, item: &str) -> Result<Item, String> {
        m.items.iter().find(|i| i.path == item).cloned().ok_or(format!("{item} gehört nicht zum Projekt."))
    }

    /// Reserves an item for `user`: nobody else can check it in until it is checked in again.
    pub fn check_out(&self, file: &Path, user: &str) -> Result<String, String> {
        let item = self.item_path(file)?;
        let it = self.item(&self.manifest()?, &item)?;
        match it.state {
            State::InWork => {}
            State::Released => return Err(format!("{item} ist freigegeben: zuerst mit „revise“ eine neue Revision öffnen.")),
            State::Obsolete => return Err(format!("{item} ist ungültig.")),
        }
        let lf = self.lock_file(&item);
        let lock = Lock { user: user.into(), time: now() };
        match fs::OpenOptions::new().write(true).create_new(true).open(&lf) {
            Ok(mut f) => {
                use std::io::Write;
                f.write_all(serde_json::to_string(&lock).unwrap_or_default().as_bytes()).and_then(|_| f.sync_all()).map_err(|e| e.to_string())?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let by = self.lock_of(&item).map(|l| l.user).unwrap_or_else(|| "?".into());
                if by == user {
                    return Ok(item);
                }
                return Err(format!("{item} ist von {by} ausgecheckt."));
            }
            Err(e) => return Err(e.to_string()),
        }
        set_readonly(&self.working(&item), false);
        Ok(item)
    }

    fn own_lock(&self, item: &str, user: &str) -> Result<(), String> {
        match self.lock_of(item) {
            Some(l) if l.user == user => Ok(()),
            Some(l) => Err(format!("{item} ist von {} ausgecheckt.", l.user)),
            None => Err(format!("{item} ist nicht ausgecheckt.")),
        }
    }

    /// Stores the working file as a new revision and (unless `keep`) ends the check-out.
    /// Returns the new revision number, or the current one when the file did not change.
    pub fn check_in(&self, file: &Path, user: &str, comment: &str, keep: bool) -> Result<u32, String> {
        let item = self.item_path(file)?;
        self.own_lock(&item, user)?;
        let data = fs::read(self.working(&item)).map_err(|e| format!("{item}: {e}"))?;
        let hash = self.store(&data)?;
        let n = self.transact(|m| {
            let it = m.items.iter_mut().find(|i| i.path == item).ok_or(format!("{item} gehört nicht zum Projekt."))?;
            if it.latest().is_some_and(|r| r.hash == hash) {
                return Ok(it.latest().unwrap().n);
            }
            let n = it.latest().map_or(1, |r| r.n + 1);
            it.revisions.push(Revision { n, hash: hash.clone(), size: data.len() as u64, user: user.into(), time: now(), comment: comment.into(), released: false });
            Ok(n)
        })?;
        if !keep {
            fs::remove_file(self.lock_file(&item)).map_err(|e| e.to_string())?;
            set_readonly(&self.working(&item), true);
        }
        Ok(n)
    }

    /// Ends a check-out without a new revision; the working file returns to the latest revision.
    pub fn undo_check_out(&self, file: &Path, user: &str) -> Result<(), String> {
        let item = self.item_path(file)?;
        self.own_lock(&item, user)?;
        let it = self.item(&self.manifest()?, &item)?;
        let rev = it.latest().ok_or("Keine Revision vorhanden.")?;
        let w = self.working(&item);
        write_atomic(&w, self.load(&rev.hash)?).map_err(|e| e.to_string())?;
        fs::remove_file(self.lock_file(&item)).map_err(|e| e.to_string())?;
        set_readonly(&w, true);
        Ok(())
    }

    /// Writes revision `n` into the working file (the item must be checked out by `user`); the
    /// next check-in makes it the newest revision.
    pub fn restore(&self, file: &Path, n: u32, user: &str) -> Result<(), String> {
        let item = self.item_path(file)?;
        self.own_lock(&item, user)?;
        let it = self.item(&self.manifest()?, &item)?;
        let rev = it.revisions.iter().find(|r| r.n == n).ok_or(format!("{item} hat keine Revision {n}."))?;
        write_atomic(self.working(&item), self.load(&rev.hash)?).map_err(|e| e.to_string())
    }

    /// Freigabe: freezes the latest revision. Refused while checked out or modified.
    pub fn release(&self, file: &Path, user: &str) -> Result<u32, String> {
        let item = self.item_path(file)?;
        if let Some(l) = self.lock_of(&item) {
            return Err(format!("{item} ist von {} ausgecheckt: zuerst einchecken.", l.user));
        }
        let st = self.status()?.into_iter().find(|s| s.path == item).ok_or(format!("{item} gehört nicht zum Projekt."))?;
        if st.modified {
            return Err(format!("{item} weicht von der letzten Revision ab."));
        }
        self.transact(|m| {
            let it = m.items.iter_mut().find(|i| i.path == item).ok_or(format!("{item} gehört nicht zum Projekt."))?;
            if it.state != State::InWork {
                return Err(format!("{item} ist {}.", it.state.name()));
            }
            it.state = State::Released;
            let r = it.revisions.last_mut().ok_or("Keine Revision vorhanden.")?;
            r.released = true;
            r.comment = if r.comment.is_empty() { format!("freigegeben von {user}") } else { format!("{} · freigegeben von {user}", r.comment) };
            Ok(r.n)
        })
    }

    /// Opens a released item for changes again.
    pub fn revise(&self, file: &Path) -> Result<(), String> {
        let item = self.item_path(file)?;
        self.transact(|m| {
            let it = m.items.iter_mut().find(|i| i.path == item).ok_or(format!("{item} gehört nicht zum Projekt."))?;
            if it.state != State::Released {
                return Err(format!("{item} ist nicht freigegeben."));
            }
            it.state = State::InWork;
            Ok(())
        })
    }

    pub fn history(&self, file: &Path) -> Result<Vec<Revision>, String> {
        let item = self.item_path(file)?;
        Ok(self.item(&self.manifest()?, &item)?.revisions)
    }

    pub fn status(&self) -> Result<Vec<Status>, String> {
        let m = self.manifest()?;
        Ok(m.items
            .iter()
            .map(|it| {
                let w = self.working(&it.path);
                let latest = it.latest();
                let data = fs::read(&w).ok();
                Status {
                    path: it.path.clone(),
                    state: it.state,
                    revision: latest.map_or(0, |r| r.n),
                    modified: match (&data, latest) {
                        (Some(d), Some(r)) => sha256_hex(d) != r.hash,
                        _ => false,
                    },
                    missing: data.is_none(),
                    locked_by: self.lock_of(&it.path).map(|l| l.user),
                }
            })
            .collect())
    }

    /// Checks every stored revision against its hash; returns the damaged ones.
    pub fn verify(&self) -> Result<Vec<String>, String> {
        let m = self.manifest()?;
        Ok(m.items.iter().flat_map(|it| it.revisions.iter().filter(|r| self.load(&r.hash).is_err()).map(move |r| format!("{} Rev. {}", it.path, r.n))).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
