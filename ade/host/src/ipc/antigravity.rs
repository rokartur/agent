//! Input limits for agy. Only read the original attachments chosen in the window.
//! Blocks for history or mentions can come from elsewhere and are never opened here.
use ade_core::prompt::image_mime;
use base64::Engine as _;
use serde_json::{Value, json};
use std::io::Read;
use std::path::Path;

const MEDIA: u64 = 30 << 20;
const TOTAL: u64 = 50 << 20;
const UNREADABLE: &str = "Cannot read an Antigravity attachment. Remove it and attach the file again.";

fn link(path: &Path) -> Result<Value, String> {
    let uri = crate::shell::Url::from_file_path(path).map_err(|_| UNREADABLE)?;
    let name = path.file_name().and_then(|n| n.to_str()).ok_or(UNREADABLE)?;
    Ok(json!({"type":"resource_link", "name":name, "uri":uri.as_str()}))
}

pub(super) fn linked_prompt(text: &str, paths: &[String]) -> Result<Vec<Value>, String> {
    let mut blocks = vec![json!({"type":"text","text":text})];
    for path in paths {
        blocks.push(link(Path::new(path))?);
    }
    Ok(blocks)
}

// Upload storage keeps the filename but not the browser MIME type. Ambiguous
// containers are links unless the header identifies an audio-only stream.
fn audio(path: &Path, ext: &str) -> Option<&'static str> {
    Some(match ext {
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "ogg" | "oga" => "audio/ogg",
        "wav" => "audio/wav",
        "weba" => "audio/webm",
        "webm" | "mp4" => {
            let mut prefix = vec![];
            std::fs::File::open(path).ok()?.take(65536).read_to_end(&mut prefix).ok()?;
            if ext == "mp4" && prefix.get(4..12) == Some(b"ftypM4A ") {
                "audio/mp4"
            } else if ext == "webm"
                && prefix.starts_with(&[0x1a, 0x45, 0xdf, 0xa3])
                && !prefix.windows(2).any(|s| s == b"V_")
                && (prefix.windows(6).any(|s| s == b"A_OPUS") || prefix.windows(8).any(|s| s == b"A_VORBIS"))
            {
                "audio/webm"
            } else {
                return None;
            }
        }
        _ => return None,
    })
}

pub(super) fn attachments(paths: &[String], caps: &Value) -> Result<Vec<Value>, String> {
    let (mut total, mut media) = (TOTAL, MEDIA);
    let mut blocks = Vec::with_capacity(paths.len());
    for name in paths {
        let path = Path::new(name);
        let mut block = link(path)?;
        let info = path.metadata().map_err(|_| UNREADABLE)?;
        if !info.is_file() {
            return Err(UNREADABLE.into());
        }
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or_default().to_ascii_lowercase();
        let image = image_mime(name);
        let sound = audio(path, &ext);
        let (kind, mime, limit) = if let Some(mime) = image {
            ("image", mime, 10 << 20)
        } else if let Some(mime) = sound {
            ("audio", mime, 20 << 20)
        } else {
            ("embeddedContext", "text/plain", 1 << 20)
        };
        let binary = image.is_some() || sound.is_some();
        let inline = caps[kind] == true && info.len() <= limit && info.len() <= total && (!binary || info.len() <= media);
        if sound.is_none() && matches!(ext.as_str(), "mp4" | "webm" | "mov" | "mkv" | "m4v" | "avi" | "mpeg" | "mpg" | "ogv" | "pdf") {
            if ext == "pdf" {
                block["mimeType"] = json!("application/pdf");
                block["size"] = json!(info.len());
            }
        } else if inline {
            let mut bytes = Vec::new();
            std::fs::File::open(path).and_then(|f| f.take(info.len() + 1).read_to_end(&mut bytes)).map_err(|_| UNREADABLE)?;
            if bytes.len() as u64 != info.len() {
                return Err(UNREADABLE.into());
            }
            if binary {
                total -= info.len();
                media -= info.len();
                block = json!({"type":kind,"mimeType":mime,"data":base64::engine::general_purpose::STANDARD.encode(bytes)});
            } else if !bytes.contains(&0)
                && let Ok(text) = String::from_utf8(bytes)
            {
                total -= info.len();
                block = json!({"type":"resource","resource":{"uri":block["uri"],"mimeType":mime,"text":text}});
            }
        }
        blocks.push(block);
    }
    Ok(blocks)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inline_audio_obeys_capability_and_per_file_and_prompt_budgets() {
        let dir = tempfile::tempdir().unwrap();
        let mut paths = Vec::new();
        for (name, size) in [("one.WAV", 20 << 20), ("two.mp3", 11 << 20), ("large.flac", (20 << 20) + 1), ("movie #2.mp4", 9), ("last.m4a", 8)] {
            let path = dir.path().join(name);
            std::fs::File::create(&path).unwrap().set_len(size).unwrap();
            paths.push(path.to_string_lossy().to_string());
        }
        assert!(attachments(&paths, &json!({})).unwrap().iter().all(|block| block["type"] == "resource_link"));
        let blocks = attachments(&paths, &json!({"audio":true,"embeddedContext":true})).unwrap();
        assert_eq!(blocks[0]["type"], "audio");
        assert_eq!(blocks[0]["mimeType"], "audio/wav");
        assert!(blocks[1..4].iter().all(|block| block["type"] == "resource_link"));
        assert!(blocks[3]["uri"].as_str().unwrap().ends_with("movie%20%232.mp4"));
        assert_eq!(blocks[4]["type"], "audio");
    }
}
