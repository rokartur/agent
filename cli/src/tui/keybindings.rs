//! Rebindable TUI keybindings loaded from `~/.agents/keybindings.json`, with chord support and `/keybindings`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::Value;

/// Two-step chords like `ctrl+x ctrl+e` expire after this duration.
pub const CHORD_TIMEOUT: Duration = Duration::from_secs(1);

const QWERTY: &[u8; 26] = b"qwertyuiopasdfghjklzxcvbnm";
/// The letters on the `QWERTY` keys in Russian, Ukrainian, Belarusian, Greek, Hebrew and Arabic; a space where a key has none.
/// shortcut: a phonetic layout (Bulgarian, Serbian) gets the Russian key; read the kitty protocol's base-layout key once
/// crossterm reports it, 0.29 drops it.
const LAYOUTS: [&str; 6] =
    ["йцукенгшщзфывапролдячсмить", "йцукенгшщзфівапролдячсмить", "йцукенгшўзфывапролдячсміть", " ςερτυθιοπασδφγηξκλζχψωβνμ", "  קראטוןםפשדגכעיחלךזסבהנמצ", "ضصثقفغعهخحشسيبلاتنمئءؤر ىة"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    ChatSubmit,
    ChatSendNow,
    ChatNewline,
    ChatExternalEditor,
    ChatStashDraft,
    ChatCycleMode,
    ChatCycleThinking,
    ChatEffortUp,
    ChatEffortDown,
    ChatOpenModels,
    ChatCyclePinnedModel,
    ChatFast,
    ChatHistorySearch,
    ChatPasteImage,
    ChatHistoryPrev,
    ChatHistoryNext,
    TranscriptExpand,
    AppRedraw,
    AppSuspend,
    ChatBackground,
    /// Works while the git sidebar has the keys, so its key stays free to type in the prompt.
    GitReveal,
    NavBack,
    NavForward,
}

impl Action {
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "chat:submit" => Some(Self::ChatSubmit),
            "chat:sendNow" => Some(Self::ChatSendNow),
            "chat:newline" => Some(Self::ChatNewline),
            "chat:externalEditor" => Some(Self::ChatExternalEditor),
            "chat:stashDraft" => Some(Self::ChatStashDraft),
            "chat:cycleMode" => Some(Self::ChatCycleMode),
            "chat:cycleThinking" => Some(Self::ChatCycleThinking),
            "chat:effortUp" => Some(Self::ChatEffortUp),
            "chat:effortDown" => Some(Self::ChatEffortDown),
            "chat:openModels" => Some(Self::ChatOpenModels),
            "chat:cyclePinnedModel" => Some(Self::ChatCyclePinnedModel),
            "chat:fast" => Some(Self::ChatFast),
            "chat:historySearch" => Some(Self::ChatHistorySearch),
            "chat:pasteImage" => Some(Self::ChatPasteImage),
            "chat:historyPrev" => Some(Self::ChatHistoryPrev),
            "chat:historyNext" => Some(Self::ChatHistoryNext),
            "transcript:expand" => Some(Self::TranscriptExpand),
            "app:redraw" => Some(Self::AppRedraw),
            "app:suspend" => Some(Self::AppSuspend),
            "chat:background" => Some(Self::ChatBackground),
            "git:reveal" => Some(Self::GitReveal),
            "nav:back" => Some(Self::NavBack),
            "nav:forward" => Some(Self::NavForward),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::ChatSubmit => "chat:submit",
            Self::ChatSendNow => "chat:sendNow",
            Self::ChatNewline => "chat:newline",
            Self::ChatExternalEditor => "chat:externalEditor",
            Self::ChatStashDraft => "chat:stashDraft",
            Self::ChatCycleMode => "chat:cycleMode",
            Self::ChatCycleThinking => "chat:cycleThinking",
            Self::ChatEffortUp => "chat:effortUp",
            Self::ChatEffortDown => "chat:effortDown",
            Self::ChatOpenModels => "chat:openModels",
            Self::ChatCyclePinnedModel => "chat:cyclePinnedModel",
            Self::ChatFast => "chat:fast",
            Self::ChatHistorySearch => "chat:historySearch",
            Self::ChatPasteImage => "chat:pasteImage",
            Self::ChatHistoryPrev => "chat:historyPrev",
            Self::ChatHistoryNext => "chat:historyNext",
            Self::TranscriptExpand => "transcript:expand",
            Self::AppRedraw => "app:redraw",
            Self::AppSuspend => "app:suspend",
            Self::ChatBackground => "chat:background",
            Self::GitReveal => "git:reveal",
            Self::NavBack => "nav:back",
            Self::NavForward => "nav:forward",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyStroke {
    pub code: KeyCode,
    pub modifiers: KeyModifiers,
}

impl KeyStroke {
    pub fn from_event(key: KeyEvent) -> Self {
        let mut modifiers = key.modifiers & (KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT | KeyModifiers::SUPER);
        let code = match key.code {
            KeyCode::Char(ch) if ch.is_ascii_uppercase() => {
                modifiers |= KeyModifiers::SHIFT;
                KeyCode::Char(ch.to_ascii_lowercase())
            }
            // A terminal reports Shift with it, and "shift+tab" is read as this key alone.
            KeyCode::BackTab | KeyCode::Tab if modifiers.contains(KeyModifiers::SHIFT) => {
                modifiers -= KeyModifiers::SHIFT;
                KeyCode::BackTab
            }
            other => other,
        };
        Self { code, modifiers }
    }

