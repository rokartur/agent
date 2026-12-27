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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_interrupted_request_ends_with_the_reason() {
        let cdp = Cdp::default();
        let (reply, answer) = async_channel::bounded(1);
        cdp.pending.lock().unwrap().insert(9, reply.clone());
        cdp.interrupt("A dialog is open.");
        assert_eq!(answer.try_recv().unwrap(), Err("A dialog is open.".to_string()));
        assert!(cdp.pending.lock().unwrap().is_empty());
    }

    #[test]
    fn a_request_ends_when_its_time_is_up_or_the_page_is_gone() {
        use crate::shell::{self, Request, task};
        use crate::view::{Act, Rect, Spec};
        let (app, requests) = shell::app();
        let window = std::thread::spawn(move || {
            let mut unanswered = Vec::new();
            while let Ok(request) = requests.recv_blocking() {
                match request {
                    Request::Page(_, made) => made.try_send(Ok(())).unwrap(),
                    Request::View(_, Act::Call { method, answer, .. }) if method == "Page.slow" => unanswered.push(answer),
                    Request::View(_, Act::Call { answer, .. }) => answer.try_send(Err("No node".into())).unwrap(),
                    Request::View(_, Act::Close) => return,
                    _ => {}
                }
            }
        });
        let spec = Spec {
            label: "one".into(),
            window: "main".into(),
            url: crate::shell::Url::parse("https://example.com").unwrap(),
            bounds: Rect::default(),
            hidden: false,
            profile: None,
            allows: std::sync::Arc::new(|_| true),
            heard: std::sync::Arc::new(|_| {}),
        };
        let view = task::block_on(View::open(&app, spec)).unwrap();
        let cdp = Cdp::default();
        assert_eq!(task::block_on(cdp.call(&view, "DOM.resolveNode", Value::Null)), Err("No node".to_string()));
        assert_eq!(task::block_on(cdp.call_within(&view, "Page.slow", Value::Null, Duration::from_millis(20))), Err("The page did not answer in time.".to_string()));
        view.close().unwrap();
        assert!(task::block_on(cdp.call(&view, "Page.enable", Value::Null)).is_err());
        assert!(cdp.pending.lock().unwrap().is_empty());
        window.join().unwrap();
    }

    #[test]
    fn a_png_header_gives_the_size() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&1280u32.to_be_bytes());
        png.extend_from_slice(&720u32.to_be_bytes());
        assert_eq!(png_size(&png), Some((1280, 720)));
        assert_eq!(png_size(b"GIF89a"), None);
        png[12] = b'X';
        assert_eq!(png_size(&png), None);
    }
}
