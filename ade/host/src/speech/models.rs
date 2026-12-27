//! The local models: the whisper ones of the CLI's `/voice settings` and the others (models/gguf.rs) this app runs by
//! itself. Which of them this device has, and fetching one.
//!
//! A whisper model is fetched by `curl` from the address the CLI uses into `ggml-<name>.bin.part` beside its place, and moved
//! into place only when its size and SHA-256 are the published ones, so a cut or tampered transfer never becomes the
//! model. A cut transfer keeps its part, and the next try, here or in the CLI, goes on from it.

pub(super) mod existing;
mod gguf;
use std::collections::HashMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;

pub(super) use gguf::{Gguf, gguf};

/// Where the CLI fetches its models (cli/src/tools/video.rs, `WHISPER_MODELS_URL`).
const MODELS_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";
/// How often a running download looks at whether it was cancelled.
const TICK: Duration = Duration::from_millis(200);
/// curl's exit code for a server that cannot go on from a byte: the part is then of no use to the next try.
const CANNOT_RESUME: i32 = 33;

/// Keeps a model that has arrived as the one in use.
type Use = Box<dyn FnOnce(&str) -> Result<(), String> + Send>;

/// A model the CLI lists (cli/src/tui/voice_models.rs, `WHISPER_MODELS`) or one of gguf.rs: its size and SHA-256 as published, and the
/// CLI's own marks for speed and accuracy, 1 to 5.
pub(super) struct Known {
    pub name: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
    pub speed: u8,
    pub accuracy: u8,
}

/// Every model the page lists: the CLI's in its order, then the others.
fn every() -> impl Iterator<Item = &'static Known> {
    KNOWN.iter().chain(gguf::GGUF.iter().map(|gguf| &gguf.model))
}

