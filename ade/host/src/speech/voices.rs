//! The local voices on this device: which are here, fetching one, taking a file the user has, and removing one. The
//! list is voices/catalog.rs. They live in `~/.agents/models/voices`: a model's file, the files of its voices, and what
//! voices share, the engine that runs them and eSpeak's data. The shared files come with the first voice that needs
//! them and go with the last.
//!
//! A file is fetched as a speech model is (models.rs): it takes its place only with its published size and SHA-256, and
//! a cut transfer goes on from where it stopped.

pub(super) mod catalog;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;

use super::engine::{Ask, Runtime, runtime};
use super::models::{self, Known, ModelState, existing};
use super::speaker::Engine;
use catalog::Model;

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct ReadingVoice {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct ReadingModel {
    pub id: String,
    pub name: String,
    /// The size of all it needs, with the engine and what it shares with other models.
    pub bytes: u32,
    /// How much of that is on this device.
    pub received: u32,
    pub state: ModelState,
    /// Why its last download ended without it, until the next try.
    pub problem: Option<String>,
    pub voices: Vec<ReadingVoice>,
    pub languages: Vec<String>,
    pub license: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct ReadingModels {
    pub models: Vec<ReadingModel>,
    /// The model that finds the word that sounds; not a voice.
    pub word_timing: ReadingModel,
    /// Why this computer cannot run any of them; None when it can.
    pub unavailable: Option<String>,
}

/// One file of a model.
struct Part {
    file: String,
    url: String,
    bytes: u64,
    sha256: &'static str,
    /// Its repository on Hugging Face and its place there: a copy may be in the user's cache.
    cached: Option<(&'static str, String)>,
}

const ESPEAK_FILE: &str = "espeak-ng-data.bin";

impl Model {
    fn own(&self) -> Part {
        let source = if self.id == catalog::WORD_TIMING.id { catalog::WORD_TIMING_SOURCE } else { (catalog::REPOSITORY, catalog::REVISION) };
        Part::repository(source, format!("{}.gguf", self.id), self.path.into(), self.bytes, self.sha256)
    }

    /// The file of voice `id`, when it has one of its own.
    fn voice(&self, voice: &catalog::Voice) -> Option<Part> {
        let (bytes, sha256) = voice.file?;
        if voice.said.is_some() {
            let url = format!("{}/{}/audio-{}-voice-{}.wav", catalog::RELEASES, catalog::RECORDINGS, catalog::RECORDINGS, voice.id);
            return Some(Part { file: format!("{}-{}.wav", self.id, voice.id), url, bytes, sha256, cached: None });
        }
        let folder = self.path.rsplit_once('/').map_or("", |(folder, _)| folder);
        let source = (catalog::REPOSITORY, catalog::REVISION);
        Some(Part::repository(source, format!("{}-{}.safetensors", self.id, voice.id), format!("{folder}/embeddings/{}.safetensors", voice.id), bytes, sha256))
    }

    /// Its own files, the model first, then eSpeak's data if it reads through that.
    fn parts(&self) -> Vec<Part> {
        let mut parts = vec![self.own()];
        parts.extend(self.voices.iter().filter_map(|voice| self.voice(voice)));
        if self.espeak {
            let (bytes, sha256) = catalog::ESPEAK;
            let url = format!("{}/{}/audio-{}-espeak-ng-data.bin", catalog::RELEASES, catalog::VERSION, catalog::VERSION);
            parts.push(Part { file: ESPEAK_FILE.into(), url, bytes, sha256, cached: None });
        }
        parts
    }

    fn known(&self, part: &Part) -> Known {
        Known { name: self.name, bytes: part.bytes, sha256: part.sha256, speed: 0, accuracy: 0 }
    }
}

impl Part {
    fn repository((repository, revision): (&'static str, &str), file: String, path: String, bytes: u64, sha256: &'static str) -> Part {
        let url = format!("https://huggingface.co/{repository}/resolve/{revision}/{path}");
        Part { file, url, bytes, sha256, cached: Some((repository, path)) }
    }

    fn here(&self, dir: &Path) -> bool {
        size(&dir.join(&self.file)) == self.bytes
    }

    /// How much of it is on this device, whole or cut.
    fn received(&self, dir: &Path) -> u64 {
        let path = dir.join(&self.file);
        if self.here(dir) { self.bytes } else { size(&models::part_of(&path)).min(self.bytes) }
    }
}

impl Runtime {
    fn folder(dir: &Path) -> PathBuf {
        dir.join(format!("engine-{}", catalog::VERSION))
    }

    fn library(&self, dir: &Path) -> PathBuf {
        self.library.split('/').fold(Runtime::folder(dir), |path, part| path.join(part))
    }

    fn archive(&self, dir: &Path) -> PathBuf {
        dir.join(self.archive)
    }

    fn here(&self, dir: &Path) -> bool {
        self.library(dir).is_file()
    }
}

/// The size of the file at `path`; 0 without one.
fn size(path: &Path) -> u64 {
    std::fs::metadata(path).ok().filter(|meta| meta.is_file()).map_or(0, |meta| meta.len())
}

fn dir(home: &Path) -> PathBuf {
    home.join(".agents/models/voices")
}

pub(super) fn model(id: &str) -> Option<&'static Model> {
    catalog::MODELS.iter().find(|model| model.id == id)
}

/// The voices and the word timing: all that is fetched, kept and removed here.
fn all() -> impl Iterator<Item = &'static Model> {
    catalog::MODELS.iter().chain([&catalog::WORD_TIMING])
}

/// One of `all`.
fn known(id: &str) -> Option<&'static Model> {
    all().find(|model| model.id == id)
}

const NO_ENGINE: &str = "Local voices do not run on this computer: there is no voice engine for its system and processor.";

/// Whether everything `model` needs is here.
fn installed(model: &Model, dir: &Path, runtime: &Runtime) -> bool {
    runtime.here(dir) && model.parts().iter().all(|part| part.here(dir))
}

/// The download that runs, and why the last one of a model ended without it. One runs at a time, since models share
/// files.
#[derive(Clone, Default)]
pub(super) struct Downloads(Arc<Mutex<Inner>>);

#[derive(Default)]
struct Inner {
    running: Option<(&'static str, Arc<AtomicBool>)>,
    problems: HashMap<&'static str, String>,
}

impl Downloads {
    /// Starts fetching what `id` still needs, on a thread of its own.
    pub(super) fn start(&self, home: &Path, curl: Option<&Path>, id: &str) -> Result<(), String> {
        let model = known(id).ok_or_else(|| format!("{id} is not a voice Agent can download."))?;
        let runtime = runtime().ok_or(NO_ENGINE)?;
        let curl = curl.ok_or("Downloading a voice needs curl, and this device has none.")?.to_path_buf();
        let cancel = {
            let mut inner = self.0.lock().unwrap();
            if let Some((running, _)) = &inner.running {
                return if *running == model.id { Ok(()) } else { Err("Another voice is being downloaded. Wait for it to end, or cancel it.".into()) };
            }
            let cancel = Arc::new(AtomicBool::new(false));
            inner.running = Some((model.id, cancel.clone()));
            inner.problems.remove(model.id);
            cancel
        };
        let (downloads, home) = (self.clone(), home.to_path_buf());
        std::thread::spawn(move || {
            let result = fetch(&home, &curl, model, &runtime, &cancel);
            let cancelled = cancel.load(Ordering::Relaxed);
            if cancelled {
                // What it had so far goes too, as with a speech model.
                let _ = remove_files(&dir(&home), model);
            }
            let mut inner = downloads.0.lock().unwrap();
            inner.running = None;
            if let Err(problem) = result
                && !cancelled
            {
                inner.problems.insert(model.id, problem);
            }
        });
        Ok(())
    }

    /// Ends the fetch of `id`, if it runs; its thread removes what it had.
    pub(super) fn cancel(&self, id: &str) {
        if let Some((running, cancel)) = &self.0.lock().unwrap().running
            && *running == id
        {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

fn fetch(home: &Path, curl: &Path, model: &Model, runtime: &Runtime, cancel: &AtomicBool) -> Result<(), String> {
    let dir = dir(home);
    if !runtime.here(&dir) {
        let archive = runtime.archive(&dir);
        let url = format!("{}/{}/audio-{}-lib-{}", catalog::RELEASES, catalog::VERSION, catalog::VERSION, runtime.archive);
        let known = Known { name: model.name, bytes: runtime.bytes, sha256: runtime.sha256, speed: 0, accuracy: 0 };
        models::download(curl, &url, &archive, &known, cancel)?;
        let unpacked = unpack(&archive, &dir, runtime);
        let _ = std::fs::remove_file(&archive);
        unpacked?;
    }
    for part in model.parts().iter().filter(|part| !part.here(&dir)) {
        let (path, known) = (dir.join(&part.file), model.known(part));
        // One of another size is not it, and would stay in its way.
        let _ = std::fs::remove_file(&path);
        if !in_cache(home, part).iter().any(|copy| existing::copy(copy, &path, &known, cancel).is_ok()) {
            models::download(curl, &part.url, &path, &known, cancel)?;
        }
    }
    Ok(())
}

/// Copies of `part` in the user's Hugging Face cache.
fn in_cache(home: &Path, part: &Part) -> Vec<PathBuf> {
    let Some((repository, cached)) = &part.cached else { return Vec::new() };
    let snapshots = home.join(format!(".cache/huggingface/hub/models--{}/snapshots", repository.replace('/', "--")));
    let copies = std::fs::read_dir(snapshots).into_iter().flatten().flatten().take(128).map(|entry| entry.path().join(cached));
    copies.filter(|copy| size(copy) == part.bytes).collect()
}

/// Unpacks the engine beside its place and moves it there whole. Its archive was just checked against its SHA-256.
fn unpack(archive: &Path, dir: &Path, runtime: &Runtime) -> Result<(), String> {
    let failed = |error: std::io::Error| format!("Cannot unpack the voice engine: {error}");
    let tar = crate::updates::tools::tool(if cfg!(windows) { "tar.exe" } else { "tar" }).map_err(|_| "Unpacking the voice engine needs the system's tar, and this computer has none.")?;
    let stage = tempfile::Builder::new().prefix(".engine-").tempdir_in(dir).map_err(failed)?;
    let status = super::quiet(tar.sealed()).arg("-xf").arg(archive).arg("-C").arg(stage.path()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().map_err(failed)?;
    if !status.success() || !stage.path().join(runtime.library).is_file() {
        return Err("The voice engine could not be unpacked.".into());
    }
    // The engine of an earlier version of the app has no user any more.
    remove_engines(dir)?;
    std::fs::rename(stage.path(), Runtime::folder(dir)).map_err(failed)
}

fn remove_engines(dir: &Path) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|entry| entry.file_name().to_string_lossy().starts_with("engine-")) {
        std::fs::remove_dir_all(entry.path()).map_err(|error| format!("Cannot delete {}: {error}", entry.path().display()))?;
    }
    Ok(())
}

/// Removes the engine, which a download of any model then brings back.
pub(super) fn remove_engine(home: &Path) -> Result<(), String> {
    remove_engines(&dir(home))
}

pub(super) fn list(home: Option<&Path>, downloads: &Downloads) -> ReadingModels {
    let inner = downloads.0.lock().unwrap();
    let (dir, runtime) = (home.map(dir), runtime());
    let short = |bytes: u64| u32::try_from(bytes).unwrap_or(u32::MAX);
    let row = |model: &Model| {
        let parts = model.parts();
        let received = |part: &Part| dir.as_deref().map_or(0, |dir| part.received(dir));
        let engine = match (&dir, &runtime) {
            (Some(dir), Some(runtime)) if runtime.here(dir) => runtime.bytes,
            (Some(dir), Some(runtime)) => size(&models::part_of(&runtime.archive(dir))),
            _ => 0,
        };
        // eSpeak's data and the engine may be another model's.
        let own = parts.iter().filter(|part| part.file != ESPEAK_FILE).map(received).sum::<u64>();
        let state = if inner.running.as_ref().is_some_and(|(id, _)| *id == model.id) {
            ModelState::Downloading
        } else if let (Some(dir), Some(runtime)) = (&dir, &runtime)
            && installed(model, dir, runtime)
        {
            ModelState::Installed
        } else if own > 0 || inner.problems.contains_key(model.id) && engine > 0 {
            ModelState::Partial
        } else {
            ModelState::Missing
        };
        ReadingModel {
            id: model.id.into(),
            name: model.name.into(),
            bytes: short(parts.iter().map(|part| part.bytes).sum::<u64>() + runtime.map_or(0, |runtime| runtime.bytes)),
            received: short(parts.iter().map(received).sum::<u64>() + engine),
            state,
            problem: inner.problems.get(model.id).cloned(),
            voices: model.voices.iter().map(|voice| ReadingVoice { id: voice.id.into(), name: voice.name.into() }).collect(),
            languages: model.languages.split_whitespace().map(str::to_string).collect(),
            license: model.license.into(),
        }
    };
    ReadingModels { models: catalog::MODELS.iter().map(row).collect(), word_timing: row(&catalog::WORD_TIMING), unavailable: runtime.is_none().then(|| NO_ENGINE.into()) }
}

/// Takes the file the user picked as the model it is, by its size and SHA-256. What else that model needs is still to
/// be fetched.
pub(super) fn import(home: &Path, source: &Path, downloads: &Downloads) -> Result<&'static str, String> {
    let bytes = source.metadata().ok().filter(|meta| meta.is_file()).ok_or("Select a regular model file.")?.len();
    let model = catalog::MODELS.iter().find(|model| model.bytes == bytes).ok_or("This file is not the size of any voice in the list. Use a .gguf file of audio.cpp.")?;
    if downloads.0.lock().unwrap().running.is_some() {
        return Err("A voice is being downloaded. Wait for it to end, or cancel it.".into());
    }
    let part = model.own();
    existing::copy(source, &dir(home).join(&part.file), &model.known(&part), &AtomicBool::new(false))?;
    Ok(model.id)
}

/// Removes model `id`, whole or cut, and what no other model here needs any more.
pub(super) fn delete(home: &Path, id: &str, downloads: &Downloads) -> Result<(), String> {
    let model = known(id).ok_or_else(|| format!("{id} is not a voice of the list."))?;
    let mut inner = downloads.0.lock().unwrap();
    if inner.running.is_some() {
        return Err("A voice is being downloaded. Wait for it to end, or cancel it.".into());
    }
    remove_files(&dir(home), model)?;
    inner.problems.remove(model.id);
    Ok(())
}

fn remove_files(dir: &Path, model: &Model) -> Result<(), String> {
    let others: Vec<&Model> = all().filter(|other| other.id != model.id && other.own().received(dir) > 0).collect();
    for part in model.parts() {
        if part.file == ESPEAK_FILE && others.iter().any(|other| other.espeak) {
            continue;
        }
        let path = dir.join(&part.file);
        for target in [models::part_of(&path), path] {
            if let Err(error) = std::fs::remove_file(&target)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                return Err(format!("Cannot delete {}: {error}", target.display()));
            }
        }
    }
    if !others.is_empty() {
        return Ok(());
    }
    if let Some(runtime) = runtime() {
        let _ = std::fs::remove_file(models::part_of(&runtime.archive(dir)));
    }
    let _ = std::fs::remove_dir_all(dir.join("espeak"));
    remove_engines(dir)
}

/// What reads `text` with `voice` of model `id`: the engine, the model's file and what to ask of it. A voice the model
/// does not have is its first one.
pub(super) fn reading(home: &Path, id: &str, voice: Option<&str>, text: &str) -> Result<(Engine, PathBuf, Ask), String> {
    let runtime = runtime().ok_or(NO_ENGINE)?;
    let dir = dir(home);
    let model = model(id).filter(|model| installed(model, &dir, &runtime)).ok_or("The voice chosen in Settings → Voice is not on this device. Download it there.")?;
    let voice = model.voices.iter().find(|one| Some(one.id) == voice).unwrap_or(&model.voices[0]);
    let file = model.voice(voice).map(|part| dir.join(part.file));
    let mut ask = Ask { text: text.into(), ..Ask::default() };
    match (voice.said, file) {
        (Some(said), clip) => {
            ask.options.push(("reference_text".into(), said.into()));
            ask.clip = clip;
        }
        (None, Some(file)) => ask.options.push(("voice_embedding_file".into(), file.to_string_lossy().into_owned())),
        // A model with a single voice inside has no choice to make.
        (None, None) if model.voices.len() == 1 => {}
        (None, None) => ask.options.push(("voice_id".into(), voice.id.into())),
    }
    Ok((engine(model, &dir, &runtime), dir.join(model.own().file), ask))
}

fn engine(model: &Model, dir: &Path, runtime: &Runtime) -> Engine {
    let espeak = model.espeak.then(|| (dir.join(ESPEAK_FILE), dir.join("espeak")));
    Engine { library: runtime.library(dir), backend: runtime.backend, espeak }
}

/// What finds words in a sound; None until it is on this device.
pub(super) fn word_timing(home: &Path) -> Option<(Engine, PathBuf)> {
    let (dir, model, runtime) = (dir(home), &catalog::WORD_TIMING, runtime()?);
    installed(model, &dir, &runtime).then(|| (engine(model, &dir, &runtime), dir.join(model.own().file)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> tempfile::TempDir {
        tempfile::Builder::new().prefix("ade-w2-voice-voices-").tempdir().unwrap()
    }

    /// A file of the size `bytes` that takes no room on the disk.
    fn sized(path: &Path, bytes: u64) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::File::create(path).unwrap().set_len(bytes).unwrap();
    }

    #[cfg(unix)]
    fn row<'a>(models: &'a ReadingModels, id: &str) -> &'a ReadingModel {
        models.models.iter().find(|model| model.id == id).unwrap()
    }

    #[test]
    fn a_picked_file_is_taken_only_when_its_bytes_are_a_models() {
        let home = home();
        let downloads = Downloads::default();
        let picked = home.path().join("downloaded.gguf");
        sized(&picked, 1234);
        assert!(import(home.path(), &picked, &downloads).unwrap_err().contains("not the size of any voice"));
        // Piper's size, and nothing but zeros in it.
        sized(&picked, 62_662_016);
        assert_eq!(import(home.path(), &picked, &downloads), Err("The selected file does not match the catalog SHA-256.".into()));
        assert!(!dir(home.path()).join("piper-lessac.gguf").exists() && picked.exists());
        assert!(import(home.path(), home.path(), &downloads).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_download_that_stops_says_why_and_one_with_other_bytes_is_not_kept() {
        use std::os::unix::fs::PermissionsExt as _;
        let home = home();
        let curl = home.path().join("curl");
        let ends_with = |body: &str| {
            std::fs::write(&curl, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
            let downloads = Downloads::default();
            downloads.start(home.path(), Some(&curl), "piper-lessac").unwrap();
            while downloads.0.lock().unwrap().running.is_some() {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            row(&list(Some(home.path()), &downloads), "piper-lessac").clone()
        };
        let stopped = ends_with("echo 'curl: (6) Could not resolve host' >&2; exit 6");
        assert!(stopped.problem.unwrap().contains("(6) Could not resolve host"));
        assert_eq!(stopped.state, ModelState::Missing);
        // It writes what the engine's archive is not.
        let other = ends_with("while [ \"$1\" != --output ]; do shift; done; echo other > \"$2\"");
        assert!(other.problem.unwrap().contains("does not match its published size and SHA-256"));
        assert!(!runtime().unwrap().here(&dir(home.path())));
    }
}
