//! Files the module writes under the store root: each readable by its owner only, each replaced whole.

use std::io::Write as _;
use std::path::{Path, PathBuf};

/// A file open for writing that only its owner can read.
pub fn create_private(path: &Path, append: bool) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true);
    if append {
        options.append(true);
    } else {
        options.write(true).truncate(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
        let file = options.mode(0o600).open(path)?;
        // The mode above applies to a new file only; one from an older build may be wider.
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        Ok(file)
    }
    #[cfg(not(unix))]
    options.open(path)
}

/// A folder only its owner can list, made with its parents.
pub fn private_dir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|error| format!("Cannot make {}: {error}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(|error| format!("Cannot protect {}: {error}", dir.display()))?;
    }
    Ok(())
}

/// Writes `bytes` to `path` through a sibling file and a rename, so a crash leaves the old file or the new one.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let failed = |error: std::io::Error| format!("Cannot write {}: {error}. The file it replaces is unchanged; check disk space and permissions, then retry.", path.display());
    let temporary = sibling(path);
    let written = create_private(&temporary, false).and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all())).and_then(|()| std::fs::rename(&temporary, path));
    written.map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        failed(error)
    })
}

fn sibling(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::super::env::test_support::scratch;
    use super::*;

    #[test]
    fn a_written_file_is_whole_and_private_and_leaves_no_temporary_file() {
        let root = scratch("files");
        let dir = root.join("feedback");
        private_dir(&dir).unwrap();
        let path = dir.join("reports.json");
        write_private(&path, b"one").unwrap();
        write_private(&path, b"two").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "the temporary file is gone");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
            // A file an older build left readable by others is narrowed when it is opened again.
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            drop(create_private(&path, true).unwrap());
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_failed_write_says_what_is_kept_and_how_to_go_on() {
        let root = scratch("files-missing");
        let error = write_private(&root.join("no-such-folder").join("reports.json"), b"one").unwrap_err();
        assert!(error.contains("The file it replaces is unchanged") && error.contains("retry"), "{error}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
