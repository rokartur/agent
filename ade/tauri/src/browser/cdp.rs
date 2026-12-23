//! A tab's DevTools protocol: requests and the results that answer them. Every browser's results reach every
//! observer, so a tab takes only those of the ids it allocated, as tauri-runtime-cef requires.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{Value, json};
use tauri::Webview;
use tauri_runtime_cef::{WebviewCefExt, allocate_devtools_message_id};

/// How long a request may take before the tab stops waiting.
pub(super) const TIMEOUT: Duration = Duration::from_secs(10);

type Reply = async_channel::Sender<Result<Value, String>>;

#[derive(Default)]
pub struct Cdp {
    pending: Mutex<HashMap<i32, Reply>>,
}

impl Cdp {
    /// Sends `method` to the tab's page and waits for its result.
    pub async fn call(&self, webview: &Webview, method: &str, params: Value) -> Result<Value, String> {
        self.call_within(webview, method, params, TIMEOUT).await
    }

    pub async fn call_within(&self, webview: &Webview, method: &str, params: Value, limit: Duration) -> Result<Value, String> {
        let id = allocate_devtools_message_id().map_err(|error| error.to_string())?;
        let (reply, answer) = async_channel::bounded(1);
        self.pending.lock().unwrap().insert(id, reply.clone());
        let message = json!({ "id": id, "method": method, "params": params }).to_string();
        if let Err(error) = webview.send_dev_tools_message(message.as_bytes()) {
            self.pending.lock().unwrap().remove(&id);
            return Err(error.to_string());
        }
        // No timer in this crate's runtime: a sleeping thread answers for a page that never does.
        let _ = std::thread::Builder::new().name("ade-browser-timeout".into()).spawn(move || {
            std::thread::sleep(limit);
            let _ = reply.try_send(Err("The page did not answer in time.".into()));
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

    /// Hands a result to the request that asked for it. Runs on CEF's UI thread, so it only passes the result on.
    pub fn resolve(&self, id: i32, success: bool, result: &[u8]) {
        let Some(reply) = self.pending.lock().unwrap().remove(&id) else { return };
        let _ = reply.try_send(answer(success, result));
    }
}

fn answer(success: bool, result: &[u8]) -> Result<Value, String> {
    let value: Value = serde_json::from_slice(result).unwrap_or(Value::Null);
    if success {
        return Ok(value);
    }
    let message = value["message"].as_str().or_else(|| value["error"]["message"].as_str()).unwrap_or("The page refused the request.");
    Err(message.to_string())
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
    fn a_result_or_its_error_reaches_the_request() {
        let cdp = Cdp::default();
        let (reply, answer) = async_channel::bounded(1);
        cdp.pending.lock().unwrap().insert(7, reply);
        cdp.resolve(8, true, b"{}");
        assert!(answer.try_recv().is_err(), "another id's result is someone else's");
        cdp.resolve(7, true, br#"{"data":"x"}"#);
        assert_eq!(answer.try_recv().unwrap().unwrap()["data"], "x");
        assert!(cdp.pending.lock().unwrap().is_empty());
        let (reply, answer) = async_channel::bounded(1);
        cdp.pending.lock().unwrap().insert(9, reply);
        cdp.interrupt("A dialog is open.");
        assert_eq!(answer.try_recv().unwrap(), Err("A dialog is open.".to_string()));
        cdp.resolve(9, true, b"{}");
        assert!(answer.try_recv().is_err(), "a late result reaches nobody");
        assert_eq!(super::answer(false, br#"{"code":-32000,"message":"No node"}"#), Err("No node".to_string()));
        assert_eq!(super::answer(false, b"not json"), Err("The page refused the request.".to_string()));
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
