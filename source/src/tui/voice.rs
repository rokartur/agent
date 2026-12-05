use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::Instant;

pub struct Recording {
    ffmpeg: Child,
    wav: PathBuf,
    whisper: Whisper,
    language: String,
    pub started: Instant,
}

/// A whisper-server started with the recording, so the model loads while the user speaks.
struct Whisper {
    server: Child,
    socket: PathBuf,
}

impl Drop for Whisper {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
        let _ = std::fs::remove_file(&self.socket);
    }
}

pub fn start(home: &Path, model: &str, language: &str) -> Result<Recording, String> {
    // ffmpeg's dshow input has no default microphone; it takes a device name.
    if cfg!(windows) {
        return Err("/voice does not work on Windows yet.".into());
    }
    let model = crate::tools::video::whisper_model(&home.join(".agents"), model)?;
    // In a private dir: on Linux a socket in the shared /tmp could be bound first by another user, who would hear the audio.
    let sockets = home.join(".agents/voice");
    crate::process::private_dir(&sockets)?;
    let socket = sockets.join(format!("{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&socket);
    let whisper = Whisper::start(&model, socket)?;
    // Unique per recording, and created here so ffmpeg -y overwrites our own file, never a planted link.
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock is after 1970").as_nanos();
    let wav = std::env::temp_dir().join(format!("agent-voice-{}-{nonce}.wav", std::process::id()));
    crate::process::private_file().write(true).create_new(true).open(&wav).map_err(|e| format!("Cannot create {}: {e}", wav.display()))?;
    let ffmpeg = crate::process::command("ffmpeg")
        .args(["-loglevel", "error", "-y"])
        .args(if cfg!(target_os = "macos") { ["-f", "avfoundation", "-i", ":default"] } else { ["-f", "pulse", "-i", "default"] })
        .args(["-ar", "16000", "-ac", "1"])
        .arg(&wav)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            let _ = std::fs::remove_file(&wav);
            format!("Cannot run ffmpeg: {e}")
        })?;
    Ok(Recording { ffmpeg, wav, whisper, language: language.to_string(), started: Instant::now() })
}

impl Recording {
    pub fn cancel(mut self) {
        let _ = self.ffmpeg.kill();
        let _ = self.ffmpeg.wait();
        let _ = std::fs::remove_file(&self.wav);
    }

    /// Blocks until whisper-server answers, so call it off the UI thread.
    pub fn transcribe(mut self) -> Result<String, String> {
        // ffmpeg writes the WAV header sizes only when it quits on "q", not on kill.
        let quit = self.ffmpeg.stdin.take().expect("stdin is piped").write_all(b"q");
        let status = self.ffmpeg.wait().map_err(|e| format!("ffmpeg: {e}"))?;
        let audio = std::fs::read(&self.wav);
        let _ = std::fs::remove_file(&self.wav);
        if quit.is_err() || !status.success() {
            return Err("Recording failed. Check that the terminal may use the microphone.".into());
        }
        let audio = audio.map_err(|e| format!("Cannot read the recording: {e}"))?;
        spoken_text(&self.whisper.transcribe(&audio, &self.language)?)
    }
}

impl Whisper {
    fn start(model: &Path, socket: PathBuf) -> Result<Whisper, String> {
        let server = crate::process::command("whisper-server")
            .arg("-m")
            .arg(model)
            .arg("--host")
            .arg(&socket)
            .arg("-nt")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Cannot run whisper-server: {e}. Install it: brew install whisper-cpp"))?;
        Ok(Whisper { server, socket })
    }