#[rustfmt::skip]
pub(super) static KNOWN: [Known; 32] = [
    Known { name: "large-v3-turbo-q5_0", bytes: 574041195, sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2", speed: 3, accuracy: 4 },
    Known { name: "large-v3-turbo-q8_0", bytes: 874188075, sha256: "317eb69c11673c9de1e1f0d459b253999804ec71ac4c23c17ecf5fbe24e259a1", speed: 3, accuracy: 4 },
    Known { name: "large-v3-turbo", bytes: 1624555275, sha256: "1fc70f774d38eb169993ac391eea357ef47c88757ef72ee5943879b7e8e2bc69", speed: 3, accuracy: 4 },
    Known { name: "large-v3-q5_0", bytes: 1081140203, sha256: "d75795ecff3f83b5faa89d1900604ad8c780abd5739fae406de19f23ecd98ad1", speed: 1, accuracy: 5 },
    Known { name: "large-v3", bytes: 3095033483, sha256: "64d182b440b98d5203c4f9bd541544d84c605196c4f7b845dfa11fb23594d1e2", speed: 1, accuracy: 5 },
    Known { name: "large-v2-q5_0", bytes: 1080732091, sha256: "3a214837221e4530dbc1fe8d734f302af393eb30bd0ed046042ebf4baf70f6f2", speed: 1, accuracy: 4 },
    Known { name: "large-v2-q8_0", bytes: 1656129691, sha256: "fef54e6d898246a65c8285bfa83bd1807e27fadf54d5d4e81754c47634737e8c", speed: 1, accuracy: 4 },
    Known { name: "large-v2", bytes: 3094623691, sha256: "9a423fe4d40c82774b6af34115b8b935f34152246eb19e80e376071d3f999487", speed: 1, accuracy: 4 },
    Known { name: "medium-q5_0", bytes: 539212467, sha256: "19fea4b380c3a618ec4723c3eef2eb785ffba0d0538cf43f8f235e7b3b34220f", speed: 2, accuracy: 4 },
    Known { name: "medium-q8_0", bytes: 823369779, sha256: "42a1ffcbe4167d224232443396968db4d02d4e8e87e213d3ee2e03095dea6502", speed: 2, accuracy: 4 },
    Known { name: "medium", bytes: 1533763059, sha256: "6c14d5adee5f86394037b4e4e8b59f1673b6cee10e3cf0b11bbdbee79c156208", speed: 2, accuracy: 4 },
    Known { name: "medium.en-q5_0", bytes: 539225533, sha256: "76733e26ad8fe1c7a5bf7531a9d41917b2adc0f20f2e4f5531688a8c6cd88eb0", speed: 2, accuracy: 4 },
    Known { name: "medium.en-q8_0", bytes: 823382461, sha256: "43fa2cd084de5a04399a896a9a7a786064e221365c01700cea4666005218f11c", speed: 2, accuracy: 4 },
    Known { name: "medium.en", bytes: 1533774781, sha256: "cc37e93478338ec7700281a7ac30a10128929eb8f427dda2e865faa8f6da4356", speed: 2, accuracy: 4 },
    Known { name: "small-q5_1", bytes: 190085487, sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb", speed: 4, accuracy: 3 },
    Known { name: "small-q8_0", bytes: 264464607, sha256: "49c8fb02b65e6049d5fa6c04f81f53b867b5ec9540406812c643f177317f779f", speed: 4, accuracy: 3 },
    Known { name: "small", bytes: 487601967, sha256: "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b", speed: 4, accuracy: 3 },
    Known { name: "small.en-q5_1", bytes: 190098681, sha256: "bfdff4894dcb76bbf647d56263ea2a96645423f1669176f4844a1bf8e478ad30", speed: 4, accuracy: 3 },
    Known { name: "small.en-q8_0", bytes: 264477561, sha256: "67a179f608ea6114bd3fdb9060e762b588a3fb3bd00c4387971be4d177958067", speed: 4, accuracy: 3 },
    Known { name: "small.en", bytes: 487614201, sha256: "c6138d6d58ecc8322097e0f987c32f1be8bb0a18532a3f88f734d1bbf9c41e5d", speed: 4, accuracy: 3 },
    Known { name: "base-q5_1", bytes: 59707625, sha256: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898", speed: 5, accuracy: 2 },
    Known { name: "base-q8_0", bytes: 81768585, sha256: "c577b9a86e7e048a0b7eada054f4dd79a56bbfa911fbdacf900ac5b567cbb7d9", speed: 5, accuracy: 2 },
    Known { name: "base", bytes: 147951465, sha256: "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe", speed: 5, accuracy: 2 },
    Known { name: "base.en-q5_1", bytes: 59721011, sha256: "4baf70dd0d7c4247ba2b81fafd9c01005ac77c2f9ef064e00dcf195d0e2fdd2f", speed: 5, accuracy: 2 },
    Known { name: "base.en-q8_0", bytes: 81781811, sha256: "a4d4a0768075e13cfd7e19df3ae2dbc4a68d37d36a7dad45e8410c9a34f8c87e", speed: 5, accuracy: 2 },
    Known { name: "base.en", bytes: 147964211, sha256: "a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002", speed: 5, accuracy: 2 },
    Known { name: "tiny-q5_1", bytes: 32152673, sha256: "818710568da3ca15689e31a743197b520007872ff9576237bda97bd1b469c3d7", speed: 5, accuracy: 1 },
    Known { name: "tiny-q8_0", bytes: 43537433, sha256: "c2085835d3f50733e2ff6e4b41ae8a2b8d8110461e18821b09a15c40c42d1cca", speed: 5, accuracy: 1 },
    Known { name: "tiny", bytes: 77691713, sha256: "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21", speed: 5, accuracy: 1 },
    Known { name: "tiny.en-q5_1", bytes: 32166155, sha256: "c77c5766f1cef09b6b7d47f21b546cbddd4157886b3b5d6d4f709e91e66c7c2b", speed: 5, accuracy: 1 },
    Known { name: "tiny.en-q8_0", bytes: 43550795, sha256: "5bc2b3860aa151a4c6e7bb095e1fcce7cf12c7b020ca08dcec0c6d018bb7dd94", speed: 5, accuracy: 1 },
    Known { name: "tiny.en", bytes: 77704715, sha256: "921e4cf8686fdd993dcd081a5da5b6c365bfde1162e72b08d75ac75289920b1f", speed: 5, accuracy: 1 },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ModelState {
    /// Its file is in place.
    Installed,
    /// It is being fetched now.
    Downloading,
    /// A cut download left a part of it.
    Partial,
    Missing,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct VoiceModel {
    pub name: String,
    /// Its size when complete; of a model the list does not know, the size of its file.
    pub bytes: u32,
    /// Marks from 1 to 5, the CLI's for a whisper model; 0 for a model the list does not know.
    pub speed: u8,
    pub accuracy: u8,
    /// Whether the list knows it, and so can fetch it.
    pub known: bool,
    pub state: ModelState,
    /// The bytes on disk of a download that runs or was cut.
    pub received: u32,
    /// Why its last download ended without the model, until the next try.
    pub problem: Option<String>,
    /// The languages it hears; none stands for every language of whisper.
    pub languages: Vec<String>,
    /// It tells the language by itself.
    pub detects: bool,
    /// It can translate what it hears to English.
    pub translates: bool,
    /// What the model is published under; empty for a model the list does not know.
    pub license: String,
}

/// The file model `name` is published and kept as.
fn file_name(name: &str) -> String {
    gguf(name).map_or_else(|| format!("ggml-{name}.bin"), Gguf::file_name)
}

/// Where model `name` sits, as in the CLI.
pub(super) fn file(home: &Path, name: &str) -> PathBuf {
    home.join(".agents/models").join(file_name(name))
}

/// Where a download of the model at `path` is kept until it is whole: the CLI's own name, so either resumes the other's.
pub(super) fn part_of(path: &Path) -> PathBuf {
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    part.into()
}

/// Whisper hears every language, except by a model made for English alone.
fn whisper_languages(name: &str) -> Vec<String> {
    if name.contains(".en") { vec!["en".into()] } else { Vec::new() }
}

pub(super) fn whisper_translates(name: &str) -> bool {
    !name.contains(".en") && !name.contains("turbo")
}

/// The downloads that run, and why the last try of a model ended without it.
#[derive(Clone, Default)]
pub(super) struct Downloads(Arc<Mutex<Inner>>);

#[derive(Default)]
struct Inner {
    /// The flag that ends each running download.
    running: HashMap<String, Arc<AtomicBool>>,
    problems: HashMap<String, String>,
}

impl Downloads {
    /// Starts fetching `name` on a thread of its own, unless it is here already or on its way. Once here `chosen` makes
    /// it the model in use, as the CLI does.
    pub(super) fn start(&self, home: &Path, curl: Option<&Path>, name: &str, chosen: Use) -> Result<(), String> {
        let model = every().find(|model| model.name == name).ok_or_else(|| format!("{name} is not a model Agent can download."))?;
        let path = file(home, model.name);
        if path.is_file() {
            return Ok(());
        }
        let cached = existing::candidates(home, model);
        let curl = curl.map(Path::to_path_buf);
        if cached.is_empty() && curl.is_none() {
            return Err("Downloading a model needs curl, and this device has none.".into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut inner = self.0.lock().unwrap();
            if inner.running.contains_key(model.name) {
                return Ok(());
            }
            inner.running.insert(model.name.to_string(), cancel.clone());
            inner.problems.remove(model.name);
        }
        let (downloads, home) = (self.clone(), home.to_path_buf());
        let url = gguf(model.name).map_or_else(|| format!("{MODELS_URL}/{}", file_name(model.name)), Gguf::url);
        std::thread::spawn(move || {
            let install = || -> Result<(), String> {
                for source in cached {
                    if cancel.load(Ordering::Relaxed) {
                        return Err("Import cancelled.".into());
                    }
                    if existing::install(&home, &source, model, &cancel).is_ok() {
                        return Ok(());
                    }
                }
                if cancel.load(Ordering::Relaxed) {
                    return Err("Download cancelled.".into());
                }
                let curl = curl.as_deref().ok_or("Could not verify the cached model. Install curl to download a fresh copy.")?;
                download(curl, &url, &path, model, &cancel)
            };
            let result = install().and_then(|()| chosen(model.name));
            let mut inner = downloads.0.lock().unwrap();
            inner.running.remove(model.name);
            // A cancel is what the user asked for, not a problem to show.
            if let Err(problem) = result
                && !cancel.load(Ordering::Relaxed)
            {
                inner.problems.insert(model.name.to_string(), problem);
            }
        });
        Ok(())
    }

    /// Ends the fetch of `name`, if one runs; its thread removes the part.
    pub(super) fn cancel(&self, name: &str) {
        if let Some(cancel) = self.0.lock().unwrap().running.get(name) {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    fn running(&self, name: &str) -> bool {
        self.0.lock().unwrap().running.contains_key(name)
    }
}

/// The models for the window: the CLI's list in its order, the others, then the files of the models folder the list does not know,
/// and last the model in use if it is neither.
pub(super) fn list(home: Option<&Path>, chosen: &str, downloads: &Downloads) -> Vec<VoiceModel> {
    let inner = downloads.0.lock().unwrap();
    let size = |path: &Path| std::fs::metadata(path).ok().filter(|meta| meta.is_file()).map(|meta| meta.len());
    let short = |bytes: u64| u32::try_from(bytes).unwrap_or(u32::MAX);
    let mut models = Vec::new();
    for model in every() {
        let gguf = gguf(model.name);
        let path = home.map(|home| file(home, model.name));
        let installed = path.as_deref().and_then(size).is_some();
        let received = path.as_deref().and_then(|path| size(&part_of(path))).unwrap_or(0);
        let state = if installed {
            ModelState::Installed
        } else if inner.running.contains_key(model.name) {
            ModelState::Downloading
        } else if received > 0 {
            ModelState::Partial
        } else {
            ModelState::Missing
        };
        models.push(VoiceModel {
            name: model.name.to_string(),
            bytes: short(model.bytes),
            speed: model.speed,
            accuracy: model.accuracy,
            known: true,
            state,
            received: if installed { 0 } else { short(received) },
            problem: inner.problems.get(model.name).cloned(),
            languages: gguf.map(|gguf| gguf.languages.split(' ').map(str::to_string).collect()).unwrap_or_else(|| whisper_languages(model.name)),
            detects: gguf.map_or(!model.name.contains(".en"), |gguf| gguf.detects),
            translates: gguf.map_or_else(|| whisper_translates(model.name), |gguf| gguf.translates),
            license: gguf.map_or("MIT", |gguf| gguf.license).to_string(),
        });
    }
    let unknown = |name: String, bytes: u64, state: ModelState| VoiceModel {
        languages: whisper_languages(&name),
        detects: !name.contains(".en"),
        translates: whisper_translates(&name),
        name,
        bytes: short(bytes),
        speed: 0,
        accuracy: 0,
        known: false,
        state,
        received: 0,
        problem: None,
        license: String::new(),
    };
    if let Some(home) = home {
        let mut others = Vec::new();
        for entry in std::fs::read_dir(home.join(".agents/models")).into_iter().flatten().flatten() {
            let Ok(file_name) = entry.file_name().into_string() else { continue };
            let Some(name) = file_name.strip_prefix("ggml-").and_then(|rest| rest.strip_suffix(".bin")) else { continue };
            // The folder also keeps the voice-activity model of the CLI's video tool, which is no whisper model.
            if name.starts_with("silero") || !super::plain(name, 64) || every().any(|model| model.name == name) {
                continue;
            }
            if let Some(bytes) = size(&entry.path()) {
                others.push((name.to_string(), bytes));
            }
        }
        others.sort();
        models.extend(others.into_iter().map(|(name, bytes)| unknown(name, bytes, ModelState::Installed)));
    }
    if !models.iter().any(|model| model.name == chosen) {
        models.push(unknown(chosen.to_string(), 0, ModelState::Missing));
    }
    models
}

/// Removes model `name` and what a cut download left of it. The model in use stays, and so does the one of the CLI,
/// `shared`: another is picked first, as in the CLI.
pub(super) fn delete(home: &Path, chosen: &str, shared: &str, name: &str, downloads: &Downloads) -> Result<(), String> {
    if !super::plain(name, 64) {
        return Err(format!("{name} is not a model's name."));
    }
    if name == chosen {
        return Err(format!("{name} is in use. Pick another model first."));
    }
    let path = file(home, name);
    if name == shared && path.is_file() {
        return Err(format!("/voice in the Agent CLI uses {name}. Pick another model there first."));
    }
    if downloads.running(name) {
        return Err(format!("{name} is being downloaded. Cancel the download first."));
    }
    for target in [part_of(&path), path] {
        if let Err(error) = std::fs::remove_file(&target)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(format!("Cannot delete {}: {error}", target.display()));
        }
    }
    downloads.0.lock().unwrap().problems.remove(name);
    Ok(())
}

const VAD: Known = Known { name: "silero-v5.1.2", bytes: 885098, sha256: "29940d98d42b91fbd05ce489f3ecf7c72f0a42f027e4875919a28fb4c04ea2cf", speed: 0, accuracy: 0 };
pub(super) fn verified_vad(home: &Path) -> Option<PathBuf> {
    let path = file(home, VAD.name);
    if !path.metadata().is_ok_and(|m| m.is_file() && m.len() == VAD.bytes) {
        return None;
    }
    let (size, digest) = digest(&path, &AtomicBool::new(false)).ok()??;
    (size == VAD.bytes && digest == VAD.sha256).then_some(path)
}

pub(super) fn install_vad(home: &Path, curl: &Path) -> Result<(), String> {
    // Stage separately to avoid racing another window or a CLI download.
    let path = file(home, VAD.name);
    if path.exists() {
        return Err("The existing Silero VAD file differs from the published model.".into());
    }
    let stage = tempfile::tempdir().map_err(|e| e.to_string())?;
    let source = stage.path().join("vad.bin");
    let cancel = AtomicBool::new(false);
    download(curl, "https://huggingface.co/ggml-org/whisper-vad/resolve/main/ggml-silero-v5.1.2.bin", &source, &VAD, &cancel)?;
    existing::install(home, &source, &VAD, &cancel)
}

/// Fetches `model` from `url` to `path` with `curl`. The part stays after a cut transfer, for the next try; it goes
/// after a cancel and when what arrived is not the model.
pub(super) fn download(curl: &Path, url: &str, path: &Path, model: &Known, cancel: &AtomicBool) -> Result<(), String> {
    let cancelled = || format!("Cancelled the download of {}.", model.name);
    let dir = path.parent().ok_or_else(|| format!("{} has no folder.", path.display()))?;
    std::fs::create_dir_all(dir).map_err(|error| format!("Cannot create {}: {error}", dir.display()))?;
    let part = part_of(path);
    let mut have = std::fs::metadata(&part).map(|meta| meta.len()).unwrap_or(0);
    if have > model.bytes {
        // More than the whole model: not a part of it.
        std::fs::remove_file(&part).map_err(|error| format!("Cannot delete {}: {error}", part.display()))?;
        have = 0;
    }
    if have < model.bytes {
        let mut command = Command::new(curl);
        // https only, also after a redirect; a minute without a byte is a dead connection, and the part stays.
        command.args(["--fail", "--location", "--silent", "--show-error", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "30", "--speed-limit", "1", "--speed-time", "60"]);
        if have > 0 {
            command.arg("--continue-at").arg(have.to_string());
        }
        command.arg("--output").arg(&part).arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|error| format!("Cannot run {}: {error}", curl.display()))?;
        let status = loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&part);
                return Err(cancelled());
            }
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => std::thread::sleep(TICK),
                Err(error) => return Err(format!("Cannot wait for {}: {error}", curl.display())),
            }
        };
        if !status.success() {
            // With --silent --show-error curl says one line, far less than a pipe holds.
            let mut said = String::new();
            if let Some(mut stderr) = child.stderr.take() {
                let _ = stderr.read_to_string(&mut said);
            }
            if status.code() == Some(CANNOT_RESUME) {
                let _ = std::fs::remove_file(&part);
            }
            let said = said.lines().next_back().unwrap_or_default().trim().trim_start_matches("curl: ");
            let why = if said.is_empty() { String::new() } else { format!(": {said}") };
            return Err(format!("The download of {} stopped{why}. Download it again to go on from where it stopped.", model.name));
        }
    }
    let Some((received, sha256)) = digest(&part, cancel)? else {
        let _ = std::fs::remove_file(&part);
        return Err(cancelled());
    };
    if received != model.bytes || sha256 != model.sha256 {
        let _ = std::fs::remove_file(&part);
        return Err(format!("The download of {} does not match its published size and SHA-256, so it was deleted.", model.name));
    }
    std::fs::rename(&part, path).map_err(|error| format!("Cannot move {} into place: {error}", part.display()))
}

/// The size of the file at `path` and its SHA-256 in hex; None when `cancel` is set before its end.
pub(super) fn digest(path: &Path, cancel: &AtomicBool) -> Result<Option<(u64, String)>, String> {
    let failed = |error: std::io::Error| format!("Cannot read {}: {error}", path.display());
    let mut file = std::fs::File::open(path).map_err(failed)?;
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    let mut chunk = vec![0u8; 1 << 20];
    let mut bytes = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let read = file.read(&mut chunk).map_err(failed)?;
        if read == 0 {
            break;
        }
        hash.update(&chunk[..read]);
        bytes += read as u64;
    }
    Ok(Some((bytes, hash.finish().as_ref().iter().map(|byte| format!("{byte:02x}")).collect())))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SHA-256 of the five bytes `hello`.
    const HELLO: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    #[cfg(unix)]
    const TEST_MODEL: Known = Known { name: "test", bytes: 5, sha256: HELLO, speed: 5, accuracy: 1 };

    fn home() -> tempfile::TempDir {
        tempfile::Builder::new().prefix("ade-t3-6517-media-models-").tempdir().unwrap()
    }

    /// For a download that must not end with a model in use.
    fn unused() -> Use {
        Box::new(|name| panic!("{name} was chosen"))
    }

    fn row<'a>(models: &'a [VoiceModel], name: &str) -> &'a VoiceModel {
        models.iter().find(|model| model.name == name).unwrap_or_else(|| panic!("{name} is listed"))
    }

    /// A model as a row of the CLI's table.
    fn written(Known { name, bytes, sha256, speed, accuracy }: &Known) -> String {
        format!("WhisperModel {{ name: \"{name}\", bytes: {bytes}, sha256: \"{sha256}\", speed: {speed}, accuracy: {accuracy} }}")
    }

    #[test]
    fn the_list_is_the_clis() {
        let cli = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cli/src");
        let read = |source: &str| std::fs::read_to_string(cli.join(source)).unwrap_or_else(|error| panic!("the CLI's {source} is needed beside ade/ to compare the model list with: {error}"));
        let source = read("tui/voice_models.rs");
        // The table alone: the CLI's tests build a model of their own further down, and that one is no row of the list.
        let table = source.split_once("const WHISPER_MODELS: [WhisperModel; ").and_then(|(_, rest)| rest.split_once("];")).map(|(table, _)| table);
        let (length, rows) = table.and_then(|table| table.split_once("] = [")).expect("the CLI declares WHISPER_MODELS as one table");
        assert_eq!(length.parse::<usize>(), Ok(KNOWN.len()));
        let theirs: Vec<&str> = rows.lines().map(|line| line.trim().trim_end_matches(',')).filter(|line| !line.is_empty()).collect();
        let ours: Vec<String> = KNOWN.iter().map(written).collect();
        // The same rows in the same order: none more, none fewer, none changed.
        assert_eq!(theirs, ours);
        assert_eq!(theirs.len(), KNOWN.len());
        assert!(read("tools/video.rs").contains(&format!("WHISPER_MODELS_URL: &str = \"{MODELS_URL}\"")));
        // Every size fits the number the window gets.
        assert!(KNOWN.iter().all(|model| u32::try_from(model.bytes).is_ok()));
    }

    #[test]
    fn a_model_sits_where_the_cli_keeps_it() {
        let path = file(Path::new("/home/user"), "base.en");
        assert_eq!(path, Path::new("/home/user/.agents/models/ggml-base.en.bin"));
        assert_eq!(part_of(&path), Path::new("/home/user/.agents/models/ggml-base.en.bin.part"));
        // The others keep the name they are published under, which Handy and the Hugging Face cache keep too.
        let path = file(Path::new("/home/user"), "parakeet-tdt-0.6b-v3");
        assert_eq!(path, Path::new("/home/user/.agents/models/parakeet-tdt-0.6b-v3-Q8_0.gguf"));
        assert_eq!(part_of(&path), Path::new("/home/user/.agents/models/parakeet-tdt-0.6b-v3-Q8_0.gguf.part"));
    }

    #[test]
    fn the_page_sees_what_is_here_what_is_cut_and_what_is_missing() {
        let home = home();
        let models = home.path().join(".agents/models");
        std::fs::create_dir_all(&models).unwrap();
        std::fs::write(models.join("ggml-tiny.bin"), "model").unwrap();
        std::fs::write(models.join("ggml-base.bin.part"), "half").unwrap();
        std::fs::write(models.join("ggml-my-own.bin"), "custom").unwrap();
        std::fs::write(models.join("ggml-silero-v5.1.2.bin"), "vad").unwrap();
        std::fs::write(models.join("notes.txt"), "").unwrap();
        let downloads = Downloads::default();
        downloads.0.lock().unwrap().running.insert("small".into(), Arc::new(AtomicBool::new(false)));
        downloads.0.lock().unwrap().problems.insert("base".into(), "The download of base stopped.".into());
        let listed = list(Some(home.path()), "tiny", &downloads);
        let names: Vec<&str> = listed.iter().map(|model| model.name.as_str()).collect();
        let mut expected: Vec<&str> = every().map(|model| model.name).collect();
        expected.push("my-own");
        assert_eq!(names, expected);
        let tiny = row(&listed, "tiny");
        assert_eq!((tiny.state, tiny.bytes, tiny.received, tiny.known, tiny.speed, tiny.accuracy), (ModelState::Installed, 77691713, 0, true, 5, 1));
        let base = row(&listed, "base");
        assert_eq!((base.state, base.received, base.problem.as_deref()), (ModelState::Partial, 4, Some("The download of base stopped.")));
        assert_eq!(row(&listed, "small").state, ModelState::Downloading);
        assert_eq!(row(&listed, "large-v3").state, ModelState::Missing);
        assert_eq!(row(&listed, "large-v3").bytes, 3095033483);
        assert_eq!(
            *row(&listed, "my-own"),
            VoiceModel {
                name: "my-own".into(),
                bytes: 6,
                speed: 0,
                accuracy: 0,
                known: false,
                state: ModelState::Installed,
                received: 0,
                problem: None,
                languages: vec![],
                detects: true,
                translates: true,
                license: String::new()
            }
        );
        // A model named in settings.json that is neither listed nor here is still shown, as missing.
        let named = list(Some(home.path()), "distil-large", &downloads);
        assert_eq!(
            *named.last().unwrap(),
            VoiceModel {
                name: "distil-large".into(),
                bytes: 0,
                speed: 0,
                accuracy: 0,
                known: false,
                state: ModelState::Missing,
                received: 0,
                problem: None,
                languages: vec![],
                detects: true,
                translates: true,
                license: String::new()
            }
        );
        // What a model hears comes from the list: Whisper every language but by its English models, the others theirs.
        let hears = |name: &str| (row(&listed, name).languages.join(" "), row(&listed, name).detects, row(&listed, name).translates, row(&listed, name).license.as_str());
        assert_eq!(hears("tiny"), (String::new(), true, true, "MIT"));
        assert_eq!(hears("tiny.en"), ("en".into(), false, false, "MIT"));
        assert_eq!(hears("large-v3-turbo"), (String::new(), true, false, "MIT"));
        assert_eq!(hears("moonshine-tiny"), ("en".into(), false, false, "MIT"));
        assert_eq!(hears("canary-180m-flash"), ("en de es fr".into(), false, true, "CC BY 4.0"));
        // Without a home nothing is here.
        assert!(list(None, "tiny", &Downloads::default()).iter().all(|model| model.state == ModelState::Missing));
    }

    #[test]
    fn deleting_keeps_the_model_in_use_and_a_running_download() {
        let home = home();
        let models = home.path().join(".agents/models");
        std::fs::create_dir_all(&models).unwrap();
        for name in ["ggml-tiny.bin", "ggml-base.bin", "ggml-base.bin.part", "ggml-small.bin.part"] {
            std::fs::write(models.join(name), "x").unwrap();
        }
        let downloads = Downloads::default();
        downloads.0.lock().unwrap().problems.insert("base".into(), "stopped".into());
        assert_eq!(delete(home.path(), "tiny", "tiny", "tiny", &downloads), Err("tiny is in use. Pick another model first.".to_string()));
        assert_eq!(delete(home.path(), "tiny", "tiny", "../tiny", &downloads), Err("../tiny is not a model's name.".to_string()));
        downloads.0.lock().unwrap().running.insert("small".into(), Arc::new(AtomicBool::new(false)));
        assert_eq!(delete(home.path(), "tiny", "tiny", "small", &downloads), Err("small is being downloaded. Cancel the download first.".to_string()));
        assert_eq!(delete(home.path(), "tiny", "tiny", "base", &downloads), Ok(()));
        assert!(models.join("ggml-tiny.bin").is_file() && models.join("ggml-small.bin.part").is_file());
        assert!(!models.join("ggml-base.bin").exists() && !models.join("ggml-base.bin.part").exists());
        assert!(downloads.0.lock().unwrap().problems.is_empty());
        // The CLI's own model stays while this app uses another.
        std::fs::write(models.join("moonshine-tiny-Q8_0.gguf"), "x").unwrap();
        assert_eq!(delete(home.path(), "moonshine-tiny", "tiny", "tiny", &downloads), Err("/voice in the Agent CLI uses tiny. Pick another model there first.".to_string()));
        assert_eq!(delete(home.path(), "tiny", "tiny", "moonshine-tiny", &downloads), Ok(()));
        assert!(models.join("ggml-tiny.bin").is_file() && !models.join("moonshine-tiny-Q8_0.gguf").exists());
        // Nothing to delete is no failure.
        assert_eq!(delete(home.path(), "tiny", "tiny", "medium", &downloads), Ok(()));
    }

    #[test]
    fn a_download_asks_only_for_a_listed_model_and_needs_curl() {
        let home = home();
        let downloads = Downloads::default();
        assert_eq!(downloads.start(home.path(), None, "my-own", unused()), Err("my-own is not a model Agent can download.".to_string()));
        assert_eq!(downloads.start(home.path(), None, "tiny", unused()), Err("Downloading a model needs curl, and this device has none.".to_string()));
        assert!(downloads.0.lock().unwrap().running.is_empty());
        // A model that is here already is not fetched again, whatever curl there is.
        std::fs::create_dir_all(home.path().join(".agents/models")).unwrap();
        std::fs::write(home.path().join(".agents/models/ggml-tiny.bin"), "model").unwrap();
        assert_eq!(downloads.start(home.path(), None, "tiny", unused()), Ok(()));
        assert!(downloads.0.lock().unwrap().running.is_empty());
        // Cancelling what does not run is nothing.
        downloads.cancel("tiny");
    }

    #[test]
    fn the_digest_is_sha256_in_hex_and_stops_when_cancelled() {
        let home = home();
        let greeting = home.path().join("hello");
        std::fs::write(&greeting, "hello").unwrap();
        assert_eq!(digest(&greeting, &AtomicBool::new(false)), Ok(Some((5, HELLO.to_string()))));
        assert_eq!(digest(&greeting, &AtomicBool::new(true)), Ok(None));
        assert!(digest(&home.path().join("missing"), &AtomicBool::new(false)).unwrap_err().starts_with("Cannot read "));
    }

    /// The downloads below run a shell script in place of curl: nothing here reaches a network.
    #[cfg(unix)]
    mod with_a_fake_curl {
        use std::os::unix::fs::PermissionsExt as _;

        use super::*;

        /// A curl that writes the five bytes beside it to `--output`, from `--continue-at` on, and notes what it was
        /// asked. The file `mode` beside it makes it fail half way (`cut`), not resume (`norange`) or never end
        /// (`hang`).
        const CURL: &str = r#"#!/bin/sh
dir=$(dirname "$0")
echo "$*" >> "$dir/asked"
out=
from=0
while [ $# -gt 0 ]; do
  case "$1" in
    --output) out=$2; shift ;;
    --continue-at) from=$2; shift ;;
  esac
  shift