    pub fn format(self) -> String {
        let mut parts = Vec::new();
        if self.modifiers.contains(KeyModifiers::CONTROL) {
            parts.push("Ctrl");
        }
        if self.modifiers.contains(KeyModifiers::ALT) {
            parts.push(if cfg!(target_os = "macos") { "Option" } else { "Alt" });
        }
        if self.modifiers.contains(KeyModifiers::SUPER) {
            parts.push(if cfg!(target_os = "macos") { "Cmd" } else { "Super" });
        }
        if self.modifiers.contains(KeyModifiers::SHIFT) {
            parts.push("Shift");
        }
        let key = match self.code {
            KeyCode::Enter => "Enter".into(),
            KeyCode::Tab => "Tab".into(),
            KeyCode::BackTab => "Shift+Tab".into(),
            KeyCode::Esc => "Esc".into(),
            KeyCode::Backspace => "Backspace".into(),
            KeyCode::Delete => "Delete".into(),
            KeyCode::Up => "Up".into(),
            KeyCode::Down => "Down".into(),
            KeyCode::Left => "Left".into(),
            KeyCode::Right => "Right".into(),
            KeyCode::PageUp => "PageUp".into(),
            KeyCode::PageDown => "PageDown".into(),
            KeyCode::Home => "Home".into(),
            KeyCode::End => "End".into(),
            KeyCode::Insert => "Insert".into(),
            KeyCode::F(number) => format!("F{number}"),
            KeyCode::Char(' ') => "Space".into(),
            // The sign itself joins the keys of a stroke.
            KeyCode::Char('+') => "Plus".into(),
            KeyCode::Char(c) => c.to_ascii_uppercase().to_string(),
            other => format!("{other:?}"),
        };
        if parts.is_empty() { key } else { format!("{}+{key}", parts.join("+")) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Chord(pub Vec<KeyStroke>);

impl Chord {
    pub fn format(&self) -> String {
        self.0.iter().map(|s| s.format()).collect::<Vec<_>>().join(" ")
    }
}

pub fn parse_chord(spec: &str) -> Result<Chord, String> {
    let parts: Vec<&str> = spec.split_whitespace().collect();
    if parts.is_empty() || parts.len() > 2 {
        return Err(format!("invalid key chord `{spec}` (expected 1 or 2 strokes)"));
    }
    let mut strokes = Vec::with_capacity(parts.len());
    for part in parts {
        strokes.push(parse_stroke(part)?);
    }
    Ok(Chord(strokes))
}

fn parse_stroke(spec: &str) -> Result<KeyStroke, String> {
    let mut modifiers = KeyModifiers::NONE;
    let tokens: Vec<&str> = spec.split('+').filter(|t| !t.is_empty()).collect();
    if tokens.is_empty() {
        return Err(format!("empty key stroke `{spec}`"));
    }
    for &mod_tok in &tokens[..tokens.len() - 1] {
        match mod_tok.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => modifiers |= KeyModifiers::CONTROL,
            "alt" | "option" | "opt" | "meta" => modifiers |= KeyModifiers::ALT,
            "shift" => modifiers |= KeyModifiers::SHIFT,
            "cmd" | "super" | "command" => modifiers |= KeyModifiers::SUPER,
            "mod" => modifiers |= if cfg!(target_os = "macos") { KeyModifiers::SUPER } else { KeyModifiers::CONTROL },
            other => return Err(format!("unknown modifier `{other}` in `{spec}`")),
        }
    }
    let last = tokens[tokens.len() - 1].to_ascii_lowercase();
    let code = match last.as_str() {
        "enter" | "return" => KeyCode::Enter,
        "tab" if modifiers.contains(KeyModifiers::SHIFT) => {
            modifiers -= KeyModifiers::SHIFT;
            KeyCode::BackTab
        }
        "tab" => KeyCode::Tab,
        "backtab" => KeyCode::BackTab,
        "esc" | "escape" => KeyCode::Esc,
        "space" => KeyCode::Char(' '),
        "plus" => KeyCode::Char('+'),
        "insert" | "ins" => KeyCode::Insert,
        "backspace" => KeyCode::Backspace,
        "delete" | "del" => KeyCode::Delete,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "pageup" | "pgup" => KeyCode::PageUp,
        "pagedown" | "pgdn" => KeyCode::PageDown,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        s if let Some(number) = s.strip_prefix('f').and_then(|number| number.parse().ok()).filter(|number| (1..=24).contains(number)) => KeyCode::F(number),
        s if s.chars().count() == 1 => KeyCode::Char(s.chars().next().unwrap()),
        other => return Err(format!("unknown key `{other}` in `{spec}`")),
    };
    Ok(KeyStroke { code, modifiers })
}

#[derive(Clone, Debug)]
pub struct Keymap {
    bindings: HashMap<Action, Vec<Chord>>,
    /// User overrides (only actions explicitly configured in `keybindings.json`).
    overridden: HashMap<Action, Vec<Chord>>,
}

impl Default for Keymap {
    fn default() -> Self {
        let mut bindings = HashMap::new();
        let mut bind = |action: Action, specs: &[&str]| {
            bindings.insert(action, specs.iter().filter_map(|s| parse_chord(s).ok()).collect());
        };
        bind(Action::ChatSubmit, &["enter"]);
        // Terminal.app sends Ctrl+Enter as a plain Enter, so a chord reaches it there.
        bind(Action::ChatSendNow, &["ctrl+enter", "ctrl+x ctrl+s"]);
        bind(Action::ChatNewline, &["shift+enter", "ctrl+j"]);
        bind(Action::ChatExternalEditor, &["ctrl+g", "ctrl+x ctrl+e"]);
        bind(Action::ChatStashDraft, &["ctrl+s"]);
        bind(Action::ChatCycleMode, &["shift+tab", "alt+m"]);
        bind(Action::ChatCycleThinking, &["alt+t"]);
        // Terminal.app sends Shift+Up and Shift+Down as plain arrows.
        bind(Action::ChatEffortUp, &["shift+up", "ctrl+x ="]);
        bind(Action::ChatEffortDown, &["shift+down", "ctrl+x -"]);
        bind(Action::ChatOpenModels, &["alt+p"]);
        bind(Action::ChatCyclePinnedModel, &["alt+shift+p"]);
        bind(Action::ChatFast, &["alt+o"]);
        bind(Action::ChatHistorySearch, &["ctrl+r"]);
        bind(Action::ChatPasteImage, if cfg!(windows) { &["alt+v", "ctrl+v"] } else { &["ctrl+v"] });
        bind(Action::ChatHistoryPrev, &["ctrl+p"]);
        bind(Action::ChatHistoryNext, &["ctrl+n"]);
        bind(Action::TranscriptExpand, &["ctrl+o"]);
        bind(Action::AppRedraw, &["ctrl+l"]);
        #[cfg(unix)]
        bind(Action::AppSuspend, &["ctrl+z"]);
        bind(Action::ChatBackground, &["ctrl+b"]);
        bind(Action::GitReveal, &["f"]);
        bind(Action::NavBack, &["alt+shift+left", "alt+h"]);
        bind(Action::NavForward, &["alt+shift+right", "alt+l"]);
        Self { bindings, overridden: HashMap::new() }
    }
}

impl Keymap {
    pub fn path(home: &Path) -> PathBuf {
        home.join(".agents/keybindings.json")
    }

    /// Loads `~/.agents/keybindings.json`, returning `(keymap, warnings)`. Invalid entries fall back to defaults.
    pub fn load(home: &Path) -> (Self, Vec<String>) {
        let path = Self::path(home);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return (Self::default(), Vec::new());
        };
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> (Self, Vec<String>) {
        let mut map = Self::default();
        let mut warnings = Vec::new();
        let value: Value = match serde_json::from_str(text) {
            Ok(v) => v,
            Err(e) => {
                warnings.push(format!("keybindings.json is not valid JSON ({e}); using defaults."));
                return (map, warnings);
            }
        };
        let Some(obj) = value.as_object() else {
            warnings.push("keybindings.json must be a JSON object; using defaults.".into());
            return (map, warnings);
        };
        for (key, val) in obj {
            if key.starts_with('$') || key == "comment" {
                continue;
            }
            let Some(action) = Action::from_id(key) else {
                warnings.push(format!("keybindings.json: unknown action `{key}` (ignored)."));
                continue;
            };
            match val {
                Value::Null => {
                    map.bindings.insert(action, Vec::new());
                    map.overridden.insert(action, Vec::new());
                }
                Value::String(spec) => match parse_chord(spec) {
                    Ok(chord) => {
                        if let Some(warn) = windows_terminal_warning(&chord) {
                            warnings.push(warn);
                        }
                        map.bindings.insert(action, vec![chord.clone()]);
                        map.overridden.insert(action, vec![chord]);
                    }
                    Err(e) => warnings.push(format!("keybindings.json `{key}`: {e}.")),
                },
                Value::Array(arr) => {
                    let mut chords = Vec::new();
                    for item in arr {
                        let Some(spec) = item.as_str() else {
                            warnings.push(format!("keybindings.json `{key}`: expected string chord."));
                            continue;
                        };
                        match parse_chord(spec) {
                            Ok(chord) => {
                                if let Some(warn) = windows_terminal_warning(&chord) {
                                    warnings.push(warn);
                                }
                                chords.push(chord);
                            }
                            Err(e) => warnings.push(format!("keybindings.json `{key}`: {e}.")),
                        }
                    }
                    if !chords.is_empty() {
                        map.bindings.insert(action, chords.clone());
                        map.overridden.insert(action, chords);
                    }
                }
                _ => warnings.push(format!("keybindings.json `{key}`: expected string, array of strings, or null.")),
            }
        }
        (map, warnings)
    }

    pub fn ensure_file(home: &Path) -> Result<PathBuf, String> {
        let path = Self::path(home);
        if !path.exists() {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create {}: {e}", parent.display()))?;
            }
            let starter = "{\n  \"chat:submit\": \"enter\",\n  \"chat:newline\": [\"shift+enter\", \"ctrl+j\"],\n  \"chat:externalEditor\": [\"ctrl+g\", \"ctrl+x ctrl+e\"],\n  \"chat:stashDraft\": \"ctrl+s\"\n}\n";
            std::fs::write(&path, starter).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        }
        Ok(path)
    }

    pub fn has_overrides(&self) -> bool {
        !self.overridden.is_empty()
    }

    pub fn is_overridden(&self, action: Action) -> bool {
        self.overridden.contains_key(&action)
    }

    /// Resolves a single-stroke action from the user's overrides (or full map when `all` is true).
    pub fn resolve_override_single(&self, key: KeyEvent) -> Option<Action> {
        let stroke = KeyStroke::from_event(key);
        self.overridden.iter().filter(|(action, _)| **action != Action::GitReveal).find_map(|(&action, chords)| chords.iter().any(|c| c.0.len() == 1 && c.0[0] == stroke).then_some(action))
    }

    /// A shortcut typed on a layout without Latin letters, as the Latin key in the same place: Ctrl+С is Ctrl+C.
    /// A binding with the layout's own letter goes first.
    pub fn latin(&self, mut key: KeyEvent) -> KeyEvent {
        let KeyCode::Char(typed) = key.code else { return key };
        if !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER) {
            return key;
        }
        let stroke = KeyStroke::from_event(key);
        if self.overridden.values().flatten().any(|chord| chord.0.contains(&stroke)) {
            return key;
        }
        let small = typed.to_lowercase().next().unwrap_or(typed);
        for layout in LAYOUTS {
            if let Some(at) = layout.chars().position(|ch| ch == small && ch != ' ') {
                if small != typed {
                    key.modifiers |= KeyModifiers::SHIFT;
                }
                key.code = KeyCode::Char(char::from(QWERTY[at]));
                return key;
            }
        }
        key
    }

