//! One recursive folder watcher. A canary verifies that notifications arrive; otherwise poll.
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use notify::{EventKind, RecursiveMode, Watcher};

/// How long a write git ignores waits for its listing. The watcher sees no commit made in a linked worktree and no edit
/// of the global excludes file, so such a write may still be the only sign of a change.
const IGNORED_DELAY: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 10 });

pub struct FileWatch {
    wake: mpsc::SyncSender<()>,
    stopped: Arc<AtomicBool>,
    ignored: Arc<Mutex<HashSet<PathBuf>>>,
}

impl FileWatch {
    /// `changed` gets whether the folder's listing may differ: false when only what `ignore` named was written.
    pub fn start(root: &Path, changed: impl Fn(bool) + Send + 'static) -> Self {
        let (wake, events) = mpsc::sync_channel(1);
        let ignored = Arc::<Mutex<HashSet<PathBuf>>>::default();
        let stale = Arc::new(AtomicBool::new(false));
        let proven = Arc::new(AtomicBool::new(false));
        let git = root.join(".git");
        let probe_dir = if git.symlink_metadata().is_ok_and(|meta| meta.is_dir()) { git.as_path() } else { root };
        let canary = probe_dir.join(crate::files::CANARY);
        let handler = {
            let wake = wake.clone();
            let proven = proven.clone();
            let root = root.to_path_buf();
            let canary = canary.clone();
            let ignored = ignored.clone();
            let stale = stale.clone();
            move |event: notify::Result<notify::Event>| {
                let mut listed = true;
                if let Ok(event) = event {
                    if matches!(event.kind, EventKind::Access(_)) {
                        return;
                    }
                    if event.paths.contains(&canary) {
                        proven.store(true, Ordering::Relaxed);
                    }
                    if !event.paths.is_empty() && !event.need_rescan() {
                        if event
                            .paths
                            .iter()
                            .all(|path| path == &canary || path.strip_prefix(&root).ok().is_some_and(|p| p.starts_with(".git") && p != Path::new(".git/index") && p != Path::new(".git/HEAD")))
                        {
                            return;
                        }
                        let ignored = ignored.lock().unwrap();
                        listed = !event.paths.iter().all(|path| path.ancestors().any(|part| ignored.contains(part)));
                    }
                }
                if listed {
                    stale.store(true, Ordering::Relaxed);
                }
                let _ = wake.try_send(());
            }
        };
        let watcher = notify::recommended_watcher(handler)
            .and_then(|mut watcher| {
                watcher.watch(root, RecursiveMode::Recursive)?;
                Ok(watcher)
            })
            .ok();
        // Leave an existing file of this name alone, including one made by another process.
        let created = watcher.is_some() && std::fs::File::create_new(&canary).is_ok();
        if created {
            let _ = std::fs::remove_file(&canary);
        }
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = stopped.clone();
        let root = root.to_path_buf();
        std::thread::spawn(move || {
            let _watcher = watcher;
            let deadline = Instant::now() + Duration::from_secs(2);
            let mut checking = created;
            let mut native = false;
            let mut due: Option<Instant> = None;
            while !stop.load(Ordering::Relaxed) {
                let signal = if checking {
                    events.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                } else if let Some(due) = due {
                    events.recv_timeout(due.saturating_duration_since(Instant::now()))
                } else if native {
                    events.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
                } else {
                    events.recv_timeout(Duration::from_secs(3))
                };
                if stop.load(Ordering::Relaxed) || matches!(signal, Err(mpsc::RecvTimeoutError::Disconnected)) {
                    break;
                }
                if checking && Instant::now() >= deadline {
                    checking = false;
                    native = proven.load(Ordering::Relaxed);
                }
                if signal.is_ok() {
                    std::thread::sleep(Duration::from_millis(150));
                    let _ = events.try_recv();
                }
                if !stop.load(Ordering::Relaxed) {
                    let removed = matches!(root.try_exists(), Ok(false));
                    let listed = stale.swap(false, Ordering::Relaxed) || removed || !native || signal.is_err() || due.is_some_and(|due| due <= Instant::now());
                    due = if listed { None } else { due.or(Some(Instant::now() + IGNORED_DELAY)) };
                    changed(listed);
                    if removed {
                        break;
                    }
                }
            }
        });
        Self { wake, stopped, ignored }
    }

