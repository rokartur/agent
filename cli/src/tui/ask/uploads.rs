//! Window attachments are scoped to one pending form and connection. The
//! terminal's own drafts and pasted images stay untouched until a winner.
use std::collections::HashSet;
use std::path::Path;

use serde_json::{Value, json};

use super::{Answer, AskPanel};
use crate::agent::answer_files::{Storage, Target};
use crate::image;

const CHUNK: usize = 256 << 10;
const MAX_FILES: usize = 100;
const MAX_TEXT: usize = 1 << 20;
const MAX_IMAGE: usize = 10 << 20;
const MAX_IMAGES: usize = 80 << 20;
const MAX_FILE: usize = 50 << 20;
const BAD_FILE: &str = "The attachment is incomplete or changed. Remove it and attach it again.";
const BAD_NAME: &str = "Rename the file and attach it again. Choose a filename without a path or credentials.";
const BAD_IMAGE: &str = "Attach a valid PNG, JPEG, GIF or WebP image with its correct type.";
const BAD_ANSWER: &str = "Review the answer and its files on each question, then submit it again.";
const EXPIRED: &str = "This upload is no longer available on this connection. Attach the file again.";
const PRIVATE: &str = "Private sessions accept images and up to 1 MiB of UTF-8 text across all answers. Remove the file or choose a smaller text file.";
const PRIVATE_IMAGE: &str = "Private sessions accept images up to 3.75 MiB and 3000 px a side. Attach a smaller image.";
const INLINE_IMAGE: usize = (5 << 20) / 4 * 3;
const NO_MEMORY: &str = "Not enough memory to attach this file. Remove a file and try again.";

pub(super) struct Uploads {
    target: Target,
    files: Vec<Upload>,
}

#[derive(PartialEq)]
struct Info {
    name: String,
    mime: String,
    image: bool,
    size: usize,
}

struct Upload {
    owner: u64,
    ticket: String,
    info: Info,
    storage: Storage,
    digest: ring::digest::Context,
    next: usize,
    // A repeated fragment after a lost acknowledgement must not append twice.
    last: Option<(u64, usize, String)>,
}

fn fields(value: &Value, keys: &[&str]) -> bool {
    value.as_object().is_some_and(|map| map.keys().all(|key| keys.contains(&key.as_str())))
}

fn number(value: &Value) -> Result<usize, String> {
    value.as_u64().and_then(|n| usize::try_from(n).ok()).ok_or_else(|| BAD_FILE.into())
}

