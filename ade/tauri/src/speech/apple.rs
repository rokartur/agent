//! Apple's on-device speech recognizer, as the earlier ADE used it: the default microphone through cpal, resampled to
//! 16 kHz, fed to `SFSpeechRecognizer` with on-device recognition, so no sound leaves the Mac. It reports the words
//! heard so far while the user still speaks.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use block2::RcBlock;
use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use cpal::{ErrorKind, FromSample, Sample, SampleFormat, SizedSample, StreamConfig};
use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol as _;
use objc2::{AnyThread as _, sel};
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_avf_audio::{AVAudioCommonFormat, AVAudioFormat, AVAudioPCMBuffer};
use objc2_foundation::{NSBundle, NSError, NSString};
use objc2_speech::{SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognitionTask, SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus};

use crate::speech::pcm::{RATE, rms_level};
use crate::speech::{Control, DictationEvent, Events, Failure, SPEECH_BLOCKED, SPEECH_DENIED, asked};

const USAGE_DESCRIPTION_KEY: &str = "NSSpeechRecognitionUsageDescription";
const NO_SPEECH_DOMAIN: &str = "kAFAssistantErrorDomain";
const NO_SPEECH_CODE: isize = 1110;
/// How long the recognizer gets for its last words after the microphone closes.
const LAST_WORDS: Duration = Duration::from_millis(1200);

const MICROPHONE_DENIED: &str = "Allow Microphone for Agent in System Settings, Privacy & Security.";
const NOT_BUNDLED: &str = "Speech recognition requires the bundled macOS app.";
const NO_RECOGNIZER: &str = "On-device speech recognition is unavailable.";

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

/// Why the recognizer cannot run now; None when it can. Asking never opens a system prompt.
pub(in crate::speech) fn unavailable() -> Option<String> {
    let status = unsafe { SFSpeechRecognizer::authorizationStatus() };
    if is_speech_denied(status) {
        return Some(SPEECH_DENIED.into());
    }
    if !has_usage_description() {
        return Some(NOT_BUNDLED.into());
    }
    on_device_recognizer().is_none().then(|| NO_RECOGNIZER.to_string())
}

enum WorkerMsg {
    Audio(Vec<f32>),
    AudioError(String),
    Authorized(bool),
    Result { text: String, is_final: bool },
    Error { domain: String, code: isize, message: String },
    Stop,
    Cancel,
}

/// How a recording ended.
enum End {
    Text(String),
    /// It was stopped and the recognizer heard no words.
    Silence,
    Failed(Failure),
    Cancelled,
}

/// The words heard, or silence when there are none.
fn heard(text: &str) -> End {
    let text = text.trim();
    if text.is_empty() { End::Silence } else { End::Text(text.to_string()) }
}

/// Opens the microphone and starts recognizing. The first use asks the user for Speech Recognition; the sound of that
/// moment is kept and recognized once they allow it.
pub(in crate::speech) fn start(events: Events, control: mpsc::Receiver<Control>) -> Result<(), Failure> {
    let status = unsafe { SFSpeechRecognizer::authorizationStatus() };
    if is_speech_denied(status) {
        return Err(Failure::new(SPEECH_BLOCKED, SPEECH_DENIED));
    }
    if is_microphone_denied() {
        return Err(Failure::new("microphone-blocked", MICROPHONE_DENIED));
    }
    if !has_usage_description() {
        return Err(Failure::new("unavailable", NOT_BUNDLED));
    }
    listen(events, control, open_microphone, move |(stream, source_rate), tx, rx, events| run_session(stream, source_rate, status, tx, rx, events));
    Ok(())
}

/// Runs a recording on a thread of its own, from `open` on: the first use waits in there until the user answers macOS
/// about the microphone, and the window must live on meanwhile.
fn listen<M>(
    events: Events,
    control: mpsc::Receiver<Control>,
    open: impl FnOnce(&mpsc::Sender<WorkerMsg>) -> Result<M, Failure> + Send + 'static,
    run: impl FnOnce(M, mpsc::Sender<WorkerMsg>, mpsc::Receiver<WorkerMsg>, Events) + Send + 'static,
) {
    std::thread::spawn(move || {
        let (tx, rx) = mpsc::channel::<WorkerMsg>();
        let opened = open(&tx);
        // Ended before it began: macOS must not ask about Speech Recognition for it.
        if asked(&control, Duration::ZERO).is_some() {
            events.send(DictationEvent::Stopped);
            return;
        }
        let microphone = match opened {
            Ok(microphone) => microphone,
            Err(failure) => {
                events.fail(failure);
                events.send(DictationEvent::Stopped);
                return;
            }
        };
        // What the page asks reaches the worker as one more message. A page that went away cancels.
        let forward = tx.clone();
        std::thread::spawn(move || {
            loop {
                let message = match control.recv() {
                    Ok(Control::Stop) => WorkerMsg::Stop,
                    Ok(Control::Cancel) | Err(_) => WorkerMsg::Cancel,
                };
                let last = matches!(message, WorkerMsg::Cancel);
                if forward.send(message).is_err() || last {
                    return;
                }
            }
        });
        run(microphone, tx, rx, events);
    });
}

