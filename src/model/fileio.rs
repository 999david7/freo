//! Crash-safe file writing. The new content goes to a temporary file in the same folder, is
//! flushed to disk and then renamed over the target, so an interrupted save (crash, power
//! loss, full disk) leaves either the old or the new file, never a truncated one.

use std::io::Write;
use std::path::Path;

pub fn write_atomic(path: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    let path = path.as_ref();
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => std::path::PathBuf::from("."),
    };
    // replacing by rename would ignore a write protection (for example a project file that is
    // not checked out), so a read-only target is refused like a plain write would be
    if std::fs::metadata(path).is_ok_and(|m| m.permissions().readonly()) {
        return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, format!("{} ist schreibgeschützt (im Projekt nicht ausgecheckt?)", path.display())));
    }
    let name = path.file_name().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "kein Dateiname"))?;
    let mut tmp = tempfile::Builder::new().prefix(&format!(".{}.", name.to_string_lossy())).suffix(".tmp").tempfile_in(&dir)?;
    tmp.write_all(bytes.as_ref())?;
    tmp.as_file().sync_all()?;
    // keep the permissions of the file being replaced
    if let Ok(meta) = std::fs::metadata(path) {
        let _ = tmp.as_file().set_permissions(meta.permissions());
    }
    tmp.persist(path).map_err(|e| e.error)?;
    #[cfg(unix)]
    if let Ok(d) = std::fs::File::open(&dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replaces_and_leaves_no_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("teil.swprt");
        write_atomic(&p, "alt").unwrap();
        write_atomic(&p, "neu").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "neu");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        // a read-only target is refused and stays unchanged
        let mut perm = std::fs::metadata(&p).unwrap().permissions();
        perm.set_readonly(true);
        std::fs::set_permissions(&p, perm.clone()).unwrap();
        assert_eq!(write_atomic(&p, "überschrieben").unwrap_err().kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "neu");
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        std::fs::set_permissions(&p, perm).unwrap();
        // a target in a missing folder fails without touching anything
        assert!(write_atomic(dir.path().join("fehlt/x.swprt"), "x").is_err());
    }
}
