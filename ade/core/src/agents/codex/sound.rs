//! What OpenAI Sound made with `$sound`: the WAV behind a signed address becomes a file among the store's
//! attachments. The address is a secret: it reaches neither the event, the log nor a command line.

use std::fs::File;
use std::io::{Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde_json::{Value, json};

use super::{State, tool_update};
use crate::event::Event;

const NOT_SAVED: &str = "Agent could not save the generated audio.";
const MAX_BYTES: u64 = 116_000_000;
const SECONDS: &str = "60";
/// The host of a signed address, the only one a download may come from.
const SIGNED: &str = ".oaiusercontent.com/";

pub(super) fn made(item: &Value) -> bool {
    item["type"] == "mcpToolCall" && item["server"] == "codex_apps" && matches!(item["tool"].as_str(), Some("sound.generate_audio" | "sound.extend_audio" | "sound.get_audio_result"))
}

/// `item` without its signed addresses: a result keeps its text blocks only.
pub(super) fn plain(item: &Value) -> Value {
    let mut item = item.clone();
    if let Some(result) = item.get_mut("result").filter(|result| !result.is_null()) {
        let text: Vec<Value> = result["content"].as_array().into_iter().flatten().filter(|block| block["type"] == "text").map(|block| json!({"type": "text", "text": block["text"]})).collect();
        *result = json!({"content": text});
    }
    unsign(&mut item);
    item
}

fn unsign(value: &mut Value) {
    match value {
        Value::String(text) if text.contains(SIGNED) => *text = text.split_inclusive(char::is_whitespace).filter(|word| !word.contains(SIGNED)).collect(),
        Value::Array(items) => items.iter_mut().for_each(unsign),
        Value::Object(fields) => fields.values_mut().for_each(unsign),
        _ => {}
    }
}

/// What a finished call of Sound shows now. Without one the audio is still on its way and the update follows it.
pub(super) fn completed(state: &State, item: &Value) -> Option<Event> {
    let mut shown = plain(item);
    if item["status"] != "completed" {
        return tool_update(&shown);
    }
    let blocks = || item["result"]["content"].as_array().into_iter().flatten();
    if !item["error"].is_null() || item["result"]["structuredContent"]["isError"] == true || blocks().any(|block| block["isError"] == true) {
        shown["status"] = json!("failed");
        return tool_update(&shown);
    }
    let sounds: Vec<&Value> = blocks().filter(|block| block["type"] == "resource_link" && block["mimeType"] == "audio/wav").collect();
    if sounds.is_empty() {
        return tool_update(&shown);
    }
    let (Some(clip), Some(blobs)) = (sounds.into_iter().find_map(Clip::read), state.attachments.clone()) else { return failed(shown) };
    let events = state.events.clone();
    let (saving, saved) = async_channel::bounded::<()>(1);
    state.sounds.lock().unwrap().push(saved);
    std::thread::spawn(move || {
        let event = match clip.save(&blobs, "=https") {
            Some(path) => attached(&shown, &clip, &path),
            None => failed(shown),
        };
        if let Some(event) = event {
            let _ = events.send_blocking(event);
        }
        drop(saving);
    });
    None
}

fn failed(mut shown: Value) -> Option<Event> {
    shown["status"] = json!("failed");
    shown["error"] = json!({"message": NOT_SAVED});
    shown["result"] = Value::Null;
    tool_update(&shown)
}

fn attached(shown: &Value, clip: &Clip, path: &Path) -> Option<Event> {
    let mut event = tool_update(shown)?;
    if let Event::ToolUpdate { content, .. } = &mut event {
        content.get_or_insert_default().push(json!({"type": "attachment", "path": path, "name": clip.name, "mimeType": "audio/wav", "size": clip.size}));
    }
    Some(event)
}

struct Clip {
    name: String,
    size: u64,
    address: String,
}

impl Clip {
    fn read(block: &Value) -> Option<Clip> {
        let name = block["name"].as_str().filter(|name| named(name))?;
        let size = block["size"].as_u64().filter(|size| (45..=MAX_BYTES).contains(size))?;
        let address = block["_meta"]["openai/downloadUrl"].as_str().filter(|address| signed(address))?;
        block["uri"].as_str().filter(|uri| uri.starts_with("sediment://"))?;
        Some(Clip { name: name.into(), size, address: address.into() })
    }

    /// Downloads to a folder of its own in `blobs`. A file that is not the promised WAV is removed.
    fn save(&self, blobs: &Path, scheme: &str) -> Option<PathBuf> {
        std::fs::create_dir_all(blobs).ok()?;
        let folder = tempfile::Builder::new().prefix("sound-").tempdir_in(blobs).ok()?;
        let path = folder.path().join(&self.name);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&path).ok()?;
        self.download(&mut file, scheme)?;
        file.sync_all().ok()?;
        drop(file);
        if !is_wav(&path, self.size) {
            return None;
        }
        let _ = folder.keep();
        Some(path)
    }

    /// The system's `curl`, which follows no redirect here. It reads the address on stdin: other programs see arguments.
    fn download(&self, file: &mut File, scheme: &str) -> Option<()> {
        let arguments = ["-q", "-sS", "-g", "--max-redirs", "0", "--proto", scheme, "--max-time", SECONDS, "-o", "-", "-w", "\n%{http_code}", "--config", "-"];
        let mut child = crate::agents::command("curl").args(arguments).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        let asked = child.stdin.take()?.write_all(format!("url = \"{}\"\n", self.address).as_bytes());
        let mut answer = child.stdout.take()?;
        let size = std::io::copy(&mut answer.by_ref().take(self.size), file);
        // After exactly the promised bytes comes the line `-w` wrote, the status.
        let mut rest = Vec::new();
        let read = answer.take(16).read_to_end(&mut rest);
        let _ = child.kill();
        let _ = child.wait();
        (asked.is_ok() && read.is_ok() && size.is_ok_and(|size| size == self.size) && rest == b"\n200").then_some(())
    }
}