done
case "$(cat "$dir/mode" 2>/dev/null)" in
  cut) printf hel > "$out"; echo "curl: (18) transfer closed with 2 bytes remaining to read" >&2; exit 18 ;;
  norange) echo "curl: (33) HTTP server does not seem to support byte ranges. Cannot resume." >&2; exit 33 ;;
  hang) printf he > "$out"; exec sleep 30 ;;
  *) tail -c "+$((from + 1))" "$dir/body" >> "$out" ;;
esac
"#;

        struct Fixture {
            dir: tempfile::TempDir,
            curl: PathBuf,
            path: PathBuf,
        }

        impl Fixture {
            fn new(body: &str) -> Fixture {
                let dir = home();
                let curl = dir.path().join("curl");
                std::fs::write(&curl, CURL).unwrap();
                std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
                std::fs::write(dir.path().join("body"), body).unwrap();
                let path = file(dir.path(), TEST_MODEL.name);
                Fixture { dir, curl, path }
            }

            fn mode(&self, mode: &str) {
                std::fs::write(self.dir.path().join("mode"), mode).unwrap();
            }

            fn asked(&self) -> Vec<String> {
                std::fs::read_to_string(self.dir.path().join("asked")).unwrap_or_default().lines().map(str::to_string).collect()
            }

            fn fetch(&self, cancel: &AtomicBool) -> Result<(), String> {
                download(&self.curl, "https://models.invalid/ggml-test.bin", &self.path, &TEST_MODEL, cancel)
            }

            fn part(&self) -> PathBuf {
                part_of(&self.path)
            }
        }

        #[test]
        fn a_download_lands_only_whole_and_as_published() {
            let fixture = Fixture::new("hello");
            assert_eq!(fixture.fetch(&AtomicBool::new(false)), Ok(()));
            assert_eq!(std::fs::read_to_string(&fixture.path).unwrap(), "hello");
            assert!(!fixture.part().exists());
            let asked = fixture.asked();
            assert_eq!(asked.len(), 1, "{asked:?}");
            // https only, also after a redirect, and an end to a dead connection: asked of every transfer.
            const ALWAYS: &str = "--fail --location --silent --show-error --proto =https --proto-redir =https --connect-timeout 30 --speed-limit 1 --speed-time 60";
            assert_eq!(asked[0], format!("{ALWAYS} --output {} https://models.invalid/ggml-test.bin", fixture.part().display()));
        }

        #[test]
        fn what_is_not_the_published_model_is_deleted() {
            // Same size, other bytes; then one byte too many.
            for body in ["jello", "hello!"] {
                let fixture = Fixture::new(body);
                assert_eq!(fixture.fetch(&AtomicBool::new(false)), Err("The download of test does not match its published size and SHA-256, so it was deleted.".to_string()));
                assert!(!fixture.path.exists() && !fixture.part().exists(), "{body}");
            }
        }

        #[test]
        fn a_cut_download_keeps_its_part_and_the_next_try_goes_on_from_it() {
            let fixture = Fixture::new("hello");
            fixture.mode("cut");
            let stopped = "The download of test stopped: (18) transfer closed with 2 bytes remaining to read. Download it again to go on from where it stopped.";
            assert_eq!(fixture.fetch(&AtomicBool::new(false)), Err(stopped.to_string()));
            assert_eq!(std::fs::read_to_string(fixture.part()).unwrap(), "hel");
            assert!(!fixture.path.exists());
            fixture.mode("");
            assert_eq!(fixture.fetch(&AtomicBool::new(false)), Ok(()));
            assert_eq!(std::fs::read_to_string(&fixture.path).unwrap(), "hello");
            assert!(!fixture.part().exists());
            let asked = fixture.asked();
            assert!(asked[1].contains(&format!("--continue-at 3 --output {}", fixture.part().display())), "{asked:?}");
        }

        #[test]
        fn a_part_that_is_whole_is_checked_without_asking_and_one_too_long_is_fetched_anew() {
            let whole = Fixture::new("hello");
            std::fs::create_dir_all(whole.path.parent().unwrap()).unwrap();
            std::fs::write(whole.part(), "hello").unwrap();
            assert_eq!(whole.fetch(&AtomicBool::new(false)), Ok(()));
            assert!(whole.asked().is_empty());
            assert_eq!(std::fs::read_to_string(&whole.path).unwrap(), "hello");
            let long = Fixture::new("hello");
            std::fs::create_dir_all(long.path.parent().unwrap()).unwrap();
            std::fs::write(long.part(), "far too long").unwrap();
            assert_eq!(long.fetch(&AtomicBool::new(false)), Ok(()));
            assert_eq!(std::fs::read_to_string(&long.path).unwrap(), "hello");
            assert!(!long.asked()[0].contains("--continue-at"), "{:?}", long.asked());
        }

        #[test]
        fn a_server_that_cannot_resume_loses_the_part() {
            let fixture = Fixture::new("hello");
            std::fs::create_dir_all(fixture.path.parent().unwrap()).unwrap();
            std::fs::write(fixture.part(), "hel").unwrap();
            fixture.mode("norange");
            assert!(fixture.fetch(&AtomicBool::new(false)).unwrap_err().starts_with("The download of test stopped: (33) "));
            assert!(!fixture.part().exists());
        }

        #[test]
        fn a_missing_curl_is_said_and_leaves_nothing() {
            let fixture = Fixture::new("hello");
            std::fs::remove_file(&fixture.curl).unwrap();
            assert!(fixture.fetch(&AtomicBool::new(false)).unwrap_err().starts_with("Cannot run "));
            assert!(!fixture.path.exists() && !fixture.part().exists());
        }

        #[test]
        fn a_cancel_ends_the_transfer_and_removes_the_part() {
            let fixture = Fixture::new("hello");
            fixture.mode("hang");
            let cancel = AtomicBool::new(false);
            std::thread::scope(|scope| {
                let fetching = scope.spawn(|| fixture.fetch(&cancel));
                let started = std::time::Instant::now();
                while !fixture.part().exists() {
                    assert!(started.elapsed() < Duration::from_secs(20), "the fake curl writes its first bytes");
                    std::thread::sleep(Duration::from_millis(20));
                }
                cancel.store(true, Ordering::Relaxed);
                assert_eq!(fetching.join().unwrap(), Err("Cancelled the download of test.".to_string()));
            });
            assert!(!fixture.path.exists() && !fixture.part().exists());
        }

        #[test]
        fn a_finished_download_becomes_the_model_in_use_and_a_failed_one_says_why() {
            // The list's own models are too large for a test, so this goes through the same steps the thread of
            // `Downloads::start` does: fetch, then choose.
            let fixture = Fixture::new("hello");
            let root = fixture.dir.path();
            std::fs::create_dir_all(root.join(".agents")).unwrap();
            std::fs::write(root.join(".agents/settings.json"), r#"{"model":"keep","voice_language":"pl"}"#).unwrap();
            fixture.fetch(&AtomicBool::new(false)).and_then(|()| crate::speech::set_voice(root, None, Some(TEST_MODEL.name))).unwrap();
            let settings: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(root.join(".agents/settings.json")).unwrap()).unwrap();
            assert_eq!(settings, serde_json::json!({ "model": "keep", "voice_language": "pl", "voice_model": "test" }));
            // A listed model whose transfer fails is a problem the window shows, and no download runs after it.
            let failing = Fixture::new("hello");
            failing.mode("cut");
            let downloads = Downloads::default();
            for name in ["tiny-q5_1", "moonshine-tiny"] {
                downloads.start(failing.dir.path(), Some(&failing.curl), name, unused()).unwrap();
                let started = std::time::Instant::now();
                while downloads.running(name) {
                    assert!(started.elapsed() < Duration::from_secs(20), "the failed download ends");
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            let listed = list(Some(failing.dir.path()), "tiny", &downloads);
            let model = row(&listed, "tiny-q5_1");
            assert_eq!((model.state, model.received), (ModelState::Partial, 3));
            assert!(model.problem.as_deref().unwrap().starts_with("The download of tiny-q5_1 stopped: (18) "), "{model:?}");
            let asked = failing.asked();
            assert_eq!(asked[0].split(' ').next_back(), Some("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny-q5_1.bin"));
            // The others are fetched at the revision whose size and SHA-256 the list holds.
            assert_eq!(asked[1].split(' ').next_back(), Some(gguf("moonshine-tiny").unwrap().url().as_str()));
            assert_eq!(row(&listed, "moonshine-tiny").state, ModelState::Partial);
        }
    }
}
