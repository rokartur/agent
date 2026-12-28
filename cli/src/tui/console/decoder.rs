//! Makes crossterm events of a Windows console's virtual terminal input.

use std::collections::VecDeque;

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

const ESC: u16 = 0x1b;
const CTRL_C: u16 = 3;
const BRACKET: u16 = b'[' as u16;
/// Longer than any key report, `ESC [ 65535;65535;65535;1;65535;65535 _`.
const REPORT_LIMIT: usize = 40;

const VK_MENU: u16 = 0x12;
const VK_NUMPAD0: u16 = 0x60;
const VK_NUMPAD9: u16 = 0x69;

/// The fields of a `KEY_EVENT_RECORD` that matter here.
#[derive(Clone, Copy)]
pub(super) struct Key {
    /// 0 for a unit of raw terminal input.
    pub vk: u16,
    pub unit: u16,
    pub down: bool,
    pub state: u32,
}

/// The console gives raw input one UTF-16 unit a record. Keys are in it as reports of whole key records (win32-input-mode,
/// `ESC [ Vk;Sc;Uc;Kd;Cs;Rc _`), and a console inside another may wrap every unit of a sequence in one, so reports are
/// unwrapped first and what they carry is read as input again.
pub(super) struct Decoder {
    pub events: VecDeque<Event>,
    /// The terminal answered `ESC [ ? 9001 $ p`: it sends key records.
    pub key_records: bool,
    /// The terminal told its device attributes, asked for after that, so no other answer comes.
    pub answered: bool,
    /// The terminal's answer to a question for its background color.
    pub background: Option<String>,
    /// The character a key types on the current keyboard layout, without modifiers.
    layout: fn(u16) -> Option<char>,
    /// The start of what may be a key report.
    report: Vec<u16>,
    /// The start of an escape sequence.
    sequence: Vec<u16>,
    paste: Option<Vec<u16>>,
    high_surrogate: Option<u16>,
}

impl Decoder {
    pub const fn new(layout: fn(u16) -> Option<char>) -> Self {
        Self { events: VecDeque::new(), key_records: false, answered: false, background: None, layout, report: Vec::new(), sequence: Vec::new(), paste: None, high_surrogate: None }
    }

    /// Drops input that was cut off when another program took the terminal.
    pub fn reset(&mut self) {
        self.report.clear();
        self.sequence.clear();
        self.paste = None;
        self.high_surrogate = None;
    }

    pub fn key(&mut self, key: Key) {
        // A character composed on the numeric keypad comes with the release of Alt.
        let composed = key.vk == VK_MENU && !key.down && key.unit != 0;
        // Terminals strip control characters from a paste, so this is the user, and the end of the paste got lost.
        if key.vk != 0 && key.down && key.unit == CTRL_C {
            self.reset();
        }
        if key.vk == 0 {
            if key.down {
                self.wire(key.unit);
            }
        } else if let Some(paste) = &mut self.paste {
            // The console turns the line breaks and tabs of a paste into keys.
            if (key.down || composed) && key.unit != 0 {
                paste.push(key.unit);
            }
        } else {
            self.flush();
            self.native(key, composed);
        }
    }

    /// Whether an escape sequence waits for its end, which may be a lone Esc instead.
    pub fn waiting(&self) -> bool {
        self.paste.is_none() && !(self.report.is_empty() && self.sequence.is_empty())
    }

    /// Nothing followed the start of a sequence: it was the Esc key, or Alt with a character.
    pub fn flush(&mut self) {
        for unit in std::mem::take(&mut self.report) {
            self.terminal(unit);
        }
        if self.paste.is_some() {
            return;
        }
        match std::mem::take(&mut self.sequence)[..] {
            [ESC] => self.press(KeyCode::Esc, KeyModifiers::NONE),
            // A terminal that sends key records sends Alt+[ as one too, so this is the start of a report that was cut short.
            [ESC, BRACKET] if self.key_records => {}
            [ESC, unit] => self.text(unit, KeyModifiers::ALT),
            _ => {}
        }
    }

