//! A prompt as ACP content blocks.

use std::path::Path;

use base64::Engine as _;
use serde_json::{Value, json};

/// The prompt as ACP content blocks: the text, then each attachment as an image, an embedded text file, or a link.
pub fn prompt_blocks(text: &str, attachments: &[String]) -> Vec<Value> {
    let mut blocks = vec![json!({"type": "text", "text": text})];
    for path in attachments {
        let uri = format!("file://{path}");
        let name = Path::new(path).file_name().unwrap_or_default().to_string_lossy().into_owned();
        let block = match (image_mime(path), std::fs::read(path)) {
            (Some(mime), Ok(bytes)) => json!({"type": "image", "mimeType": mime, "data": base64::engine::general_purpose::STANDARD.encode(bytes), "uri": uri}),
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
    }
}
