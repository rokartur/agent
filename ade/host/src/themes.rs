//! Themes published for this computer: `<app data>/themes/<id>.json`, each with an image beside it if it has one, and
//! the theme and the mode last set for its windows in `<app data>/theme.json`. The `theme` command line
//! (`theme_cli.rs`), an outside agent (`agent_theme_set`) and a person with a text editor all write here. The windows
//! read it through `themes`, take a set once, and keep what the person chooses after it (`appearance-store.ts`).

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use crate::shell::{AppHandle, State};
use ade_core::store::{Appearance, Store};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The themes the windows come with, the stock one first; `BUILTIN_THEMES` in appearance-themes.ts.
pub const BUILT_IN: [&str; 5] = [STOCK, "grove", "ocean", "ember", "iris"];
pub const STOCK: &str = "agent";
/// The modes, which a theme named so would hide.
const MODES: [&str; 3] = ["system", "light", "dark"];

const MAX_FILES: usize = 32;
const MAX_FILE: u64 = 512 * 1024;
const MAX_CSS: usize = 64 * 1024;
/// Every window keeps a copy in its local storage, which holds a few megabytes.
const MAX_TOTAL: usize = 2 * 1024 * 1024;
pub const MAX_BACKGROUND: u64 = 16 * 1024 * 1024;
/// The first of these beside a theme is its background.
const IMAGES: [&str; 4] = ["webp", "png", "jpg", "jpeg"];
const POLL: Duration = Duration::from_millis(400);

