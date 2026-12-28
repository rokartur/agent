//! The files of the message being written (`composer-uploads.ts`, `composer-image.ts`, `draft-bridge.tsx`): each goes to
//! the host as soon as it is there. A file over the limits stays in the message with why, and the message waits: nothing is
//! left out without a word.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Duration;

use ade_host::shell::{AppHandle, Upload as Parcel};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, EventEmitter, PathPromptOptions, SharedString, Stateful, Window, div, px};

use super::attachments::{Attachment, LIMITS, MediaKind, Sized, Source, Upload, attachment_mention, check, format_size, linked, media_kind, mentionable, mime_for};
use super::file_card::{FileCard, State, picture};
use super::question_form::files_at;
use crate::host;
use crate::i18n::{tr, tr_with};

const MIB: usize = 1 << 20;
/// What the host takes in one piece.
const WHOLE: u64 = 50 << 20;
/// The longest side of a picture a model reads anyway.
const MAX_EDGE: u32 = 2_000;
#[cfg(target_os = "macos")]
const CONVERTING: Duration = Duration::from_secs(60);

pub enum FilesEvent {
    /// Why a file was not taken.
    Refused(SharedString),
    /// The file's button was pressed: the message field has the keyboard again.
    Back,
}

/// The upload of one file, which stops when the file leaves.
struct Running {
    file: u64,
    stopped: Arc<AtomicBool>,
    percent: Arc<AtomicU8>,
}

pub struct Files {
    session: String,
    pub list: Vec<Attachment>,
    running: Vec<Running>,
    /// The files the text names, to take one out once its mention is deleted.
    named: Vec<u64>,
}

impl EventEmitter<FilesEvent> for Files {}

/// Ids are the window's, so that a file keeps its own in the queue and the stash.
fn next_id() -> u64 {
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    LAST.fetch_add(1, Ordering::Relaxed)
}

/// A file the host has already, by its place there.
pub fn stored(path: &str) -> Attachment {
    let name = path.rsplit(['/', '\\']).next().filter(|name| !name.is_empty()).unwrap_or("attachment");
    let size = std::fs::metadata(path).map_or(0, |file| file.len());
    Attachment { id: next_id(), sized: Sized { name: name.into(), size, kind: mime_for(name, "") }, source: Source::Draft(path.into()), upload: Upload::Done(path.into()) }
}

/// Asks the system for files to attach.
pub fn choose(cx: &mut App, then: impl FnOnce(Vec<(Sized, Source)>, &mut App) + 'static) {
    let asked = host::choose(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None }, cx);
    cx.spawn(async move |cx| {
        if let Ok(paths) = asked.await {
            cx.update(|cx| then(files_at(paths), cx));
        }
    })
    .detach();
}

impl Files {
    /// `paths` are the files of the stored draft.
    pub fn new(session: &str, paths: &[String], cx: &mut Context<Self>) -> Files {
        let list: Vec<Attachment> = paths.iter().map(|path| stored(path)).collect();
        for (file, path) in list.iter().zip(paths) {
            if !Path::new(path).is_file() {
                Files::reopen(file.id, session, path, cx);
            }
        }
        Files { session: session.into(), list, running: Vec::new(), named: Vec::new() }
    }

    /// Asks the host for a file of the draft that is not on the disk: a private session's is in its memory only. The
    /// card has its size and its picture then, and a file that is gone says so.
    fn reopen(id: u64, session: &str, path: &str, cx: &mut Context<Self>) {
        let (session, path) = (session.to_string(), path.to_string());
        let reading = host::call(move |app| async move { ade_host::thread::draft_attachment(app.state(), app.state(), session, path, None).await }, cx);
        cx.spawn(async move |this, cx| {
            let bytes = reading.await;
            let _ = this.update(cx, |this, cx| match bytes {
                Ok(bytes) => {
                    if let Some(file) = this.list.iter_mut().find(|file| file.id == id) {
                        file.sized.size = bytes.len() as u64;
                        file.source = Source::Bytes(bytes.into());
                        cx.notify();
                    }
                }
                Err(reason) => cx.emit(FilesEvent::Refused(reason.into())),
            });
        })
        .detach();
    }

    /// What the stored draft names them by; those still on their way are not in it yet.
    pub fn paths(&self) -> Vec<String> {
        self.list.iter().filter_map(|file| file.path().map(str::to_string)).collect()
    }