    pub fn is_bound(&self, action: Action, key: KeyEvent) -> bool {
        let stroke = KeyStroke::from_event(key);
        self.bindings[&action].iter().any(|chord| chord.0 == [stroke])
    }

    /// Resolves a two-stroke chord from the full keymap.
    pub fn resolve_chord(&self, first: KeyEvent, second: KeyEvent) -> Option<Action> {
        let (a, b) = (KeyStroke::from_event(first), KeyStroke::from_event(second));
        self.bindings.iter().find_map(|(&action, chords)| chords.iter().any(|c| c.0.len() == 2 && c.0[0] == a && c.0[1] == b).then_some(action))
    }

    pub fn starts_chord(&self, key: KeyEvent) -> bool {
        let stroke = KeyStroke::from_event(key);
        self.bindings.values().any(|chords| chords.iter().any(|c| c.0.len() == 2 && c.0[0] == stroke))
    }

    pub fn keys_label(&self, action: Action) -> String {
        match self.bindings.get(&action) {
            Some(chords) if !chords.is_empty() => chords.iter().map(Chord::format).collect::<Vec<_>>().join(", "),
            _ => "(unbound)".into(),
        }
    }

    pub fn overrides_summary(&self) -> Vec<(String, String)> {
        let mut rows: Vec<(String, String)> = self.overridden.keys().map(|&a| (self.keys_label(a), a.id().to_string())).collect();
        rows.sort_by(|a, b| a.1.cmp(&b.1));
        rows
    }
}

fn windows_terminal_warning(chord: &Chord) -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let first = chord.0.first()?;
    if first.modifiers == (KeyModifiers::CONTROL | KeyModifiers::SHIFT) && matches!(first.code, KeyCode::Char('t' | 'w' | 'c' | 'v')) {
        return Some(format!("keybindings.json: {} is intercepted by Windows Terminal by default.", chord.format()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebinds_submit_and_newline_and_unbinds_with_null() {
        let json = r#"{
            "chat:submit": "ctrl+enter",
            "chat:newline": "enter",
            "chat:stashDraft": null
        }"#;
        let (map, warnings) = Keymap::parse(json);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(map.resolve_override_single(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL)), Some(Action::ChatSubmit));
        assert_eq!(map.resolve_override_single(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)), Some(Action::ChatNewline));
        assert_eq!(map.keys_label(Action::ChatStashDraft), "(unbound)");
        assert!(map.is_overridden(Action::ChatStashDraft));
    }

