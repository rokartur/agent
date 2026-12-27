//! Files that go with an answer (`question-files.ts`, `question-uploads.tsx`): what fits, and the upload of one in chunks
//! to the agent that asked. They never go through the message's own upload or its saved draft.

use std::future::Future;

use ade_host::ipc::question_file::{Action, Kind};
use base64::Engine as _;
use serde_json::Value;

use super::attachments::{LIMITS, MediaKind, Sized, media_kind, mime_for};

const MIB: u64 = 1024 * 1024;
const CHUNK: usize = 256 * 1024;

pub const UNAVAILABLE: &str = "This agent cannot receive files with an answer. You can still answer without files.";
pub const INTERRUPTED: &str = "The upload did not finish. Check your connection and upload again.";
pub const UNSUPPORTED: &str = "Private answers accept only images and UTF-8 text.";
pub const LOST: &str = "Upload interrupted. Upload again.";
pub const NOT_REMOVED: &str = "The agent did not confirm removal. The file is excluded from your answer.";
const NOT_CONFIRMED: &str = "The agent did not confirm the upload. Try again.";
const REMOVED: &str = "The file was removed.";

/// What the agent takes with the answers of one form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    pub private: bool,
    pub most: u64,
}

pub fn policy(schema: &Value) -> Option<Policy> {
    let offer = &schema["_meta"]["agent"]["questionAttachments"];
    let private = offer["private"].as_bool()?;
    let most = offer["maxTotalBytes"].as_u64().filter(|most| *most > 0)?;
    Some(Policy { private, most: most.min(if private { 64 } else { 256 } * MIB) })
}

pub fn is_image(file: &Sized) -> bool {
    file.kind.to_ascii_lowercase().starts_with("image/") || media_kind(&file.name, "") == MediaKind::Image
}