    pub fn sizes(&self) -> Vec<Sized> {
        self.list.iter().filter(|file| !matches!(file.upload, Upload::Failed(_))).map(|file| file.sized.clone()).collect()
    }

    /// Why the message has to wait for its files.
    pub fn blocked(&self, cx: &App) -> Option<SharedString> {
        if self.list.iter().any(|file| matches!(file.upload, Upload::Running(_))) {
            return Some(tr("Waiting for files to finish uploading", cx));
        }
        self.list.iter().any(|file| matches!(file.upload, Upload::Failed(_))).then(|| tr("Retry or remove the files that didn’t upload", cx))
    }

    pub fn add(&mut self, files: Vec<(Sized, Source)>, cx: &mut Context<Self>) {
        for (sized, source) in files {
            if self.sizes().len() >= LIMITS.files {
                let reason = tr_with("You can attach up to {max} files", &[("max", &LIMITS.files)], cx);
                cx.emit(FilesEvent::Refused(reason));
                break;
            }
            let id = next_id();
            self.list.push(Attachment { id, sized, source, upload: Upload::Running(None) });
            self.start(id, cx);
        }
        cx.notify();
    }

    /// Files of a message that was not sent, back where they were.
    pub fn restore(&mut self, files: Vec<Attachment>, cx: &mut Context<Self>) {
        self.list.splice(0..0, files);
        cx.notify();
    }

    /// Takes the files that are with the host out of the message.
    pub fn take(&mut self, cx: &mut Context<Self>) -> Vec<Attachment> {
        self.stop_all();
        cx.notify();
        let mut list = std::mem::take(&mut self.list);
        list.retain(|file| file.path().is_some());
        list
    }

    /// All of them, sent or not: what the stash keeps.
    pub fn take_all(&mut self, cx: &mut Context<Self>) -> Vec<Attachment> {
        self.stop_all();
        cx.notify();
        std::mem::take(&mut self.list)
    }

    fn stop_all(&mut self) {
        self.running.drain(..).for_each(|run| run.stopped.store(true, Ordering::Relaxed));
        self.named.clear();
    }

    fn stop(&mut self, id: u64) {
        self.running.retain(|run| {
            if run.file == id {
                run.stopped.store(true, Ordering::Relaxed);
            }
            run.file != id
        });
    }

    pub fn remove(&mut self, id: u64, cx: &mut Context<Self>) {
        self.stop(id);
        self.list.retain(|file| file.id != id);
        cx.notify();
    }

    pub fn retry(&mut self, id: u64, cx: &mut Context<Self>) {
        self.stop(id);
        self.start(id, cx);
        cx.notify();
    }

