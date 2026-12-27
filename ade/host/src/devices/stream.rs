//! A device's screen for one panel: a thread that reads the screen and sends each new image, until the panel stops
//! it, its window closes or the window stops listening. Nothing runs for a device no panel shows, and stopping a
//! stream never touches the device itself.
//!
//! Pace: right after input as fast as the device tool reads (a simulator's JPEG takes about 0.1 s, `screencap` about
//! 0.5 s), then four times a second, then once a second while the screen stays the same. An image equal to the last
//! one is not sent again.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::frame;

/// After this many failed reads in a row, about half a minute, the stream ends and says why.
const GIVE_UP_AFTER: u32 = 30;
const BUSY: Duration = Duration::from_secs(3);
const QUIET: Duration = Duration::from_secs(10);

/// What a stream asks of its device and tells its panel. The app's implementation reads the device and sends over
/// the window's channels; the tests' records what it is asked.
pub trait Pump: Send + 'static {
    /// The screen now, as a PNG or JPEG.
    fn read(&mut self) -> Result<Vec<u8>, String>;
    /// False when the window no longer listens.
    fn frame(&mut self, bytes: Vec<u8>) -> bool;
    fn event(&mut self, event: super::model::StreamEvent) -> bool;
    /// The screen's size changed, for the input that follows.
    fn size(&mut self, width: u32, height: u32);
}

/// A running stream's controls.
#[derive(Clone)]
pub struct Handle {
    stop: Arc<AtomicBool>,
    wake: Arc<(Mutex<bool>, Condvar)>,
    /// Unix milliseconds of the last input, which speeds the stream up.
    active: Arc<AtomicU64>,
}

impl Handle {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.poke();
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// Input just went to the device: read it again now, and fast for a while.
    pub fn touched(&self) {
        self.active.store(now_ms(), Ordering::SeqCst);
        self.poke();
    }

    fn poke(&self) {
        let (lock, condvar) = &*self.wake;
        *lock.lock().unwrap() = true;
        condvar.notify_all();
    }

    fn sleep(&self, duration: Duration) {
        let (lock, condvar) = &*self.wake;
        let mut woken = lock.lock().unwrap();
        if !*woken {
            woken = condvar.wait_timeout(woken, duration).unwrap().0;
        }
        *woken = false;
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|time| time.as_millis() as u64).unwrap_or(0)
}

/// Starts `pump` on a thread of its own. `ended` runs once when it stops, for whatever reason.
pub fn start(mut pump: impl Pump, ended: impl FnOnce() + Send + 'static) -> Handle {
    let handle = Handle { stop: Arc::new(AtomicBool::new(false)), wake: Arc::new((Mutex::new(false), Condvar::new())), active: Arc::new(AtomicU64::new(now_ms())) };
    let own = handle.clone();
    std::thread::spawn(move || {
        run(&mut pump, &own);
        own.stop.store(true, Ordering::SeqCst);
        ended();
    });
    handle
}

fn run(pump: &mut impl Pump, handle: &Handle) {
    let mut seq = 0u32;
    let mut last: Option<(u64, (u32, u32))> = None;
    let mut changed_at = Instant::now();
    let mut failures = 0u32;
    while !handle.stopped() {
        let started = Instant::now();
        let read = pump.read().and_then(|image| frame::size(&image).map(|size| (image, size)).ok_or_else(|| "The device tool wrote no image.".to_string()));
        match read {
            Ok((image, size)) => {
                if failures >= 3 && !pump.event(super::model::StreamEvent::Resumed) {
                    return;
                }
                failures = 0;
                let digest = digest(&image);
                if last.map(|(_, known)| known) != Some(size) {
                    pump.size(size.0, size.1);
                    if !pump.event(super::model::StreamEvent::Size { width: size.0, height: size.1 }) {
                        return;
                    }
                }
                if last.map(|(known, _)| known) != Some(digest) {
                    seq = seq.wrapping_add(1);
                    if handle.stopped() || !pump.frame(frame::encode(seq, size.0, size.1, &image)) {
                        return;
                    }
                    changed_at = Instant::now();
                }
                last = Some((digest, size));
            }
            Err(reason) => {
                failures += 1;
                if failures == 3 && !pump.event(super::model::StreamEvent::Stalled { reason: reason.clone() }) {
                    return;
                }
                if failures >= GIVE_UP_AFTER {
                    pump.event(super::model::StreamEvent::Ended { reason: Some(reason) });
                    return;
                }
                handle.sleep(Duration::from_millis(1000));
                continue;
            }
        }
        let since_input = Duration::from_millis(now_ms().saturating_sub(handle.active.load(Ordering::SeqCst)));
        let pause = if since_input < BUSY {
            Duration::ZERO
        } else if changed_at.elapsed() < QUIET {
            Duration::from_millis(250)
        } else {
            Duration::from_millis(1000)
        };
        let spent = started.elapsed();
        if pause > spent {
            handle.sleep(pause - spent);
        }
    }
}