/// `music-12.5s-abcdef123456.wav`: the name also becomes a file's.
fn named(name: &str) -> bool {
    let Some((length, id)) = name.strip_prefix("music-").or_else(|| name.strip_prefix("sound-")).and_then(|rest| rest.strip_suffix(".wav")).and_then(|rest| rest.split_once("s-")) else {
        return false;
    };
    let digits = |text: &str, most: usize| (1..=most).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit());
    let (whole, part) = length.split_once('.').unwrap_or((length, "0"));
    digits(whole, 3) && digits(part, 2) && id.len() == 12 && id.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn signed(address: &str) -> bool {
    let host = address.strip_prefix("https://sdmnt").and_then(|rest| rest.split_once(SIGNED)).map(|(host, _)| host);
    host.is_some_and(|host| !host.is_empty() && host.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()))
        && address.bytes().all(|byte| byte.is_ascii_graphic() && !matches!(byte, b'"' | b'\\'))
}

fn is_wav(path: &Path, size: u64) -> bool {
    let mut head = [0; 12];
    if File::open(path).and_then(|mut file| file.read_exact(&mut head)).is_err() || &head[..4] != b"RIFF" || &head[8..] != b"WAVE" {
        return false;
    }
    // A streaming encoder can leave the length unknown.
    let length = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
    length == u32::MAX || u64::from(length) + 8 <= size
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    const SECRET: &str = "https://sdmnttest.oaiusercontent.com/wav?sig=private";

    fn wav() -> Vec<u8> {
        [b"RIFF".as_slice(), &38u32.to_le_bytes(), b"WAVEfmt ", &[0; 30]].concat()
    }

    fn item() -> Value {
        json!({"id": "sound-call", "type": "mcpToolCall", "server": "codex_apps", "tool": "sound.get_audio_result", "status": "completed", "arguments": {"source": SECRET}, "result": {"content": [
            {"type": "resource_link", "uri": "sediment://test-dat", "name": "music-1s-abcdef123456.dat", "mimeType": "application/octet-stream", "size": 13985, "_meta": {"openai/downloadUrl": SECRET}},
            {"type": "resource_link", "uri": "sediment://test-wav", "name": "music-1s-abcdef123456.wav", "mimeType": "audio/wav", "size": 46, "_meta": {"openai/downloadUrl": SECRET}},
            {"type": "text", "text": format!("Completed {SECRET} now")},
        ]}})
    }

    /// Answers one request with `head` and `body`.
    fn serve(head: &str, body: Vec<u8>) -> Clip {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/wav", listener.local_addr().unwrap());
        let head = format!("HTTP/1.1 {head}\r\nConnection: close\r\n\r\n");
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 2048]);
            let _ = stream.write_all(&[head.as_bytes(), &body].concat());
        });
        Clip { name: "sound-1.25s-abcdef123456.wav".into(), size: 46, address }
    }

    #[test]
    fn a_download_is_kept_only_when_it_is_the_promised_wav() {
        let blobs = tempfile::tempdir().unwrap();
        let path = serve("200 OK", wav()).save(blobs.path(), "=http").unwrap();
        assert!(path.starts_with(blobs.path()) && std::fs::read(&path).unwrap() == wav());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
        let other = || [b"RIFX".as_slice(), &wav()[4..]].concat();
        for (why, clip) in [
            ("a redirect", serve("302 Found\r\nLocation: https://example.com/", wav())),
            ("an error", serve("403 Forbidden", wav())),
            ("too short", serve("200 OK", wav()[..40].to_vec())),
            ("too long", serve("200 OK", [wav(), vec![0; 4096]].concat())),
            ("no WAV", serve("200 OK", other())),
            ("another scheme", serve("200 OK", wav())),
        ] {
            let scheme = if why == "another scheme" { "=https" } else { "=http" };
            assert_eq!(clip.save(blobs.path(), scheme), None, "{why}");
        }
        assert_eq!(std::fs::read_dir(blobs.path()).unwrap().count(), 0, "nothing of a refused download stays");
    }

    #[test]
    fn only_a_signed_wav_of_openai_is_downloaded() {
        let clip = |change: &dyn Fn(&mut Value)| {
            let mut block = item()["result"]["content"][1].clone();
            change(&mut block);
            Clip::read(&block).is_some()
        };
        assert!(clip(&|_| {}));
        for address in [
            "http://sdmnttest.oaiusercontent.com/a",
            "https://sdmnt.oaiusercontent.com/a",
            "https://sdmnta.example.com/.oaiusercontent.com/",
            "https://sdmnta@example.com/",
            "https://sdmnta.oaiusercontent.com/\"\noutput = \"/tmp/x",
        ] {
            assert!(!clip(&|block| block["_meta"]["openai/downloadUrl"] = json!(address)), "{address}");
        }
        for name in ["../music-1s-abcdef123456.wav", "music-1s-abcdef12345.wav", "music-1234s-abcdef123456.wav", "voice-1s-abcdef123456.wav"] {
            assert!(!clip(&|block| block["name"] = json!(name)), "{name}");
        }
        for size in [44, MAX_BYTES + 1] {
            assert!(!clip(&|block| block["size"] = json!(size)), "{size}");
        }
        assert!(!clip(&|block| block["uri"] = json!("file:///etc/passwd")));
    }

    #[test]
    fn the_signed_address_is_in_no_event() {
        let (events, sent) = async_channel::unbounded();
        let (mut state, _ended) = State::new(events);
        let item = item();
        assert!(!plain(&item).to_string().contains("sig=private"));
        // Nowhere to save it, as in a private thread: the call fails with its reason and says no address.
        let Some(Event::ToolUpdate { status, output, .. }) = completed(&state, &item) else { panic!("no update") };
        assert_eq!((status.as_deref(), output.unwrap()["message"].as_str()), (Some("failed"), Some(NOT_SAVED)));
        let blobs = tempfile::tempdir().unwrap();
        state.attachments = Some(blobs.path().into());
        let mut unsigned = item.clone();
        unsigned["result"]["content"][1]["_meta"] = Value::Null;
        assert!(matches!(completed(&state, &unsigned), Some(Event::ToolUpdate { status: Some(status), .. }) if status == "failed"));
        assert!(sent.is_empty());
        let clip = Clip::read(&item["result"]["content"][1]).unwrap();
        let event = attached(&plain(&item), &clip, &blobs.path().join("sound-1/music-1s-abcdef123456.wav")).unwrap();
        assert!(!serde_json::to_string(&event).unwrap().contains("sig=private"));
        let Event::ToolUpdate { content: Some(content), .. } = event else { panic!("no content") };
        assert_eq!((content[0]["content"]["text"].as_str(), content[1]["name"].as_str()), (Some("Completed now"), Some("music-1s-abcdef123456.wav")));
    }
}
