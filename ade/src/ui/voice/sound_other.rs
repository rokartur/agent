//! Sound through the default output, decoded here, and on Windows the voices of its speech interface. Linux has no voice
//! that every desktop comes with, and Chromium offered none there.

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use cpal::{ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig};

use super::super::decode::{Pcm, decode};
use super::{Sound, Told};

/// The end to end tests really play and speak, unheard by whoever sits at that computer.
const QUIET: bool = cfg!(feature = "driver");

/// The sound decoded last for its waveform, which plays next.
static DECODED: Mutex<Option<(u64, Arc<Pcm>)>> = Mutex::new(None);

fn mark(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The samples of the first channel of the file at `path`, for its waveform. Off the main thread: it decodes it all.
pub fn samples(path: &Path) -> Option<Vec<f32>> {
    let bytes = std::fs::read(path).ok()?;
    let pcm = Arc::new(decode(&bytes)?);
    *held(&DECODED) = Some((mark(&bytes), pcm.clone()));
    Some(pcm.first_channel())
}

/// The sound of a file's bytes, None for what cannot be decoded.
pub fn open(bytes: &[u8]) -> Option<Box<dyn Sound>> {
    let decoded = held(&DECODED).take().filter(|(of, _)| *of == mark(bytes));
    let pcm = decoded.map_or_else(|| decode(bytes).map(Arc::new), |(_, pcm)| Some(pcm))?;
    Some(Box::new(Player {
        play: Arc::new(Mutex::new(Play { tape: Tape::new(pcm), playing: false, silent: 0 })),
        output: None,
        #[cfg(feature = "driver")]
        level: super::heard::level(bytes),
    }))
}

/// What the output reads from.
struct Play {
    tape: Tape,
    playing: bool,
    /// Frames of silence since the sound ended: the output still holds its last part until some have gone.
    silent: u32,
}

struct Player {
    play: Arc<Mutex<Play>>,
    /// The open output, and whether it broke.
    output: Option<(Stream, Arc<AtomicBool>)>,
    #[cfg(feature = "driver")]
    level: f64,
}

impl Player {
    fn output(&mut self) -> bool {
        if self.output.as_ref().is_none_or(|(_, broken)| broken.load(Ordering::Relaxed)) {
            self.output = connect(&self.play);
        }
        self.output.as_ref().is_some_and(|(stream, _)| stream.play().is_ok())
    }
}

impl Sound for Player {
    fn duration(&self) -> f64 {
        let play = held(&self.play);
        play.tape.pcm.frames() as f64 / f64::from(play.tape.pcm.rate)
    }

    fn position(&self) -> f64 {
        let play = held(&self.play);
        play.tape.at / f64::from(play.tape.pcm.rate)
    }

    fn play(&mut self, from: f64) -> bool {
        #[cfg(feature = "driver")]
        {
            let speed = held(&self.play).tape.speed as f32;
            super::heard::played(speed, self.duration(), self.level);
            if super::heard::hangs() {
                return true;
            }
        }
        {
            let mut play = held(&self.play);
            play.tape.seek(from);
            (play.playing, play.silent) = (true, 0);
        }
        let opened = self.output();
        held(&self.play).playing &= opened;
        opened
    }

    fn pause(&mut self) {
        held(&self.play).playing = false;
        if let Some((stream, _)) = &self.output {
            // Where the device cannot rest it plays silence.
            let _ = stream.pause();
        }
    }

    fn set_rate(&mut self, rate: f32) {
        held(&self.play).tape.speed = f64::from(rate).clamp(0.25, 8.);
    }

    fn is_playing(&self) -> bool {
        #[cfg(feature = "driver")]
        if super::heard::hangs() {
            return true;
        }
        held(&self.play).playing
    }
}

fn connect(play: &Arc<Mutex<Play>>) -> Option<(Stream, Arc<AtomicBool>)> {
    let device = cpal::default_host().default_output_device()?;
    let supported = device.default_output_config().ok()?;
    let (format, config) = (supported.sample_format(), StreamConfig::from(supported));
    match format {
        SampleFormat::F32 => stream::<f32>(&device, config, play),
        SampleFormat::I16 => stream::<i16>(&device, config, play),
        SampleFormat::U16 => stream::<u16>(&device, config, play),
        SampleFormat::I32 => stream::<i32>(&device, config, play),
        SampleFormat::U8 => stream::<u8>(&device, config, play),
        _ => None,
    }
}

fn stream<T: SizedSample + FromSample<f32>>(device: &cpal::Device, config: StreamConfig, play: &Arc<Mutex<Play>>) -> Option<(Stream, Arc<AtomicBool>)> {
    let (channels, rate) = (usize::from(config.channels.max(1)), config.sample_rate);
    let broken = Arc::new(AtomicBool::new(false));
    let (play, breaks) = (play.clone(), broken.clone());
    let write = move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
        let mut play = held(&play);
        for frame in data.chunks_mut(channels) {
            let next = if play.playing && play.silent == 0 { play.tape.next(rate) } else { None };
            if next.is_none() && play.playing {
                play.silent += 1;
                play.playing = play.silent < rate / 10;
            }
            let [left, right] = next.filter(|_| !QUIET).unwrap_or_default();
            for (channel, sample) in frame.iter_mut().enumerate() {
                *sample = T::from_sample(match (channels, channel) {
                    (1, _) => (left + right) / 2.,
                    (_, 0) => left,
                    (_, 1) => right,
                    _ => 0.,
                });
            }
        }
    };
    let error = move |error: cpal::Error| {
        // cpal reports these while the stream keeps running.
        if !matches!(error.kind(), ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied) {
            breaks.store(true, Ordering::Relaxed);
        }
    };
    Some((device.build_output_stream(config, write, error, None).ok()?, broken))
}