    /// The files and folders a rule of git ignores, as the last listing found them.
    pub fn ignore(&self, paths: HashSet<PathBuf>) {
        *self.ignored.lock().unwrap() = paths;
    }
}

impl Drop for FileWatch {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
        let _ = self.wake.try_send(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::{git, test_support};

    type Wakes = mpsc::Receiver<bool>;

    const SOON: Duration = Duration::from_secs(10);

    /// Watches `repo` with what its listing ignores. A loaded machine may prove the watcher too late, and it then polls.
    fn watch(repo: &Path) -> (FileWatch, Wakes) {
        for _ in 0..10 {
            let (send, wakes) = mpsc::channel();
            let watch = FileWatch::start(repo, move |listed| {
                let _ = send.send(listed);
                // Longer than the 20 ms between the storm's writes: a wake always waits, so `recv_timeout` never times out.
                std::thread::sleep(Duration::from_millis(100));
            });
            watch.ignore(crate::files::read(repo).unwrap().by_rule.iter().map(|name| repo.join(name)).collect());
            std::thread::sleep(Duration::from_millis(2300));
            settle(&wakes);
            std::fs::write(repo.join("target/debug/proof"), "x").unwrap();
            if wakes.recv_timeout(Duration::from_secs(1)) == Ok(false) {
                assert_eq!(wakes.recv_timeout(SOON), Ok(true), "an ignored write gets its listing late");
                return (watch, wakes);
            }
        }
        panic!("no native watcher");
    }

    fn settle(wakes: &Wakes) {
        while wakes.recv_timeout(Duration::from_millis(600)).is_ok() {}
    }

    #[test]
    fn a_write_git_ignores_lists_late_and_any_other_change_at_once() {
        let repo = test_support::repo("file-watch");
        let write = |name: &str| {
            std::fs::create_dir_all(repo.join(name).parent().unwrap()).unwrap();
            std::fs::write(repo.join(name), format!("{:?}", Instant::now())).unwrap();
        };
        for name in ["target/debug/a.o", "out/kept", "out/deep/a.o", "logs/a.log", "star/a.o"] {
            write(name);
        }
        std::fs::write(repo.join(".gitignore"), "target/\nout/\n*.log\nstar/*\n!star/*.rs\n").unwrap();
        git(&repo, &["add", "--force", "out/kept", ".gitignore"]).unwrap();
        assert_eq!(crate::files::read(&repo.join("star")).unwrap().by_rule, ["a.o"], "a session in `star` itself");
        let (_watch, wakes) = watch(&repo);

        // A file added by force stays listed. `logs` and `star` hold only ignored files, but a new one need not be.
        for name in ["README.md", "out/kept", "logs/new.txt", "star/new.rs", ".gitignore", "new/a", "target.txt"] {
            write(name);
            assert_eq!(wakes.recv_timeout(SOON), Ok(true), "{name}");
            settle(&wakes);
        }
        git(&repo, &["add", "--force", "target/debug/a.o"]).unwrap();
        assert_eq!(wakes.recv_timeout(SOON), Ok(true), "the index");
        settle(&wakes);

        let begun = Instant::now();
        while begun.elapsed() < IGNORED_DELAY * 2 {
            write("target/debug/b.o");
            std::thread::sleep(Duration::from_millis(20));
        }
        let storm: Vec<bool> = wakes.try_iter().collect();
        let listed = storm.iter().filter(|listed| **listed).count();
        assert!(listed > 0 && listed * 2 < storm.len(), "{storm:?}");
        let _ = std::fs::remove_dir_all(repo.parent().unwrap());
    }
}
