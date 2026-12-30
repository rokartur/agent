//! What earlier reads parsed, so a refresh parses only the files that changed since. It stays in memory: the numbers of
//! another agent's history go with the permission to read them.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use super::{Journal, Rec, UsageAccess, UsageAgent, codex, files};

const THREADS: usize = 8;

/// A whole file, whatever window asked for it.
pub struct Parsed {
    /// Without its replies: those are `recs`.
    pub journal: Journal,
    pub recs: Vec<Rec>,
    pub malformed: u32,
    pub duplicates: u32,
    pub observed: Option<codex::Observed>,
}

impl Parsed {
    pub fn within(&self, from: u64, to: u64) -> Journal {
        Journal { recs: self.recs.iter().filter(|rec| (from..to).contains(&rec.at)).cloned().collect(), ..self.journal.clone() }
    }
}

/// shortcut: outside Unix a file replaced by one of the same size and time passes for the old one, until Rust can read its file index.
#[derive(Clone, Copy, PartialEq)]
struct Stamp {
    len: u64,
    modified: SystemTime,
    #[cfg(unix)]
    inode: (u64, i64, i64),
}

fn stamp(path: &Path) -> std::io::Result<Stamp> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    let meta = path.metadata()?;
    Ok(Stamp {
        len: meta.len(),
        modified: meta.modified()?,
        #[cfg(unix)]
        inode: (meta.ino(), meta.ctime(), meta.ctime_nsec()),
    })
}

type ByPath = HashMap<PathBuf, (Stamp, Arc<Parsed>)>;

#[derive(Clone, Default)]
pub struct Files(Arc<Mutex<ByPath>>);

impl Files {
    /// The lock is not held while a file is read, so two reads at once may both parse it.
    pub fn read(&self, path: &Path, parse: impl FnOnce(&Path) -> std::io::Result<Parsed>) -> std::io::Result<Arc<Parsed>> {
        // Taken before the read: a write that lands meanwhile makes the next read parse the file again.
        let stamp = stamp(path)?;
        let found = self.0.lock().unwrap().get(path).filter(|(kept, _)| *kept == stamp).map(|(_, parsed)| parsed.clone());
        if let Some(parsed) = found {
            return Ok(parsed);
        }
        let parsed = Arc::new(parse(path)?);
        self.0.lock().unwrap().insert(path.to_path_buf(), (stamp, parsed.clone()));
        Ok(parsed)
    }

    /// Parses on several threads what the scan that follows would parse one by one. An error is left to that scan.
    pub fn fill(&self, paths: &[PathBuf], from: u64, parse: fn(&Path) -> std::io::Result<Parsed>) {
        let next = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..THREADS {
                scope.spawn(|| {
                    while let Some(path) = paths.get(next.fetch_add(1, Ordering::Relaxed)) {
                        if files::touched(path).is_none_or(|touched| touched >= from) {
                            let _ = self.read(path, parse);
                        }
                    }
                });
            }
        });
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.0.lock().unwrap().len()
    }

    /// Forgets the files that are gone or were last written before `since`.
    fn prune(&self, since: u64) {
        let paths: Vec<PathBuf> = self.0.lock().unwrap().keys().cloned().collect();
        let gone: HashSet<PathBuf> = paths.into_iter().filter(|path| files::touched(path).is_none_or(|touched| touched < since)).collect();
        self.0.lock().unwrap().retain(|path, _| !gone.contains(path));
    }
}

#[derive(Clone, Default)]
pub struct Kept {
    pub cli: Files,
    pub claude: Files,
    pub codex: Files,
}

impl Kept {
    /// Drops what was read of every agent `access` does not allow. A read that already runs fills the maps it took,
    /// which are no longer these, and they go when it ends.
    pub fn forget_denied(&mut self, access: &UsageAccess) {
        if !access.allows(UsageAgent::Claude) {
            self.claude = Files::default();
        }
        if !access.allows(UsageAgent::Codex) {
            self.codex = Files::default();
        }
    }

    pub fn prune(&self, since: u64) {
        for files in [&self.cli, &self.claude, &self.codex] {
            files.prune(since);
        }
    }
}
