//! On-device voice dictation for the composer.
//!
//! macOS uses `SFSpeechRecognizer` with on-device recognition and caches availability so rendering the mic button never
//! queries `tccd` per frame. Windows and Linux report dictation unavailable and show no mic button.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::State;
use tauri::ipc::Channel;

/// How long `dictation_available` trusts its last answer before checking macOS again. Answering asks `tccd` over XPC
/// (~4 ms on Apple Silicon), so caching avoids per-frame stalls while still noticing permission changes in Settings.
const AVAILABILITY_TTL: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DictationEvent {
    Started,
    Level {
        level: f32,
    },
    Partial {
        text: String,
    },
    Final {
        text: String,
    },
    #[allow(dead_code)]
    Error {
        message: String,
    },
    Stopped,
}

struct ActiveSession {
    stop: Option<std::sync::mpsc::Sender<()>>,
}

impl Drop for ActiveSession {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

pub struct Speech {
    cached: Mutex<Option<(bool, Instant)>>,
    active: Mutex<Option<ActiveSession>>,
}

impl Speech {
    pub fn new() -> Self {
        Self { cached: Mutex::new(None), active: Mutex::new(None) }
    }

    fn available_with(&self, now: Instant, probe: impl FnOnce() -> bool) -> bool {
        let mut cached = self.cached.lock().unwrap();
        if let Some((available, read_at)) = *cached
            && now.saturating_duration_since(read_at) < AVAILABILITY_TTL
        {
            return available;
        }
        let available = probe();
        *cached = Some((available, now));
        available
    }

    pub fn is_available(&self) -> bool {
        self.available_with(Instant::now(), platform_available)
    }

    pub fn stop(&self) {
        let _ = self.active.lock().unwrap().take();
    }
}

#[tauri::command]
pub fn dictation_available(speech: State<Speech>) -> bool {
    speech.is_available()
}

#[tauri::command]
pub fn dictation_start(speech: State<Speech>, channel: Channel<DictationEvent>) -> Result<(), String> {
    speech.stop();
    if let Some(fake) = fake_transcript() {
        let session = start_fake(fake, channel);
        *speech.active.lock().unwrap() = Some(session);
        return Ok(());
    }
    let session = platform_start(channel)?;
    *speech.active.lock().unwrap() = Some(session);
    Ok(())
}

#[tauri::command]
pub fn dictation_stop(speech: State<Speech>) {
    speech.stop();
}

/// Deterministic dictation script for tests on macOS (`ADE_FAKE_DICTATION="spoken words"`).
fn fake_transcript() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        std::env::var("ADE_FAKE_DICTATION").ok().filter(|value| !value.trim().is_empty())
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

fn start_fake(text: String, channel: Channel<DictationEvent>) -> ActiveSession {
    let (stop_tx, stop_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = channel.send(DictationEvent::Started);
        let words: Vec<&str> = text.split_whitespace().collect();
        let partial = if words.len() > 1 { words[..words.len() - 1].join(" ") } else { text.clone() };
        let _ = channel.send(DictationEvent::Level { level: 0.45 });
        let _ = channel.send(DictationEvent::Partial { text: partial });
        let levels = [0.65_f32, 0.35, 0.72, 0.28];
        let mut tick = 0usize;
        while stop_rx.recv_timeout(Duration::from_millis(60)).is_err() {
            let _ = channel.send(DictationEvent::Level { level: levels[tick % levels.len()] });
            tick = tick.wrapping_add(1);
        }
        let _ = channel.send(DictationEvent::Final { text });
        let _ = channel.send(DictationEvent::Stopped);
    });
    ActiveSession { stop: Some(stop_tx) }
}

/// Root-mean-square amplitude of mono PCM samples normalized to `0.0..=1.0`.
#[cfg(any(target_os = "macos", test))]
fn rms_level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f32 = samples.iter().map(|&sample| sample * sample).sum();
    let rms = (sum_sq / samples.len() as f32).sqrt();
    // Speech typically sits around -24..-6 dBFS; scale so normal voice fills the meter clearly.
    (rms * 4.0).clamp(0.0, 1.0)
}