/// Why `file` cannot join the `others` of the form.
pub fn problem(file: &Sized, others: &[Sized], policy: Policy) -> Option<String> {
    let name = file.name.trim();
    let odd = |letter: char| letter.is_control() || matches!(letter, '/' | ':' | '\\' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    if matches!(name, "" | "." | "..") || file.name.contains(odd) || file.name.len() > 255 {
        return Some("Choose a file with a valid name.".into());
    }
    if others.len() >= LIMITS.files {
        return Some(format!("You can attach up to {} files across all questions.", LIMITS.files));
    }
    let image = is_image(file);
    let total = |images: Option<bool>| -> u64 { file.size + others.iter().filter(|other| images.is_none_or(|images| is_image(other) == images)).map(|other| other.size).sum::<u64>() };
    if image && file.size > LIMITS.image {
        Some("Choose an image up to 10 MiB.".into())
    } else if file.size > LIMITS.other {
        Some("Choose a file up to 50 MiB.".into())
    } else if total(None) > policy.most {
        Some(format!("Attachments across all questions must fit within {} MiB.", policy.most as f64 / MIB as f64))
    } else if image && total(Some(true)) > LIMITS.images {
        Some("Images can total up to 80 MiB across all questions. Choose smaller images or remove some.".into())
    } else if policy.private && !image && total(Some(false)) > MIB {
        Some("Private answers accept images and up to 1 MiB of UTF-8 text across all questions.".into())
    } else {
        None
    }
}

/// Whether a file that is no picture may go with a private answer.
pub fn is_text(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_ok_and(|text| !text.contains('\0'))
}

/// Sends `bytes` in chunks, each after the one before was acknowledged, an empty file as one empty chunk. `accepted`
/// hears the ticket and the percent after each, and says whether the file is still wanted.
pub async fn upload<F: Future<Output = Result<Value, String>>>(
    file: &Sized,
    bytes: &[u8],
    mut send: impl FnMut(Action) -> F,
    mut accepted: impl FnMut(&str, u8) -> bool,
) -> Result<String, String> {
    let (mut offset, mut ticket) = (0, None::<String>);
    loop {
        let end = bytes.len().min(offset + CHUNK);
        let chunk = Action::Upload {
            name: file.name.clone(),
            kind: if is_image(file) { Kind::Image } else { Kind::File },
            mime_type: mime_for(&file.name, &file.kind),
            size: bytes.len(),
            offset,
            data: base64::engine::general_purpose::STANDARD.encode(&bytes[offset..end]),
            ticket: ticket.clone(),
        };
        let reply = send(chunk).await?;
        let given = reply["ticket"].as_str().filter(|given| !given.is_empty() && ticket.as_ref().is_none_or(|ticket| ticket == given)).ok_or(NOT_CONFIRMED)?;
        if reply["offset"].as_u64() != Some(end as u64) {
            return Err(NOT_CONFIRMED.into());
        }
        offset = end;
        let percent = if end == bytes.len() { 100 } else { (100 * end / bytes.len()) as u8 };
        let wanted = accepted(given, percent);
        ticket = Some(given.into());
        if offset == bytes.len() {
            return Ok(given.into());
        }
        if !wanted {
            return Err(REMOVED.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use serde_json::json;

    use super::*;

    fn file(name: &str, size: u64) -> Sized {
        Sized { name: name.into(), size, kind: String::new() }
    }

    fn block_on<T>(work: impl Future<Output = T>) -> T {
        ade_host::shell::task::block_on(work)
    }

    const OPEN: Policy = Policy { private: false, most: 256 * MIB };
    const PRIVATE: Policy = Policy { private: true, most: 64 * MIB };

    #[test]
    fn the_offer_is_read_and_bounded() {
        let offer = |private: Value, most: Value| json!({ "_meta": { "agent": { "questionAttachments": { "private": private, "maxTotalBytes": most } } } });
        assert_eq!(policy(&offer(json!(false), json!(1024 * MIB))), Some(OPEN));
        assert_eq!(policy(&offer(json!(true), json!(1024 * MIB))), Some(PRIVATE));
        assert_eq!(policy(&offer(json!(true), json!(5))), Some(Policy { private: true, most: 5 }));
        for schema in [offer(json!("no"), json!(5)), offer(json!(true), json!(0)), offer(json!(true), json!(1.5)), json!({})] {
            assert_eq!(policy(&schema), None);
        }
    }

    #[test]
    fn a_file_that_does_not_fit_says_why() {
        assert_eq!(problem(&file("a.txt", 1), &[], OPEN), None);
        for name in ["", " ", "..", "a/b", "a\\b", "a:b", "a\u{202e}b", "a\nb"] {
            assert_eq!(problem(&file(name, 1), &[], OPEN).unwrap(), "Choose a file with a valid name.");
        }
        assert!(problem(&file("a.txt", 1), &vec![file("b", 1); 100], OPEN).unwrap().contains("up to 100 files"));
        assert_eq!(problem(&file("a.png", 11 * MIB), &[], OPEN).unwrap(), "Choose an image up to 10 MiB.");
        assert_eq!(problem(&file("a.zip", 51 * MIB), &[], OPEN).unwrap(), "Choose a file up to 50 MiB.");
        assert_eq!(problem(&file("a.zip", 40 * MIB), &vec![file("b.zip", 50 * MIB); 5], OPEN).unwrap(), "Attachments across all questions must fit within 256 MiB.");
        assert!(problem(&file("a.png", 9 * MIB), &vec![file("b.png", 9 * MIB); 8], OPEN).unwrap().starts_with("Images can total"));
        assert!(problem(&file("a.txt", MIB), &[file("b.txt", 1)], PRIVATE).unwrap().starts_with("Private answers"));
        assert_eq!(problem(&file("a.png", MIB), &[file("b.txt", MIB)], PRIVATE), None);
    }

    #[test]
    fn chunks_follow_one_another_until_the_last_is_acknowledged() {
        let bytes = vec![7; CHUNK + 10];
        let sent = RefCell::new(Vec::new());
        let progress = RefCell::new(Vec::new());
        let send = |action: Action| {
            let Action::Upload { offset, size, ticket, data, .. } = action else { panic!("an upload") };
            let length = base64::engine::general_purpose::STANDARD.decode(data).unwrap().len();
            sent.borrow_mut().push((offset, size, ticket));
            async move { Ok(json!({ "ticket": "t", "offset": offset + length })) }
        };
        let done = block_on(upload(&file("a.bin", bytes.len() as u64), &bytes, send, |ticket, percent| {
            progress.borrow_mut().push((ticket.to_string(), percent));
            true
        }));
        assert_eq!(done.as_deref(), Ok("t"));
        assert_eq!(*sent.borrow(), [(0, CHUNK + 10, None), (CHUNK, CHUNK + 10, Some("t".into()))]);
        assert_eq!(*progress.borrow(), [("t".to_string(), 99), ("t".to_string(), 100)]);
    }

    #[test]
    fn a_wrong_acknowledgement_or_a_removal_ends_it() {
        let wrong = |_| async { Ok(json!({ "ticket": "t", "offset": 1 })) };
        assert_eq!(block_on(upload(&file("a", 0), &[], wrong, |_, _| true)), Err(NOT_CONFIRMED.into()));
        let empty = |_| async { Ok(json!({ "ticket": "t", "offset": 0 })) };
        assert_eq!(block_on(upload(&file("a", 0), &[], empty, |_, _| true)).as_deref(), Ok("t"));
        let first = |_| async { Ok(json!({ "ticket": "t", "offset": CHUNK })) };
        assert_eq!(block_on(upload(&file("a", 0), &vec![0; 2 * CHUNK], first, |_, _| false)), Err(REMOVED.into()));
    }

    #[test]
    fn private_text_is_utf_8_without_nul() {
        assert!(is_text("żółw".as_bytes()));
        assert!(!is_text(&[0xff]) && !is_text(b"a\0b"));
    }
}
