//! `/terminal-setup`: detects the attached terminal and installs or explains Shift+Enter newline
//! and Option-as-Meta bindings while preserving existing user config comments and writing a `.bak` backup.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Terminal {
    VsCode(&'static str),
    Alacritty,
    Zed,
    WezTerm,
    Apple,
    ITerm2,
    Windows,
    Kitty,
    Ghostty,
    Unknown(String),
}

pub fn detect(env: impl Fn(&str) -> Option<String>) -> Terminal {
    let term_program = env("TERM_PROGRAM").unwrap_or_default();
    let term_lower = term_program.to_ascii_lowercase();
    if env("KITTY_WINDOW_ID").is_some() || env("TERM").is_some_and(|t| t == "xterm-kitty") {
        return Terminal::Kitty;
    }
    if env("GHOSTTY_RESOURCES_DIR").is_some() || term_lower == "ghostty" {
        return Terminal::Ghostty;
    }
    if env("WT_SESSION").is_some() {
        return Terminal::Windows;
    }
    if env("ZED_TERM").is_some() || term_lower == "zed" {
        return Terminal::Zed;
    }
    if env("ALACRITTY_SOCKET").is_some() || env("ALACRITTY_LOG").is_some() || env("TERM").is_some_and(|t| t.starts_with("alacritty")) {
        return Terminal::Alacritty;
    }
    if env("WEZTERM_EXECUTABLE").is_some() || term_lower == "wezterm" {
        return Terminal::WezTerm;
    }
    if term_lower.contains("cursor") {
        return Terminal::VsCode("Cursor");
    }
    if term_lower.contains("windsurf") {
        return Terminal::VsCode("Windsurf");
    }
    if term_lower == "vscode" || env("VSCODE_IPC_HOOK_CLI").is_some() {
        return Terminal::VsCode("Code");
    }
    if term_program == "Apple_Terminal" {
        return Terminal::Apple;
    }
    if term_program == "iTerm.app" || env("LC_TERMINAL").is_some_and(|t| t == "iTerm2") {
        return Terminal::ITerm2;
    }
    Terminal::Unknown(if !term_program.is_empty() { term_program } else { env("TERM").unwrap_or_else(|| "unknown".into()) })
}

pub fn plan(terminal: &Terminal, home: &Path) -> String {
    match terminal {
        Terminal::Kitty => "Kitty supports the kitty keyboard protocol natively — Shift+Enter already inserts a newline.".into(),
        Terminal::Ghostty => "Ghostty supports the kitty keyboard protocol natively — Shift+Enter already inserts a newline.".into(),
        Terminal::Windows => "Windows Terminal reports Shift+Enter natively via win32-input-mode. Alt+V pastes clipboard images.".into(),
        Terminal::VsCode(app) => {
            let path = vscode_keybindings_path(app, home);
            format!(
                "Detected {app}. Will add a Shift+Enter -> newline binding to:\n  {}\n\nRun `/terminal-setup apply` to write it (saves a .bak backup and preserves comments).",
                path.display()
            )
        }
        Terminal::Alacritty => {
            let path = alacritty_config_path(home);
            format!(
                "Detected Alacritty. Will append a Shift+Enter -> newline binding to:\n  {}\n\nRun `/terminal-setup apply` to write it (saves a .bak backup).",
                path.display()
            )
        }
        Terminal::Zed => {
            let path = zed_keymap_path(home);
            format!(
                "Detected Zed. Will add a Shift+Enter -> newline binding to:\n  {}\n\nRun `/terminal-setup apply` to write it (saves a .bak backup and preserves comments).",
                path.display()
            )
        }
        Terminal::WezTerm => "Detected WezTerm. Add this to ~/.wezterm.lua inside `config.keys`:\n  { key = 'Enter', mods = 'SHIFT', action = wezterm.action.SendString '\\x1b\\r' }\nYou can also use Ctrl+J or Alt+Enter for a newline anytime.".into(),
        Terminal::Apple => "Detected Apple Terminal.\n- Option as Meta: Settings -> Profiles -> Keyboard -> enable \"Use Option as Meta key\".\n- Newline: use Option+Enter or Ctrl+J (Terminal.app does not distinguish Shift+Enter).".into(),
        Terminal::ITerm2 => "Detected iTerm2.\n- Option as Meta: Settings -> Profiles -> Keys -> set Left Option key to \"Esc+\".\n- Shift+Enter: Settings -> Profiles -> Keys -> Key Bindings -> '+' -> Shift+Return -> Send Escape Sequence -> `\\r` (or enable CSI u).".into(),
        Terminal::Unknown(name) => format!(
            "Terminal `{name}` has no automatic setup.\n- Map Shift+Enter in your terminal to send `\\x1b\\r` (ESC + CR), or enable the kitty keyboard protocol.\n- Ctrl+J and Alt+Enter always insert a newline."
        ),
    }
}

