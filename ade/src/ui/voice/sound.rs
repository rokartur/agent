//! Sound of a file's bytes and of the system's voices (`audio.ts`, `systemSpeechEngine` of `read-aloud.ts`): what plays,
//! where it is, and its waveform. One sound plays per window: a second pauses the first.

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::{App, Global, WindowId};

/// The loudest sample of each of `bars` equal parts, 0 to 1.
pub fn peaks(samples: &[f32], bars: usize) -> Vec<f32> {
    let mut out = vec![0.; bars];
    let per = (samples.len() as f64 / bars as f64).max(1.);
    for (ix, sample) in samples.iter().enumerate() {
        let bar = ((ix as f64 / per) as usize).min(bars - 1);
        out[bar] = sample.abs().min(1.).max(out[bar]);
    }
    out
}

/// A sound ready to play. Its speed keeps the pitch.
pub trait Sound {
    /// In seconds.
    fn duration(&self) -> f64;
    fn position(&self) -> f64;
    /// Plays from `from`; false when the output does not open.
    fn play(&mut self, from: f64) -> bool;
    fn pause(&mut self);
    fn set_rate(&mut self, rate: f32);
    /// False once it came to its end.
    fn is_playing(&self) -> bool;
}

/// What a voice of the system says of an utterance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    Started,
    /// It reached the word at this place, in UTF-16 units, of this length.
    Word(usize, usize),
    Ended,
}

type Pause = Rc<dyn Fn(&mut App)>;

/// What sounds in each window, with the number of its claim.
#[derive(Default)]
struct Sounding {
    last: u64,
    pauses: HashMap<WindowId, (u64, Pause)>,
}

impl Global for Sounding {}

/// Makes the caller the window's one sounding source and pauses the one before. `release` ends the claim.
pub fn claim(window: WindowId, pause: impl Fn(&mut App) + 'static, cx: &mut App) -> u64 {
    let sounding = cx.default_global::<Sounding>();
    sounding.last += 1;
    let claim = sounding.last;
    if let Some((_, before)) = sounding.pauses.insert(window, (claim, Rc::new(pause))) {
        before(cx);
    }
    claim
}

pub fn release(window: WindowId, claim: u64, cx: &mut App) {
    let sounding = cx.default_global::<Sounding>();
    if sounding.pauses.get(&window).is_some_and(|(held, _)| *held == claim) {
        sounding.pauses.remove(&window);
    }
}

#[cfg(target_os = "macos")]
pub use mac as platform;
#[cfg(not(target_os = "macos"))]
pub use other as platform;
pub use platform::{open, samples};

// An end to end test can put a silent voice in the system's place.
#[cfg(feature = "driver")]
pub use crate::e2e::voice::{System, voices};
#[cfg(not(feature = "driver"))]
pub use platform::{System, voices};

#[cfg(target_os = "macos")]
pub mod mac {
    use std::path::Path;

    use objc2::rc::Retained;
    use objc2::runtime::ProtocolObject;
    use objc2::{AnyThread, DefinedClass, define_class, msg_send};
    use objc2_avf_audio::{AVAudioFile, AVAudioPCMBuffer, AVAudioPlayer, AVSpeechBoundary, AVSpeechSynthesisVoice, AVSpeechSynthesizer, AVSpeechSynthesizerDelegate, AVSpeechUtterance};
    use objc2_foundation::{NSData, NSObject, NSObjectProtocol, NSRange, NSString, NSURL};

    use super::{Sound, Told};

    /// The rate of an utterance at the speed 1, `AVSpeechUtteranceDefaultSpeechRate`.
    const SPEECH_RATE: f32 = 0.5;
    /// The end to end tests really play and speak, unheard by whoever sits at that computer.
    const QUIET: bool = cfg!(feature = "driver");

    struct Player(Retained<AVAudioPlayer>);

    /// The sound of a file's bytes, None for what the system cannot decode.
    pub fn open(bytes: &[u8]) -> Option<Box<dyn Sound>> {
        let data = NSData::with_bytes(bytes);
        // SAFETY: the player keeps the data, and lives on the main thread alone.
        let player = unsafe {
            let player = AVAudioPlayer::initWithData_error(AVAudioPlayer::alloc(), &data).ok()?;
            player.setEnableRate(true);
            if QUIET {
                player.setVolume(0.);
            }
            player.prepareToPlay().then_some(player)?
        };
        Some(Box::new(Player(player)))
    }