/// The colors a file may name: the app's own tokens, then T3 Code's roles that have a token here
/// (`KIT_TOKENS` and `T3_ROLES` in appearance-themes.ts).
const TOKENS: [&str; 17] = [
    "background",
    "foreground",
    "sidebar.background",
    "popover.background",
    "muted.background",
    "secondary.foreground",
    "muted.foreground",
    "border",
    "input.border",
    "primary.background",
    "primary.foreground",
    "ring",
    "selection.background",
    "danger.background",
    "success.background",
    "warning.background",
    "info.background",
];
const ROLES: [&str; 18] = [
    "canvas",
    "text",
    "chrome",
    "sidebar",
    "surfaceRaised",
    "muted",
    "secondaryForeground",
    "secondaryLabel",
    "textMuted",
    "border",
    "input",
    "accent",
    "accentForeground",
    "focus",
    "accentSurface",
    "error",
    "warning",
    "update",
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct PublishedTheme {
    pub id: String,
    /// The file as written.
    pub text: String,
    /// Which image is beside it; another one gets another name here.
    pub background: Option<String>,
}

/// What `theme.json` holds. Each value has the time it was set, so setting the same one again is heard, and setting
/// one does not undo a later choice of the other.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default, rename_all = "camelCase")]
pub struct Selection {
    pub theme: Option<String>,
    pub theme_set_at: u64,
    /// `light`, `dark` or `system`.
    pub appearance: Option<String>,
    pub appearance_set_at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct Themes {
    pub themes: Vec<PublishedTheme>,
    pub selection: Selection,
    /// The files in the folder that are not used, each with the reason.
    pub skipped: Vec<String>,
}

/// What to set: a theme, published first when it brings its file, a mode, or both.
#[derive(Clone, Copy, Debug, Default)]
pub struct Set<'a> {
    pub theme: Option<&'a str>,
    pub file: Option<&'a str>,
    pub appearance: Option<&'a str>,
}

pub fn dir(root: &Path) -> PathBuf {
    root.join("themes")
}

fn selected(root: &Path) -> PathBuf {
    root.join("theme.json")
}

fn valid_id(id: &str) -> bool {
    id.len() <= 48 && id.starts_with(|ch: char| ch.is_ascii_lowercase() || ch.is_ascii_digit()) && id.bytes().all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

fn reserved(id: &str) -> bool {
    MODES.contains(&id) || BUILT_IN.contains(&id)
}

/// Whether a theme may be published as `id`; the error says what one looks like.
pub fn publishable(id: &str) -> Result<(), String> {
    if valid_id(id) && !reserved(id) {
        return Ok(());
    }
    Err(format!("Theme \"{id}\" is not a valid theme id. Use lowercase letters, digits and hyphens, up to 48, and not a built-in name."))
}

/// The bytes of a regular file of at most `limit`; never through a link, and never waiting on a pipe.
fn guarded(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    if !fs::symlink_metadata(path).map_err(|error| error.to_string())?.is_file() {
        return Err("it is not a regular file".into());
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path).map_err(|error| error.to_string())?;
    if !file.metadata().is_ok_and(|metadata| metadata.is_file()) {
        return Err("it is not a regular file".into());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
    if bytes.len() as u64 > limit {
        return Err(format!("it is larger than {} KiB", limit / 1024));
    }
    Ok(bytes)
}

fn text_of(bytes: Vec<u8>) -> Result<String, String> {
    let text = String::from_utf8(bytes).map_err(|_| "it is not UTF-8 text")?;
    Ok(text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text))
}

fn hex_color(text: &str) -> bool {
    text.strip_prefix('#').is_some_and(|digits| matches!(digits.len(), 3 | 4 | 6 | 8) && digits.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// A color the windows are sure to read. They also read names and `color-mix()`, which a file may use beside one of
/// these.
fn color(value: &Value) -> bool {
    let Some(text) = value.as_str().map(|text| text.trim().to_ascii_lowercase()) else { return false };
    let call = text.strip_suffix(')').and_then(|text| text.split_once('('));
    hex_color(&text)
        || text == "accent" && value.as_str().is_some_and(|text| text.trim() == "ACCENT")
        || call.is_some_and(|(name, inner)| {
            matches!(name, "rgb" | "rgba" | "hsl" | "hsla" | "hwb" | "lab" | "lch" | "oklab" | "oklch")
                && (1..=80).contains(&inner.len())
                && inner.chars().all(|ch| ch.is_ascii_alphanumeric() || "%.,/+- \t\n".contains(ch))
                && !["url", "var", "calc", "env", "attr", "from", "currentcolor"].iter().any(|word| inner.contains(word))
        })
}

/// What follows a quoted string that `text` starts with.
fn after_string(text: &str) -> &str {
    let quote = text.chars().next().unwrap_or('"');
    let mut chars = text.char_indices().skip(1);
    while let Some((at, ch)) = chars.next() {
        match ch {
            '\\' => drop(chars.next()),
            '\n' => return &text[at..],
            _ if ch == quote => return &text[at + ch.len_utf8()..],
            _ => {}
        }
    }
    ""
}

/// Whether this CSS could load a file. It is there to say so early: escapes can get past it, and a window
/// cleans what it applies, whatever is in the file.
fn loads_files(css: &str) -> bool {
    let css = css.to_ascii_lowercase();
    let (mut rest, mut code) = (css.as_str(), String::new());
    while let Some(ch) = rest.chars().next() {
        if let Some(comment) = rest.strip_prefix("/*") {
            rest = comment.split_once("*/").map_or("", |(_, after)| after);
        } else if let Some(address) = rest.strip_prefix("url(") {
            let address = address.trim_start_matches([' ', '\t', '\n', '\r', '\u{c}']);
            let quoted = address.starts_with(['"', '\'']);
            let bare = if quoted { &address[1..] } else { address };
            if !bare.starts_with("data:") && !bare.starts_with('#') {
                return true;
            }
            rest = if quoted { after_string(address) } else { address.find(')').map_or("", |at| &address[at..]) };
        } else if matches!(ch, '"' | '\'') {
            rest = after_string(rest);
        } else {
            code.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    ["@import", "image-set(", "src("].iter().any(|loads| code.contains(loads))
}

/// Why `text` is no theme file, as the end of a sentence about it.
fn problem(text: &str) -> Option<String> {
    if text.len() as u64 > MAX_FILE {
        return Some(format!("is larger than {} KiB.", MAX_FILE / 1024));
    }
    let file: Value = match serde_json::from_str(text) {
        Ok(file) => file,
        Err(error) => return Some(format!("is not valid JSON: {error}.")),
    };
    if !file.is_object() {
        return Some("does not hold one JSON object.".into());
    }
    if !file["name"].as_str().is_some_and(|name| (1..=48).contains(&name.trim().encode_utf16().count())) {
        return Some("needs a name of 1 to 48 characters.".into());
    }
    let own = file["mode"].is_string();
    if !matches!(file[if own { "mode" } else { "appearance" }].as_str(), Some("light" | "dark")) {
        return Some("needs an appearance (or, in Agent's own format, a mode) of \"light\" or \"dark\".".into());
    }
    if !own && file.get("version").is_some_and(|version| version != 1) {
        return Some("has a version other than 1.".into());
    }
    let known: &[&str] = if own { &TOKENS } else { &ROLES };
    let seeds = !own && ["canvas", "accent"].iter().all(|seed| file[*seed].as_str().is_some_and(|text| matches!(text.trim().len(), 4 | 7) && hex_color(text.trim())));
    if !seeds && !file["colors"].as_object().is_some_and(|colors| colors.iter().any(|(name, value)| known.contains(&name.as_str()) && color(value))) {
        return Some("has no colors Agent can use. Give canvas and accent as #rrggbb, or at least one color role as hex or a function such as oklch().".into());
    }
    match &file["css"] {
        Value::Null => None,
        Value::String(css) if css.len() > MAX_CSS => Some(format!("has more than {} KiB of CSS.", MAX_CSS / 1024)),
        Value::String(css) if loads_files(css) => Some("has CSS that loads files. Remove @import, image-set(), and url() that is not data: or #id.".into()),
        Value::String(_) => None,
        _ => Some("has css that is not text.".into()),
    }
}

/// The image beside a theme, and what tells it from another one. Links and oversized files are passed over.
fn background(dir: &Path, id: &str) -> Option<(PathBuf, String)> {
    IMAGES.iter().find_map(|extension| {
        let path = dir.join(format!("{id}.{extension}"));
        let metadata = fs::symlink_metadata(&path).ok()?;
        (metadata.is_file() && metadata.len() <= MAX_BACKGROUND).then(|| (path, stamp(&metadata)))
    })
}

fn stamp(metadata: &fs::Metadata) -> String {
    #[cfg(unix)]
    let node = std::os::unix::fs::MetadataExt::ino(metadata);
    #[cfg(not(unix))]
    let node = 0;
    let modified = metadata.modified().ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).unwrap_or_default().as_nanos();
    format!("{node:x}-{:x}-{modified:x}", metadata.len())
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|entry| entry.file_name().into_string().ok()).collect();
    names.sort();
    names
}

/// The themes in the folder, by id, and why each other file is left out.
pub fn published(dir: &Path) -> (Vec<PublishedTheme>, Vec<String>) {
    let (mut themes, mut skipped) = (Vec::new(), Vec::new());
    let (mut examined, mut total) = (0, 0);
    for name in names(dir) {
        let Some(id) = name.strip_suffix(".json") else { continue };
        // A theme that a window would never show, or that would hide one of its own.
        if let Err(reason) = publishable(id) {
            skipped.push(format!("{name}: {reason}"));
            continue;
        }
        examined += 1;
        if examined > MAX_FILES {
            skipped.push(format!("{name}: only {MAX_FILES} themes are read."));
            continue;
        }
        let text = match guarded(&dir.join(&name), MAX_FILE).and_then(text_of) {
            Ok(text) => text,
            Err(reason) => {
                skipped.push(format!("{name}: {reason}."));
                continue;
            }
        };
        if let Some(problem) = problem(&text) {
            skipped.push(format!("{name}: {problem}"));
            continue;
        }
        if total + text.len() > MAX_TOTAL {
            skipped.push(format!("{name}: the themes together are larger than {} MiB.", MAX_TOTAL / 1024 / 1024));
            continue;
        }
        total += text.len();
        themes.push(PublishedTheme { id: id.into(), text, background: background(dir, id).map(|(_, revision)| revision) });
    }
    (themes, skipped)
}

pub fn selection(root: &Path) -> Result<Selection, String> {
    Ok(ade_core::store::read_json(&selected(root))?.unwrap_or_default())
}

pub fn read(root: &Path) -> Result<Themes, String> {
    let (themes, skipped) = published(&dir(root));
    Ok(Themes { themes, selection: selection(root)?, skipped })
}

/// Puts `text` in place in one step, so no reader ever sees half a file.
pub(crate) fn replace(destination: &Path, text: &[u8]) -> Result<(), String> {
    let staging = destination.with_extension(format!("json.staging-{}", std::process::id()));
    let put = || {
        let _ = fs::remove_file(&staging);
        // A link left at this path is removed above and never written through.
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&staging)?;
        file.write_all(text)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&staging, destination)
    };
    put().map_err(|error| {
        let _ = fs::remove_file(&staging);
        error.to_string()
    })
}

/// Writes the theme and answers what undoes it. The caller holds the publishing lock.
fn publish(dir: &Path, id: &str, text: &str) -> Result<impl Fn() + use<>, String> {
    publishable(id)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if let Some(problem) = problem(text) {
        return Err(format!("Theme \"{id}\" {problem}"));
    }
    let destination = dir.join(format!("{id}.json"));
    let before = match fs::symlink_metadata(&destination) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        // What cannot be read back could not be put back either.
        _ => Some(guarded(&destination, MAX_FILE).map_err(|_| format!("Theme \"{id}\" would replace a file that could not be backed up. Use another theme id."))?),
    };
    let served = published(dir).0;
    let undo = {
        let destination = destination.clone();
        move || {
            let _ = match &before {
                Some(bytes) => replace(&destination, bytes),
                None => fs::remove_file(&destination).map_err(|error| error.to_string()),
            };
        }
    };
    replace(&destination, text.as_bytes()).map_err(|error| format!("Theme \"{id}\" could not be published in {}: {error}.", dir.display()))?;
    // The limits hold for the folder, so this file can go unread, or push another one out.
    let now = published(dir).0;
    let still = |id: &str| now.iter().any(|theme| theme.id == id);
    if still(id) && served.iter().all(|theme| still(&theme.id)) {
        return Ok(undo);
    }
    undo();
    Err(format!("Theme \"{id}\" could not be published. The folder holds at most {MAX_FILES} themes and {} MiB: {}.", MAX_TOTAL / 1024 / 1024, dir.display()))
}

/// Changes `theme.json` under the lock the caller holds.
fn select(root: &Path, change: impl FnOnce(&mut Selection)) -> Result<(), String> {
    let mut selection = selection(root)?;
    change(&mut selection);
    let value = serde_json::to_value(selection).map_err(|error| error.to_string())?;
    ade_core::store::write_json(&selected(root), &value)
}

/// One writer at a time, in this process and any other.
fn turn(root: &Path) -> Result<ade_core::store::EditGuard, String> {
    let dir = dir(root);
    fs::create_dir_all(&dir).map_err(|error| format!("Cannot create {}: {error}.", dir.display()))?;
    ade_core::store::edit_turn(&dir.join("publish"))
}

/// Sets a theme, a mode, or both for the windows of this computer; with a file, publishes the theme first. What fails
/// leaves the theme that was there and the one that is set as they were.
pub fn apply(root: &Path, set: Set, now: u64) -> Result<(), String> {
    let Set { theme, file, appearance } = set;
    if theme.is_none() && (file.is_some() || appearance.is_none()) {
        return Err("Give a themeId, an appearance, or both. A theme needs a themeId.".into());
    }
    if appearance.is_some_and(|mode| !MODES.contains(&mode)) {
        return Err("The appearance is \"light\", \"dark\" or \"system\".".into());
    }
    let _turn = turn(root)?;
    let dir = dir(root);
    let undo = match (theme, file) {
        (Some(id), Some(text)) => Some(publish(&dir, id, text)?),
        (Some(id), None) if !BUILT_IN.contains(&id) => {
            let themes = published(&dir).0;
            if !themes.iter().any(|theme| theme.id == id) {
                let known: Vec<&str> = BUILT_IN.into_iter().chain(themes.iter().map(|theme| theme.id.as_str())).collect();
                return Err(format!("Theme \"{id}\" is not a built-in or published theme. Available: {}.", known.join(", ")));
            }
            None
        }
        _ => None,
    };
    select(root, |selection| {
        // Later than every set before it: a window hears a set by its time, and compares the two.
        let at = now.max(selection.theme_set_at.max(selection.appearance_set_at) + 1);
        if let Some(id) = theme {
            selection.theme_set_at = at;
            selection.theme = Some(id.into());
        }
        if let Some(mode) = appearance {
            selection.appearance_set_at = at;
            selection.appearance = Some(mode.into());
        }
    })
    .map_err(|error| {
        if let Some(undo) = undo {
            undo();
        }
        format!("Not applied, because the choice could not be saved: {error}")
    })
}

/// Takes the theme for this computer away. The windows keep the one they show.
pub fn clear(root: &Path) -> Result<(), String> {
    let _turn = turn(root)?;
    select(root, |selection| selection.theme = None)
}

/// What changes whenever a theme, an image or the choice does.
fn signature(root: &Path) -> Vec<(String, String)> {
    let dir = dir(root);
    let stamped = |path: &Path| fs::symlink_metadata(path).map(|metadata| stamp(&metadata)).unwrap_or_default();
    let theme = |name: &String| Path::new(name).extension().and_then(|extension| extension.to_str()).is_some_and(|extension| extension == "json" || IMAGES.contains(&extension));
    names(&dir).into_iter().filter(theme).map(|name| (stamped(&dir.join(&name)), name)).chain([(stamped(&selected(root)), String::new())]).collect()
}

/// Tells every window `themes-changed` whenever the folder or the choice changes, as long as the app runs.
pub fn start(app: &AppHandle) {
    let root = app.state::<Mutex<Store>>().lock().unwrap().root.clone();
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("themes".into()).spawn(move || {
        let mut seen = signature(&root);
        loop {
            std::thread::sleep(POLL);
            let now = signature(&root);
            if now != seen {
                seen = now;
                let _ = app.emit("themes-changed", ());
            }
        }
    });
    if let Err(error) = spawned {
        eprintln!("ade: published themes are not watched, so a change shows in the next window: {error}");
    }
}

/// The themes published for this computer and the one set for its windows.
#[tauri::command]
pub fn themes(store: State<Mutex<Store>>) -> Result<Themes, String> {
    let (root, chosen) = {
        let store = store.lock().unwrap();
        (store.root.clone(), store.settings(None).appearance)
    };
    let mut themes = read(&root)?;
    // Agent 0.1.138 kept the mode in settings.json. With no time of its own, a window takes it once.
    if themes.selection.appearance.is_none() && chosen != Appearance::System {
        themes.selection.appearance = serde_json::to_value(chosen).ok().and_then(|mode| mode.as_str().map(str::to_owned));
    }
    Ok(themes)
}

/// The bytes of a published theme's background, for the window to make an image of.
#[tauri::command]
pub async fn theme_background(store: State<'_, Mutex<Store>>, id: String) -> Result<tauri::ipc::Response, String> {
    let root = store.lock().unwrap().root.clone();
    image(&dir(&root), &id).map(tauri::ipc::Response::new)
}

fn image(dir: &Path, id: &str) -> Result<Vec<u8>, String> {
    publishable(id)?;
    let (path, _) = background(dir, id).ok_or_else(|| format!("Theme \"{id}\" has no background."))?;
    let bytes = guarded(&path, MAX_BACKGROUND).map_err(|reason| format!("Cannot use {}: {reason}.", path.display()))?;
    let known = bytes.starts_with(&[0xff, 0xd8, 0xff]) || bytes.starts_with(b"\x89PNG\r\n\x1a\n") || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"));
    if known { Ok(bytes) } else { Err(format!("{} is not a JPEG, PNG or WebP image.", path.display())) }
}

/// The themes as an agent reads them, with one theme's file when it asks for it.
pub fn for_agent(root: &Path, id: Option<&str>) -> Result<serde_json::Map<String, Value>, String> {
    let Themes { themes, selection, .. } = read(root)?;
    let files: Vec<(&PublishedTheme, Value)> = themes.iter().map(|theme| (theme, serde_json::from_str(&theme.text).unwrap_or_default())).collect();
    let published: Vec<Value> = files
        .iter()
        .map(|(theme, file)| json!({"id": theme.id, "name": file["name"], "hasCss": file["css"].as_str().is_some_and(|css| !css.is_empty()), "hasBackground": theme.background.is_some()}))
        .collect();
    let mut answer = serde_json::Map::from_iter([
        ("current".into(), json!(selection.theme.unwrap_or_default())),
        ("builtIn".into(), json!(BUILT_IN)),
        ("published".into(), json!(published)),
        ("themesDir".into(), json!(dir(root))),
        ("guide".into(), json!(guide())),
    ]);
    if let Some(id) = id {
        let known = || themes.iter().map(|theme| theme.id.as_str()).collect::<Vec<_>>().join(", ");
        let file = files.iter().find(|(theme, _)| theme.id == id).ok_or_else(|| format!("Theme \"{id}\" is not a published theme. Available: {}.", known()))?;
        answer.insert("theme".into(), file.1.clone());
    }
    Ok(answer)
}

/// What an agent needs to restyle the app; `agent_theme_read` returns it.
fn guide() -> String {
    let hooks: String = HOOKS.iter().map(|(selector, styles)| format!("\n- {selector}: {styles}")).collect();
    format!(
        r##"A theme file is JSON with "name", "appearance" ("light" or "dark") and colors. "canvas" and "accent" (hex) make a full palette. "colors" sets single roles over it, and "variants.light" or "variants.dark" gives the colors of the other appearance. Colors are literal: hex, rgb(), oklch() and the like. Prefer colors over CSS.
Roles: {}.

"css" applies over the app's styles, once the person turns on Allow custom CSS in Settings, Appearance; until then only the colors show, so tell them. It cannot load files: no @import, no image-set(), and url() only with data: or #id. It holds {} KiB. Rules for elements are paused while Agent asks the person something.
Agent draws its interface itself, so two kinds of rules apply. The editor of the theme lists what does not.
1. Rules for :root, html, body or *, also as :root[data-theme=dark] or :root[data-theme=light] for one appearance, and in @media (prefers-color-scheme), (prefers-contrast) or (prefers-reduced-motion). They set variables, which may name each other with var(), plus font-family and font-size.
Colors: {}, and more of the same kind. Corners: --radius-sm, --radius-md, --radius-lg, --radius-xl, --radius-2xl, --radius-control, --radius-panel, --radius-surface, as px or rem.
Text that could not be read on its background is changed until it can.
2. Rules for one of these elements, alone or after :root or one of its forms above. Combining them, :hover and other selectors do nothing.{hooks}
They set color, background (a color, a picture, a linear-gradient of two colors), border, border-radius, outline, opacity, font, font-family, font-size, font-weight, font-style and line-height. If one has no effect, the app's own style wins: add !important.
For a background image, copy a JPEG, PNG or WebP file of up to 16 MB to <themesDir>/<themeId>.jpg (or .png, .webp), beside the theme file. CSS shows it with var(--theme-background-image), such as `.chat-body {{ background: var(--theme-background-image) center / cover no-repeat; }}`. Delete the file to remove it.

You cannot see the result. Make small changes, then ask the person how it looks. To undo, set "agent", the stock theme, or another built-in one. An empty "current" means no theme was set for this computer."##,
        ROLES.join(", "),
        MAX_CSS / 1024,
        VARIABLES.join(", ")
    )
}

/// The elements a theme's CSS can name; the app draws each with `look::elements::hook`.
pub const HOOKS: [(&str, &str); 8] = [
    (".session-list", "the sidebar"),
    (".chat-body", "the chat area, behind the messages"),
    (".transcript-markdown", "the agent's text"),
    (".transcript-code", "a code block"),
    (".composer-wrap", "the composer"),
    (".composer-editor", "the composer's text"),
    (".thread-details", "the thread details panel"),
    ("[data-slot=\"button\"]", "a button"),
];

/// Colors a theme's CSS can set that no role of the file names, among them.
const VARIABLES: [&str; 12] =
    ["--background", "--surface", "--surface-raised", "--foreground", "--text-muted", "--border", "--accent", "--control-on", "--success", "--warning", "--details-surface", "--composer-outline"];

#[cfg(test)]
#[path = "themes_tests.rs"]
mod tests;
