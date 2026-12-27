//! Uploads for --no-session. Only a scoped handle crosses the draft IPC boundary.
//! Neither that handle nor the content can be used as a path by another session.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ade_core::prompt::image_mime;
use base64::Engine as _;
use serde_json::{Value, json};

const MISSING: &str = "This attachment is no longer in the private draft. Attach it again. The rest of your draft is unchanged.";
const UNSUPPORTED: &str = "Private sessions accept text and images only. Remove this file and attach a supported format. Your other attachments are unchanged.";
const FULL: &str = "Private attachments use up to 100 MiB per session. Remove a file or attach a smaller one. Your draft is unchanged.";
const LIMIT: usize = 100 << 20;

// A file can be removed while it is still uploading, before the draft writer has
// referenced it. Such unclaimed entries are discarded at the next upload.
const UNCLAIMED: Duration = Duration::from_secs(300);

#[derive(Clone)]
struct Upload {
    bytes: Arc<[u8]>,
    pending: Option<Instant>,
}

#[derive(Default)]
pub(crate) struct Files(Mutex<HashMap<String, HashMap<String, Upload>>>);

impl Files {
    pub fn add(&self, owner: &str, name: &str, bytes: &[u8]) -> Result<String, String> {
        if bytes.len() > LIMIT {
            return Err(FULL.into());
        }
        if image_mime(name).is_none() && (bytes.contains(&0) || std::str::from_utf8(bytes).is_err()) {
            return Err(UNSUPPORTED.into());
        }
        let mut files = self.0.lock().unwrap();
        let uploads = files.entry(owner.into()).or_default();
        uploads.retain(|_, entry| entry.pending.is_none_or(|start| start.elapsed() < UNCLAIMED));
        if bytes.len() + uploads.values().map(|file| file.bytes.len()).sum::<usize>() > LIMIT {
            return Err(FULL.into());
        }
        let handle = format!("memory://{}/{name}", super::new_id());
        uploads.insert(handle.clone(), Upload { bytes: bytes.into(), pending: Some(Instant::now()) });
        Ok(handle)
    }

    pub fn read(&self, owner: &str, handle: &str) -> Result<Arc<[u8]>, String> {
        self.0.lock().unwrap().get(owner).and_then(|set| set.get(handle)).map(|upload| upload.bytes.clone()).ok_or_else(|| MISSING.into())
    }

    /// Check all handles before changing any. A failed operation cannot evict
    /// the previous draft. A pending turn keeps a rejected prompt restorable.
    pub fn retain(&self, owner: &str, draft: &[String], sending: bool) -> Result<(), String> {
        let mut files = self.0.lock().unwrap();
        let Some(uploads) = files.get_mut(owner) else {
            return if draft.is_empty() { Ok(()) } else { Err(MISSING.into()) };
        };
        if draft.iter().any(|key| !uploads.contains_key(key)) {
            return Err(MISSING.into());
        }
        uploads.retain(|key, file| {
            if draft.contains(key) {
                file.pending = None;
                return true;
            }
            sending || file.pending.is_some()
        });
        if uploads.is_empty() {
            files.remove(owner);
        }
        Ok(())
    }

    /// Sending can finish before the draft writer has even claimed an upload.
    /// Drop those handles too, but keep the user's next edit and any unrelated
    /// upload still in flight. Bookkeeping must not turn a success into a retry.
    pub fn sent(&self, owner: &str, submitted: &[String], draft: &[String]) {
        let mut files = self.0.lock().unwrap();
        if let Some(uploads) = files.get_mut(owner) {
            uploads.retain(|key, file| draft.contains(key) || (file.pending.is_some() && !submitted.contains(key)));
            if uploads.is_empty() {
                files.remove(owner);
            }
        }
    }

    /// Starting in another checkout copies the draft, with independent lifetime.
    pub fn copy(&self, owner: &str, target: &str, draft: &[String]) -> Result<(), String> {
        if draft.is_empty() {
            return Ok(());
        }
        let mut files = self.0.lock().unwrap();
        let source = files.get(owner).ok_or(MISSING)?;
        let copied = draft.iter().map(|key| Ok((key.clone(), source.get(key).ok_or(MISSING)?.clone()))).collect::<Result<HashMap<_, _>, String>>()?;
        files.insert(target.into(), copied);
        Ok(())
    }

    pub fn blocks(&self, owner: &str, paths: &[String]) -> Result<Vec<Value>, String> {
        let mut blocks = Vec::new();
        let mut total = 0;
        for path in paths {
            let bytes = self.read(owner, path)?;
            total += bytes.len();
            if total > LIMIT {
                return Err(FULL.into());
            }
            // Encode the name as a URL path segment. A pasted filename must
            // not close the file element the CLI wraps around inline text.
            let name = path.rsplit('/').next().ok_or(MISSING)?;
            let mut uri = crate::shell::Url::parse("memory://private/").map_err(|error| error.to_string())?;
            uri.path_segments_mut().map_err(|_| MISSING)?.pop_if_empty().push(name);
            let block = if let Some(mime) = image_mime(name) {
                json!({"type":"image","mimeType":mime,"data":base64::engine::general_purpose::STANDARD.encode(bytes.as_ref()),"uri":uri.as_str()})
            } else {
                let text = std::str::from_utf8(&bytes).map_err(|_| UNSUPPORTED)?;
                json!({"type":"resource","resource":{"uri":uri.as_str(),"text":text}})
            };
            blocks.push(block);
        }
        Ok(blocks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmed_uploads_are_released_without_discarding_the_next_draft() {
        let files = Files::default();
        let sent = files.add("first", "sent.txt", b"old").unwrap();
        let same = files.add("first", "kept.txt", b"keep").unwrap();
        let next = files.add("first", "pending.txt", b"next").unwrap();
        files.retain("first", std::slice::from_ref(&same), true).unwrap();
        files.sent("first", &[sent.clone(), same.clone()], std::slice::from_ref(&same));
        assert!(files.read("first", &sent).is_err());
        assert!(files.read("first", &same).is_ok());
        assert!(files.read("first", &next).is_ok());
    }

    #[test]
    fn only_a_private_drafts_owner_can_read_its_files() {
        let files = Files::default();
        let first = files.add("first", "quote\" >.md", b"secret text").unwrap();
        let image = files.add("first", "chart.png", &[137, 80, 78, 71]).unwrap();
        let paths = vec![first.clone(), image.clone()];
        files.retain("first", &paths, false).unwrap();
        assert!(files.read("other", &first).is_err());
        assert!(files.retain("other", &paths, false).is_err());
        assert!(files.add("first", "archive.bin", &[0, 255]).is_err());
        assert!(files.retain("first", &["/tmp/file".into()], false).is_err());
        let blocks = files.blocks("first", &paths).unwrap();
        assert_eq!(blocks[0]["resource"]["text"], "secret text");
        assert_eq!(blocks[0]["resource"]["uri"], "memory://private/quote%22%20%3E.md");
        assert_eq!(blocks[1]["data"], "iVBORw==");
        files.copy("first", "second", &paths).unwrap();
        files.retain("first", &[], true).unwrap();
        assert_eq!(files.blocks("first", &paths).unwrap(), blocks);
        files.retain("first", &[], false).unwrap();
        assert!(files.read("first", &image).is_err());
        assert_eq!(files.blocks("second", &paths).unwrap(), blocks);
    }
}