/// Linearly resamples mono `f32` audio at `source_rate` to 16 kHz mono `i16`.
#[cfg(any(target_os = "macos", test))]
struct Resampler {
    step: f64,
    position: f64,
    previous: f32,
}

#[cfg(any(target_os = "macos", test))]
impl Resampler {
    const TARGET_RATE: u32 = 16_000;

    fn new(source_rate: u32) -> Self {
        Self { step: source_rate.max(1) as f64 / Self::TARGET_RATE as f64, position: 0.0, previous: 0.0 }
    }

    fn push(&mut self, samples: &[f32]) -> Vec<i16> {
        if samples.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(((samples.len() as f64 / self.step) as usize) + 2);
        let len = samples.len() as f64;
        while self.position < len {
            let idx = self.position.floor() as isize;
            let frac = (self.position - idx as f64) as f32;
            let a = if idx <= 0 { self.previous } else { samples[(idx - 1) as usize] };
            let b = samples[(idx.max(0) as usize).min(samples.len() - 1)];
            let sample = (a + (b - a) * frac).clamp(-1.0, 1.0);
            out.push((sample * i16::MAX as f32).round() as i16);
            self.position += self.step;
        }
        self.position -= len;
        self.previous = *samples.last().unwrap_or(&self.previous);
        out
    }
}

#[cfg(not(target_os = "macos"))]
fn platform_available() -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
fn platform_start(_channel: Channel<DictationEvent>) -> Result<ActiveSession, String> {
    Err("Dictation is not supported on this platform.".into())
}

#[cfg(target_os = "macos")]
fn platform_available() -> bool {
    if fake_transcript().is_some() {
        return true;
    }
    macos::is_available()
}

#[cfg(target_os = "macos")]
fn platform_start(channel: Channel<DictationEvent>) -> Result<ActiveSession, String> {
    macos::start(channel)
}

#[cfg(target_os = "macos")]
mod macos {
    use std::sync::mpsc::{self, RecvTimeoutError};
    use std::time::{Duration, Instant};

    use block2::RcBlock;
    use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
    use cpal::{FromSample, Sample, SampleFormat, SizedSample, StreamConfig};
    use objc2::rc::Retained;
    use objc2::runtime::NSObjectProtocol as _;
    use objc2::{AnyThread as _, sel};
    use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
    use objc2_avf_audio::{AVAudioCommonFormat, AVAudioFormat, AVAudioPCMBuffer};
    use objc2_foundation::{NSBundle, NSError, NSString};
    use objc2_speech::{SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognitionTask, SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus};
    use tauri::ipc::Channel;

    use super::{ActiveSession, DictationEvent, Resampler, rms_level};

    const USAGE_DESCRIPTION_KEY: &str = "NSSpeechRecognitionUsageDescription";
    const NO_SPEECH_DOMAIN: &str = "kAFAssistantErrorDomain";
    const NO_SPEECH_CODE: isize = 1110;

    fn has_usage_description() -> bool {
        NSBundle::mainBundle().objectForInfoDictionaryKey(&NSString::from_str(USAGE_DESCRIPTION_KEY)).is_some()
    }

    fn is_speech_denied(status: SFSpeechRecognizerAuthorizationStatus) -> bool {
        status == SFSpeechRecognizerAuthorizationStatus::Denied || status == SFSpeechRecognizerAuthorizationStatus::Restricted
    }

