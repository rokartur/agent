use super::*;
use std::path::Path;

/// A model from ggerganov/whisper.cpp on Hugging Face; size and SHA-256 as its LFS pointer lists them.
/// `speed` and `accuracy` run 1 to 5, measured through /voice's whisper-server on an M1 Max with Polish clips: a 5 s
/// clip took 0.06 s on tiny, 0.16 s on small, 0.25 s on turbo, 0.35 s on medium and 0.57 s on large-v3. Quantized
/// variants of a model ran within 10% of each other and wrote the same text.
pub(super) struct WhisperModel {
    pub name: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
    pub speed: u8,
    pub accuracy: u8,
}

#[rustfmt::skip]
pub(super) const WHISPER_MODELS: [WhisperModel; 32] = [
    WhisperModel { name: "large-v3-turbo-q5_0", bytes: 574041195, sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2", speed: 3, accuracy: 4 },
    WhisperModel { name: "large-v3-turbo-q8_0", bytes: 874188075, sha256: "317eb69c11673c9de1e1f0d459b253999804ec71ac4c23c17ecf5fbe24e259a1", speed: 3, accuracy: 4 },
    WhisperModel { name: "large-v3-turbo", bytes: 1624555275, sha256: "1fc70f774d38eb169993ac391eea357ef47c88757ef72ee5943879b7e8e2bc69", speed: 3, accuracy: 4 },
    WhisperModel { name: "large-v3-q5_0", bytes: 1081140203, sha256: "d75795ecff3f83b5faa89d1900604ad8c780abd5739fae406de19f23ecd98ad1", speed: 1, accuracy: 5 },
    WhisperModel { name: "large-v3", bytes: 3095033483, sha256: "64d182b440b98d5203c4f9bd541544d84c605196c4f7b845dfa11fb23594d1e2", speed: 1, accuracy: 5 },
    WhisperModel { name: "large-v2-q5_0", bytes: 1080732091, sha256: "3a214837221e4530dbc1fe8d734f302af393eb30bd0ed046042ebf4baf70f6f2", speed: 1, accuracy: 4 },
    WhisperModel { name: "large-v2-q8_0", bytes: 1656129691, sha256: "fef54e6d898246a65c8285bfa83bd1807e27fadf54d5d4e81754c47634737e8c", speed: 1, accuracy: 4 },
    WhisperModel { name: "large-v2", bytes: 3094623691, sha256: "9a423fe4d40c82774b6af34115b8b935f34152246eb19e80e376071d3f999487", speed: 1, accuracy: 4 },
    WhisperModel { name: "medium-q5_0", bytes: 539212467, sha256: "19fea4b380c3a618ec4723c3eef2eb785ffba0d0538cf43f8f235e7b3b34220f", speed: 2, accuracy: 4 },
    WhisperModel { name: "medium-q8_0", bytes: 823369779, sha256: "42a1ffcbe4167d224232443396968db4d02d4e8e87e213d3ee2e03095dea6502", speed: 2, accuracy: 4 },
    WhisperModel { name: "medium", bytes: 1533763059, sha256: "6c14d5adee5f86394037b4e4e8b59f1673b6cee10e3cf0b11bbdbee79c156208", speed: 2, accuracy: 4 },
    WhisperModel { name: "medium.en-q5_0", bytes: 539225533, sha256: "76733e26ad8fe1c7a5bf7531a9d41917b2adc0f20f2e4f5531688a8c6cd88eb0", speed: 2, accuracy: 4 },
    WhisperModel { name: "medium.en-q8_0", bytes: 823382461, sha256: "43fa2cd084de5a04399a896a9a7a786064e221365c01700cea4666005218f11c", speed: 2, accuracy: 4 },
    WhisperModel { name: "medium.en", bytes: 1533774781, sha256: "cc37e93478338ec7700281a7ac30a10128929eb8f427dda2e865faa8f6da4356", speed: 2, accuracy: 4 },
    WhisperModel { name: "small-q5_1", bytes: 190085487, sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb", speed: 4, accuracy: 3 },
    WhisperModel { name: "small-q8_0", bytes: 264464607, sha256: "49c8fb02b65e6049d5fa6c04f81f53b867b5ec9540406812c643f177317f779f", speed: 4, accuracy: 3 },
    WhisperModel { name: "small", bytes: 487601967, sha256: "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b", speed: 4, accuracy: 3 },
    WhisperModel { name: "small.en-q5_1", bytes: 190098681, sha256: "bfdff4894dcb76bbf647d56263ea2a96645423f1669176f4844a1bf8e478ad30", speed: 4, accuracy: 3 },
    WhisperModel { name: "small.en-q8_0", bytes: 264477561, sha256: "67a179f608ea6114bd3fdb9060e762b588a3fb3bd00c4387971be4d177958067", speed: 4, accuracy: 3 },
    WhisperModel { name: "small.en", bytes: 487614201, sha256: "c6138d6d58ecc8322097e0f987c32f1be8bb0a18532a3f88f734d1bbf9c41e5d", speed: 4, accuracy: 3 },
    WhisperModel { name: "base-q5_1", bytes: 59707625, sha256: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898", speed: 5, accuracy: 2 },
    WhisperModel { name: "base-q8_0", bytes: 81768585, sha256: "c577b9a86e7e048a0b7eada054f4dd79a56bbfa911fbdacf900ac5b567cbb7d9", speed: 5, accuracy: 2 },
    WhisperModel { name: "base", bytes: 147951465, sha256: "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe", speed: 5, accuracy: 2 },
    WhisperModel { name: "base.en-q5_1", bytes: 59721011, sha256: "4baf70dd0d7c4247ba2b81fafd9c01005ac77c2f9ef064e00dcf195d0e2fdd2f", speed: 5, accuracy: 2 },
    WhisperModel { name: "base.en-q8_0", bytes: 81781811, sha256: "a4d4a0768075e13cfd7e19df3ae2dbc4a68d37d36a7dad45e8410c9a34f8c87e", speed: 5, accuracy: 2 },
    WhisperModel { name: "base.en", bytes: 147964211, sha256: "a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002", speed: 5, accuracy: 2 },
    WhisperModel { name: "tiny-q5_1", bytes: 32152673, sha256: "818710568da3ca15689e31a743197b520007872ff9576237bda97bd1b469c3d7", speed: 5, accuracy: 1 },
    WhisperModel { name: "tiny-q8_0", bytes: 43537433, sha256: "c2085835d3f50733e2ff6e4b41ae8a2b8d8110461e18821b09a15c40c42d1cca", speed: 5, accuracy: 1 },
    WhisperModel { name: "tiny", bytes: 77691713, sha256: "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21", speed: 5, accuracy: 1 },
    WhisperModel { name: "tiny.en-q5_1", bytes: 32166155, sha256: "c77c5766f1cef09b6b7d47f21b546cbddd4157886b3b5d6d4f709e91e66c7c2b", speed: 5, accuracy: 1 },
    WhisperModel { name: "tiny.en-q8_0", bytes: 43550795, sha256: "5bc2b3860aa151a4c6e7bb095e1fcce7cf12c7b020ca08dcec0c6d018bb7dd94", speed: 5, accuracy: 1 },
    WhisperModel { name: "tiny.en", bytes: 77704715, sha256: "921e4cf8686fdd993dcd081a5da5b6c365bfde1162e72b08d75ac75289920b1f", speed: 5, accuracy: 1 },
];

/// Languages the settings row cycles through; any other whisper code still works from settings.json.
pub(super) const VOICE_LANGUAGES: [&str; 12] = ["auto", "en", "pl", "de", "es", "fr", "it", "pt", "uk", "ru", "ja", "zh"];

/// A download in progress: the bytes on disk, and the flag ctrl+d sets to cancel it.
pub(super) struct VoiceDownload {
    pub received: u64,
    cancel: Arc<AtomicBool>,
}

impl App {
    fn voice_model_path(&self, name: &str) -> PathBuf {
        self.home.join(".agents").join(crate::tools::video::whisper_model_file(name))
    }

    pub(super) fn open_voice_models(&mut self) {
        let index = WHISPER_MODELS.iter().position(|model| model.name == self.settings.voice_model).unwrap_or(0);
        self.panel = Some(Panel::VoiceModels { query: Editor::new(), index, confirm: false });
    }

    pub(super) fn voice_models_key(&mut self, key: KeyEvent) {
        let Some(Panel::VoiceModels { query, index, confirm }) = self.panel.as_mut() else { return };
        let confirmed = std::mem::take(confirm);
        let matches = matching_voice_models(&query.text());
        let delete = key.code == KeyCode::Char('d') && key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => return self.panel = Some(Panel::Settings { row: Setting::VoiceModel, query: None, focus: SettingsFocus::List }),
            KeyCode::Up => return *index = index.saturating_sub(1),
            KeyCode::Down => return *index = (*index + 1).min(matches.len().saturating_sub(1)),
            KeyCode::Enter => {}
            _ if delete => {}
            _ => {
                if query.edit_key(key) {
                    *index = 0;
                }
                return;
            }
        }
        let Some(&model) = matches.get(*index) else { return };
        let path = self.voice_model_path(model.name);
        let part = path.with_extension("bin.part");
        let downloading = self.voice_downloads.get(model.name);
        if !delete {
            if path.exists() {
                self.use_voice_model(model.name);
                self.panel = Some(Panel::Settings { row: Setting::VoiceModel, query: None, focus: SettingsFocus::List });
            } else if downloading.is_none() {
                self.download_voice_model(model);
            }
            return;
        }
        if model.name == self.settings.voice_model {
            self.hint = Some(("In use: pick another model first".into(), Instant::now()));
            return;
        }
        if downloading.is_none() && !path.exists() && !part.exists() {
            return;
        }
        // Up to 3 GB that takes minutes to download again, so it takes a second press.
        if !confirmed {
            if let Some(Panel::VoiceModels { confirm, .. }) = self.panel.as_mut() {
                *confirm = true;
            }
            return;
        }
        if let Some(download) = downloading {
            // The download thread removes its part once it sees the flag.
            return download.cancel.store(true, Ordering::Relaxed);
        }
        for file in [&path, &part] {
            if let Err(e) = std::fs::remove_file(file)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                self.push(Item::Error(format!("Cannot delete {}: {e}", file.display())));
            }
        }
    }

    fn download_voice_model(&mut self, model: &'static WhisperModel) {
        let cancel = Arc::new(AtomicBool::new(false));
        self.voice_downloads.insert(model.name.to_string(), VoiceDownload { received: 0, cancel: cancel.clone() });
        let (path, events) = (self.voice_model_path(model.name), self.events.clone());
        std::thread::spawn(move || {
            let url = format!("{}/ggml-{}.bin", crate::tools::video::WHISPER_MODELS_URL, model.name);
            let report = |received| _ = events.send(Msg::VoiceDownload { name: model.name, received });
            let result = download(&url, &path, model, &cancel, &report);
            let _ = events.send(Msg::VoiceDownloaded { name: model.name, result });
        });
    }

    fn use_voice_model(&mut self, name: &str) {
        self.update_settings(|s| s.voice_model = name.to_string());
        // whisper.cpp ignores the language on these and writes English, whatever was said.
        if name.contains(".en") && !["en", "auto"].contains(&self.settings.voice_language.as_str()) {
            self.warn("voice", format!("{name} hears English only, so Voice language {} does not apply.", self.settings.voice_language));
        }
    }

    pub(super) fn voice_download_progress(&mut self, name: &str, received: u64) {
        if let Some(download) = self.voice_downloads.get_mut(name) {
            download.received = received;
        }
    }

    pub(super) fn voice_download_done(&mut self, name: &str, result: Result<(), String>) {
        let download = self.voice_downloads.remove(name).expect("a finished download was started");
        match result {
            _ if download.cancel.load(Ordering::Relaxed) => self.system("voice", format!("Cancelled the download of {name}.")),
            Ok(()) => {
                self.system("voice", format!("Downloaded {name}, /voice uses it now."));
                self.use_voice_model(name);
            }
            Err(e) => self.push(Item::Error(e)),
        }
    }

    /// The download progress of model `name` for its rows: running, or paused with a part on disk.
    pub(super) fn voice_download_state(&self, name: &str, bytes: u64) -> Option<Span> {
        if let Some(download) = self.voice_downloads.get(name) {
            return Some(span(format!("⬇ {}%  {}/{}", download.received * 100 / bytes, download.received / 1_000_000, size(bytes)), WARN));
        }
        let part = std::fs::metadata(self.voice_model_path(name).with_extension("bin.part")).ok()?;
        Some(span(format!("paused {}%  enter resumes", part.len() * 100 / bytes), WARN))
    }

    pub(super) fn voice_models_panel(&self, query: &Editor, index: &usize, confirm: &bool, width: usize) -> Vec<Line> {
        let matches = matching_voice_models(&query.text());
        let rows: Vec<list::Row> = matches
            .iter()
            .enumerate()
            .map(|(row, model)| {
                let mut right = vec![span("speed ", MUTED)];
                right.extend(meter(model.speed));
                right.push(span("  accuracy ", MUTED));
                right.extend(meter(model.accuracy));
                right.push(span(format!("  {:>7}  ", size(model.bytes)), MUTED));
                let downloading = self.voice_downloads.contains_key(model.name);
                right.push(if *confirm && row == *index {
                    span(if downloading { "ctrl+d again to cancel" } else { "ctrl+d again to delete" }, ERROR)
                } else if model.name == self.settings.voice_model && self.voice_model_path(model.name).exists() {
                    span("✓ in use", OK)
                } else if self.voice_model_path(model.name).exists() {
                    span("installed", BRIGHT.bold())
                } else {
                    self.voice_download_state(model.name, model.bytes).unwrap_or(span("", PLAIN))
                });
                if model.name.contains(".en") {
                    right.push(span("  English only", MUTED));
                }
                list::Row { left: model.name.to_string(), right }
            })
            .collect();
        let view = list::List {
            title: "Voice model".into(),
            tabs: &[],
            tab: 0,
            search: Some(query.field(None)),
            rows: &rows,
            selected: *index,
            empty: "No matching models.",
            hint: "type to search     ↑↓ navigate     enter use or download     ctrl+d delete or cancel     esc back",
        };
        view.render(width, PANEL_ROWS)
    }
}

pub(super) fn matching_voice_models(query: &str) -> Vec<&'static WhisperModel> {
    list::search(&WHISPER_MODELS, query, |model| model.name.to_string())
}