    fn wire(&mut self, unit: u16) {
        if self.report.is_empty() {
            if unit == ESC {
                self.report.push(unit)
            } else {
                self.terminal(unit)
            }
            return;
        }
        let ch = char::from_u32(u32::from(unit)).unwrap_or_default();
        if ch == '_'
            && let Some(key) = key_report(&self.report)
        {
            self.report.clear();
            if key.vk == 0 && key.down {
                self.terminal(key.unit)
            } else {
                self.key(key)
            }
            return;
        }
        let expected = if self.report.len() == 1 { ch == '[' } else { ch.is_ascii_digit() || ch == ';' };
        if expected && self.report.len() < REPORT_LIMIT {
            self.report.push(unit);
        } else {
            for unit in std::mem::take(&mut self.report) {
                self.terminal(unit);
            }
            self.wire(unit);
        }
    }

    /// Takes the next unit of what the terminal sent.
    fn terminal(&mut self, unit: u16) {
        if self.sequence.is_empty() {
            match &mut self.paste {
                _ if unit == ESC => self.sequence.push(unit),
                Some(paste) => paste.push(unit),
                None => self.text(unit, KeyModifiers::NONE),
            }
            return;
        }
        self.sequence.push(unit);
        let sequence = String::from_utf16_lossy(&self.sequence);
        let body = &sequence[1..];
        let done = match body.as_bytes()[0] {
            b'[' => match body[1..].char_indices().last() {
                None | Some((_, ' '..='?')) => false,
                Some((at, end @ '@'..='~')) => {
                    self.control(&body[1..1 + at], end);
                    true
                }
                Some(_) => true,
            },
            b'O' => body[1..].chars().next().is_some_and(|end| {
                self.control("", end);
                true
            }),
            b']' | b'P' | b'^' | b'_' => {
                let ended = body.ends_with('\x07') || body.ends_with("\x1b\\");
                if ended && body.starts_with("]11;") {
                    self.background = Some(body.to_string());
                }
                ended
            }
            0x1b => {
                self.press(KeyCode::Esc, KeyModifiers::NONE);
                self.sequence.pop();
                return;
            }
            _ => {
                self.text(unit, KeyModifiers::ALT);
                true
            }
        };
        if done {
            self.sequence.clear();
        }
    }

    /// A sequence `ESC [ parameters end`, or `ESC O end`.
    fn control(&mut self, parameters: &str, end: char) {
        if let Some(paste) = &self.paste {
            if (parameters, end) == ("201", '~') {
                self.events.push_back(Event::Paste(String::from_utf16_lossy(paste)));
                self.paste = None;
            }
            return;
        }
        if let Some(state) = parameters.strip_prefix("?9001;").and_then(|rest| rest.strip_suffix('$')) {
            self.key_records = state == "1";
            return;
        }
        if parameters.starts_with('?') && end == 'c' {
            self.answered = true;
            return;
        }
        if let Some(button) = parameters.strip_prefix('<') {
            self.events.extend(mouse(button, end).map(Event::Mouse));
            return;
        }
        let mut numbers = parameters.split(';').map(|number| number.parse::<u8>().unwrap_or(1));
        let number = numbers.next().unwrap_or(1);
        // Sequences the user bound to keys in the terminal, or a terminal's own keys: Shift 1, Alt 2, Ctrl 4, counted from 1.
        let held = numbers.next().unwrap_or(1).saturating_sub(1);
        let modifiers = modifiers(held & 1 != 0, held & 2 != 0, held & 4 != 0);
        let code = match (end, number) {
            ('~', 200) => {
                self.paste = Some(Vec::new());
                return;
            }
            ('I' | 'O', _) if parameters.is_empty() => {
                self.events.push_back(if end == 'I' { Event::FocusGained } else { Event::FocusLost });
                return;
            }
            ('A', _) => KeyCode::Up,
            ('B', _) => KeyCode::Down,
            ('C', _) => KeyCode::Right,
            ('D', _) => KeyCode::Left,
            ('H', _) | ('~', 1 | 7) => KeyCode::Home,
            ('F', _) | ('~', 4 | 8) => KeyCode::End,
            ('Z', _) => return self.press(KeyCode::BackTab, KeyModifiers::SHIFT),
            ('~', 2) => KeyCode::Insert,
            ('~', 3) => KeyCode::Delete,
            ('~', 5) => KeyCode::PageUp,
            ('~', 6) => KeyCode::PageDown,
            ('P'..='S', _) => KeyCode::F(end as u8 - b'O'),
            ('~', 11..=15) => KeyCode::F(number - 10),
            ('~', 17..=21) => KeyCode::F(number - 11),
            ('~', 23 | 24) => KeyCode::F(number - 12),
            _ => return,
        };
        self.press(code, modifiers);
    }

