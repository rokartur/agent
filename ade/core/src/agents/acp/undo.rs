//! Keep local ACP file edits in memory for the lifetime of this connection.
//! Never send preimages through the event log, IPC, or a provider handoff.
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const LIMIT: usize = 8 * 1024 * 1024;
const NO_SNAPSHOT: &str = "The complete file checkpoint is unavailable. Revert and keep changes instead.";
const CHANGED: &str = "A file changed since the agent wrote it. Revert and keep changes instead.";

#[derive(Default)]
pub(super) struct Journal {
    edits: Vec<Edit>,
    bytes: usize,
}

struct Edit {
    path: PathBuf,
    before: Option<Vec<u8>>,
    after: Vec<u8>,
}

impl Journal {
    pub(super) fn record(&mut self, path: PathBuf, before: Option<Vec<u8>>, after: &[u8]) {
        let size = before.as_ref().map_or(0, Vec::len).saturating_add(after.len());
        if self.edits.len() >= 256 || size > LIMIT - self.bytes {
            self.edits.clear();
            self.bytes = 0;
        }
        if size <= LIMIT {
            self.edits.push(Edit { path, before, after: after.to_vec() });
            self.bytes += size;
        }
    }

    pub(super) fn restore(&self, root: &Path, paths: &[&str], commit: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        if paths.is_empty() || paths.len() > self.edits.len() {
            return Err(NO_SNAPSHOT.into());
        }
        let root = crate::workspace::canonicalize(root).map_err(|_| NO_SNAPSHOT)?;
        let mut files: BTreeMap<&Path, (Option<&[u8]>, &[u8])> = BTreeMap::new();
        for (path, edit) in paths.iter().zip(&self.edits[self.edits.len() - paths.len()..]) {
            if edit.path.to_str() != Some(*path) || !edit.path.starts_with(&root) {
                return Err(NO_SNAPSHOT.into());
            }
            let prior = edit.before.as_deref();
            if let Some((_, previous)) = files.get_mut(edit.path.as_path()) {
                if Some(*previous) != prior {
                    return Err(CHANGED.into());
                }
                *previous = &edit.after;
            } else {
                files.insert(&edit.path, (prior, &edit.after));
            }
        }
        // Check every file before changing any. A second check at replacement also
        // protects earlier files during compensation after an I/O failure.
        for (path, (_, after)) in &files {
            check(path, Some(after))?;
        }
        let mut done = Vec::new();
        let result = (|| {
            for (path, (before, after)) in files {
                replace(path, Some(after), before)?;
                done.push((path, before, after));
            }
            commit()
        })();
        if result.is_err() {
            let mut failed = false;
            for (path, before, after) in done.into_iter().rev() {
                failed |= replace(path, before, Some(after)).is_err();
            }
            if failed {
                return Err("Could not undo every file safely. Check the workspace before continuing.".into());
            }
        }
        result
    }
}

fn check(path: &Path, expected: Option<&[u8]>) -> Result<(), String> {
    let parent = path.parent().ok_or(CHANGED)?;
    if crate::workspace::canonicalize(parent).as_deref().ok() != Some(parent) {
        return Err(CHANGED.into());
    }
    let Some(bytes) = expected else {
        return match path.try_exists() {
            Ok(false) => Ok(()),
            _ => Err(CHANGED.into()),
        };
    };
    let metadata = path.symlink_metadata().map_err(|_| CHANGED)?;
    if !metadata.is_file() || metadata.len() != bytes.len() as u64 || fs::read(path).map_err(|_| CHANGED)? != bytes {
        return Err(CHANGED.into());
    }
    Ok(())
}

fn replace(path: &Path, expected: Option<&[u8]>, replacement: Option<&[u8]>) -> Result<(), String> {
    check(path, expected)?;
    let Some(bytes) = replacement else {
        return fs::remove_file(path).map_err(|e| e.to_string());
    };
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or(CHANGED)?).map_err(|e| e.to_string())?;
    temp.write_all(bytes).map_err(|e| e.to_string())?;
    if expected.is_some() {
        temp.as_file().set_permissions(path.symlink_metadata().map_err(|_| CHANGED)?.permissions()).map_err(|e| e.to_string())?;
        check(path, expected)?;
        temp.persist(path)
    } else {
        temp.persist_noclobber(path)
    }
    .map(|_| ())
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protects_parallel_edits_and_reverts_exact_bytes_only_after_preflight() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::workspace::canonicalize(dir.path()).unwrap();
        let a = root.join("a");
        let b = root.join("b");
        let mut journal = Journal::default();
        journal.record(a.clone(), Some(vec![0xff, 0]), b"a1");
        journal.record(a.clone(), Some(b"a1".to_vec()), b"a2");
        journal.record(b.clone(), None, b"b");
        fs::write(&a, "a2").unwrap();
        fs::write(&b, "other").unwrap();
        let paths = [a.to_str().unwrap(), a.to_str().unwrap(), b.to_str().unwrap()];
        assert!(journal.restore(&root, &paths, || panic!()).is_err());
        assert_eq!(fs::read(&a).unwrap(), b"a2");
        fs::write(&b, "b").unwrap();
        assert!(journal.restore(&root, &paths, || Err("log full".into())).is_err());
        assert_eq!(fs::read(&a).unwrap(), b"a2");
        assert_eq!(fs::read(&b).unwrap(), b"b");
        journal.restore(&root, &paths, || Ok(())).unwrap();
        assert_eq!(fs::read(&a).unwrap(), [0xff, 0]);
        assert!(!b.exists());
    }
}