fn meter(filled: u8) -> Line {
    vec![span("●".repeat(filled.into()), PLAIN), span("○".repeat((5 - filled).into()), DIM)]
}

pub(super) fn size(bytes: u64) -> String {
    if bytes < 1_000_000_000 { format!("{} MB", bytes / 1_000_000) } else { format!("{:.1} GB", bytes as f64 / 1e9) }
}

/// Fetches into `<path>.part` and renames it into place only when its size and SHA-256 match `model`, so a cut or
/// tampered download never becomes the model. A cut transfer keeps its part for the next try to resume.
fn download(url: &str, path: &Path, model: &WhisperModel, cancel: &AtomicBool, report: &dyn Fn(u64)) -> Result<(), String> {
    let part = path.with_extension("bin.part");
    let fetched = fetch(url, &part, model, cancel, report);
    if cancel.load(Ordering::Relaxed) {
        let _ = std::fs::remove_file(&part);
        return Err(format!("Cancelled the download of {}.", model.name));
    }
    let (received, digest) = fetched.map_err(|e| format!("{e}. Enter on {} in /voice settings resumes the download.", model.name))?;
    if received != model.bytes || digest != model.sha256 {
        let _ = std::fs::remove_file(&part);
        return Err(format!("The download of {} does not match its published size and SHA-256, so it was deleted.", model.name));
    }
    std::fs::rename(&part, path).map_err(|e| format!("Cannot move {} into place: {e}", part.display()))
}

