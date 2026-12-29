//! A system voice that makes no sound: it notes what it is asked to say, and a test tells it when it reaches a word and
//! its end. Until a test installs it, the system's own voice speaks.

use std::sync::Mutex;
use std::time::Instant;

use serde_json::{Value, json};

use crate::ui::voice::sound::{Sound, Told, platform};

type Voices = Vec<(String, String, String)>;

#[derive(Default)]
struct Fake {
    spoken: Vec<Value>,
    paused: bool,
    cancels: usize,
    voices: Option<Voices>,
    tell: Option<async_channel::Sender<Told>>,
}

static FAKE: Mutex<Option<Fake>> = Mutex::new(None);

pub enum System {
    Real(platform::System),
    Fake,
}

impl System {
    pub fn speak(text: &str, voice: Option<&str>, rate: f32) -> Option<(System, async_channel::Receiver<Told>)> {
        let mut fake = FAKE.lock().unwrap();
        let Some(fake) = &mut *fake else {
            let (system, told) = platform::System::speak(text, voice, rate)?;
            return Some((System::Real(system), told));
        };
        let (tell, told) = async_channel::unbounded();
        let _ = tell.try_send(Told::Started);
        fake.tell = Some(tell);
        fake.paused = false;
        fake.spoken.push(json!({ "text": text, "rate": rate, "voice": voice }));
        Some((System::Fake, told))
    }

    pub fn pause(&self) {
        self.rests(true);
    }

    pub fn resume(&self) {
        self.rests(false);
    }

    fn rests(&self, paused: bool) {
        match self {
            System::Real(system) if paused => system.pause(),
            System::Real(system) => system.resume(),
            System::Fake => {
                if let Some(fake) = &mut *FAKE.lock().unwrap() {
                    fake.paused = paused;
                }
            }
        }
    }
}

impl Drop for System {
    fn drop(&mut self) {
        // One that came to its end was not cut off.
        if matches!(self, System::Fake)
            && let Some(fake) = &mut *FAKE.lock().unwrap()
            && fake.tell.as_ref().is_some_and(|tell| !tell.is_closed())
        {
            fake.cancels += 1;
        }
    }
}

pub fn voices() -> Voices {
    FAKE.lock().unwrap().as_ref().and_then(|fake| fake.voices.clone()).unwrap_or_else(platform::voices)
}

/// `{"does": "install" | "word" | "end"}`, or nothing to read what was said; `voices` replaces the system's list.
pub fn run(request: &Value) -> Value {
    let mut held = FAKE.lock().unwrap();
    if request["does"] == "install" {
        *held = Some(Fake::default());
    }
    let Some(fake) = &mut *held else { return Value::Null };
    if let Ok(voices) = serde_json::from_value(request["voices"].clone()) {
        fake.voices = Some(voices);
    }
    match request["does"].as_str() {
        Some("word") => {
            let number = |name: &str| request[name].as_u64().unwrap_or_default() as usize;
            if let Some(tell) = &fake.tell {
                let _ = tell.try_send(Told::Word(number("at"), number("length")));
            }
        }
        Some("end") => {
            if let Some(tell) = fake.tell.take() {
                let _ = tell.try_send(Told::Ended);
            }
        }
        _ => {}
    }
    json!({ "spoken": fake.spoken, "paused": fake.paused, "cancels": fake.cancels })
}

/// A sound that goes by the clock where the computer has no output for it, as GitHub's Windows runners.
struct Unheard {
    sound: Box<dyn Sound>,
    rate: f64,
    /// Where it started and when, while the clock plays it.
    since: Option<(f64, Instant)>,
    /// Where the clock was paused.
    rests: Option<f64>,
}

pub fn open(bytes: &[u8]) -> Option<Box<dyn Sound>> {
    Some(Box::new(Unheard { sound: platform::open(bytes)?, rate: 1., since: None, rests: None }))
}

impl Unheard {
    fn clock(&self) -> Option<f64> {
        self.since.map(|(from, at)| from + at.elapsed().as_secs_f64() * self.rate)
    }
}

impl Sound for Unheard {
    fn duration(&self) -> f64 {
        self.sound.duration()
    }

    fn position(&self) -> f64 {
        self.clock().or(self.rests).map_or_else(|| self.sound.position(), |at| at.min(self.duration()))
    }

    fn play(&mut self, from: f64) -> bool {
        self.rests = None;
        self.since = (!self.sound.play(from)).then(|| (from, Instant::now()));
        true
    }

    fn pause(&mut self) {
        self.rests = self.clock();
        self.since = None;
        self.sound.pause();
    }

    fn set_rate(&mut self, rate: f32) {
        self.since = self.clock().map(|at| (at, Instant::now()));
        self.rate = f64::from(rate);
        self.sound.set_rate(rate);
    }

    fn is_playing(&self) -> bool {
        self.clock().map_or_else(|| self.sound.is_playing(), |at| at < self.duration())
    }
}