/// Gives a sound's frames at a speed that leaves its pitch (WSOLA): short pieces lie over each other, each taken from
/// near where the speed puts it, there where it goes on best from the piece before.
struct Tape {
    pcm: Arc<Pcm>,
    speed: f64,
    /// How far the sound is, in its own frames.
    at: f64,
    /// Where the next piece is meant to start, and where the one before went on.
    place: f64,
    follows: usize,
    /// Frames ready to be heard at the sound's own rate, and the place between them.
    ready: Vec<[f32; 2]>,
    read: f64,
}

impl Tape {
    fn new(pcm: Arc<Pcm>) -> Tape {
        Tape { pcm, speed: 1., at: 0., place: 0., follows: 0, ready: Vec::new(), read: 1. }
    }

    fn seek(&mut self, seconds: f64) {
        self.at = (seconds.max(0.) * f64::from(self.pcm.rate)).min(self.pcm.frames() as f64);
        (self.place, self.follows, self.read) = (self.at, self.at as usize, 1.);
        self.ready.clear();
    }

    fn frame(&self, at: usize) -> [f32; 2] {
        let channels = self.pcm.channels;
        let Some(frame) = self.pcm.samples.get(at * channels..(at + 1) * channels) else { return [0.; 2] };
        let sample = |channel: usize| f32::from(frame[channel.min(channels - 1)]) / 32_768.;
        [sample(0), sample(1)]
    }

    /// Adds half a window of frames; false at the end of the sound.
    fn piece(&mut self) -> bool {
        let half = (self.pcm.rate as usize / 80).max(8);
        if self.place >= self.pcm.frames() as f64 {
            return false;
        }
        let meant = self.place as usize;
        let start = if (self.speed - 1.).abs() < 1e-3 { self.follows } else { self.closest(meant, half) };
        for step in 0..half {
            let share = step as f32 / half as f32;
            let ([old_left, old_right], [left, right]) = (self.frame(self.follows + step), self.frame(start + step));
            self.ready.push([old_left + (left - old_left) * share, old_right + (right - old_right) * share]);
        }
        self.follows = start + half;
        self.place += half as f64 * self.speed;
        true
    }