    /// A file whose mention leaves the text leaves the message.
    pub fn follow_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let named = linked(text, &self.list);
        let gone: Vec<u64> = self.named.iter().filter(|id| !named.contains(id)).copied().collect();
        self.named = named;
        let gone: Vec<u64> = mentionable(&self.list).map(|file| file.id).filter(|id| gone.contains(id)).collect();
        gone.into_iter().for_each(|id| self.remove(id, cx));
    }

    fn fail(&mut self, id: u64, reason: SharedString, cx: &mut Context<Self>) {
        if let Some(file) = self.list.iter_mut().find(|file| file.id == id) {
            file.upload = Upload::Failed(reason);
            cx.notify();
        }
    }

    fn start(&mut self, id: u64, cx: &mut Context<Self>) {
        let others: Vec<Sized> = self.list.iter().filter(|file| file.id != id && !matches!(file.upload, Upload::Failed(_))).map(|file| file.sized.clone()).collect();
        let Some(file) = self.list.iter_mut().find(|file| file.id == id) else { return };
        if let Some(refused) = check(&file.sized, &others, true) {
            return self.fail(id, refused.into(), cx);
        }
        let large = file.sized.size > WHOLE;
        file.upload = Upload::Running(large.then_some(0));
        let (sized, source, session) = (file.sized.clone(), file.source.clone(), self.session.clone());
        let resize = crate::prefs::get(cx).resize_image_attachments;
        let run = Running { file: id, stopped: Arc::default(), percent: Arc::default() };
        let (stopped, percent) = (run.stopped.clone(), run.percent.clone());
        self.running.push(run);
        let sent = host::blocking(move |app| send(&app, &session, &sized, &source, &others, resize, &stopped, &percent), cx);
        cx.spawn(async move |this, cx| {
            let answer = sent.await;
            let _ = this.update(cx, |this, cx| {
                // One that was removed or asked for again meanwhile has another run, or none.
                let mine = this.running.iter().position(|run| run.file == id);
                let Some(at) = mine else { return };
                this.running.remove(at);
                match answer {
                    Ok(path) => {
                        if let Some(file) = this.list.iter_mut().find(|file| file.id == id) {
                            file.upload = Upload::Done(path);
                        }
                        cx.notify();
                    }
                    Err(reason) => this.fail(id, reason.into(), cx),
                }
            });
        })
        .detach();
        if large {
            self.watch(id, cx);
        }
    }

    /// Shows how far a large file is.
    fn watch(&self, id: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(200)).await;
                let going = this.update(cx, |this, cx| {
                    let Some(done) = this.running.iter().find(|run| run.file == id).map(|run| run.percent.load(Ordering::Relaxed)) else { return false };
                    if let Some(file) = this.list.iter_mut().find(|file| file.id == id)
                        && file.upload != Upload::Running(Some(done))
                    {
                        file.upload = Upload::Running(Some(done));
                        cx.notify();
                    }
                    true
                });
                if !going.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// The strip over the message, sideways when it is long. A press on a picture opens it.
    pub fn strip(&self, open: impl Fn(u64, &mut Window, &mut App) + Clone + 'static, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.list.is_empty() {
            return None;
        }
        let cards = self.list.clone().into_iter().map(|file| {
            let (id, name) = (file.id, SharedString::from(file.sized.name.clone()));
            let state = match &file.upload {
                Upload::Running(percent) => State::Uploading(percent.unwrap_or(0)),
                Upload::Done(_) => State::Done,
                Upload::Failed(_) => State::Failed,
            };
            let line: SharedString = match &file.upload {
                Upload::Running(Some(percent)) => tr_with("Uploading {progress}%", &[("progress", percent)], cx),
                Upload::Running(None) => tr("Uploading", cx),
                Upload::Failed(reason) => reason.clone(),
                Upload::Done(_) => format_size(file.sized.size).into(),
            };
            let picture = picture(&file.sized, &file.source, cx);
            let mut card = FileCard::new(("file", id), name.clone()).small().state(state).description(line);
            if picture.is_some() {
                let open = open.clone();
                card = card.picture(picture).on_open(tr_with("Preview {name}", &[("name", &name)], cx), move |_, window, cx| open(id, window, cx));
            }
            if state == State::Failed {
                card = card.action(tr_with("Retry {name}", &[("name", &name)], cx), "", "refresh-cw", cx.listener(move |this, _, _, cx| this.retry(id, cx)));
            }
            card.action(
                tr_with("Remove {name}", &[("name", &name)], cx),
                "",
                "close",
                cx.listener(move |this, _, _, cx| {
                    this.remove(id, cx);
                    cx.emit(FilesEvent::Back);
                }),
            )
        });
        let cards: Vec<_> = cards.collect();
        // The cards stand in the strip itself: a card is no wider than it, and the strip scrolls over all of them.
        let strip: Stateful<Div> = div().id("file-strip").flex().gap(px(12.)).p(px(4.)).min_w_0().w_full().overflow_x_scroll();
        Some(strip.children(cards).into_any_element())
    }

    /// The names the add menu offers to write into the text.
    pub fn mentions(&self) -> Vec<(SharedString, String)> {
        mentionable(&self.list).map(|file| (file.sized.name.clone().into(), attachment_mention(&file.sized.name))).collect()
    }
}