    impl Sound for Player {
        fn duration(&self) -> f64 {
            unsafe { self.0.duration() }
        }

        fn position(&self) -> f64 {
            unsafe { self.0.currentTime() }
        }

        fn play(&mut self, from: f64) -> bool {
            unsafe {
                self.0.setCurrentTime(from);
                self.0.play()
            }
        }

        fn pause(&mut self) {
            unsafe { self.0.pause() }
        }

        fn set_rate(&mut self, rate: f32) {
            unsafe { self.0.setRate(rate) }
        }

        fn is_playing(&self) -> bool {
            unsafe { self.0.isPlaying() }
        }
    }

    impl Drop for Player {
        fn drop(&mut self) {
            unsafe { self.0.stop() }
        }
    }

    /// The samples of the first channel of the file at `path`, for its waveform. Off the main thread: it reads it all.
    pub fn samples(path: &Path) -> Option<Vec<f32>> {
        /// Half a minute of a usual file at a time.
        const FRAMES: u32 = 1 << 20;
        let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str()?));
        // SAFETY: the buffer has the file's own processing format, which is 32-bit float, one pointer per channel, each to
        // `frameLength` samples, a stride apart.
        unsafe {
            let file = AVAudioFile::initForReading_error(AVAudioFile::alloc(), &url).ok()?;
            let buffer = AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(AVAudioPCMBuffer::alloc(), &file.processingFormat(), FRAMES)?;
            let mut out = Vec::with_capacity(usize::try_from(file.length()).ok()?);
            while file.readIntoBuffer_error(&buffer).is_ok() && buffer.frameLength() > 0 {
                let channels = buffer.floatChannelData();
                if channels.is_null() {
                    return None;
                }
                let (first, stride) = ((*channels).as_ptr(), buffer.stride());
                out.extend((0..buffer.frameLength() as usize).map(|frame| *first.add(frame * stride)));
            }
            Some(out)
        }
    }

    struct Heard {
        tell: async_channel::Sender<Told>,
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[ivars = Heard]
        struct Listener;

        unsafe impl NSObjectProtocol for Listener {}

        unsafe impl AVSpeechSynthesizerDelegate for Listener {
            #[unsafe(method(speechSynthesizer:didStartSpeechUtterance:))]
            fn started(&self, _: &AVSpeechSynthesizer, _: &AVSpeechUtterance) {
                self.tell(Told::Started);
            }

            #[unsafe(method(speechSynthesizer:didFinishSpeechUtterance:))]
            fn finished(&self, _: &AVSpeechSynthesizer, _: &AVSpeechUtterance) {
                self.tell(Told::Ended);
            }

            #[unsafe(method(speechSynthesizer:willSpeakRangeOfSpeechString:utterance:))]
            fn reached(&self, _: &AVSpeechSynthesizer, range: NSRange, _: &AVSpeechUtterance) {
                self.tell(Told::Word(range.location, range.length));
            }
        }
    );

    impl Listener {
        fn tell(&self, told: Told) {
            let _ = self.ivars().tell.try_send(told);
        }
    }

    /// An utterance of a system voice. Dropped, it is silent.
    pub struct System {
        synthesizer: Retained<AVSpeechSynthesizer>,
        _listener: Retained<Listener>,
    }

    impl System {
        /// Speaks `text`; `voice` is an identifier or a name of `voices`. None when that voice is not here.
        pub fn speak(text: &str, voice: Option<&str>, rate: f32) -> Option<(System, async_channel::Receiver<Told>)> {
            let (tell, told) = async_channel::unbounded();
            // SAFETY: plain calls on the main thread; the listener outlives the synthesizer's use of it, as `System` has both.
            unsafe {
                let utterance = AVSpeechUtterance::speechUtteranceWithString(&NSString::from_str(text));
                utterance.setRate(SPEECH_RATE * rate);
                if QUIET {
                    utterance.setVolume(0.);
                }
                if let Some(wanted) = voice {
                    let known = AVSpeechSynthesisVoice::speechVoices();
                    let voice = known.iter().find(|voice| voice.identifier().to_string() == wanted || voice.name().to_string() == wanted)?;
                    utterance.setVoice(Some(&voice));
                }
                let listener = Listener::alloc().set_ivars(Heard { tell });
                let listener: Retained<Listener> = msg_send![super(listener), init];
                let synthesizer = AVSpeechSynthesizer::new();
                synthesizer.setDelegate(Some(ProtocolObject::from_ref(&*listener)));
                synthesizer.speakUtterance(&utterance);
                Some((System { synthesizer, _listener: listener }, told))
            }
        }

        pub fn pause(&self) {
            unsafe { self.synthesizer.pauseSpeakingAtBoundary(AVSpeechBoundary::Immediate) };
        }

        pub fn resume(&self) {
            unsafe { self.synthesizer.continueSpeaking() };
        }
    }

    impl Drop for System {
        fn drop(&mut self) {
            unsafe {
                self.synthesizer.setDelegate(None);
                self.synthesizer.stopSpeakingAtBoundary(AVSpeechBoundary::Immediate);
            }
        }
    }

    /// The voices of this computer: the identifier, the name and the language of each.
    pub fn voices() -> Vec<(String, String, String)> {
        unsafe { AVSpeechSynthesisVoice::speechVoices().iter().map(|voice| (voice.identifier().to_string(), voice.name().to_string(), voice.language().to_string())).collect() }
    }
}