    /// The start near `meant` whose sound is most like what would have followed.
    fn closest(&self, meant: usize, half: usize) -> usize {
        let mono = |at: usize| self.frame(at).iter().sum::<f32>();
        // A few points tell a likeness; every one would cost the output's thread too much.
        let points: Vec<(usize, f32)> = (0..half).step_by((half / 60).max(1)).map(|step| (step, mono(self.follows + step))).collect();
        let reach = half * 2 / 3;
        let likeness = |start: usize| {
            let (sum, power) = points.iter().fold((0., 1e-6), |(sum, power), (step, wanted)| {
                let sample = mono(start + step);
                (sum + sample * wanted, power + sample * sample)
            });
            sum / f32::sqrt(power)
        };
        (meant.saturating_sub(reach)..=meant + reach).step_by((reach / 120).max(1)).max_by(|one, other| likeness(*one).total_cmp(&likeness(*other))).unwrap_or(meant)
    }

    /// The next frame for an output of `rate`; None at the end.
    fn next(&mut self, rate: u32) -> Option<[f32; 2]> {
        while self.read as usize + 3 > self.ready.len() {
            // One frame before the place stays for the curve through it.
            let gone = (self.read as usize).saturating_sub(1).min(self.ready.len());
            self.ready.drain(..gone);
            self.read -= gone as f64;
            if !self.piece() {
                self.at = self.pcm.frames() as f64;
                return None;
            }
        }
        let (at, between) = (self.read as usize, self.read.fract() as f32);
        let curve = |side: usize| {
            let [a, b, c, d] = [self.ready[at - 1][side], self.ready[at][side], self.ready[at + 1][side], self.ready[at + 2][side]];
            b + 0.5 * between * (c - a + between * (2. * a - 5. * b + 4. * c - d + between * (3. * (b - c) + d - a)))
        };
        let frame = [curve(0), curve(1)];
        let step = f64::from(self.pcm.rate) / f64::from(rate);
        self.read += step;
        self.at = (self.at + step * self.speed).min(self.pcm.frames() as f64);
        Some(frame)
    }
}

#[cfg(windows)]
pub use windows_voice::{System, voices};

/// SAPI, which Chromium spoke with.
#[cfg(windows)]
mod windows_voice {
    use std::sync::mpsc;

    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::Globalization::LCIDToLocaleName;
    use windows::Win32::Media::Speech::{
        ISpObjectToken, ISpObjectTokenCategory, ISpVoice, SPCAT_VOICES, SPEI_END_INPUT_STREAM, SPEI_START_INPUT_STREAM, SPEI_WORD_BOUNDARY, SPEVENT, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK,
        SpObjectTokenCategory, SpVoice,
    };
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
    use windows::core::{HSTRING, PCWSTR, PWSTR, w};

    use super::{QUIET, Told};

    enum Order {
        Pause,
        Resume,
    }

    /// An utterance of a system voice. Dropped, it is silent.
    pub struct System(mpsc::Sender<Order>);

    impl System {
        /// Speaks `text`; `voice` is a name of `voices`. None when that voice is not here.
        pub fn speak(text: &str, voice: Option<&str>, rate: f32) -> Option<(System, async_channel::Receiver<Told>)> {
            let (tell, told) = async_channel::unbounded();
            let (order, orders) = mpsc::channel();
            let (ready, begun) = mpsc::channel();
            let (text, wanted) = (text.to_string(), voice.map(str::to_string));
            std::thread::Builder::new().name("voice".into()).spawn(move || with_com(|| say(&text, wanted.as_deref(), rate, &ready, &orders, &tell))).ok()?;
            begun.recv().ok()?;
            Some((System(order), told))
        }

        pub fn pause(&self) {
            let _ = self.0.send(Order::Pause);
        }

        pub fn resume(&self) {
            let _ = self.0.send(Order::Resume);
        }
    }

    /// Runs `work` with COM, on a thread of its own: the interface's may not be the one COM wants.
    fn with_com<T>(work: impl FnOnce() -> T) -> T {
        // SAFETY: what `work` makes of COM is gone before COM is.
        unsafe {
            let entered = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let done = work();
            if entered {
                CoUninitialize();
            }
            done
        }
    }