/// The running default microphone and its sample rate.
fn open_microphone(tx: &mpsc::Sender<WorkerMsg>) -> Result<(cpal::Stream, u32), Failure> {
    let failed = |error: String| Failure::new("microphone-failed", error);
    let device = cpal::default_host().default_input_device().ok_or_else(|| Failure::new("microphone-missing", "No microphone input device is available."))?;
    let supported = device.default_input_config().map_err(|error| failed(error.to_string()))?;
    let sample_format = supported.sample_format();
    let config: StreamConfig = supported.into();
    let source_rate = config.sample_rate;
    let stream = match sample_format {
        SampleFormat::F32 => build_stream::<f32>(&device, config, tx.clone()),
        SampleFormat::I16 => build_stream::<i16>(&device, config, tx.clone()),
        SampleFormat::U16 => build_stream::<u16>(&device, config, tx.clone()),
        SampleFormat::I32 => build_stream::<i32>(&device, config, tx.clone()),
        other => Err(format!("Unsupported microphone format: {other}")),
    };
    let played = stream.and_then(|stream| stream.play().map(|()| stream).map_err(|error| error.to_string()));
    // Core Audio does not name the cause when the user has just refused the microphone.
    if is_microphone_denied() {
        return Err(Failure::new("microphone-blocked", MICROPHONE_DENIED));
    }
    Ok((played.map_err(failed)?, source_rate))
}

fn build_stream<T>(device: &cpal::Device, config: StreamConfig, tx: mpsc::Sender<WorkerMsg>) -> Result<cpal::Stream, String>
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
                // cpal reports these while the stream keeps running.
                if matches!(error.kind(), ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied) {
                    return;
                }
                let _ = err_tx.send(WorkerMsg::AudioError(error.to_string()));
            },
            None,
        )
        .map_err(|error| error.to_string())
}