/// shortcut: sound plays on macOS alone; add an output through cpal and a decoder before a gpui release for Linux or
/// Windows.
#[cfg(not(target_os = "macos"))]
pub mod other {
    use std::path::Path;

    use super::{Sound, Told};

    pub fn open(_: &[u8]) -> Option<Box<dyn Sound>> {
        None
    }

    pub fn samples(_: &Path) -> Option<Vec<f32>> {
        None
    }

    pub struct System;

    impl System {
        pub fn speak(_: &str, _: Option<&str>, _: f32) -> Option<(System, async_channel::Receiver<Told>)> {
            None
        }

        pub fn pause(&self) {}

        pub fn resume(&self) {}
    }

    pub fn voices() -> Vec<(String, String, String)> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waveform_has_the_loudest_sample_of_each_part() {
        assert_eq!(peaks(&[0.1, -0.5, 0.2, 2.], 2), [0.5, 1.]);
        assert_eq!(peaks(&[], 3), [0., 0., 0.]);
        assert_eq!(peaks(&[0.3], 2), [0.3, 0.]);
    }

    #[gpui_kit::test]
    fn a_second_sound_pauses_the_first(cx: &mut gpui_kit::TestAppContext) {
        use std::cell::Cell;
        let paused = Rc::new(Cell::new(0));
        let window = WindowId::from(1);
        cx.update(|cx| {
            let heard = paused.clone();
            let first = claim(window, move |_| heard.set(heard.get() + 1), cx);
            let second = claim(window, |_| {}, cx);
            assert_eq!(paused.get(), 1);
            // The first no longer holds the window, so its release changes nothing.
            release(window, first, cx);
            release(window, second, cx);
            claim(window, |_| {}, cx);
            assert_eq!(paused.get(), 1);
        });
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_wav_is_read_for_its_waveform_and_played() {
        let mut wav = Vec::new();
        let samples: Vec<i16> = (0..8_000).map(|ix| if ix < 4_000 { 0 } else { 16_384 }).collect();
        let size = (samples.len() * 2) as u32;
        wav.extend(b"RIFF");
        wav.extend((36 + size).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend([1u16, 1].iter().flat_map(|half| half.to_le_bytes()));
        wav.extend([8_000u32, 16_000].iter().flat_map(|word| word.to_le_bytes()));
        wav.extend([2u16, 16].iter().flat_map(|half| half.to_le_bytes()));
        wav.extend(b"data");
        wav.extend(size.to_le_bytes());
        wav.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
        let file = std::env::temp_dir().join(format!("ade-thread-sound-{}.wav", std::process::id()));
        std::fs::write(&file, &wav).unwrap();
        let read = super::samples(&file);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(peaks(&read.expect("the system reads a WAV"), 2), [0., 0.5]);
        assert!(super::open(b"not a sound").is_none());
    }
}
