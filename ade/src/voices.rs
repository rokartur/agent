//! The voices of macOS, which read replies aloud: WebKit names a page only those the system came with, and leaves out the
//! better ones the user installed.

use std::cell::RefCell;
use std::collections::HashMap;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread as _, DefinedClass as _, define_class, msg_send};
use objc2_avf_audio::{AVSpeechBoundary, AVSpeechSynthesisVoice, AVSpeechSynthesizer, AVSpeechSynthesizerDelegate, AVSpeechUtterance};
use objc2_foundation::{NSObject, NSObjectProtocol, NSRange, NSString};
use tauri::WebviewWindow;
use tauri::ipc::Channel;

/// The rate of an utterance at the speed 1, `AVSpeechUtteranceDefaultSpeechRate`.
const SPEECH_RATE: f32 = 0.5;

#[derive(serde::Serialize)]
pub struct Voice {
    id: String,
    name: String,
    language: String,
}

/// What a voice says of its utterance.
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Told {
    Started,
    /// It reached the word at this place, in UTF-16 units, of this length.
    Word(usize, usize),
    Ended,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    Pause,
    Resume,
    Stop,
}

thread_local! {
    /// What each window reads now. One that goes is silent.
    static SPEAKING: RefCell<HashMap<String, Speaking>> = RefCell::default();
}

/// The voices of this computer.
#[tauri::command]
pub fn system_voices() -> Vec<Voice> {
    let about = |voice: Retained<AVSpeechSynthesisVoice>| {
        // SAFETY: plain calls.
        unsafe { Voice { id: voice.identifier().to_string(), name: voice.name().to_string(), language: voice.language().to_string() } }
    };
    // SAFETY: as above.
    unsafe { AVSpeechSynthesisVoice::speechVoices() }.iter().map(about).collect()
}

/// Speaks `text` in place of what the window reads; `voice` is an identifier or a name of `system_voices`. False when that
/// voice is not here. Not async: the synthesizer stays on the main thread.
#[tauri::command]
pub fn system_voice_speak(window: WebviewWindow, text: String, voice: Option<String>, rate: f32, told: Channel<Told>) -> bool {
    let speaking = Speaking::new(&text, voice.as_deref(), rate, told);
    let found = speaking.is_some();
    stop(window.label());
    if let Some(speaking) = speaking {
        // SAFETY: a plain call on the thread that made both.
        unsafe { speaking.synthesizer.speakUtterance(&speaking.utterance) };
        SPEAKING.with_borrow_mut(|all| all.insert(window.label().into(), speaking));
    }
    found
}

#[tauri::command]
pub fn system_voice_act(window: WebviewWindow, act: Act) {
    if matches!(act, Act::Stop) {
        return stop(window.label());
    }
    SPEAKING.with_borrow(|all| {
        let Some(Speaking { synthesizer, .. }) = all.get(window.label()) else { return };
        // SAFETY: plain calls on the thread that made the synthesizer.
        unsafe {
            match act {
                Act::Pause => synthesizer.pauseSpeakingAtBoundary(AVSpeechBoundary::Immediate),
                _ => synthesizer.continueSpeaking(),
            }
        };
    });
}

/// The window is gone, or its page starts anew.
pub fn stop(window: &str) {
    SPEAKING.with_borrow_mut(|all| drop(all.remove(window)));
}

struct Speaking {
    synthesizer: Retained<AVSpeechSynthesizer>,
    utterance: Retained<AVSpeechUtterance>,
    _listener: Retained<Listener>,
}

impl Speaking {
    fn new(text: &str, voice: Option<&str>, rate: f32, told: Channel<Told>) -> Option<Speaking> {
        // SAFETY: plain calls on the main thread; the listener outlives the synthesizer's use of it, as `Speaking` has both.
        unsafe {
            let utterance = AVSpeechUtterance::speechUtteranceWithString(&NSString::from_str(text));
            utterance.setRate(SPEECH_RATE * rate);
            if let Some(wanted) = voice {
                let known = AVSpeechSynthesisVoice::speechVoices();
                let voice = known.iter().find(|voice| voice.identifier().to_string() == wanted || voice.name().to_string() == wanted)?;
                utterance.setVoice(Some(&voice));
            }
            let listener = Listener::alloc().set_ivars(told);
            let listener: Retained<Listener> = msg_send![super(listener), init];
            let synthesizer = AVSpeechSynthesizer::new();
            synthesizer.setDelegate(Some(ProtocolObject::from_ref(&*listener)));
            Some(Speaking { synthesizer, utterance, _listener: listener })
        }
    }
}

impl Drop for Speaking {
    fn drop(&mut self) {
        // SAFETY: plain calls on the thread that made the synthesizer.
        unsafe {
            self.synthesizer.setDelegate(None);
            self.synthesizer.stopSpeakingAtBoundary(AVSpeechBoundary::Immediate);
        }
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[ivars = Channel<Told>]
    struct Listener;

    unsafe impl NSObjectProtocol for Listener {}

    unsafe impl AVSpeechSynthesizerDelegate for Listener {
        #[unsafe(method(speechSynthesizer:didStartSpeechUtterance:))]
        fn started(&self, _: &AVSpeechSynthesizer, _: &AVSpeechUtterance) {
            let _ = self.ivars().send(Told::Started);
        }

        #[unsafe(method(speechSynthesizer:didFinishSpeechUtterance:))]
        fn finished(&self, _: &AVSpeechSynthesizer, _: &AVSpeechUtterance) {
            let _ = self.ivars().send(Told::Ended);
        }

        #[unsafe(method(speechSynthesizer:willSpeakRangeOfSpeechString:utterance:))]
        fn reached(&self, _: &AVSpeechSynthesizer, range: NSRange, _: &AVSpeechUtterance) {
            let _ = self.ivars().send(Told::Word(range.location, range.length));
        }
    }
);
