//! A prompt as ACP content blocks.

use std::path::Path;

use base64::Engine as _;
use serde_json::{Value, json};

/// The prompt as ACP content blocks: the text, then each attachment as an image, an embedded text file, or a link.
pub fn prompt_blocks(text: &str, attachments: &[String]) -> Vec<Value> {
    prompt_with_audio(text, attachments, false)
}

/// Only callers with a verified model capability may opt in. Keep ordinary attachment handling unchanged.
pub fn prompt_with_audio(text: &str, attachments: &[String], audio: bool) -> Vec<Value> {
    let mut remaining = 50usize << 20;
    let mut blocks = vec![json!({"type": "text", "text": text})];
    for path in attachments {
        let uri = format!("file://{path}");
        let name = Path::new(path).file_name().unwrap_or_default().to_string_lossy().into_owned();
        let block = match (image_mime(path), embedded(path)) {
            (Some(mime), Ok(bytes)) => json!({"type": "image", "mimeType": mime, "data": base64::engine::general_purpose::STANDARD.encode(bytes), "uri": uri}),
            (None, Ok(bytes)) if audio && bytes.len() <= remaining && name.to_ascii_lowercase().ends_with(".wav") && bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE") => {
                remaining -= bytes.len();
                json!({"type":"audio","mimeType":"audio/wav","data":base64::engine::general_purpose::STANDARD.encode(bytes),"uri":uri})
            }
            (None, Ok(bytes)) => match String::from_utf8(bytes) {
                Ok(text) => json!({"type": "resource", "resource": {"uri": uri, "text": text}}),
                Err(_) => json!({"type": "resource_link", "uri": uri, "name": name}),
            },
            (_, Err(_)) => json!({"type": "resource_link", "uri": uri, "name": name}),
        };
        blocks.push(block);
    }
    blocks
}

/// Keep attachment limits consistent even for photos a particular agent cannot render.
pub fn is_image(path: &str) -> bool {
    image_mime(path).is_some()
        || Path::new(path).extension().and_then(|ext| ext.to_str()).is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "avif" | "heic" | "heif" | "tif" | "tiff" | "bmp"))
}

/// Large local files stay in the blob store. An ACP resource link already identifies them by path.
fn embedded(path: &str) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let limit = if is_image(path) { 10 << 20 } else { 50 << 20 };
    let file = std::fs::File::open(path)?;
    if file.metadata()?.len() > limit {
        return Err(std::io::Error::other("File too large to embed"));
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(std::io::Error::other("File grew too large to embed"));
    }
    Ok(bytes)
}

pub fn image_mime(path: &str) -> Option<&'static str> {
    let extension = Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachments_become_image_resource_and_link_blocks() {
        let dir = std::env::temp_dir().join(format!("ade-blocks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let image = dir.join("a.png");
        let text = dir.join("notes.md");
        let binary = dir.join("blob.bin");
        std::fs::write(&image, [137, 80, 78, 71]).unwrap();
        std::fs::write(&text, "# notes").unwrap();
        std::fs::write(&binary, [0xff, 0xfe, 0x00]).unwrap();
        let paths: Vec<String> = [&image, &text, &binary].iter().map(|path| path.to_string_lossy().into_owned()).collect();
        let blocks = prompt_blocks("look", &paths);
        assert_eq!(blocks[0], json!({"type": "text", "text": "look"}));
        assert_eq!((blocks[1]["type"].as_str(), blocks[1]["data"].as_str()), (Some("image"), Some("iVBORw==")));
        assert_eq!(blocks[2]["resource"]["text"], "# notes");
        assert_eq!(blocks[3]["type"], "resource_link");
        let wav = dir.join("speech.wav");
        std::fs::write(&wav, b"RIFF\x04\0\0\0WAVE").unwrap();
        let recording = [wav.to_string_lossy().into_owned()];
        assert_ne!(prompt_blocks("read", &recording)[1]["type"], "audio");
        assert_eq!(prompt_with_audio("read", &recording, true)[1]["type"], "audio");
        std::fs::write(&wav, b"not a wav").unwrap();
        assert_ne!(prompt_with_audio("read", &recording, true)[1]["type"], "audio");
        let large = dir.join("archive.dat");
        std::fs::File::create(&large).unwrap().set_len((50 << 20) + 1).unwrap();
        assert_eq!(prompt_blocks("read", &[large.to_string_lossy().into_owned()])[1]["type"], "resource_link");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