impl Info {
    fn parse(control: &Value) -> Result<Self, String> {
        let name = control["name"].as_str().ok_or(BAD_NAME)?;
        if name.len() > 255
            || name.trim().is_empty()
            || matches!(name, "." | "..")
            || name.chars().any(|c| c.is_control() || matches!(c,'/'|'\\'|':'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
            || crate::move_thread::excluded(name)
            || crate::tui::transfer_secret(name)
        {
            return Err(BAD_NAME.into());
        }
        let mime = control["mimeType"].as_str().filter(|s| s.len() <= 127 && s.bytes().all(|b| b.is_ascii_graphic())).ok_or(BAD_FILE)?;
        let mime = mime.to_ascii_lowercase();
        let image = match control["kind"].as_str() {
            Some("file") => mime.starts_with("image/") || image::media_type(Path::new(name)).is_some(),
            Some("image") => true,
            _ => return Err(BAD_FILE.into()),
        };
        let size = number(&control["size"])?;
        if size > MAX_FILE || image && size > MAX_IMAGE {
            return Err("Attach an image up to 10 MiB or a file up to 50 MiB.".into());
        }
        Ok(Self { name: name.into(), mime, image, size })
    }
}

impl Upload {
    fn append(&mut self, offset: usize, bytes: &[u8], id: u64, hash: String) -> Result<Value, String> {
        if self.last.as_ref().is_some_and(|(previous, at, digest)| *at == offset && digest == &hash && (offset != 0 || *previous == id)) {
            return Ok(self.ack());
        }
        if offset != self.next || self.last.is_some() && self.next == self.info.size {
            return Err(BAD_FILE.into());
        }
        self.storage.append(offset, bytes)?;
        let next = offset + bytes.len();
        if next == self.info.size {
            if self.info.image {
                let bytes = self.storage.read(next)?;
                let mime = image::sniffed_media_type(&bytes).ok_or(BAD_IMAGE)?;
                if (!matches!(self.info.mime.as_str(), "" | "application/octet-stream") && self.info.mime != mime) || !image::dimensions(&bytes).is_some_and(|(w, h)| w > 0 && h > 0) {
                    return Err(BAD_IMAGE.into());
                }
            } else if let Storage::Memory(data) = &self.storage
                && (data.contains(&0) || std::str::from_utf8(data).is_err())
            {
                return Err(PRIVATE.into());
            }
        }
        self.digest.update(bytes);
        self.next = next;
        self.last = Some((id, offset, hash));
        Ok(self.ack())
    }

    fn ack(&self) -> Value {
        json!({"ticket":self.ticket,"offset":self.next})
    }

    fn describe(&mut self, question: usize, blocks: &mut Vec<Value>, available: &mut usize) -> Result<(), String> {
        // The provider refuses a larger one, and the history would send it again with every request.
        if self.info.image && self.info.size > INLINE_IMAGE && matches!(self.storage, Storage::Memory(_)) {
            return Err(PRIVATE_IMAGE.into());
        }
        blocks.push(self.storage.description(question, self.info.image)?);
        if !self.info.image {
            return Ok(());
        }
        // A saved image always has a path, even if a large set of pictures
        // would exceed the provider's inline payload. Private images never go
        // through a resizer that stages input in a temporary directory.
        let saved = matches!(self.storage, Storage::File { .. });
        if saved && (self.info.size > INLINE_IMAGE || self.info.size > *available) {
            return Ok(());
        }
        let bytes = self.storage.read(self.info.size)?;
        if image::dimensions(&bytes).is_some_and(|(w, h)| w.max(h) > image::MAX_IMAGE_SIDE) {
            // Every later request sends the image again, and once it holds many images the provider refuses this one.
            return if saved { Ok(()) } else { Err(PRIVATE_IMAGE.into()) };
        }
        let mut data = String::new();
        data.try_reserve_exact(bytes.len().div_ceil(3) * 4).map_err(|_| NO_MEMORY)?;
        image::append_base64(&mut data, &bytes);
        *available = available.saturating_sub(self.info.size);
        let mime = image::sniffed_media_type(&bytes).ok_or(BAD_IMAGE)?;
        let mut block = json!({"type":"image","source":{"type":"base64","media_type":mime}});
        block["source"]["data"] = Value::String(data);
        blocks.push(block);
        Ok(())
    }
}

impl Uploads {
    fn upload(&mut self, owner: u64, control: &Value) -> Result<Value, String> {
        if !fields(control, &["id", "method", "request", "name", "kind", "mimeType", "size", "offset", "data", "ticket"]) {
            return Err(BAD_FILE.into());
        }
        let id = control["id"].as_u64().ok_or(BAD_FILE)?;
        let info = Info::parse(control)?;
        let offset = number(&control["offset"])?;
        let raw = control["data"].as_str().filter(|s| s.len() <= CHUNK.div_ceil(3) * 4).ok_or(BAD_FILE)?;
        let bytes = image::unbase64(raw).filter(|bytes| bytes.len() <= CHUNK && (info.size == 0 || !bytes.is_empty()) && image::base64(bytes) == raw).ok_or(BAD_FILE)?;
        if offset > info.size || bytes.len() > info.size - offset {
            return Err(BAD_FILE.into());
        }
        let hash = crate::process::hash(raw);
        if let Some(ticket) = control.get("ticket") {
            let item = self.files.iter_mut().find(|f| f.owner == owner && ticket == &f.ticket).ok_or(EXPIRED)?;
            if offset == 0 || item.info != info {
                return Err(BAD_FILE.into());
            }
            return item.append(offset, &bytes, id, hash);
        }
        if offset != 0 {
            return Err(BAD_FILE.into());
        }
        if let Some(item) = self.files.iter().find(|f| f.owner == owner && f.info == info && f.last.as_ref().is_some_and(|(prev, at, digest)| *prev == id && *at == 0 && digest == &hash)) {
            return Ok(item.ack());
        }
        if self.files.len() >= MAX_FILES {
            return Err("Attach at most 100 files across all questions.".into());
        }
        let declared = self.files.iter().map(|f| f.info.size).sum::<usize>();
        if declared + info.size > self.target.limit() {
            return Err(format!("Attachments for this question set exceed {} MiB. Remove a file before trying again.", self.target.limit() >> 20));
        }
        if info.image && info.size + self.files.iter().filter(|f| f.info.image).map(|f| f.info.size).sum::<usize>() > MAX_IMAGES {
            return Err("Images can total up to 80 MiB per question response. Use smaller images or send fewer at once.".into());
        }
        if self.target.journal.is_none() && !info.image && info.size + self.files.iter().filter(|f| !f.info.image).map(|f| f.info.size).sum::<usize>() > MAX_TEXT {
            return Err(PRIVATE.into());
        }
        self.files.try_reserve(1).map_err(|_| NO_MEMORY)?;
        let storage = self.target.open(&info.name)?;
        let digest = ring::digest::Context::new(&ring::digest::SHA256);
        let mut file = Upload { owner, ticket: crate::api::oauth::random_hex(16), info, storage, digest, next: 0, last: None };
        let reply = file.append(0, &bytes, id, hash)?;
        self.files.push(file);
        Ok(reply)
    }

    fn remove(&mut self, owner: u64, control: &Value) -> Result<Value, String> {
        if !fields(control, &["id", "method", "request", "ticket"]) {
            return Err(BAD_FILE.into());
        }
        let index = self.files.iter().position(|f| f.owner == owner && control["ticket"] == f.ticket).ok_or(EXPIRED)?;
        self.files.swap_remove(index);
        Ok(json!({"removed":true}))
    }

    fn selected(&self, owner: u64, control: &Value, count: usize) -> Result<Vec<(usize, usize)>, String> {
        if !fields(control, &["id", "method", "request", "result", "attachments"])
            || !fields(&control["result"], &["action", "content"])
            || control["result"]["action"] != "accept"
            || !control["result"]["content"].is_object()
        {
            return Err(BAD_ANSWER.into());
        }
        let mut used = HashSet::new();
        let attachments = control["attachments"].as_array().filter(|list| (1..=MAX_FILES).contains(&list.len())).ok_or(BAD_ANSWER)?;
        let mut selected = Vec::new();
        for attachment in attachments {
            let question = number(&attachment["question"])?;
            if !fields(attachment, &["question", "ticket"]) || question >= count {
                return Err(BAD_ANSWER.into());
            }
            let at = self.files.iter().position(|f| f.owner == owner && attachment["ticket"] == f.ticket).ok_or(EXPIRED)?;
            if !used.insert(at) || self.files[at].next != self.files[at].info.size {
                return Err(BAD_ANSWER.into());
            }
            selected.push((question, at));
        }
        Ok(selected)
    }
}

impl AskPanel {
    pub(in crate::tui) fn accept_files(&mut self, target: Target) {
        self.uploads = Some(Box::new(Uploads { target, files: Vec::new() }));
    }

    pub(in crate::tui) fn disconnect(&mut self, client: u64) {
        if let Some(uploads) = &mut self.uploads {
            uploads.files.retain(|file| file.owner != client);
        }
    }

    pub(in crate::tui) fn files(&mut self, client: u64, control: &Value) -> Result<Value, String> {
        let uploads = self.uploads.as_mut().ok_or("This form does not accept files.")?;
        match control["method"].as_str() {
            Some("question_upload") => return uploads.upload(client, control),
            Some("question_remove") => return uploads.remove(client, control),
            Some("question_answer") => {}
            _ => return Err(BAD_ANSWER.into()),
        }
        let selected = uploads.selected(client, control, self.questions.len())?;
        for (key, value) in control["result"]["content"].as_object().ok_or(BAD_ANSWER)? {
            let valid = self.questions.iter().enumerate().any(|(index, question)| {
                if key == &format!("q{index}_typed") {
                    return value.is_string();
                }
                if key != &format!("q{index}") {
                    return false;
                }
                let choice = |entry: &Value| question.options.iter().any(|item| entry == &item.label);
                if question.multi { value.as_array().is_some_and(|items| items.len() <= question.options.len() && items.iter().all(choice)) } else { choice(value) }
            });
            if !valid {
                return Err(BAD_ANSWER.into());
            }
        }
        let mut answers = crate::acp::form_answers(&self.questions, &control["result"]["content"]);
        let mut blocks = Vec::new();
        blocks.try_reserve_exact(selected.len() * 2).map_err(|_| NO_MEMORY)?;
        let mut published = Vec::new();
        published.try_reserve_exact(selected.len()).map_err(|_| NO_MEMORY)?;
        let mut available = 8 << 20;
        for (question, index) in selected {
            let file = &mut uploads.files[index];
            published.push(file.storage.publish(file.info.size, file.digest.clone().finish())?);
            file.describe(question, &mut blocks, &mut available)?;
            let label = format!("[{}: {}]", if file.info.image { "Image" } else { "File" }, file.info.name);
            let answer = answers[question].get_or_insert_with(|| Answer::Typed(String::new()));
            let text = match answer {
                Answer::Picked(i) => {
                    let value = &self.questions[question].options[*i].label;
                    *answer = Answer::Typed(format!("{value} {label}"));
                    continue;
                }
                Answer::Typed(text) | Answer::Multi { typed: text, .. } => text,
            };
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&label);
        }
        self.reply.send((answers, blocks)).map_err(|_| "The agent is no longer waiting for an answer.")?;
        for file in published {
            file.commit();
        }
        Ok(json!({"answered":true}))
    }
}