/// Sends one file to the host. The answer names it there.
#[allow(clippy::too_many_arguments)]
fn send(app: &AppHandle, session: &str, sized: &Sized, source: &Source, others: &[Sized], resize: bool, stopped: &AtomicBool, percent: &AtomicU8) -> Result<String, String> {
    let gone = |error: std::io::Error| format!("Cannot read {}: {error}", sized.name);
    let save = |parcel: Parcel| ade_host::ipc::save_attachment(app.state(), app.state(), app.state(), &parcel);
    if let Source::Disk(path) = source
        && sized.size > WHOLE
    {
        return in_pieces(path, session, sized, stopped, percent, &save);
    }
    let bytes = source.read().map_err(gone)?;
    let (sized, bytes) = match prepare(sized, &bytes, resize)? {
        Some((sized, bytes)) => {
            // What was made of it has another size: weighed once more.
            if let Some(refused) = check(&sized, others, true) {
                return Err(refused);
            }
            (sized, bytes)
        }
        None => (sized.clone(), bytes.to_vec()),
    };
    if stopped.load(Ordering::Relaxed) {
        return Err(String::new());
    }
    save(Parcel::new(bytes).with("name", sized.name).with("agent-session", session))
}

/// A file too large for one piece, four megabytes at a time, so that it is never in memory whole.
fn in_pieces(path: &Path, session: &str, sized: &Sized, stopped: &AtomicBool, percent: &AtomicU8, save: &dyn Fn(Parcel) -> Result<String, String>) -> Result<String, String> {
    use std::io::Read as _;
    let mut file = std::fs::File::open(path).map_err(|error| format!("Cannot read {}: {error}", sized.name))?;
    let (mut token, mut offset) = (String::new(), 0u64);
    let parcel = |bytes: Vec<u8>, offset: u64, token: &str| {
        let parcel = Parcel::new(bytes).with("name", sized.name.clone()).with("agent-session", session).with("upload-size", sized.size.to_string()).with("upload-offset", offset.to_string());
        if token.is_empty() { parcel } else { parcel.with("upload-id", token) }
    };
    while offset < sized.size {
        let mut piece = Vec::with_capacity(4 * MIB);
        let read = std::io::Read::by_ref(&mut file).take(4 * MIB as u64).read_to_end(&mut piece);
        let sent = match read {
            _ if stopped.load(Ordering::Relaxed) => Err(String::new()),
            Err(error) => Err(format!("Cannot read {}: {error}", sized.name)),
            Ok(0) => Err("The file changed while it was read. Attach it again.".into()),
            Ok(read) => save(parcel(piece, offset, &token)).map(|answer| (answer, read)),
        };
        match sent {
            Ok((answer, read)) => {
                token = answer;
                offset += read as u64;
                percent.store((offset * 100 / sized.size) as u8, Ordering::Relaxed);
            }
            Err(error) => {
                if !token.is_empty() {
                    let _ = save(parcel(Vec::new(), offset, &token).with("upload-cancel", "1"));
                }
                return Err(error);
            }
        }
    }
    Ok(token)
}

/// Stores files for the draft of a session that is not open, by the rules of its composer.
pub fn store(app: &AppHandle, session: &str, files: Vec<(Sized, Source)>, resize: bool) -> Result<Vec<String>, String> {
    let (mut before, mut paths) = (Vec::new(), Vec::new());
    for (sized, source) in files {
        if let Some(refused) = check(&sized, &before, true) {
            return Err(refused);
        }
        paths.push(send(app, session, &sized, &source, &before, resize, &AtomicBool::new(false), &AtomicU8::new(0))?);
        before.push(sized);
    }
    Ok(paths)
}

/// What goes to the agent in place of the picture: a JPEG for an iPhone's photo, and a smaller one for a picture larger
/// than a model reads. None sends the file as it is. An animated GIF is never flattened.
fn prepare(sized: &Sized, bytes: &[u8], resize: bool) -> Result<Option<(Sized, Vec<u8>)>, String> {
    let kind = mime_for(&sized.name, &sized.kind);
    if matches!(kind.as_str(), "image/heic" | "image/heif" | "image/heic-sequence" | "image/heif-sequence") {
        let jpeg = jpeg(bytes, resize).ok_or_else(|| format!("Cannot convert {} from HEIC or HEIF. Attach a JPEG instead.", sized.name))?;
        let base = sized.name.rsplit_once('.').map_or(sized.name.as_str(), |(base, _)| base);
        let name = format!("{}.jpg", if base.is_empty() { "photo" } else { base });
        return Ok(Some((Sized { name, size: jpeg.len() as u64, kind: "image/jpeg".into() }, jpeg)));
    }
    let format = match kind.as_str() {
        "image/png" => image::ImageFormat::Png,
        "image/jpeg" => image::ImageFormat::Jpeg,
        "image/webp" => image::ImageFormat::WebP,
        _ => return Ok(None),
    };
    if !resize {
        return Ok(None);
    }
    Ok(shrink(bytes, format).map(|smaller| (Sized { size: smaller.len() as u64, kind, ..sized.clone() }, smaller)))
}

