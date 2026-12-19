use std::fs::{File, TryLockError};
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

pub(super) const THRESHOLD: usize = 64 * 1024;
const CHUNK: usize = 8 * 1024;

pub(super) struct Upload<'a> {
    remaining: &'a [u8],
    abort: &'a AtomicBool,
    next: Instant,
    bytes_per_second: usize,
    slot: Option<File>,
}

impl<'a> Upload<'a> {
    pub(super) fn new(home: &Path, url: &str, body: &'a [u8], abort: &'a AtomicBool) -> io::Result<Self> {
        // Separate processes share the uplink. Wait before connecting so the server's body deadline
        // does not run while another session is uploading. A read-only cache still gets paced writes.
        let cache = home.join(".agents/cache");
        let hash = crate::process::hash(url.trim_end_matches('/'));
        let path = cache.join(format!("pool-upload-{}.lock", hash.trim_start_matches("sha256:")));
        let file = std::fs::create_dir_all(cache).and_then(|()| crate::process::private_file().write(true).create(true).truncate(false).open(path));
        let mut slot = None;
        if let Ok(file) = file {
            loop {
                if abort.load(Ordering::Relaxed) {
                    return Err(io::Error::other("aborted"));
                }
                match file.try_lock() {
                    Ok(()) => {
                        slot = Some(file);
                        break;
                    }
                    Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(32)),
                    Err(TryLockError::Error(_)) => break,
                }
            }
        }
        // Aim for 2 Mbit/s. Larger histories need headroom inside the pool's 60 s body deadline.
        let bytes_per_second = 250_000.max(body.len().div_ceil(40));
        Ok(Self { remaining: body, abort, next: Instant::now(), bytes_per_second, slot })
    }
}

impl Read for Upload<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.remaining.is_empty() || out.is_empty() {
            return Ok(0);
        }
        thread::sleep(self.next.saturating_duration_since(Instant::now()));
        if self.abort.load(Ordering::Relaxed) {
            return Err(io::Error::other("aborted"));
        }
        let limit = CHUNK.min(out.len());
        let n = self.remaining.read(&mut out[..limit])?;
        // Never accumulate credit during a stalled socket write.
        self.next = (self.next + Duration::from_secs_f64(n as f64 / self.bytes_per_second as f64)).max(Instant::now());
        if self.remaining.is_empty() {
            self.slot.take();
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn sessions_share_an_upload_slot_until_the_last_chunk_and_can_cancel_while_waiting() {
        let home = std::env::temp_dir().join(format!("agent-pool-upload-{}", std::process::id()));
        let running = AtomicBool::new(false);
        let mut first = Upload::new(&home, "http://pool/", b"first", &running).unwrap();
        assert!(first.slot.is_some());
        let cancel = AtomicBool::new(false);
        let (finished, result) = mpsc::channel();
        thread::scope(|scope| {
            scope.spawn(|| {
                finished.send(Upload::new(&home, "http://pool", b"second", &cancel).is_err()).unwrap();
            });
            assert!(matches!(result.recv_timeout(Duration::from_millis(100)), Err(mpsc::RecvTimeoutError::Timeout)));
            cancel.store(true, Ordering::Relaxed);
            assert!(result.recv_timeout(Duration::from_secs(5)).unwrap());
        });
        let mut chunk = [0; CHUNK];
        assert_eq!(first.read(&mut chunk).unwrap(), 5);
        let second = Upload::new(&home, "http://pool", b"second", &running).unwrap();
        assert!(second.slot.is_some());
        drop(second);
        std::fs::remove_dir_all(home).unwrap();
    }
}