/// The bytes in `part` once the transfer ends, and their SHA-256 in hex.
fn fetch(url: &str, part: &Path, model: &WhisperModel, cancel: &AtomicBool, report: &dyn Fn(u64)) -> Result<(u64, String), String> {
    use std::io::{Read, Seek, Write};
    let dir = part.parent().expect("a model path has a directory");
    std::fs::create_dir_all(dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    // Write, not append: Windows refuses set_len on a file opened for appending.
    let mut file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(part).map_err(|e| format!("Cannot open {}: {e}", part.display()))?;
    let write_error = |e: std::io::Error| format!("Cannot write {}: {e}", part.display());
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    let mut received = 0;
    let mut chunk = vec![0u8; 1 << 20];
    loop {
        let read = file.read(&mut chunk).map_err(write_error)?;
        if read == 0 {
            break;
        }
        hash.update(&chunk[..read]);
        received += read as u64;
    }
    if received > model.bytes {
        file.set_len(0).and_then(|()| file.rewind()).map_err(write_error)?;
        (hash, received) = (ring::digest::Context::new(&ring::digest::SHA256), 0);
    }
    report(received);
    if received < model.bytes {
        if let Some(free) = crate::process::free_space(dir)
            && free < model.bytes - received
        {
            return Err(format!("Not enough disk space for {}: it needs {} more and {} is free", model.name, size(model.bytes - received), size(free)));
        }
        let http: ureq::Agent = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(30))).timeout_recv_response(Some(Duration::from_secs(60))).build().into();
        let mut request = http.get(url);
        if received > 0 {
            request = request.header("Range", format!("bytes={received}-"));
        }
        let response = request.call().map_err(|e| format!("Cannot download {url}: {e}"))?;
        let resumed = response.status() == 206;
        let content_range = response.headers().get("content-range").and_then(|value| value.to_str().ok()).unwrap_or_default();
        if resumed && !content_range.starts_with(&format!("bytes {received}-")) {
            return Err(format!("{url} answered with the range {content_range}, not from byte {received}"));
        }
        if received > 0 && !resumed {
            file.set_len(0).and_then(|()| file.rewind()).map_err(write_error)?;
            (hash, received) = (ring::digest::Context::new(&ring::digest::SHA256), 0);
        }
        let body = response.into_body().into_with_config().limit(model.bytes - received).reader();
        // No byte for a minute means a dead connection that never resets; the part stays for the next try.
        let mut body = crate::api::watched_body(body, cancel, Duration::from_secs(60));
        let mut reported = received;
        loop {
            let read = body.read(&mut chunk).map_err(|e| format!("Cannot download {url}: {e}"))?;
            if read == 0 {
                break;
            }
            file.write_all(&chunk[..read]).map_err(write_error)?;
            hash.update(&chunk[..read]);
            received += read as u64;
            // A message per percent, not per chunk: each one redraws the screen.
            if received - reported >= model.bytes / 100 {
                report(received);
                reported = received;
            }
        }
    }
    Ok((received, hash.finish().as_ref().iter().map(|byte| format!("{byte:02x}")).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    const HELLO: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    /// Answers one HTTP request with `answer` of its head, and returns the URL.
    fn serve_once(answer: fn(&str) -> Vec<u8>) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/model.bin", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut head = [0; 4096];
            let read = stream.read(&mut head).unwrap();
            stream.write_all(&answer(&String::from_utf8_lossy(&head[..read]).to_lowercase())).unwrap();
        });
        url
    }

    fn ok(body: &str) -> Vec<u8> {
        format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).into_bytes()
    }

    fn model() -> WhisperModel {
        WhisperModel { name: "test", bytes: 5, sha256: HELLO, speed: 1, accuracy: 1 }
    }

    fn scratch(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("agent-voice-models-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ggml-test.bin");
        (dir, path)
    }

    fn get(url: &str, path: &Path, cancel: bool) -> Result<(), String> {
        download(url, path, &model(), &AtomicBool::new(cancel), &|_| {})
    }

    #[test]
    fn a_download_lands_only_when_its_sha256_matches() {
        let (dir, path) = scratch("sha");
        let reported = std::sync::Mutex::new(Vec::new());
        download(&serve_once(|_| ok("hello")), &path, &model(), &AtomicBool::new(false), &|received| reported.lock().unwrap().push(received)).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"hello");
        assert_eq!(reported.lock().unwrap().last(), Some(&5));
        std::fs::remove_file(&path).unwrap();
        let error = get(&serve_once(|_| ok("hellx")), &path, false).unwrap_err();
        assert!(error.contains("does not match"), "{error}");
        assert!(!path.exists() && !path.with_extension("bin.part").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_cut_download_resumes_from_its_part() {
        let (dir, path) = scratch("resume");
        let error = get(&serve_once(|_| b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\nconnection: close\r\n\r\nhe".to_vec()), &path, false).unwrap_err();
        assert!(error.contains("resumes"), "{error}");
        assert_eq!(std::fs::read(path.with_extension("bin.part")).unwrap(), b"he");
        let resumed = |head: &str| {
            assert!(head.contains("range: bytes=2-"), "{head}");
            b"HTTP/1.1 206 Partial Content\r\ncontent-range: bytes 2-4/5\r\ncontent-length: 3\r\nconnection: close\r\n\r\nllo".to_vec()
        };
        get(&serve_once(resumed), &path, false).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"hello");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_server_that_ignores_the_range_starts_the_part_over() {
        let (dir, path) = scratch("no-range");
        std::fs::write(path.with_extension("bin.part"), "hx").unwrap();
        get(&serve_once(|_| ok("hello")), &path, false).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"hello");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_cancelled_download_drops_its_part() {
        let (dir, path) = scratch("cancel");
        std::fs::write(path.with_extension("bin.part"), "he").unwrap();
        let error = get(&serve_once(|_| b"HTTP/1.1 206 Partial Content\r\ncontent-range: bytes 2-4/5\r\ncontent-length: 3\r\n\r\nllo".to_vec()), &path, true).unwrap_err();
        assert!(error.starts_with("Cancelled"), "{error}");
        assert!(!path.exists() && !path.with_extension("bin.part").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_model_bigger_than_the_free_disk_space_is_refused_before_the_transfer() {
        let (dir, path) = scratch("disk");
        let huge = WhisperModel { bytes: 1 << 60, ..model() };
        let error = download("http://127.0.0.1:1/never", &path, &huge, &AtomicBool::new(false), &|_| {}).unwrap_err();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(error.starts_with("Not enough disk space for test"), "{error}");
    }

    #[test]
    fn every_catalog_model_has_a_unique_name_and_a_sha256() {
        for (at, model) in WHISPER_MODELS.iter().enumerate() {
            assert_eq!(model.sha256.len(), 64, "{}", model.name);
            assert!((1..=5).contains(&model.speed) && (1..=5).contains(&model.accuracy), "{}", model.name);
            assert!(WHISPER_MODELS[..at].iter().all(|other| other.name != model.name), "{}", model.name);
        }
        assert!(WHISPER_MODELS.iter().any(|model| model.name == crate::settings::DEFAULT_VOICE_MODEL));
        assert_eq!(matching_voice_models("small.en")[0].name, "small.en-q5_1");
    }
}