pub fn apply(terminal: &Terminal, home: &Path) -> Result<String, String> {
    match terminal {
        Terminal::VsCode(app) => apply_vscode_keybindings(&vscode_keybindings_path(app, home)),
        Terminal::Alacritty => apply_alacritty_toml(&alacritty_config_path(home)),
        Terminal::Zed => apply_zed_keymap(&zed_keymap_path(home)),
        _ => Ok(plan(terminal, home)),
    }
}

fn vscode_keybindings_path(app: &str, home: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home.join("Library/Application Support").join(app).join("User/keybindings.json")
    }
    #[cfg(windows)]
    {
        let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home.join("AppData/Roaming"));
        base.join(app).join("User/keybindings.json")
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        home.join(".config").join(app).join("User/keybindings.json")
    }
}

fn alacritty_config_path(home: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home.join("AppData/Roaming"));
        base.join("alacritty/alacritty.toml")
    }
    #[cfg(not(windows))]
    {
        home.join(".config/alacritty/alacritty.toml")
    }
}

fn zed_keymap_path(home: &Path) -> PathBuf {
    home.join(".config/zed/keymap.json")
}

fn backup_if_exists(path: &Path) -> Result<(), String> {
    if path.is_file() {
        let backup = path.with_extension(format!("{}.bak", path.extension().and_then(|e| e.to_str()).unwrap_or("bak")));
        std::fs::copy(path, &backup).map_err(|e| format!("Cannot write backup {}: {e}", backup.display()))?;
    }
    Ok(())
}

/// Inserts a Shift+Enter entry into a JSONC array file while preserving comments and formatting.
pub fn apply_vscode_keybindings(path: &Path) -> Result<String, String> {
    const ENTRY: &str =
        "  {\n    \"key\": \"shift+enter\",\n    \"command\": \"workbench.action.terminal.sendSequence\",\n    \"args\": { \"text\": \"\\u001b\\r\" },\n    \"when\": \"terminalFocus\"\n  }";
    let existing = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "[\n]\n".to_string(),
        Err(e) => return Err(format!("Cannot read {}: {e}", path.display())),
    };
    if existing.contains("\"shift+enter\"") && existing.contains("workbench.action.terminal.sendSequence") {
        return Ok(format!("Shift+Enter binding is already configured in {}.", path.display()));
    }
    let updated = insert_jsonc_array_entry(&existing, ENTRY).ok_or_else(|| format!("{} is not a JSON array; add the Shift+Enter binding manually.", path.display()))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create {}: {e}", parent.display()))?;
    }
    backup_if_exists(path)?;
    std::fs::write(path, updated).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
    Ok(format!("Added Shift+Enter binding to {} (backup saved alongside if it existed).", path.display()))
}

pub fn apply_zed_keymap(path: &Path) -> Result<String, String> {
    const ENTRY: &str = "  {\n    \"context\": \"Terminal\",\n    \"bindings\": {\n      \"shift-enter\": [\"terminal::SendText\", \"\\u001b\\r\"]\n    }\n  }";
    let existing = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "[\n]\n".to_string(),
        Err(e) => return Err(format!("Cannot read {}: {e}", path.display())),
    };
    if existing.contains("\"shift-enter\"") && existing.contains("terminal::SendText") {
        return Ok(format!("Shift+Enter binding is already configured in {}.", path.display()));
    }
    let updated = insert_jsonc_array_entry(&existing, ENTRY).ok_or_else(|| format!("{} is not a JSON array; add the Shift+Enter binding manually.", path.display()))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create {}: {e}", parent.display()))?;
    }
    backup_if_exists(path)?;
    std::fs::write(path, updated).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
    Ok(format!("Added Shift+Enter binding to {} (backup saved alongside if it existed).", path.display()))
}

pub fn apply_alacritty_toml(path: &Path) -> Result<String, String> {
    const BLOCK: &str = "\n[[keyboard.bindings]]\nkey = \"Return\"\nmods = \"Shift\"\nchars = \"\\u001b\\r\"\n";
    let existing = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("Cannot read {}: {e}", path.display())),
    };
    if existing.contains("key = \"Return\"") && existing.contains("mods = \"Shift\"") {
        return Ok(format!("Shift+Enter binding is already configured in {}.", path.display()));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create {}: {e}", parent.display()))?;
    }
    backup_if_exists(path)?;
    let mut updated = existing;
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(BLOCK.trim_start_matches('\n'));
    std::fs::write(path, updated).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
    Ok(format!("Added Shift+Enter binding to {} (backup saved alongside if it existed).", path.display()))
}