/// The picture with its longest side at `MAX_EDGE`; None when it is small enough or cannot be read.
fn shrink(bytes: &[u8], format: image::ImageFormat) -> Option<Vec<u8>> {
    use image::{DynamicImage, ImageDecoder as _, ImageReader};
    let (width, height) = ImageReader::with_format(std::io::Cursor::new(bytes), format).into_dimensions().ok()?;
    if width.max(height) <= MAX_EDGE {
        return None;
    }
    let mut decoder = ImageReader::with_format(std::io::Cursor::new(bytes), format).into_decoder().ok()?;
    // The copy carries no EXIF, so a photo is turned the way it says first.
    let turned = decoder.orientation().ok();
    // Nor a color profile.
    let profile = decoder.icc_profile().ok().flatten();
    let mut picture = gpui_kit::in_srgb(DynamicImage::from_decoder(decoder).ok()?, profile.as_deref());
    if let Some(turned) = turned {
        picture.apply_orientation(turned);
    }
    let smaller = picture.resize(MAX_EDGE, MAX_EDGE, image::imageops::FilterType::CatmullRom);
    let mut out = std::io::Cursor::new(Vec::new());
    if format == image::ImageFormat::Jpeg {
        smaller.to_rgb8().write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92)).ok()?;
    } else {
        smaller.write_to(&mut out, format).ok()?;
    }
    // The encoder here writes WebP without loss, which can come out larger than the photo was.
    Some(out.into_inner()).filter(|out| out.len() < bytes.len() || format != image::ImageFormat::WebP)
}

/// Photos of an iPhone are read by the system; one at a time, as each takes a lot of memory.
#[cfg(target_os = "macos")]
fn jpeg(bytes: &[u8], resize: bool) -> Option<Vec<u8>> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let folder = tempfile::tempdir().ok()?;
    let (from, to) = (folder.path().join("photo.heic"), folder.path().join("photo.jpg"));
    std::fs::write(&from, bytes).ok()?;
    let mut sips = std::process::Command::new("/usr/bin/sips");
    sips.args(["-s", "format", "jpeg", "-s", "formatOptions", "92"]);
    if resize {
        sips.args(["--resampleHeightWidthMax", &MAX_EDGE.to_string()]);
    }
    // sips enlarges a small photo to the side it is given, so that is asked for only when the photo is larger.
    let size = std::process::Command::new("/usr/bin/sips").args(["-g", "pixelWidth", "-g", "pixelHeight"]).arg(&from).output().ok()?;
    let longest = String::from_utf8_lossy(&size.stdout).split_whitespace().filter_map(|word| word.parse::<u32>().ok()).max().unwrap_or(0);
    if resize && longest <= MAX_EDGE {
        sips = std::process::Command::new("/usr/bin/sips");
        sips.args(["-s", "format", "jpeg", "-s", "formatOptions", "92"]);
    }
    let mut child = sips.arg(&from).arg("--out").arg(&to).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().ok()?;
    let started = std::time::Instant::now();
    while child.try_wait().ok()?.is_none() {
        if started.elapsed() > CONVERTING {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    std::fs::read(to).ok().filter(|jpeg| !jpeg.is_empty())
}

#[cfg(not(target_os = "macos"))]
fn jpeg(bytes: &[u8], resize: bool) -> Option<Vec<u8>> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut photo = crate::ui::files::image::heif(bytes)?;
    // A JPEG has no transparency: what shows through is white.
    for pixel in photo.pixels_mut() {
        let [.., alpha] = pixel.0;
        pixel.0 = pixel.0.map(|color| ((u32::from(color) * u32::from(alpha) + 255 * (255 - u32::from(alpha))) / 255) as u8);
    }
    let mut photo = image::DynamicImage::from(photo);
    if resize && photo.width().max(photo.height()) > MAX_EDGE {
        photo = photo.resize(MAX_EDGE, MAX_EDGE, image::imageops::FilterType::CatmullRom);
    }
    let mut out = Vec::new();
    photo.to_rgb8().write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92)).ok()?;
    Some(out)
}