    /// A character the terminal typed without a key record, such as one from an input method.
    fn text(&mut self, unit: u16, modifiers: KeyModifiers) {
        let code = match unit {
            0x0d => KeyCode::Enter,
            0x09 => KeyCode::Tab,
            0x08 | 0x7f => KeyCode::Backspace,
            0 => return self.press(KeyCode::Char(' '), modifiers | KeyModifiers::CONTROL),
            1..=26 => return self.press(KeyCode::Char(char::from(b'a' - 1 + unit as u8)), modifiers | KeyModifiers::CONTROL),
            _ => match self.character(unit) {
                Some(ch) => KeyCode::Char(ch),
                None => return,
            },
        };
        self.press(code, modifiers);
    }

    /// Joins the halves of a character outside the basic plane, which come as two records.
    fn character(&mut self, unit: u16) -> Option<char> {
        let high = self.high_surrogate.take();
        if (0xd800..0xdc00).contains(&unit) {
            self.high_surrogate = Some(unit);
            return None;
        }
        char::decode_utf16(high.into_iter().chain([unit])).last()?.ok()
    }

    fn press(&mut self, code: KeyCode, modifiers: KeyModifiers) {
        self.events.push_back(Event::Key(KeyEvent::new(code, modifiers)));
    }

    /// The event crossterm makes of the same key record, whose reader this one stands in for.
    fn native(&mut self, key: Key, composed: bool) {
        let modifiers = modifiers(key.state & 0x10 != 0, key.state & 0x3 != 0, key.state & 0xc != 0);
        if composed {
            if let Some(ch) = self.character(key.unit) {
                self.press(KeyCode::Char(ch), KeyModifiers::NONE);
            }
            return;
        }
        // The digits of a character being composed.
        if modifiers == KeyModifiers::ALT && (VK_NUMPAD0..=VK_NUMPAD9).contains(&key.vk) {
            return;
        }
        let code = match key.vk {
            0x10..=VK_MENU => return,
            0x08 => KeyCode::Backspace,
            0x09 if modifiers.contains(KeyModifiers::SHIFT) => KeyCode::BackTab,
            0x09 => KeyCode::Tab,
            0x0d => KeyCode::Enter,
            0x1b => KeyCode::Esc,
            0x21 => KeyCode::PageUp,
            0x22 => KeyCode::PageDown,
            0x23 => KeyCode::End,
            0x24 => KeyCode::Home,
            0x25 => KeyCode::Left,
            0x26 => KeyCode::Up,
            0x27 => KeyCode::Right,
            0x28 => KeyCode::Down,
            0x2d => KeyCode::Insert,
            0x2e => KeyCode::Delete,
            0x70..=0x87 => KeyCode::F((key.vk - 0x6f) as u8),
            // With Ctrl a key types a control character or none, so its own is looked up. Letters are the same key code
            // on every layout, which keeps Ctrl+C on one without Latin letters.
            _ if key.unit < 0x20 => {
                let letter = u8::try_from(key.vk).ok().filter(u8::is_ascii_uppercase).map(char::from);
                let Some(ch) = letter.or_else(|| (self.layout)(key.vk)) else { return };
                let upper = (key.state & 0x10 != 0) != (key.state & 0x80 != 0);
                KeyCode::Char(if upper { ch.to_ascii_uppercase() } else { ch.to_ascii_lowercase() })
            }
            _ => match self.character(key.unit) {
                Some(ch) => KeyCode::Char(ch),
                None => return,
            },
        };
        let kind = if key.down { KeyEventKind::Press } else { KeyEventKind::Release };
        self.events.push_back(Event::Key(KeyEvent::new_with_kind(code, modifiers, kind)));
    }
}

