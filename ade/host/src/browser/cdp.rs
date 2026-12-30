//! A tab's DevTools calls: each ends with the page's answer, after its time is up, or when the page stops answering.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::Value;

use crate::view::View;

/// How long a request may take before the tab stops waiting.
pub(super) const TIMEOUT: Duration = Duration::from_secs(10);

type Reply = async_channel::Sender<Result<Value, String>>;

#[derive(Default)]
pub struct Cdp {
    next: AtomicU64,
    pending: Mutex<HashMap<u64, Reply>>,
}

impl Cdp {
    /// Sends `method` to the tab's page and waits for its result.
    pub async fn call(&self, view: &View, method: &str, params: Value) -> Result<Value, String> {
        self.call_within(view, method, params, TIMEOUT).await
    }

    pub async fn call_within(&self, view: &View, method: &str, params: Value, limit: Duration) -> Result<Value, String> {
        let (reply, answer) = async_channel::bounded(1);
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.pending.lock().unwrap().insert(id, reply.clone());
        let (view, method) = (view.clone(), method.to_string());
        crate::shell::task::spawn(async move {
            let late = async {
                smol::Timer::after(limit).await;
                Err("The page did not answer in time.".to_string())
            };
            let _ = reply.try_send(smol::future::or(view.call(&method, params), late).await);
        });
        let result = answer.recv().await.unwrap_or_else(|_| Err("The tab closed.".into()));
        self.pending.lock().unwrap().remove(&id);
        result
    }

    /// Ends every request under way with `error`: the page answers none of them for now.
    pub fn interrupt(&self, error: &str) {
        for (_, reply) in self.pending.lock().unwrap().drain() {
            let _ = reply.try_send(Err(error.into()));
        }
    }
}

/// The size of a PNG, from its header.
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let read = |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    Some((read(16), read(20)))
}
