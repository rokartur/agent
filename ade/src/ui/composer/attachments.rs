//! The files of a message: what they are, how many and how large they may be, and the way they reach a composer from
//! outside it (`media.ts`, `composer-uploads.ts`, `composer-attachments.ts`, `composer-attachment-mentions.ts`).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{App, AppContext as _, Entity, EventEmitter, Global, SharedString};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};

use super::tokens::{MentionKind, mention_ranges};

const MIB: u64 = 1024 * 1024;

pub struct Limits {
    pub files: usize,
    pub image: u64,
    pub images: u64,
    pub other: u64,
    /// Any other file of a session on this computer, which streams it instead of holding it.
    pub other_local: u64,
}

pub const LIMITS: Limits = Limits { files: 100, image: 10 * MIB, images: 80 * MIB, other: 50 * MIB, other_local: 2048 * MIB };

/// The part of a file the limits need, as a stashed draft stores it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sized {
    pub name: String,
    pub size: u64,
    #[serde(rename = "type")]
    pub kind: String,
}

/// Where the bytes of a file are, for its upload, a retry and a draft taken out in another session.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Disk(PathBuf),
    Bytes(Arc<[u8]>),
    /// A file of the stored draft: the host has it, under this session.
    Draft(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Upload {
    /// How much of a large file is with the host, in percent; None for one that goes in one piece.
    Running(Option<u8>),
    /// What `send_prompt` and the stored draft name it by: a path of the store, or a handle of a private session.
    Done(String),
    Failed(SharedString),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    pub id: u64,
    pub sized: Sized,
    pub source: Source,
    pub upload: Upload,
}

impl Source {
    /// The file's bytes; a call for a background thread.
    pub fn read(&self) -> std::io::Result<Arc<[u8]>> {
        match self {
            Source::Disk(path) => std::fs::read(path).map(Arc::from),
            Source::Draft(path) => std::fs::read(path).map(Arc::from),
            Source::Bytes(bytes) => Ok(bytes.clone()),
        }
    }
}

impl Attachment {
    pub fn path(&self) -> Option<&str> {
        match &self.upload {
            Upload::Done(path) => Some(path),
            _ => None,
        }
    }

    pub fn is_image(&self) -> bool {
        media_kind(&self.sized.name, &self.sized.kind) == MediaKind::Image
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Audio,
    Video,
    Text,
    File,
}

/// The extension in lower case, without the dot; empty for none and for a dot file.
pub fn extension(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or_default();
    base.rfind('.').filter(|dot| *dot > 0).map_or(String::new(), |dot| base[dot + 1..].to_lowercase())
}

/// The given type unless it says nothing, then the one the extension names.
pub fn mime_for(name: &str, kind: &str) -> String {
    if !kind.is_empty() && kind != "application/octet-stream" {
        return kind.into();
    }
    match extension(name).as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "heic" => "image/heic",
        "heif" => "image/heif",
        "tif" | "tiff" => "image/tiff",
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "flac" => "audio/flac",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "md" => "text/markdown",
        "txt" | "log" => "text/plain",
        "json" => "application/json",
        "csv" => "text/csv",
        _ => "application/octet-stream",
    }
    .into()
}

pub fn media_kind(name: &str, kind: &str) -> MediaKind {
    let mime = mime_for(name, kind);
    match mime.split('/').next() {
        Some("image") => MediaKind::Image,
        Some("audio") => MediaKind::Audio,
        Some("video") => MediaKind::Video,
        Some("text") => MediaKind::Text,
        _ if mime == "application/json" => MediaKind::Text,
        _ => MediaKind::File,
    }
}

pub fn format_size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..MIB => format!("{:.1} KB", bytes as f64 / 1024.),
        _ => format!("{:.1} MB", bytes as f64 / MIB as f64),
    }
}

/// Why `file` cannot join `others` in one message. `large` is a session on this computer.
pub fn check(file: &Sized, others: &[Sized], large: bool) -> Option<String> {
    let Sized { name, size, kind } = file;
    if others.len() >= LIMITS.files {
        return Some(format!("Only {} files fit in one message. {name} was left out.", LIMITS.files));
    }
    let is_image = |file: &Sized| media_kind(&file.name, &file.kind) == MediaKind::Image;
    if media_kind(name, kind) != MediaKind::Image {
        let limit = if large { LIMITS.other_local } else { LIMITS.other };
        return (*size > limit).then(|| format!("{name} is {}. Files can be up to {}.", format_size(*size), if large { "2 GB" } else { "50 MB" }));
    }
    if *size > LIMITS.image {
        return Some(format!("{name} is {}. Images can be up to 10 MB.", format_size(*size)));
    }
    let images: u64 = others.iter().filter(|other| is_image(other)).map(|other| other.size).sum();
    (images + size > LIMITS.images).then(|| format!("{name} would take the images in this message over 80 MB."))
}

/// `name`, or `name-2`, `name-3`… before the extension when it is taken.
pub fn unique_name(name: &str, taken: &[&str]) -> String {
    if !taken.contains(&name) {
        return name.into();
    }
    let extension = extension(name);
    let (base, tail) = if extension.is_empty() { (name, "") } else { name.split_at(name.len() - extension.len() - 1) };
    (2..).map(|nth| format!("{base}-{nth}{tail}")).find(|candidate| !taken.contains(&candidate.as_str())).expect("a number is free")
}