    #[test]
    fn a_shortcut_on_a_layout_without_latin_letters_is_the_key_in_that_place() {
        assert!(LAYOUTS.iter().all(|layout| layout.chars().count() == QWERTY.len()));
        let (map, _) = Keymap::parse(r#"{"chat:fast": "ctrl+shift+b", "chat:stashDraft": "ctrl+ы"}"#);
        let latin = |ch, modifiers| map.latin(KeyEvent::new(KeyCode::Char(ch), modifiers));
        for ch in ['с', 'ψ', 'ב', 'ؤ'] {
            assert_eq!(latin(ch, KeyModifiers::SUPER), KeyEvent::new(KeyCode::Char('c'), KeyModifiers::SUPER), "{ch}");
            assert_eq!(latin(ch, KeyModifiers::NONE).code, KeyCode::Char(ch), "typing stays as it is");
        }
        for (ch, modifiers) in [('и', KeyModifiers::CONTROL | KeyModifiers::SHIFT), ('И', KeyModifiers::CONTROL)] {
            assert_eq!(map.resolve_override_single(latin(ch, modifiers)), Some(Action::ChatFast));
        }
        assert_eq!(map.resolve_override_single(latin('ы', KeyModifiers::CONTROL)), Some(Action::ChatStashDraft), "its own binding goes first");
        for ch in ['c', 'ą', 'ø', 'ü'] {
            assert_eq!(latin(ch, KeyModifiers::ALT).code, KeyCode::Char(ch));
        }
    }

    #[test]
    fn a_key_is_read_back_from_the_name_it_is_shown_with() {
        use KeyCode::*;
        let named = [Enter, Tab, BackTab, Esc, Backspace, Delete, Insert, Up, Down, Left, Right, PageUp, PageDown, Home, End, F(1), F(12)];
        let typed = ['a', 'z', '5', '/', '-', '+', ' ', 'ż'].map(Char);
        let held = [
            KeyModifiers::NONE,
            KeyModifiers::CONTROL,
            KeyModifiers::ALT,
            KeyModifiers::SUPER,
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            KeyModifiers::ALT | KeyModifiers::SHIFT,
            KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER,
        ];
        for code in named.into_iter().chain(typed) {
            for modifiers in held {
                let stroke = KeyStroke::from_event(KeyEvent::new(code, modifiers));
                let name = stroke.format();
                assert_eq!(parse_chord(&name), Ok(Chord(vec![stroke])), "{name}");
                assert_eq!(parse_chord(&name.to_lowercase()), Ok(Chord(vec![stroke])), "{name} in small letters");
            }
        }
        for (written, shown) in [
            ("control+return", "Ctrl+Enter"),
            ("shift+tab", "Shift+Tab"),
            ("backtab", "Shift+Tab"),
            ("ctrl+escape", "Ctrl+Esc"),
            ("pgup", "PageUp"),
            ("pgdn", "PageDown"),
            ("del", "Delete"),
            ("ctrl+x ctrl+s", "Ctrl+X Ctrl+S"),
            ("opt+space", if cfg!(target_os = "macos") { "Option+Space" } else { "Alt+Space" }),
            ("meta+f5", if cfg!(target_os = "macos") { "Option+F5" } else { "Alt+F5" }),
            ("command+k", if cfg!(target_os = "macos") { "Cmd+K" } else { "Super+K" }),
            ("mod+k", if cfg!(target_os = "macos") { "Cmd+K" } else { "Ctrl+K" }),
        ] {
            assert_eq!(parse_chord(written).unwrap().format(), shown);
        }
        // The terminal's own report of the key finds the binding.
        let (map, _) = Keymap::parse(r#"{"chat:openModels": "Shift+Tab"}"#);
        assert_eq!(map.resolve_override_single(KeyEvent::new(BackTab, KeyModifiers::SHIFT)), Some(Action::ChatOpenModels));
    }

    #[test]
    fn a_key_windows_terminal_keeps_for_itself_gives_a_warning_there() {
        for key in ["C", "T", "V", "W"] {
            let (map, warnings) = Keymap::parse(&format!(r#"{{"chat:fast": ["Ctrl+Shift+{key}", "Ctrl+{key}"]}}"#));
            assert_eq!(map.keys_label(Action::ChatFast), format!("Ctrl+Shift+{key}, Ctrl+{key}"));
            let expected = format!("keybindings.json: Ctrl+Shift+{key} is intercepted by Windows Terminal by default.");
            assert_eq!(warnings, if cfg!(windows) { vec![expected] } else { Vec::new() });
        }
    }

    #[test]
    fn parses_two_step_chords_and_reports_invalid_entries_cleanly() {
        let json = r#"{
            "chat:externalEditor": "ctrl+x ctrl+e",
            "unknown:action": "ctrl+k",
            "chat:fast": "bogusmod+x"
        }"#;
        let (map, warnings) = Keymap::parse(json);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        let cx = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL);
        let ce = KeyEvent::new(KeyCode::Char('e'), KeyModifiers::CONTROL);
        assert!(map.starts_chord(cx));
        assert_eq!(map.resolve_chord(cx, ce), Some(Action::ChatExternalEditor));

        let (_, bad_json_warns) = Keymap::parse("{not json");
        assert_eq!(bad_json_warns.len(), 1);
    }
}
