//! One recursive folder watcher. A canary verifies that notifications arrive; otherwise poll.
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use notify::{EventKind, RecursiveMode, Watcher};

pub struct FileWatch {
    wake: mpsc::SyncSender<()>,
    stopped: Arc<AtomicBool>,
}

impl FileWatch {
    pub fn start(root: &Path, changed: impl Fn() + Send + 'static) -> Self {
        let (wake, events) = mpsc::sync_channel(1);
        let proven = Arc::new(AtomicBool::new(false));
        let git = root.join(".git");
        let probe_dir = if git.symlink_metadata().is_ok_and(|meta| meta.is_dir()) { git.as_path() } else { root };
        let canary = probe_dir.join(crate::files::CANARY);
        let handler = {
            let wake = wake.clone();
            let proven = proven.clone();
            let root = root.to_path_buf();
            let canary = canary.clone();
            move |event: notify::Result<notify::Event>| {
                if let Ok(event) = event {
                    if matches!(event.kind, EventKind::Access(_)) {
                        return;
                    }
                    if event.paths.contains(&canary) {
                        proven.store(true, Ordering::Relaxed);
                    }
                    if !event.paths.is_empty()
                        && !event.need_rescan()
                        && event
                            .paths
                            .iter()
                            .all(|path| path == &canary || path.strip_prefix(&root).ok().is_some_and(|p| p.starts_with(".git") && p != Path::new(".git/index") && p != Path::new(".git/HEAD")))
                    {
                        return;
                    }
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
            while !stop.load(Ordering::Relaxed) {
                let signal = if checking {
                    events.recv_timeout(deadline.saturating_duration_since(Instant::now()))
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
                    changed();
                    if removed {
                        break;
                    }
                }
            }
        });
        Self { wake, stopped }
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

    #[test]
    fn deleting_the_root_releases_the_watcher_and_its_callback() {
        let root = std::env::temp_dir().join(format!("ade-508-watch-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let (notify, updates) = mpsc::channel();
        let _watch = FileWatch::start(&root, move || {
            let _ = notify.send(());
        });
        std::fs::remove_dir(&root).unwrap();
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            match updates.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(()) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => panic!("the file watcher outlived its root"),
            }
        }
    }

    #[test]
    fn removal_after_the_native_watcher_is_established_reports_the_missing_tree() {
        let root = std::env::temp_dir().join(format!("ade-508-native-watch-{}", std::process::id()));
        std::fs::create_dir_all(root.join(".git")).unwrap();
        let (notify, updates) = mpsc::channel();
        let exists = root.clone();
        let _watch = FileWatch::start(&root, move || {
            let _ = notify.send(exists.is_dir());
        });
        // Let the canary complete first. Dropping a newly watched folder
        // during the probe exercises only the initial timeout.
        let established = Instant::now() + Duration::from_millis(2300);
        while let Ok(exists) = updates.recv_timeout(established.saturating_duration_since(Instant::now())) {
            assert!(exists);
        }
        std::fs::remove_dir_all(&root).unwrap();
        let deadline = Instant::now() + Duration::from_secs(4);
        while updates.recv_timeout(deadline.saturating_duration_since(Instant::now())).unwrap() {}
        assert_eq!(updates.recv_timeout(Duration::from_secs(1)), Err(mpsc::RecvTimeoutError::Disconnected));
    }
}