    fn say(text: &str, wanted: Option<&str>, rate: f32, ready: &mpsc::Sender<()>, orders: &mpsc::Receiver<Order>, tell: &async_channel::Sender<Told>) -> Option<()> {
        let tell = |told: Told| {
            #[cfg(feature = "driver")]
            super::super::heard::told(told);
            let _ = tell.try_send(told);
        };
        // SAFETY: plain calls on the thread that made the voice; the text outlives its reading, as the voice goes first.
        unsafe {
            let speaker: ISpVoice = CoCreateInstance(&SpVoice, None, CLSCTX_ALL).ok()?;
            if let Some(wanted) = wanted {
                let (token, ..) = tokens().into_iter().find(|(_, name, _)| name == wanted)?;
                speaker.SetVoice(&token).ok()?;
            }
            // Chromium's scale: three times as fast is 10.
            speaker.SetRate((10. * rate.ln() / 3_f32.ln()).round().clamp(-10., 10.) as i32).ok()?;
            if QUIET {
                speaker.SetVolume(0).ok()?;
            }
            // SPFEI: the events asked for, with the two flags that must always be there.
            let events = [SPEI_START_INPUT_STREAM, SPEI_WORD_BOUNDARY, SPEI_END_INPUT_STREAM].iter().fold(1 << 30 | 1 << 33, |events: u64, event| events | 1 << event.0);
            speaker.SetNotifyWin32Event().ok()?;
            speaker.SetInterest(events, events).ok()?;
            #[cfg(feature = "driver")]
            super::super::heard::utterance(text, wanted, 0.);
            speaker.Speak(&HSTRING::from(text), (SPF_ASYNC.0 | SPF_IS_NOT_XML.0) as u32, None).ok()?;
            ready.send(()).ok()?;
            loop {
                match orders.try_recv() {
                    Ok(Order::Pause) => drop(speaker.Pause()),
                    Ok(Order::Resume) => drop(speaker.Resume()),
                    Err(mpsc::TryRecvError::Empty) => {}
                    Err(mpsc::TryRecvError::Disconnected) => {
                        // One that rests would not take the order to be silent.
                        let _ = speaker.Resume();
                        let _ = speaker.Speak(PCWSTR::null(), (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32, None);
                        return None;
                    }
                }
                let _ = speaker.WaitForNotifyEvent(20);
                loop {
                    let (mut event, mut count) = (SPEVENT::default(), 0);
                    if speaker.GetEvents(1, &mut event, &mut count).is_err() || count == 0 {
                        break;
                    }
                    let (WPARAM(length), LPARAM(at)) = (event.wParam, event.lParam);
                    match event._bitfield & 0xFFFF {
                        id if id == SPEI_START_INPUT_STREAM.0 => tell(Told::Started),
                        id if id == SPEI_WORD_BOUNDARY.0 => tell(Told::Word(at as usize, length)),
                        id if id == SPEI_END_INPUT_STREAM.0 => {
                            tell(Told::Ended);
                            return Some(());
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// A string COM gave, which it wants back.
    unsafe fn taken(text: PWSTR) -> String {
        unsafe {
            let own = text.to_string().unwrap_or_default();
            CoTaskMemFree(Some(text.0.cast_const().cast()));
            own
        }
    }

    /// The voices, each with its name and language.
    unsafe fn tokens() -> Vec<(ISpObjectToken, String, String)> {
        /// Where Windows 10 and later keep the voices of their own settings.
        const NEWER: PCWSTR = w!("HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Speech_OneCore\\Voices");
        let mut found: Vec<(ISpObjectToken, String, String)> = Vec::new();
        for place in [SPCAT_VOICES, NEWER] {
            let listed = || unsafe {
                let category: ISpObjectTokenCategory = CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL)?;
                category.SetId(place, false)?;
                category.EnumTokens(PCWSTR::null(), PCWSTR::null())
            };
            let Ok(list) = listed() else { continue };
            loop {
                let mut token = None;
                // SAFETY: room for the one token that is asked for.
                let Some(token) = unsafe { list.Next(1, &mut token, None) }.ok().and(token) else { break };
                // SAFETY: the strings are COM's own and given back once.
                let (name, language) = unsafe {
                    let Ok(name) = token.GetStringValue(PCWSTR::null()) else { continue };
                    let language = token.OpenKey(w!("Attributes")).and_then(|about| about.GetStringValue(w!("Language"))).map(|language| taken(language));
                    (taken(name), language.map(|language| locale(&language)).unwrap_or_default())
                };
                if found.iter().all(|(_, known, _)| *known != name) {
                    found.push((token, name, language));
                }
            }
        }
        found
    }

    /// "409" is en-US.
    fn locale(language: &str) -> String {
        let Ok(id) = u32::from_str_radix(language.split(';').next().unwrap_or_default(), 16) else { return String::new() };
        let mut name = [0; 85];
        // SAFETY: the name fits the buffer, whose length goes along.
        let length = unsafe { LCIDToLocaleName(id, Some(&mut name), 0) };
        String::from_utf16_lossy(&name[..usize::try_from(length).unwrap_or(0).saturating_sub(1)])
    }

    /// The voices of this computer: the identifier, the name and the language of each. Chromium's identifier of a voice
    /// was its name, which is what the settings keep.
    pub fn voices() -> Vec<(String, String, String)> {
        // SAFETY: COM is there for as long as the tokens.
        let list = || with_com(|| unsafe { tokens() }.into_iter().map(|(_, name, language)| (name.clone(), name, language)).collect());
        std::thread::spawn(list).join().unwrap_or_default()
    }
}

#[cfg(not(windows))]
pub struct System;

#[cfg(not(windows))]
impl System {
    pub fn speak(_: &str, _: Option<&str>, _: f32) -> Option<(System, async_channel::Receiver<Told>)> {
        None
    }

    pub fn pause(&self) {}

    pub fn resume(&self) {}
}

#[cfg(not(windows))]
pub fn voices() -> Vec<(String, String, String)> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tone of `seconds` at 1 kHz.
    fn tone(seconds: usize) -> Tape {
        let samples = (0..8_000 * seconds).map(|at| ((at as f32 / 8. * std::f32::consts::TAU).sin() * 16_000.) as i16).collect();
        Tape::new(Arc::new(Pcm { rate: 8_000, channels: 1, samples }))
    }

    /// How many waves a second the output has, and how many seconds.
    fn heard(tape: &mut Tape, rate: u32) -> (f32, f32) {
        let frames: Vec<f32> = std::iter::from_fn(|| tape.next(rate)).map(|[left, _]| left).collect();
        let waves = frames.windows(2).filter(|pair| pair[0] < 0. && pair[1] >= 0.).count() as f32;
        let seconds = frames.len() as f32 / rate as f32;
        (waves / seconds, seconds)
    }

    #[test]
    fn speed_changes_the_length_and_not_the_pitch() {
        for speed in [1., 0.5, 1.5, 2.] {
            let mut tape = tone(2);
            tape.speed = speed;
            let (pitch, seconds) = heard(&mut tape, 48_000);
            assert!((pitch - 1_000.).abs() < 40., "{speed}: {pitch}");
            assert!((seconds - 2. / speed as f32).abs() < 0.05, "{speed}: {seconds}");
            assert_eq!(tape.at, 16_000.);
        }
    }

    #[test]
    fn at_its_own_speed_and_rate_a_sound_stays_as_it_is_and_starts_anywhere() {
        let mut tape = tone(1);
        tape.seek(0.5);
        let frames: Vec<f32> = std::iter::from_fn(|| tape.next(8_000)).map(|[left, _]| left).collect();
        assert!((3_990..=4_100).contains(&frames.len()), "{}", frames.len());
        for (at, frame) in frames.iter().take(3_000).enumerate() {
            assert!((frame - tape.frame(4_001 + at)[0]).abs() < 1e-3, "{at}");
        }
        tape.seek(9.);
        assert!(tape.next(8_000).is_none());
    }
}