fn run_session(stream: cpal::Stream, source_rate: u32, initial_auth: SFSpeechRecognizerAuthorizationStatus, tx: mpsc::Sender<WorkerMsg>, rx: mpsc::Receiver<WorkerMsg>, events: Events) {
    let Some(recognizer) = on_device_recognizer() else {
        events.fail(Failure::new("unavailable", NO_RECOGNIZER));
        events.send(DictationEvent::Stopped);
        return;
    };
    let Some(format) = (unsafe { AVAudioFormat::initWithCommonFormat_sampleRate_channels_interleaved(AVAudioFormat::alloc(), AVAudioCommonFormat::PCMFormatInt16, f64::from(RATE), 1, false) }) else {
        events.fail(Failure::new("start-failed", "Could not initialize the audio format."));
        events.send(DictationEvent::Stopped);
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
        events.send(DictationEvent::Started { engine: "apple".into() });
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

    let end = loop {
        let timeout = finishing_at.map_or(Duration::from_millis(200), |at| LAST_WORDS.saturating_sub(at.elapsed()));
        if finishing_at.is_some() && timeout.is_zero() {
            break heard(&latest_text);
        }
        match rx.recv_timeout(timeout) {
            Ok(WorkerMsg::Audio(mono)) => {
                if finishing_at.is_some() {
                    continue;
                }
                if last_level.elapsed() >= Duration::from_millis(50) {
                    last_level = Instant::now();
                    events.send(DictationEvent::Level { level: rms_level(&mono) });
                }
                let pcm = resampler.push(&mono);
                if task.is_some() {
                    append_pcm(&request, &format, &pcm);
                } else {
                    pending.extend_from_slice(&pcm);
                }
            }
            Ok(WorkerMsg::AudioError(message)) => break End::Failed(Failure::new("microphone-failed", message)),
            Ok(WorkerMsg::Authorized(true)) => {
                task = Some(begin_task(&recognizer, &request, tx.clone()));
                events.send(DictationEvent::Started { engine: "apple".into() });
                if !pending.is_empty() {
                    append_pcm(&request, &format, &pending);
                    pending.clear();
                }
                if finishing_at.is_some() {
                    unsafe { request.endAudio() };
                }
            }
            Ok(WorkerMsg::Authorized(false)) => break End::Failed(Failure::new(SPEECH_BLOCKED, SPEECH_DENIED)),
            Ok(WorkerMsg::Result { text, is_final }) => {
                if is_final {
                    // An empty last word does not take back what was heard before it.
                    break heard(if text.trim().is_empty() { &latest_text } else { &text });
                }
                latest_text.clone_from(&text);
                events.send(DictationEvent::Partial { text });
            }
            Ok(WorkerMsg::Error { domain, code, message }) => {
                // The recognizer reports silence as an error: what it heard before, if anything, is the result.
                if domain == NO_SPEECH_DOMAIN && code == NO_SPEECH_CODE {
                    break heard(&latest_text);
                }
                break End::Failed(Failure::new("transcription-failed", message));
            }
            Ok(WorkerMsg::Stop) => {
                if finishing_at.is_none() {
                    stream.take();
                    // Stopped before the user answered the system's question: there is nothing to wait for.
                    if task.is_none() {
                        break End::Cancelled;
                    }
                    finishing_at = Some(Instant::now());
                    unsafe { request.endAudio() };
                    events.send(DictationEvent::Transcribing);
                }
            }
            Ok(WorkerMsg::Cancel) | Err(RecvTimeoutError::Disconnected) => break End::Cancelled,
            Err(RecvTimeoutError::Timeout) => {}
        }
    };

    drop(stream);
    if let Some(task) = task {
        unsafe { task.cancel() };
    }
    match end {
        End::Text(text) => events.send(DictationEvent::Final { text }),
        End::Silence => events.fail(Failure::new("no-speech", "Heard nothing.")),
        End::Failed(failure) => events.fail(failure),
        End::Cancelled => {}
    }
    events.send(DictationEvent::Stopped);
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

/// Linearly resamples mono `f32` audio at `source_rate` to 16 kHz mono `i16`.
struct Resampler {
    step: f64,
    position: f64,
    previous: f32,
}

impl Resampler {
    fn new(source_rate: u32) -> Self {
        Self { step: source_rate.max(1) as f64 / RATE as f64, position: 0.0, previous: 0.0 }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_does_not_wait_for_the_answer_about_the_microphone() {
        let (events, seen) = crate::speech::tests::recorded();
        let (_ask, control) = mpsc::channel();
        let (answer, answered) = mpsc::channel::<()>();
        let refuse = move |_: &mpsc::Sender<WorkerMsg>| {
            answered.recv_timeout(Duration::from_secs(5)).map_err(|_| Failure::new("start-failed", "The start waited for the answer."))?;
            Err::<(), _>(Failure::new("microphone-blocked", MICROPHONE_DENIED))
        };
        listen(events, control, refuse, |_, _, _, _| panic!("there is no microphone"));
        answer.send(()).unwrap();
        let blocked = DictationEvent::Error { code: "microphone-blocked".into(), message: MICROPHONE_DENIED.into() };
        assert_eq!(crate::speech::tests::until_stopped(&seen), [blocked, DictationEvent::Stopped]);
    }

    #[test]
    fn a_recording_discarded_before_the_answer_never_begins() {
        let (events, seen) = crate::speech::tests::recorded();
        let (ask, control) = mpsc::channel();
        let (answer, answered) = mpsc::channel::<()>();
        let begun = events.clone();
        let allow = move |_: &mpsc::Sender<WorkerMsg>| answered.recv_timeout(Duration::from_secs(5)).map_err(|_| Failure::new("start-failed", "The start waited for the answer."));
        listen(events, control, allow, move |(), _, _, _| begun.send(DictationEvent::Transcribing));
        ask.send(Control::Cancel).unwrap();
        answer.send(()).unwrap();
        assert_eq!(crate::speech::tests::until_stopped(&seen), [DictationEvent::Stopped]);
    }

    #[test]
    fn resampling_keeps_the_length_in_time() {
        let mut resampler = Resampler::new(48_000);
        let out = resampler.push(&[0.0; 4800]);
        assert!((out.len() as i64 - 1600).abs() <= 1, "{}", out.len());
        let mut same = Resampler::new(RATE);
        assert_eq!(same.push(&[0.0, 0.5, -0.5]).len(), 3);
        assert!(same.push(&[]).is_empty());
    }

    #[test]
    fn resampling_keeps_the_signal_within_range() {
        let mut resampler = Resampler::new(44_100);
        let out = resampler.push(&[2.0, -2.0, 1.0, -1.0, 0.0, 0.25]);
        assert!(out.iter().all(|&sample| sample >= -i16::MAX), "{out:?}");
        assert_eq!(heard_text(heard("  fix it \n")), Some("fix it".to_string()));
        assert_eq!(heard_text(heard(" \n")), None);
    }

    fn heard_text(end: End) -> Option<String> {
        match end {
            End::Text(text) => Some(text),
            _ => None,
        }
    }
}