/// Inserts `entry` before the final `]` of a JSONC array, preserving comments and adding a comma if needed.
fn insert_jsonc_array_entry(text: &str, entry: &str) -> Option<String> {
    let close = text.rfind(']')?;
    let before = &text[..close];
    let after = &text[close..];
    let open = before.find('[')?;
    let inner = &before[open + 1..];
    // Find the last non-whitespace, non-comment token inside `[...]`.
    let last_sig = last_non_comment_char(inner);
    let mut out = String::with_capacity(text.len() + entry.len() + 8);
    out.push_str(before.trim_end());
    if let Some(ch) = last_sig
        && ch != ','
    {
        out.push(',');
    }
    out.push('\n');
    out.push_str(entry);
    out.push('\n');
    out.push_str(after);
    Some(out)
}

fn last_non_comment_char(inner: &str) -> Option<char> {
    let mut last = None;
    let bytes = inner.as_bytes();
    let mut i = 0;
    let mut in_string = false;
    while i < bytes.len() {
        if in_string {
            if bytes[i] == b'\\' {
                i += 2;
                continue;
            }
            if bytes[i] == b'"' {
                in_string = false;
                last = Some('"');
            }
            i += 1;
            continue;
        }
        if bytes[i] == b'"' {
            in_string = true;
            i += 1;
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
            continue;
        }
        let ch = inner[i..].chars().next()?;
        if !ch.is_whitespace() {
            last = Some(ch);
        }
        i += ch.len_utf8();
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_known_terminals_from_env() {
        let env = |pairs: &[(&str, &str)]| {
            let map: Vec<(String, String)> = pairs.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
            move |name: &str| map.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
        };
        assert_eq!(detect(env(&[("TERM_PROGRAM", "vscode")])), Terminal::VsCode("Code"));
        assert_eq!(detect(env(&[("TERM_PROGRAM", "Cursor")])), Terminal::VsCode("Cursor"));
        assert_eq!(detect(env(&[("ZED_TERM", "true")])), Terminal::Zed);
        assert_eq!(detect(env(&[("ALACRITTY_SOCKET", "/tmp/a.sock")])), Terminal::Alacritty);
        assert_eq!(detect(env(&[("WT_SESSION", "123")])), Terminal::Windows);
        assert_eq!(detect(env(&[("TERM_PROGRAM", "Apple_Terminal")])), Terminal::Apple);
        assert_eq!(detect(env(&[("TERM_PROGRAM", "iTerm.app")])), Terminal::ITerm2);
        assert_eq!(detect(env(&[("GHOSTTY_RESOURCES_DIR", "/opt/ghostty")])), Terminal::Ghostty);
    }

    #[test]
    #[cfg(windows)]
    fn windows_keeps_editor_and_alacritty_settings_under_appdata() {
        let appdata = PathBuf::from(std::env::var_os("APPDATA").unwrap());
        assert_eq!(vscode_keybindings_path("Code", Path::new("home")), appdata.join("Code").join("User/keybindings.json"));
        assert_eq!(alacritty_config_path(Path::new("home")), appdata.join("alacritty/alacritty.toml"));
    }

    #[test]
    fn vscode_setup_preserves_comments_writes_backup_and_is_idempotent() {
        let dir = std::env::temp_dir().join(format!("agent-term-setup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("keybindings.json");
        let original = "// User keybindings\n[\n  // Keep this\n  { \"key\": \"ctrl+k\", \"command\": \"foo\" }\n]\n";
        std::fs::write(&path, original).unwrap();

        let first = apply_vscode_keybindings(&path).unwrap();
        assert!(first.contains("Added Shift+Enter"), "{first}");
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(written.contains("// User keybindings") && written.contains("// Keep this"));
        assert!(written.contains("\"shift+enter\"") && written.contains("workbench.action.terminal.sendSequence"));
        assert_eq!(std::fs::read_to_string(dir.join("keybindings.json.bak")).unwrap(), original);

        let second = apply_vscode_keybindings(&path).unwrap();
        assert!(second.contains("already configured"), "{second}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), written);

        let alacritty = dir.join("alacritty.toml");
        assert!(apply_alacritty_toml(&alacritty).unwrap().contains("Added Shift+Enter"));
        assert!(apply_alacritty_toml(&alacritty).unwrap().contains("already configured"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
