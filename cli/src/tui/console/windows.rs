//! The Windows console's raw input, for terminals that send whole key records with it (Windows Terminal). In any other
//! one, raw input would lose keys such as Shift+Enter, so crossterm keeps reading there.

use std::fs::{File, OpenOptions};
use std::io::{Error, IsTerminal, Result, Write};
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use crossterm::event::{self, Event};

use super::decoder::{Decoder, Key};

type Handle = *mut std::ffi::c_void;

unsafe extern "system" {
    fn GetConsoleMode(console: Handle, mode: *mut u32) -> i32;
    fn SetConsoleMode(console: Handle, mode: u32) -> i32;
    fn ReadConsoleInputW(console: Handle, records: *mut Record, length: u32, read: *mut u32) -> i32;
    fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetForegroundWindow() -> Handle;
    fn GetWindowThreadProcessId(window: Handle, process: *mut u32) -> u32;
    fn GetKeyboardLayout(thread: u32) -> Handle;
    fn MapVirtualKeyExW(code: u32, kind: u32, layout: Handle) -> u32;
}

const ENABLE_VIRTUAL_TERMINAL_INPUT: u32 = 0x0200;
const WAIT_OBJECT_0: u32 = 0;
const WAIT_TIMEOUT: u32 = 0x102;
const KEY_EVENT: u16 = 1;
const WINDOW_BUFFER_SIZE_EVENT: u16 = 4;
const FOCUS_EVENT: u16 = 0x10;
const MAPVK_VK_TO_CHAR: u32 = 2;

const KEY_RECORDS_ON: &str = "\x1b[?9001h";
const KEY_RECORDS_OFF: &str = "\x1b[?9001l";
/// Asks whether the terminal sends key records, then for its device attributes, which every terminal answers.
const KEY_RECORDS_QUESTION: &str = "\x1b[?9001$p\x1b[c";
/// An answer after that would show as typed text.
const ANSWER_WAIT: Duration = Duration::from_secs(1);
/// How long after an ESC the rest of its sequence may come.
const SEQUENCE_WAIT: Duration = Duration::from_millis(20);

/// An `INPUT_RECORD`, with the fields a key event has. Other kinds fill the same bytes, and any bytes are valid here.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Record {
    kind: u16,
    down: i32,
    repeat: u16,
    vk: u16,
    scan: u16,
    unit: u16,
    state: u32,
}

/// Whether the console gives raw input now.
static RAW: AtomicBool = AtomicBool::new(false);
static READER: Mutex<Reader> = Mutex::new(Reader { input: None, decoder: Decoder::new(layout_character) });

struct Reader {
    input: Option<File>,
    decoder: Decoder,
}

/// Switches the console to raw input if the terminal sends key records. Asked once: it stays the same terminal.
pub(in crate::tui) fn start() {
    static KEY_RECORDS: OnceLock<bool> = OnceLock::new();
    let ask = || {
        let mut reader = reader();
        reader.ask(KEY_RECORDS_QUESTION).is_ok() && reader.decoder.key_records
    };
    if *KEY_RECORDS.get_or_init(ask) {
        reader().decoder.reset();
        if send(KEY_RECORDS_ON).and_then(|()| raw_input(true)).is_ok() {
            RAW.store(true, Ordering::Release);
        } else {
            let _ = send(KEY_RECORDS_OFF);
        }
    }
}

/// Gives the console back as other programs expect it. Takes no lock: the panic hook calls it.
pub(in crate::tui) fn stop() {
    if RAW.swap(false, Ordering::AcqRel) {
        let _ = send(KEY_RECORDS_OFF);
        let _ = raw_input(false);
    }
}

/// crossterm's mouse capture sets the whole console mode; this puts raw input back.
pub(in crate::tui) fn keep() {
    if RAW.load(Ordering::Acquire) {
        let _ = raw_input(true);
    }
}

/// What the terminal answers to `question`, which asks for its background color and then its device attributes. The
/// input around the answer stays for `read`.
pub(in crate::tui) fn background_answer(question: &str) -> Option<String> {
    let raw = RAW.load(Ordering::Acquire);
    // A console without raw input may give no answer: https://github.com/microsoft/terminal/pull/17729
    if !raw {
        raw_input(true).ok()?;
    }
    let mut reader = reader();
    reader.decoder.background = None;
    let asked = reader.ask(question);
    if !raw {
        let _ = raw_input(false);
    }
    asked.ok()?;
    reader.decoder.background.take()
}

pub(in crate::tui) fn poll(timeout: Duration) -> Result<bool> {
    let mut reader = reader();
    // Keys typed while the terminal was asked are read by neither crossterm nor a raw console again.
    if !reader.decoder.events.is_empty() {
        return Ok(true);
    }
    if !RAW.load(Ordering::Acquire) {
        drop(reader);
        return event::poll(timeout);
    }
    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let waiting = reader.decoder.waiting();
        if reader.wait(if waiting { left.min(SEQUENCE_WAIT) } else { left })? {
            reader.take()?;
        } else if waiting && left >= SEQUENCE_WAIT {
            reader.decoder.flush();
        }
        if !reader.decoder.events.is_empty() {
            return Ok(true);
        }
        if Instant::now() >= deadline {
            return Ok(false);
        }
    }
}

pub(in crate::tui) fn read() -> Result<Event> {
    loop {
        if let Some(event) = reader().decoder.events.pop_front() {
            return Ok(event);
        }
        if !RAW.load(Ordering::Acquire) {
            return event::read();
        }
        poll(Duration::from_millis(50))?;
    }
}