    fn transcribe(&mut self, wav: &[u8], language: &str) -> Result<String, String> {
        let boundary = format!("agent-voice-{}", crate::process::now_ms());
        let mut body = Vec::with_capacity(wav.len() + 1024);
        for (name, value) in [("language", language), ("response_format", "text"), ("audio_ctx", &audio_ctx(wav.len()).to_string())] {
            body.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes());
        }
        body.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"voice.wav\"\r\nContent-Type: audio/wav\r\n\r\n").as_bytes());
        body.extend(wav);
        body.extend(format!("\r\n--{boundary}--\r\n").as_bytes());
        let head = format!("POST /inference HTTP/1.1\r\nHost: localhost\r\nContent-Type: multipart/form-data; boundary={boundary}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
        let mut stream = self.connect()?;
        let mut response = Vec::new();
        stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&body)).and_then(|()| stream.read_to_end(&mut response)).map_err(|e| format!("whisper-server: {e}"))?;
        let response = String::from_utf8_lossy(&response);
        let (status, text) = response.split_once("\r\n\r\n").unwrap_or((&response, ""));
        // It answers a failed transcription with 200 and a JSON error.
        if !status.starts_with("HTTP/1.1 200") || text.starts_with("{\"error\"") {
            return Err(format!("whisper-server failed: {}", text.trim()));
        }
        Ok(text.to_string())
    }

    /// The socket appears once the model has loaded, under a second, so a short recording may wait for it.
    fn connect(&mut self) -> Result<crate::local_socket::Stream, String> {
        let deadline = Instant::now() + std::time::Duration::from_secs(60);
        loop {
            if let Ok(stream) = crate::local_socket::connect(&self.socket) {
                return Ok(stream);
            }
            if let Ok(Some(status)) = self.server.try_wait() {
                return Err(format!("whisper-server exited with {status} before it loaded the model."));
            }
            if Instant::now() > deadline {
                return Err("whisper-server did not load the model within 60 s.".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

/// The encoder's context in 20 ms frames: the clip plus 5 s, at least 10 s, at most the full 30 s window.
/// It encodes a 5 s clip 3x faster; a margin under ~3 s made large-v3-turbo repeat itself.
fn audio_ctx(wav_bytes: usize) -> usize {
    (wav_bytes / 640 + 250).clamp(512, 1500)
}

fn spoken_text(stdout: &str) -> Result<String, String> {
    let text = stdout.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() || text == "[BLANK_AUDIO]" {
        return Err("Heard nothing.".into());
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_segments_and_rejects_silence() {
        assert_eq!(spoken_text(" Cześć,\n sprawdź testy.\n").unwrap(), "Cześć, sprawdź testy.");
        assert!(spoken_text("\n [BLANK_AUDIO]\n").is_err());
        assert!(spoken_text("").is_err());
    }

    #[test]
    fn audio_ctx_covers_the_clip_with_a_margin() {
        assert_eq!(audio_ctx(32_000), 512);
        assert_eq!(audio_ctx(14 * 32_000), 950);
        assert_eq!(audio_ctx(60 * 32_000), 1500);
    }

    #[test]
    #[ignore = "needs macOS, ffmpeg, whisper-server and ~/.agents/models; run with --ignored"]
    fn transcribes_speech_through_whisper_server() {
        let model = crate::tools::video::whisper_model(&PathBuf::from(std::env::var("HOME").unwrap()).join(".agents"), crate::settings::DEFAULT_VOICE_MODEL).unwrap();
        let dir = std::env::temp_dir().join(format!("agent-voice-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (aiff, wav) = (dir.join("v.aiff"), dir.join("v.wav"));
        assert!(crate::process::command("say").args(["-v", "Zosia", "-o"]).arg(&aiff).arg("Sprawdź testy w katalogu source.").status().unwrap().success());
        assert!(crate::process::command("ffmpeg").args(["-loglevel", "error", "-y", "-i"]).arg(&aiff).args(["-ar", "16000", "-ac", "1"]).arg(&wav).status().unwrap().success());
        let mut whisper = Whisper::start(&model, dir.join("w.sock")).unwrap();
        let text = spoken_text(&whisper.transcribe(&std::fs::read(&wav).unwrap(), "pl").unwrap());
        drop(whisper);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(text.as_ref().unwrap().to_lowercase().contains("testy"), "{text:?}");
    }
}