fn modifiers(shift: bool, alt: bool, control: bool) -> KeyModifiers {
    let mut modifiers = KeyModifiers::NONE;
    modifiers.set(KeyModifiers::SHIFT, shift);
    modifiers.set(KeyModifiers::ALT, alt);
    modifiers.set(KeyModifiers::CONTROL, control);
    modifiers
}

/// The key record in `ESC [ Vk;Sc;Uc;Kd;Cs;Rc`.
fn key_report(report: &[u16]) -> Option<Key> {
    let report = String::from_utf16(report).ok()?;
    let mut fields = report.strip_prefix("\x1b[")?.split(';').map(|field| if field.is_empty() { Some(0) } else { field.parse::<u16>().ok() });
    let mut field = || fields.next().unwrap_or(Some(0));
    let (vk, _scan, unit, down, state) = (field()?, field()?, field()?, field()?, field()?);
    Some(Key { vk, unit, down: down != 0, state: u32::from(state) })
}

/// A mouse report `ESC [ < button;column;row` with `M` for a press and `m` for a release.
fn mouse(parameters: &str, end: char) -> Option<MouseEvent> {
    let mut numbers = parameters.split(';').map(str::parse::<u16>);
    let mut number = || numbers.next()?.ok();
    let (report, column, row) = (number()?, number()?.checked_sub(1)?, number()?.checked_sub(1)?);
    let button = match report & 0b11 {
        0 => MouseButton::Left,
        1 => MouseButton::Middle,
        _ => MouseButton::Right,
    };
    let kind = match (report & 0b1100_0011, report & 0b10_0000 != 0) {
        (64, _) => MouseEventKind::ScrollUp,
        (65, _) => MouseEventKind::ScrollDown,
        (66, _) => MouseEventKind::ScrollLeft,
        (67, _) => MouseEventKind::ScrollRight,
        (3, true) => MouseEventKind::Moved,
        (0..=2, true) => MouseEventKind::Drag(button),
        (0..=2, false) if end == 'M' => MouseEventKind::Down(button),
        (0..=2, false) => MouseEventKind::Up(button),
        _ => return None,
    };
    Some(MouseEvent { kind, column, row, modifiers: modifiers(report & 4 != 0, report & 8 != 0, report & 16 != 0) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decoder() -> Decoder {
        Decoder::new(|vk| (vk == 0xbf).then_some('/'))
    }

    fn events(decoder: &mut Decoder, input: &str) -> Vec<Event> {
        for unit in input.encode_utf16() {
            decoder.key(Key { vk: 0, unit, down: true, state: 0 });
        }
        decoder.events.drain(..).collect()
    }

    fn decode(input: &str) -> Vec<Event> {
        events(&mut decoder(), input)
    }

    fn key(code: KeyCode, modifiers: KeyModifiers) -> Event {
        Event::Key(KeyEvent::new(code, modifiers))
    }

    fn paste(text: &str) -> Event {
        Event::Paste(text.into())
    }

    #[test]
    fn a_paste_is_one_event_also_when_it_is_empty() {
        assert_eq!(decode("\x1b[200~\x1b[201~"), [paste("")]);
        assert_eq!(decode("\x1b[200~ \x1b[201~x"), [paste(" "), key(KeyCode::Char('x'), KeyModifiers::NONE)]);
        // The console reports the line break as the Enter key, pressed and released.
        assert_eq!(decode("\x1b[200~zażółć 🦀\x1b[13;28;13;1;0;1_\x1b[13;28;13;0;0;1_b\r\x1b[201~"), [paste("zażółć 🦀\rb\r")]);
    }

    #[test]
    fn a_paste_can_arrive_in_parts_and_with_every_unit_in_a_report() {
        let mut parts = decoder();
        assert!(events(&mut parts, "\x1b[200~a\x1b[20").is_empty() && !parts.waiting(), "a slow paste is not an Esc key");
        assert_eq!(events(&mut parts, "1~"), [paste("a")]);
        let wrapped: String = "\x1b[200~a🦀\x1b[201~".encode_utf16().map(|unit| format!("\x1b[0;0;{unit};1;0;1_")).collect();
        assert_eq!(decode(&wrapped), [paste("a🦀")]);
        let mut endless = decoder();
        assert_eq!(events(&mut endless, "\x1b[200~a\x1b[67;46;3;1;8;1_b"), [key(KeyCode::Char('c'), KeyModifiers::CONTROL), key(KeyCode::Char('b'), KeyModifiers::NONE)]);
        let mut cut = decoder();
        events(&mut cut, "\x1b[200~lost");
        cut.reset();
        assert_eq!(events(&mut cut, "x"), [key(KeyCode::Char('x'), KeyModifiers::NONE)]);
    }

    #[test]
    fn key_reports_give_the_keys_crossterm_reads_from_the_records() {
        let (none, shift, control, alt) = (KeyModifiers::NONE, KeyModifiers::SHIFT, KeyModifiers::CONTROL, KeyModifiers::ALT);
        for (report, expected) in [
            ("65;30;97;1;0;1", key(KeyCode::Char('a'), none)),
            ("65;30;65;1;16;1", key(KeyCode::Char('A'), shift)),
            ("13;28;13;1;16;1", key(KeyCode::Enter, shift)),
            ("9;15;9;1;16;1", key(KeyCode::BackTab, shift)),
            ("67;46;3;1;8;1", key(KeyCode::Char('c'), control)),
            ("67;46;3;1;24;1", key(KeyCode::Char('C'), control | shift)),
            ("191;53;0;1;8;1", key(KeyCode::Char('/'), control)),
            ("86;47;118;1;2;1", key(KeyCode::Char('v'), alt)),
            ("65;30;261;1;9;1", key(KeyCode::Char('ą'), control | alt)),
            ("27;1;27;1;0;1", key(KeyCode::Esc, none)),
            ("38;72;0;1;264;1", key(KeyCode::Up, control)),
            ("112;59;0;1;0;1", key(KeyCode::F(1), none)),
            ("65;30;97;0;0;1", Event::Key(KeyEvent::new_with_kind(KeyCode::Char('a'), none, KeyEventKind::Release))),
            ("18;56;261;0;0;1", key(KeyCode::Char('ą'), none)),
        ] {
            assert_eq!(decode(&format!("\x1b[{report}_")), [expected], "{report}");
        }
        assert_eq!(decode("\x1b[231;0;55358;1;0;1_\x1b[231;0;56704;1;0;1_"), [key(KeyCode::Char('🦀'), none)]);
        for silent in ["17;29;0;1;8;1", "16;42;0;1;16;1", "18;56;0;0;0;1", "97;79;0;1;2;1", "20;58;0;1;128;1"] {
            assert_eq!(decode(&format!("\x1b[{silent}_")), [], "{silent}");
        }
    }

    #[test]
    fn mouse_focus_and_plain_sequences_are_read_too() {
        let mouse = |kind, column, row, modifiers| Event::Mouse(MouseEvent { kind, column, row, modifiers });
        let none = KeyModifiers::NONE;
        assert_eq!(
            decode("\x1b[<0;3;2M\x1b[<32;4;2M\x1b[<0;4;2m\x1b[<35;1;1M\x1b[<80;300;1M"),
            [
                mouse(MouseEventKind::Down(MouseButton::Left), 2, 1, none),
                mouse(MouseEventKind::Drag(MouseButton::Left), 3, 1, none),
                mouse(MouseEventKind::Up(MouseButton::Left), 3, 1, none),
                mouse(MouseEventKind::Moved, 0, 0, none),
                mouse(MouseEventKind::ScrollUp, 299, 0, KeyModifiers::CONTROL),
            ]
        );
        assert_eq!(decode("\x1b[I\x1b[O"), [Event::FocusGained, Event::FocusLost]);
        assert_eq!(decode("\x1b[A\x1b[1;5C\x1bOP\x1b[3~"), [key(KeyCode::Up, none), key(KeyCode::Right, KeyModifiers::CONTROL), key(KeyCode::F(1), none), key(KeyCode::Delete, none)]);
        assert_eq!(decode("\x1b\r\x03é"), [key(KeyCode::Enter, KeyModifiers::ALT), key(KeyCode::Char('c'), KeyModifiers::CONTROL), key(KeyCode::Char('é'), none)]);
        assert_eq!(decode("\x1b]11;rgb:0c0c/0c0c/0c0c\x1b\\\x1b[99;99zx"), [key(KeyCode::Char('x'), none)], "an unknown sequence types nothing");
    }

    #[test]
    fn the_background_color_is_told_apart_from_the_input_around_it() {
        let mut asked = decoder();
        let input = "\x1b[13;28;13;0;32;1_\x1b[I\x1b]11;rgb:0c0c/0c0c/0c0c\x1b\\\x1b[?61;4;6c\x1b[<35;3;2M";
        let released = Event::Key(KeyEvent::new_with_kind(KeyCode::Enter, KeyModifiers::NONE, KeyEventKind::Release));
        let moved = Event::Mouse(MouseEvent { kind: MouseEventKind::Moved, column: 2, row: 1, modifiers: KeyModifiers::NONE });
        assert_eq!(events(&mut asked, input), [released, Event::FocusGained, moved]);
        assert_eq!((asked.background.as_deref(), asked.answered), (Some("]11;rgb:0c0c/0c0c/0c0c\x1b\\"), true));
    }

    #[test]
    fn every_named_key_is_the_same_key_from_a_sequence_and_from_a_key_record() {
        // The key code, and the sequence as `ESC [ 1 ; modifiers letter` or `ESC [ number ; modifiers ~`.
        let letters = [(0x26, 'A'), (0x28, 'B'), (0x27, 'C'), (0x25, 'D'), (0x23, 'F'), (0x24, 'H'), (0x70, 'P'), (0x71, 'Q'), (0x72, 'R'), (0x73, 'S')];
        let numbers = [(0x24, 1), (0x2d, 2), (0x2e, 3), (0x23, 4), (0x21, 5), (0x22, 6), (0x74, 15), (0x75, 17), (0x76, 18), (0x77, 19), (0x78, 20), (0x79, 21), (0x7a, 23), (0x7b, 24)];
        for (held, state) in [(1, 0), (2, 0x10), (3, 0x2), (5, 0x8), (6, 0x18), (7, 0xa)] {
            let sequences = letters.map(|(vk, end)| (vk, format!("\x1b[1;{held}{end}"))).into_iter().chain(numbers.map(|(vk, number)| (vk, format!("\x1b[{number};{held}~"))));
            for (vk, sequence) in sequences {
                let record = decode(&format!("\x1b[{vk};0;0;1;{state};1_"));
                assert_eq!((record.len(), &record), (1, &decode(&sequence)), "{sequence:?}");
            }
        }
        for (record, typed) in [
            ("65;30;97;1;0;1", "a"),
            ("65;30;65;1;16;1", "A"),
            ("65;30;1;1;8;1", "\x01"),
            ("86;47;118;1;2;1", "\x1bv"),
            ("13;28;13;1;0;1", "\r"),
            ("9;15;9;1;0;1", "\t"),
            ("9;15;9;1;16;1", "\x1b[Z"),
            ("8;14;8;1;0;1", "\x7f"),
            ("32;57;32;1;0;1", " "),
        ] {
            let strip = |events: Vec<Event>| {
                events.into_iter().map(|event| if let Event::Key(key) = event { (key.code, key.modifiers - KeyModifiers::SHIFT) } else { panic!("{event:?}") }).collect::<Vec<_>>()
            };
            assert_eq!(strip(decode(&format!("\x1b[{record}_"))), strip(decode(typed)), "{typed:?}");
        }
        // A lone Esc has no sequence: it is told from one by the silence after it.
        let mut lone = decoder();
        events(&mut lone, "\x1b");
        lone.flush();
        assert_eq!(lone.events.drain(..).collect::<Vec<_>>(), decode("\x1b[27;1;27;1;0;1_"));
    }

    #[test]
    fn every_mouse_button_and_wheel_direction_is_a_mouse_event() {
        for (report, end, kind) in [
            (0, 'M', MouseEventKind::Down(MouseButton::Left)),
            (1, 'M', MouseEventKind::Down(MouseButton::Middle)),
            (2, 'M', MouseEventKind::Down(MouseButton::Right)),
            (2, 'm', MouseEventKind::Up(MouseButton::Right)),
            (33, 'M', MouseEventKind::Drag(MouseButton::Middle)),
            (35, 'M', MouseEventKind::Moved),
            (64, 'M', MouseEventKind::ScrollUp),
            (65, 'M', MouseEventKind::ScrollDown),
            (66, 'M', MouseEventKind::ScrollLeft),
            (67, 'M', MouseEventKind::ScrollRight),
        ] {
            let modifiers = [(0, KeyModifiers::NONE), (4, KeyModifiers::SHIFT), (8, KeyModifiers::ALT), (16, KeyModifiers::CONTROL)];
            for (bits, modifiers) in modifiers {
                assert_eq!(decode(&format!("\x1b[<{};7;3{end}", report + bits)), [Event::Mouse(MouseEvent { kind, column: 6, row: 2, modifiers })], "{report}+{bits}");
            }
        }
    }

    #[test]
    fn a_mouse_report_cut_short_types_nothing() {
        let whole = "\x1b[<65;12;5M";
        for cut in 2..whole.len() {
            let mut split = decoder();
            split.key_records = true;
            assert!(events(&mut split, &whole[..cut]).is_empty() && split.waiting(), "{cut}");
            assert_eq!(events(&mut split, &whole[cut..]), decode(whole), "the rest of the report arrived in time");
            // The rest never came. The next key is only itself, from a record as from a character.
            for (next, code) in [("x", KeyCode::Char('x')), ("\x1b[88;45;120;1;0;1_", KeyCode::Char('x')), ("\x1b[A", KeyCode::Up)] {
                events(&mut split, &whole[..cut]);
                split.flush();
                assert!(split.events.is_empty() && !split.waiting(), "{cut}");
                assert_eq!(events(&mut split, next), [key(code, KeyModifiers::NONE)], "{cut} {next:?}");
            }
        }
        for broken in ["\x1b[<0;0;1M", "\x1b[<0;5M", "\x1b[<;;M", "\x1b[<70000;1;1M", "\x1b[<3;1;1M"] {
            assert_eq!(decode(broken), [], "{broken:?}");
        }
    }

    #[test]
    fn a_lone_escape_waits_for_a_sequence_and_is_then_the_esc_key() {
        let mut lone = decoder();
        assert!(events(&mut lone, "\x1b").is_empty() && lone.waiting());
        lone.flush();
        assert_eq!(lone.events.drain(..).collect::<Vec<_>>(), [key(KeyCode::Esc, KeyModifiers::NONE)]);
        assert!(!lone.waiting());
        assert_eq!(events(&mut lone, "\x1b\x1b[65;30;97;1;0;1_"), [key(KeyCode::Esc, KeyModifiers::NONE), key(KeyCode::Char('a'), KeyModifiers::NONE)]);
    }

    #[test]
    fn only_a_terminal_that_says_so_sends_key_records() {
        for (answer, expected) in [
            ("\x1b[?9001;1$y\x1b[?61;6;7c", (true, true)),
            ("\x1b[?9001;1$y", (true, false)),
            ("\x1b[?9001;2$y\x1b[?61;6;7c", (false, true)),
            ("\x1b[?9001;0$y\x1b[?1;2c", (false, true)),
            ("\x1b[?2004;1$y\x1b[?1;2c", (false, true)),
        ] {
            let mut asked = decoder();
            assert_eq!(events(&mut asked, answer), [], "{answer:?}");
            assert_eq!((asked.key_records, asked.answered), expected, "{answer:?}");
        }
    }
}