    fn is_microphone_denied() -> bool {
        let Some(audio) = (unsafe { AVMediaTypeAudio }) else {
            return false;
        };
        let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) };
        status == AVAuthorizationStatus::Denied || status == AVAuthorizationStatus::Restricted
    }

    fn on_device_recognizer() -> Option<Retained<SFSpeechRecognizer>> {
        if !has_usage_description() {
            return None;
        }
        let recognizer = unsafe { SFSpeechRecognizer::init(SFSpeechRecognizer::alloc()) }?;
        let ok = unsafe { recognizer.isAvailable() && recognizer.supportsOnDeviceRecognition() };
        ok.then_some(recognizer)
    }

    pub(super) fn is_available() -> bool {
        let status = unsafe { SFSpeechRecognizer::authorizationStatus() };
        !is_speech_denied(status) && on_device_recognizer().is_some()
    }

    enum WorkerMsg {
        Audio(Vec<f32>),
        AudioError(String),
        Authorized(bool),
        Result { text: String, is_final: bool },
        Error { domain: String, code: isize, message: String },
        Stop,
    }

    pub(super) fn start(channel: Channel<DictationEvent>) -> Result<ActiveSession, String> {
        let status = unsafe { SFSpeechRecognizer::authorizationStatus() };
        if is_speech_denied(status) {
            return Err("Allow Speech Recognition for ADE in System Settings, Privacy & Security.".into());
        }
        if is_microphone_denied() {
            return Err("Allow Microphone for ADE in System Settings, Privacy & Security.".into());
        }
        if !has_usage_description() {
            return Err("Speech recognition requires the bundled macOS app.".into());
        }
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();

        std::thread::spawn(move || {
            let Some(device) = cpal::default_host().default_input_device() else {
                let _ = ready_tx.send(Err("No microphone input device is available.".into()));
                return;
            };
            let supported = match device.default_input_config() {
                Ok(config) => config,
                Err(error) => {
                    let _ = ready_tx.send(Err(error.to_string()));
                    return;
                }
            };
            let sample_format = supported.sample_format();
            let config: StreamConfig = supported.into();
            let source_rate = config.sample_rate.0;

            let (tx, rx) = mpsc::channel::<WorkerMsg>();
            let stream = match sample_format {
                SampleFormat::F32 => build_stream::<f32>(&device, &config, tx.clone()),
                SampleFormat::I16 => build_stream::<i16>(&device, &config, tx.clone()),
                SampleFormat::U16 => build_stream::<u16>(&device, &config, tx.clone()),
                SampleFormat::I32 => build_stream::<i32>(&device, &config, tx.clone()),
                other => Err(format!("Unsupported microphone format: {other}")),
            };
            let stream = match stream {
                Ok(stream) => stream,
                Err(error) => {
                    let _ = ready_tx.send(Err(error));
                    return;
                }
            };
            if let Err(error) = stream.play() {
                let _ = ready_tx.send(Err(error.to_string()));
                return;
            }
            let stop_forward = tx.clone();
            std::thread::spawn(move || {
                let _ = stop_rx.recv();
                let _ = stop_forward.send(WorkerMsg::Stop);
            });
            let _ = ready_tx.send(Ok(()));
            run_session(stream, source_rate, status, tx, rx, channel);
        });

        ready_rx.recv().map_err(|_| "Dictation worker exited before starting.".to_string())??;
        Ok(ActiveSession { stop: Some(stop_tx) })
    }

    fn build_stream<T>(device: &cpal::Device, config: &StreamConfig, tx: mpsc::Sender<WorkerMsg>) -> Result<cpal::Stream, String>
    where
        T: SizedSample,
        f32: FromSample<T>,
    {
        let channels = config.channels.max(1) as usize;
        let err_tx = tx.clone();
        device
            .build_input_stream(
                config,
                move |data: &[T], _| {
                    let mono: Vec<f32> = data.chunks(channels).map(|frame| frame.iter().map(|&sample| f32::from_sample(sample)).sum::<f32>() / frame.len() as f32).collect();
                    let _ = tx.send(WorkerMsg::Audio(mono));
                },
                move |error| {
                    let _ = err_tx.send(WorkerMsg::AudioError(error.to_string()));
                },
                None,
            )
            .map_err(|error| error.to_string())
    }

    fn run_session(
        stream: cpal::Stream,
        source_rate: u32,
        initial_auth: SFSpeechRecognizerAuthorizationStatus,
        tx: mpsc::Sender<WorkerMsg>,
        rx: mpsc::Receiver<WorkerMsg>,
        channel: Channel<DictationEvent>,
    ) {
        let Some(recognizer) = on_device_recognizer() else {
            let _ = channel.send(DictationEvent::Error { message: "On-device speech recognition is unavailable.".into() });
            let _ = channel.send(DictationEvent::Stopped);
            return;
        };
        let Some(format) =
            (unsafe { AVAudioFormat::initWithCommonFormat_sampleRate_channels_interleaved(AVAudioFormat::alloc(), AVAudioCommonFormat::PCMFormatInt16, f64::from(Resampler::TARGET_RATE), 1, false) })
        else {
            let _ = channel.send(DictationEvent::Error { message: "Could not initialize audio format.".into() });
            let _ = channel.send(DictationEvent::Stopped);
            return;
        };

        let request = unsafe {
            let request = SFSpeechAudioBufferRecognitionRequest::new();
            request.setShouldReportPartialResults(true);
            request.setRequiresOnDeviceRecognition(true);
            if request.respondsToSelector(sel!(setAddsPunctuation:)) {
                request.setAddsPunctuation(true);
            }
            request
        };

        let mut task: Option<Retained<SFSpeechRecognitionTask>> = None;
        let begin_task = |recognizer: &SFSpeechRecognizer, request: &SFSpeechAudioBufferRecognitionRequest, tx: mpsc::Sender<WorkerMsg>| {
            let handler = RcBlock::new(move |result: *mut SFSpeechRecognitionResult, error: *mut NSError| {
                let (result, error) = unsafe { (result.as_ref(), error.as_ref()) };
                if let Some(result) = result {
                    let (text, is_final) = unsafe { (result.bestTranscription().formattedString().to_string(), result.isFinal()) };
                    let _ = tx.send(WorkerMsg::Result { text, is_final });
                }
                if let Some(error) = error {
                    let _ = tx.send(WorkerMsg::Error { domain: error.domain().to_string(), code: error.code(), message: error.localizedDescription().to_string() });
                }
            });
            unsafe { recognizer.recognitionTaskWithRequest_resultHandler(request, &handler) }
        };

        if initial_auth == SFSpeechRecognizerAuthorizationStatus::Authorized {
            task = Some(begin_task(&recognizer, &request, tx.clone()));
            let _ = channel.send(DictationEvent::Started);
        } else {
            let auth_tx = tx.clone();
            let handler = RcBlock::new(move |status: SFSpeechRecognizerAuthorizationStatus| {
                let _ = auth_tx.send(WorkerMsg::Authorized(status == SFSpeechRecognizerAuthorizationStatus::Authorized));
            });
            unsafe { SFSpeechRecognizer::requestAuthorization(&handler) };
        }

        let mut stream = Some(stream);
        let mut resampler = Resampler::new(source_rate);
        let mut pending: Vec<i16> = Vec::new();
        let mut last_level = Instant::now() - Duration::from_secs(1);
        let mut latest_text = String::new();
        let mut finishing_at: Option<Instant> = None;

        loop {
            let timeout = finishing_at.map_or(Duration::from_millis(200), |at| Duration::from_millis(1200).saturating_sub(at.elapsed()));
            if finishing_at.is_some() && timeout.is_zero() {
                if !latest_text.trim().is_empty() {
                    let _ = channel.send(DictationEvent::Final { text: latest_text.trim().to_string() });
                }
                break;
            }
            match rx.recv_timeout(timeout) {
                Ok(WorkerMsg::Audio(mono)) => {
                    if finishing_at.is_some() {
                        continue;
                    }
                    if last_level.elapsed() >= Duration::from_millis(50) {
                        last_level = Instant::now();
                        let _ = channel.send(DictationEvent::Level { level: rms_level(&mono) });
                    }
                    let pcm = resampler.push(&mono);
                    if task.is_some() {
                        append_pcm(&request, &format, &pcm);
                    } else {
                        pending.extend_from_slice(&pcm);
                    }
                }
                Ok(WorkerMsg::AudioError(message)) => {
                    let _ = channel.send(DictationEvent::Error { message });
                    break;
                }
                Ok(WorkerMsg::Authorized(true)) => {
                    task = Some(begin_task(&recognizer, &request, tx.clone()));
                    let _ = channel.send(DictationEvent::Started);
                    if !pending.is_empty() {
                        append_pcm(&request, &format, &pending);
                        pending.clear();
                    }
                    if finishing_at.is_some() {
                        unsafe { request.endAudio() };
                    }
                }
                Ok(WorkerMsg::Authorized(false)) => {
                    let _ = channel.send(DictationEvent::Error { message: "Allow Speech Recognition for ADE in System Settings, Privacy & Security.".into() });
                    break;
                }
                Ok(WorkerMsg::Result { text, is_final }) => {
                    latest_text = text.clone();
                    if is_final {
                        if !text.trim().is_empty() {
                            let _ = channel.send(DictationEvent::Final { text: text.trim().to_string() });
                        }
                        break;
                    }
                    let _ = channel.send(DictationEvent::Partial { text });
                }
                Ok(WorkerMsg::Error { domain, code, message }) => {
                    if domain == NO_SPEECH_DOMAIN && code == NO_SPEECH_CODE {
                        if !latest_text.trim().is_empty() {
                            let _ = channel.send(DictationEvent::Final { text: latest_text.trim().to_string() });
                        }
                        break;
                    }
                    let _ = channel.send(DictationEvent::Error { message });
                    break;
                }
                Ok(WorkerMsg::Stop) => {
                    if finishing_at.is_none() {
                        stream.take();
                        finishing_at = Some(Instant::now());
                        if task.is_some() {
                            unsafe { request.endAudio() };
                        } else {
                            break;
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }

        drop(stream);
        if let Some(task) = task {
            unsafe { task.cancel() };
        }
        let _ = channel.send(DictationEvent::Stopped);
    }

    fn append_pcm(request: &SFSpeechAudioBufferRecognitionRequest, format: &AVAudioFormat, samples: &[i16]) {
        let Ok(frames) = u32::try_from(samples.len()) else {
            return;
        };
        if frames == 0 {
            return;
        }
        let Some(buffer) = (unsafe { AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(AVAudioPCMBuffer::alloc(), format, frames) }) else {
            return;
        };
        unsafe {
            let channel = (*buffer.int16ChannelData()).as_ptr();
            std::ptr::copy_nonoverlapping(samples.as_ptr(), channel, samples.len());
            buffer.setFrameLength(frames);
            request.appendAudioPCMBuffer(&buffer);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn availability_cache_reuses_probe_within_ttl() {
        let speech = Speech::new();
        let probes = AtomicUsize::new(0);
        let t0 = Instant::now();
        assert!(speech.available_with(t0, || {
            probes.fetch_add(1, Ordering::Relaxed);
            true
        }));
        assert!(speech.available_with(t0 + Duration::from_millis(500), || {
            probes.fetch_add(1, Ordering::Relaxed);
            false
        }));
        assert_eq!(probes.load(Ordering::Relaxed), 1);
        assert!(!speech.available_with(t0 + AVAILABILITY_TTL + Duration::from_millis(1), || {
            probes.fetch_add(1, Ordering::Relaxed);
            false
        }));
        assert_eq!(probes.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn resampler_downsamples_48khz_to_16khz() {
        let mut resampler = Resampler::new(48_000);
        let input = vec![0.5_f32; 480];
        let output = resampler.push(&input);
        assert_eq!(output.len(), 160);
        assert!(output.iter().skip(1).all(|&sample| (sample - (i16::MAX / 2)).abs() <= 2));
    }

    #[test]
    fn rms_level_scales_and_clamps() {
        assert_eq!(rms_level(&[]), 0.0);
        assert_eq!(rms_level(&[0.0; 16]), 0.0);
        let quiet = rms_level(&[0.1; 16]);
        let loud = rms_level(&[0.5; 16]);
        assert!(quiet > 0.3 && quiet < 0.5);
        assert_eq!(loud, 1.0);
    }
}