/// The folders among what was dropped, which go into the text as `@path`, and the files, which go beside it.
pub fn sort_dropped(paths: Vec<PathBuf>) -> (Vec<PathBuf>, Vec<(Sized, Source)>) {
    let (folders, files): (Vec<_>, Vec<_>) = paths.into_iter().partition(|path| path.is_dir());
    (folders, files_at(files))
}

/// Pictures the add menu offers to draw on.
pub fn pictures(files: &[Attachment]) -> Vec<Attachment> {
    files.iter().filter(|file| media_kind(&file.sized.name, &file.sized.kind) == MediaKind::Image && !matches!(file.upload, Upload::Failed(_))).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(width, height).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn sized(name: &str) -> Sized {
        Sized { name: name.into(), size: 1, kind: String::new() }
    }

    #[test]
    fn only_a_large_still_picture_is_made_smaller() {
        let (made, bytes) = prepare(&sized("a.png"), &png(3000, 1500), true).unwrap().unwrap();
        assert_eq!((made.name.as_str(), made.kind.as_str(), made.size), ("a.png", "image/png", bytes.len() as u64));
        let small = image::load_from_memory(&bytes).unwrap();
        assert_eq!((small.width(), small.height()), (2000, 1000));
        assert!(prepare(&sized("a.png"), &png(2000, 100), true).unwrap().is_none());
        assert!(prepare(&sized("a.png"), &png(3000, 1500), false).unwrap().is_none());
        assert!(prepare(&sized("a.gif"), &png(3000, 1500), true).unwrap().is_none());
        assert!(prepare(&sized("a.png"), b"not a picture", true).unwrap().is_none());
    }

    #[test]
    fn a_photo_of_an_iphone_becomes_a_jpeg() {
        let (made, bytes) = prepare(&sized("IMG_1.HEIC"), include_bytes!("../../../tests/fixtures/fields.heic"), true).unwrap().unwrap();
        assert_eq!((made.name.as_str(), made.kind.as_str(), made.size), ("IMG_1.jpg", "image/jpeg", bytes.len() as u64));
        let photo = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg).unwrap();
        assert_eq!((photo.width(), photo.height()), (64, 64));
    }

    #[test]
    fn a_photo_that_cannot_be_read_says_what_to_do() {
        assert_eq!(prepare(&sized("IMG.HEIC"), b"no", false).unwrap_err(), "Cannot convert IMG.HEIC from HEIC or HEIF. Attach a JPEG instead.");
    }

    #[test]
    fn a_large_file_goes_in_pieces_and_one_that_is_removed_is_given_up() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("big.bin");
        std::fs::write(&path, vec![7; 9 * MIB]).unwrap();
        let sized = Sized { name: "big.bin".into(), size: 9 * MIB as u64, kind: String::new() };
        let heard = std::cell::RefCell::new(Vec::new());
        let save = |parcel: Parcel| {
            heard.borrow_mut().push((
                parcel.bytes.len() / MIB,
                parcel.note("upload-offset").map(|at| at.parse::<usize>().unwrap() / MIB),
                parcel.note("upload-id").map(str::to_string),
                parcel.note("upload-cancel").is_some(),
            ));
            Ok(if heard.borrow().len() == 3 { "/blob/big.bin".into() } else { "ticket".to_string() })
        };
        let percent = AtomicU8::new(0);
        assert_eq!(in_pieces(&path, "s", &sized, &AtomicBool::new(false), &percent, &save).unwrap(), "/blob/big.bin");
        let ticket = || Some("ticket".to_string());
        assert_eq!(*heard.borrow(), [(4, Some(0), None, false), (4, Some(4), ticket(), false), (1, Some(8), ticket(), false)]);
        assert_eq!(percent.load(Ordering::Relaxed), 100);

        heard.borrow_mut().clear();
        let stopped = AtomicBool::new(false);
        let stops = |parcel: Parcel| {
            stopped.store(true, Ordering::Relaxed);
            save(parcel)
        };
        assert!(in_pieces(&path, "s", &sized, &stopped, &percent, &stops).is_err());
        assert_eq!(heard.borrow().last().unwrap(), &(0, Some(4), ticket(), true));
    }
}