impl Reader {
    fn input(&mut self) -> Result<Handle> {
        if self.input.is_none() {
            self.input = Some(console_input()?);
        }
        Ok(self.input.as_ref().map_or(std::ptr::null_mut(), |input| input.as_raw_handle().cast()))
    }

    fn wait(&mut self, timeout: Duration) -> Result<bool> {
        // SAFETY: the handle is the open console input this reader keeps.
        match unsafe { WaitForSingleObject(self.input()?, timeout.as_millis() as u32) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(Error::last_os_error()),
        }
    }

    /// Reads the records that are there; blocks when none is.
    fn take(&mut self) -> Result<()> {
        let mut records = [Record::default(); 256];
        let mut count = 0;
        // SAFETY: `records` holds as many records as the call may write, and `count` outlives it.
        if unsafe { ReadConsoleInputW(self.input()?, records.as_mut_ptr(), records.len() as u32, &mut count) } == 0 {
            return Err(Error::last_os_error());
        }
        for record in &records[..count as usize] {
            match record.kind {
                KEY_EVENT => self.decoder.key(Key { vk: record.vk, unit: record.unit, down: record.down != 0, state: record.state }),
                WINDOW_BUFFER_SIZE_EVENT => self.decoder.events.extend(crossterm::terminal::size().map(|(width, height)| Event::Resize(width, height))),
                // Raw input has focus in it as a sequence; this one comes while the terminal is asked.
                FOCUS_EVENT => self.decoder.events.push_back(if record.down != 0 { Event::FocusGained } else { Event::FocusLost }),
                _ => {}
            }
        }
        Ok(())
    }

    /// Sends `question`, which ends by asking for the device attributes, and reads until the terminal told them.
    fn ask(&mut self, question: &str) -> Result<()> {
        if !std::io::stdout().is_terminal() || !crossterm::ansi_support::supports_ansi() {
            return Ok(());
        }
        self.decoder.answered = false;
        send(question)?;
        let deadline = Instant::now() + ANSWER_WAIT;
        while !self.decoder.answered
            && let Some(left) = deadline.checked_duration_since(Instant::now())
        {
            if self.wait(left)? {
                self.take()?;
            }
        }
        Ok(())
    }
}

fn reader() -> MutexGuard<'static, Reader> {
    READER.lock().unwrap_or_else(PoisonError::into_inner)
}

fn console_input() -> Result<File> {
    OpenOptions::new().read(true).write(true).open("CONIN$")
}

fn send(sequence: &str) -> Result<()> {
    let mut out = std::io::stdout().lock();
    out.write_all(sequence.as_bytes())?;
    out.flush()
}

fn raw_input(on: bool) -> Result<()> {
    let input = console_input()?;
    let mut mode = 0;
    // SAFETY: `input` is an open console input and `mode` outlives the calls.
    unsafe {
        if GetConsoleMode(input.as_raw_handle().cast(), &mut mode) == 0 {
            return Err(Error::last_os_error());
        }
        mode = if on { mode | ENABLE_VIRTUAL_TERMINAL_INPUT } else { mode & !ENABLE_VIRTUAL_TERMINAL_INPUT };
        if SetConsoleMode(input.as_raw_handle().cast(), mode) == 0 { Err(Error::last_os_error()) } else { Ok(()) }
    }
}

/// The character `vk` types alone on the layout of the window in front, the terminal's; a console program has none.
fn layout_character(vk: u16) -> Option<char> {
    // SAFETY: these calls take no memory but the optional process id, and a missing window gives this thread's layout.
    let character = unsafe {
        let layout = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut()));
        MapVirtualKeyExW(u32::from(vk), MAPVK_VK_TO_CHAR, layout)
    };
    // The top bit marks a dead key.
    char::from_u32(character).filter(|ch| !ch.is_control())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

    unsafe extern "system" {
        fn WriteConsoleInputW(console: Handle, records: *const Record, length: u32, written: *mut u32) -> i32;
    }

    /// Runs again in a process with a console of its own, since other tests share this one's.
    #[test]
    fn a_raw_console_gives_an_empty_paste_and_the_keys_around_it() {
        const CHILD: &str = "AGENT_TEST_CONSOLE";
        if std::env::var_os(CHILD).is_none() {
            let name = "tui::console::windows::tests::a_raw_console_gives_an_empty_paste_and_the_keys_around_it";
            let output = crate::process::command(std::env::current_exe().unwrap()).args(["--exact", name, "--nocapture"]).env(CHILD, "1").output().unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
            return;
        }
        raw_input(true).unwrap();
        RAW.store(true, Ordering::Release);
        let input = console_input().unwrap();
        let record = |vk, unit, state| Record { kind: KEY_EVENT, down: 1, repeat: 1, vk, scan: 0, unit, state };
        let mut records = vec![record(0x41, 97, 0)];
        // The report at the end stays cut short.
        records.extend("\x1b[200~\x1b[201~\x1b[13;28;13;1;16;1_\x1b[<0;3;2M\x1b[<0;3".encode_utf16().map(|unit| record(0, unit, 0)));
        let mut written = 0;
        // SAFETY: `input` is this process's console, and the records and `written` outlive the call.
        assert_ne!(unsafe { WriteConsoleInputW(input.as_raw_handle().cast(), records.as_ptr(), records.len() as u32, &mut written) }, 0, "{}", Error::last_os_error());
        assert_eq!(written as usize, records.len());
        let mut events = Vec::new();
        while poll(Duration::from_millis(500)).unwrap() {
            events.push(read().unwrap());
        }
        stop();
        let press = MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: 2, row: 1, modifiers: KeyModifiers::NONE };
        let expected = [Event::Key(KeyCode::Char('a').into()), Event::Paste(String::new()), Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT)), Event::Mouse(press)];
        assert_eq!(events, expected);
    }
}