/// FNV-1a: tells a new screen from the last one.
fn digest(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| (hash ^ *byte as u64).wrapping_mul(0x0100_0000_01b3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::model::StreamEvent;
    use std::sync::mpsc;

    struct Fake {
        screens: Vec<Result<Vec<u8>, String>>,
        reads: usize,
        sent: mpsc::Sender<(&'static str, String)>,
        listening: bool,
    }

    impl Pump for Fake {
        fn read(&mut self) -> Result<Vec<u8>, String> {
            let screen = self.screens.get(self.reads).cloned().unwrap_or_else(|| self.screens.last().cloned().unwrap());
            self.reads += 1;
            screen
        }
        fn frame(&mut self, bytes: Vec<u8>) -> bool {
            let _ = self.sent.send(("frame", format!("{} {}", u32::from_le_bytes(bytes[4..8].try_into().unwrap()), bytes.len())));
            self.listening
        }
        fn event(&mut self, event: StreamEvent) -> bool {
            let _ = self.sent.send(("event", format!("{event:?}")));
            self.listening
        }
        fn size(&mut self, width: u32, height: u32) {
            let _ = self.sent.send(("size", format!("{width}x{height}")));
        }
    }

    fn started(screens: Vec<Result<Vec<u8>, String>>, listening: bool) -> (Handle, mpsc::Receiver<(&'static str, String)>, mpsc::Receiver<()>) {
        let (sent, received) = mpsc::channel();
        let (ended, done) = mpsc::channel();
        let handle = start(Fake { screens, reads: 0, sent, listening }, move || {
            let _ = ended.send(());
        });
        (handle, received, done)
    }

    #[test]
    fn a_screen_is_sent_once_until_it_changes_and_a_new_size_is_told_first() {
        let (a, b) = (frame::png(2, 4), frame::png(4, 2));
        let (handle, received, done) = started(vec![Ok(a.clone()), Ok(a.clone()), Ok(b.clone())], true);
        // Stop may legitimately suppress a frame after its size event. Wait
        // for the changed frame itself before requesting cancellation.
        let first: Vec<_> = (0..6).map(|_| received.recv_timeout(Duration::from_secs(5)).unwrap()).collect();
        handle.stop();
        done.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(
            first,
            [
                ("size", "2x4".to_string()),
                ("event", "Size { width: 2, height: 4 }".to_string()),
                ("frame", format!("1 {}", frame::HEADER + a.len())),
                ("size", "4x2".to_string()),
                ("event", "Size { width: 4, height: 2 }".to_string()),
                ("frame", format!("2 {}", frame::HEADER + b.len())),
            ]
        );
    }

    #[test]
    fn a_page_that_stops_listening_ends_the_stream() {
        let (_handle, _received, done) = started(vec![Ok(frame::png(2, 2))], false);
        done.recv_timeout(Duration::from_secs(5)).unwrap();
    }

    #[test]
    fn failed_reads_stall_then_resume() {
        let png = frame::png(2, 2);
        let failing: Vec<_> = (0..3).map(|_| Err("no screen".to_string())).chain([Ok(png)]).collect();
        let (handle, received, done) = started(failing, true);
        let events: Vec<_> = std::iter::from_fn(|| received.recv_timeout(Duration::from_secs(8)).ok()).take(3).collect();
        handle.stop();
        done.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(events[0], ("event", "Stalled { reason: \"no screen\" }".to_string()));
        assert_eq!(events[1], ("event", "Resumed".to_string()));
    }

    #[test]
    fn stop_ends_the_thread_without_another_read() {
        let (handle, received, done) = started(vec![Ok(frame::png(2, 2))], true);
        received.recv_timeout(Duration::from_secs(5)).unwrap();
        handle.stop();
        done.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(handle.stopped());
    }
}