// What `encodeURIComponent` leaves alone, but the characters that would end a mention or a sentence.
const NAME: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'~');
/// Those characters as the stored drafts have them, in lower case.
const LOWER: [(&str, &str); 2] = [("%2E", "%2e"), ("%2A", "%2a")];

/// Keeps uploaded files apart from project mentions, even if they have the same name.
pub fn attachment_mention(name: &str) -> String {
    let name = utf8_percent_encode(name, NAME).to_string();
    format!("attachment:{}", LOWER.iter().fold(name, |name, (upper, lower)| name.replace(upper, lower)))
}

/// The files a prompt can name. A repeated name is ambiguous: an upload is never removed on a guess.
pub fn mentionable(files: &[Attachment]) -> impl Iterator<Item = &Attachment> {
    files.iter().filter(|file| !file.is_image() && files.iter().filter(|other| other.sized.name == file.sized.name).count() == 1)
}

/// The files the text names by an `@attachment:` mention.
pub fn linked(text: &str, files: &[Attachment]) -> Vec<u64> {
    if files.is_empty() || !text.contains("@attachment:") {
        return Vec::new();
    }
    let named: Vec<String> = mention_ranges(text, None).into_iter().filter(|mention| mention.kind == MentionKind::File).map(|mention| mention.value).collect();
    mentionable(files).filter(|file| named.contains(&attachment_mention(&file.sized.name))).map(|file| file.id).collect()
}

/// Files for the composer of a session: a capture, the review, the files tab. They wait for one that is not shown yet.
#[derive(Default)]
struct Inbox {
    waiting: BTreeMap<String, Vec<(Sized, Source)>>,
}

pub struct Inboxes(Inbox);

/// Files came for this session.
pub struct Arrived(pub String);

impl EventEmitter<Arrived> for Inboxes {}

struct Shared(Entity<Inboxes>);

impl Global for Shared {}

/// Where files for the composers arrive; a composer takes its own with `take`.
pub fn inbox(cx: &mut App) -> Entity<Inboxes> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    let inbox = cx.new(|_| Inboxes(Inbox::default()));
    cx.set_global(Shared(inbox.clone()));
    inbox
}

/// Adds `files` to the draft of session `id`, now or when its composer shows.
pub fn attach_to_composer(id: &str, files: Vec<(Sized, Source)>, cx: &mut App) {
    if files.is_empty() {
        return;
    }
    inbox(cx).update(cx, |inbox, cx| {
        let waiting = inbox.0.waiting.entry(id.into()).or_default();
        waiting.extend(files);
        // More than a message holds never fits, so more than that does not wait either.
        let over = waiting.len().saturating_sub(LIMITS.files);
        waiting.drain(..over);
        cx.emit(Arrived(id.into()));
    });
}

impl Inboxes {
    pub fn take(&mut self, id: &str) -> Vec<(Sized, Source)> {
        self.0.waiting.remove(id).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sized(name: &str, size: u64) -> Sized {
        Sized { name: name.into(), size, kind: String::new() }
    }

    fn file(id: u64, name: &str) -> Attachment {
        Attachment { id, sized: sized(name, 1), source: Source::Bytes(Arc::from([])), upload: Upload::Running(None) }
    }

    #[test]
    fn a_file_is_what_its_type_or_its_name_says() {
        assert_eq!(media_kind("photo.JPG", ""), MediaKind::Image);
        assert_eq!(media_kind("photo.jpg", "text/plain"), MediaKind::Text);
        assert_eq!(media_kind("data.json", "application/octet-stream"), MediaKind::Text);
        assert_eq!(media_kind(".png", ""), MediaKind::File);
        assert_eq!(extension("a/b.c/Makefile"), "");
        assert_eq!([format_size(12), format_size(1536), format_size(3 * MIB / 2)], ["12 B", "1.5 KB", "1.5 MB"]);
    }

    #[test]
    fn a_message_has_its_limits() {
        assert_eq!(check(&sized("a.png", 10 * MIB), &[], false), None);
        assert_eq!(check(&sized("a.png", 11 * MIB), &[], true).unwrap(), "a.png is 11.0 MB. Images can be up to 10 MB.");
        assert_eq!(check(&sized("a.zip", 51 * MIB), &[], false).unwrap(), "a.zip is 51.0 MB. Files can be up to 50 MB.");
        assert_eq!(check(&sized("a.zip", 51 * MIB), &[], true), None);
        assert_eq!(check(&sized("a.txt", 1), &vec![sized("b.txt", 1); 100], false).unwrap(), "Only 100 files fit in one message. a.txt was left out.");
        assert!(check(&sized("a.png", 5 * MIB), &vec![sized("b.png", 10 * MIB); 8], false).unwrap().contains("over 80 MB"));
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        assert_eq!(unique_name("a.png", &[]), "a.png");
        assert_eq!(unique_name("a.png", &["a.png", "a-2.png"]), "a-3.png");
        assert_eq!(unique_name("Makefile", &["Makefile"]), "Makefile-2");
    }

    #[test]
    fn only_a_file_named_once_can_be_mentioned() {
        assert_eq!(attachment_mention("my file (1).txt"), "attachment:my%20file%20%281%29%2etxt");
        let files = [file(1, "notes.txt"), file(2, "twice.txt"), file(3, "twice.txt"), file(4, "photo.png")];
        assert_eq!(mentionable(&files).map(|file| file.id).collect::<Vec<_>>(), [1]);
        assert_eq!(linked("see @attachment:notes%2etxt and @attachment:twice%2etxt", &files), [1]);
        assert!(linked("see notes.txt", &files).is_empty());
    }
}
