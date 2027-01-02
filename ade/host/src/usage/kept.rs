//! What earlier reads parsed, so a refresh parses only the files that changed since. It stays in memory: the numbers of
//! another agent's history go with the permission to read them.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ade_core::store::{Stamp, stamp};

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

type ByPath = HashMap<PathBuf, (Stamp, Arc<Parsed>)>;

#[derive(Clone, Default)]
pub struct Files(Arc<Mutex<ByPath>>);

impl Files {
    /// The lock is not held while a file is read, so two reads at once may both parse it.
    pub fn read(&self, path: &Path, parse: impl FnOnce(&Path) -> std::io::Result<Parsed>) -> std::io::Result<Arc<Parsed>> {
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
    pub copilot: Files,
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
        if !access.allows(UsageAgent::Copilot) {
            self.copilot = Files::default();
        }
    }

    pub fn prune(&self, since: u64) {
        for files in [&self.cli, &self.claude, &self.codex, &self.copilot] {
            files.prune(since);
        }
    }
}
