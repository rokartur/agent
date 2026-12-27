//! `~/.agents/widgets.json`: the Home Screen widgets agents write (the CLI's `WidgetSet`, `cli/src/tools/widgets.rs`)
//! and paired devices read and tap. Same format, content rules and lock as the CLI's, so either side may write while
//! the other reads: a write holds `widgets.json.lock` and replaces the file with one rename; a read takes no lock.
//! Keys and elements this version does not know are written back unchanged, and element indices never move, because
//! a device's taps name the element by its index.

use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// Enough for any real Home Screen; stops a looping agent from filling the file.
pub const MAX_WIDGETS: usize = 50;
/// The store's format. A newer one is never overwritten here.
const VERSION: u64 = 1;
const TONES: [&str; 6] = ["primary", "secondary", "accent", "success", "warning", "danger"];
const STYLES: [&str; 4] = ["title", "body", "caption", "metric"];
/// JavaScript's largest safe integer: T3 Code's `Schema.Int` takes no other.
const MAX_SAFE: f64 = 9_007_199_254_740_991.0;
/// More taps than any widget holds (12 elements of 8 items); bounds the work one request asks for.
const MAX_EDITS: usize = 1000;

/// Why a store call failed: the caller's input (400 for a device or app), or a store this version cannot write (409).
#[derive(Debug, PartialEq)]
pub enum Error {
    Invalid(String),
    Store(String),
}

pub fn path(home: &Path) -> PathBuf {
    home.join(".agents/widgets.json")
}

/// What an agent writes: the title and the elements, top to bottom, trimmed and checked like T3 Code's
/// `HomeWidgetContent`. `links_only` keeps an app outside Agent to buttons that open an https page.
#[derive(Debug, PartialEq)]
pub struct Content {
    pub title: String,
    pub elements: Vec<Value>,
}

pub fn content(input: &Value, links_only: bool) -> Result<Content, String> {
    let title = text(&input["title"], "title", 60)?;
    let elements = match input["elements"].as_array() {
        Some(elements) if (1..=12).contains(&elements.len()) => elements,
        _ => return Err("`elements` must hold 1 to 12 elements.".into()),
    };
    let elements = elements.iter().enumerate().map(|(index, value)| element(value, &format!("elements[{index}]"), links_only)).collect::<Result<_, _>>()?;
    Ok(Content { title, elements })
}

/// JavaScript's whitespace, which `String.prototype.trim` strips and `\s` matches: Rust's less U+0085, plus U+FEFF.
fn js_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

/// A length as JavaScript's `.length` counts it, in UTF-16 units.
fn js_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// T3 Code's trimmed, non-empty `WidgetText`, at most `max` long.
fn text(value: &Value, at: &str, max: usize) -> Result<String, String> {
    let text = value.as_str().ok_or_else(|| format!("`{at}` must be a string of 1 to {max} characters."))?.trim_matches(js_space);
    if text.is_empty() || js_len(text) > max {
        return Err(format!("`{at}` must be a string of 1 to {max} characters."));
    }
    Ok(text.to_string())
}

/// A key the writer may leave out; null counts as left out.
fn optional<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    object.get(key).filter(|value| !value.is_null())
}

/// Copies an optional `key` into `out` once `check` accepts it.
fn copy_optional(object: &Map<String, Value>, out: &mut Map<String, Value>, key: &str, at: &str, check: impl Fn(&Value, &str) -> Result<Value, String>) -> Result<(), String> {
    if let Some(value) = optional(object, key) {
        out.insert(key.into(), check(value, &format!("{at}.{key}"))?);
    }
    Ok(())
}

fn one_of(value: &Value, at: &str, allowed: &[&str]) -> Result<Value, String> {
    match value.as_str() {
        Some(word) if allowed.contains(&word) => Ok(word.into()),
        _ => Err(format!("`{at}` must be one of {}.", allowed.join(", "))),
    }
}

fn boolean(value: &Value, at: &str) -> Result<Value, String> {
    value.as_bool().map(Value::Bool).ok_or_else(|| format!("`{at}` must be true or false."))
}

/// T3 Code's `Schema.Int`: a JavaScript safe integer; `3.0` is one.
fn integer(value: &Value, at: &str) -> Result<i64, String> {
    let number = value.as_f64().filter(|n| n.fract() == 0.0 && n.abs() <= MAX_SAFE);
    number.map(|n| n as i64).ok_or_else(|| format!("`{at}` must be a whole number."))
}

fn object<'a>(value: &'a Value, at: &str) -> Result<&'a Map<String, Value>, String> {
    value.as_object().ok_or_else(|| format!("`{at}` must be an object."))
}

/// One element, checked and copied without the keys T3 Code's schema does not name.
fn element(value: &Value, at: &str, links_only: bool) -> Result<Value, String> {
    let fields = object(value, at)?;
    match fields.get("type").and_then(Value::as_str) {
        Some("text" | "gauge" | "button") => leaf(value, at, links_only),
        Some("list") => {
            let items = match fields.get("items").and_then(Value::as_array) {
                Some(items) if items.len() <= 8 => items,
                _ => return Err(format!("`{at}.items` must hold at most 8 items.")),
            };
            let mut list = Vec::new();
            for (index, item) in items.iter().enumerate() {
                let at = format!("{at}.items[{index}]");
                let item = object(item, &at)?;
                let mut out = Map::new();
                out.insert("text".into(), text(item.get("text").unwrap_or(&Value::Null), &format!("{at}.text"), 200)?.into());
                copy_optional(item, &mut out, "detail", &at, |value, at| text(value, at, 200).map(Value::from))?;
                copy_optional(item, &mut out, "done", &at, boolean)?;
                list.push(Value::Object(out));
            }
            let mut out = Map::from_iter([("type".to_string(), json!("list")), ("items".to_string(), Value::Array(list))]);
            copy_optional(fields, &mut out, "toggleable", at, boolean)?;
            Ok(Value::Object(out))
        }
        Some("row") => {
            let items = match fields.get("items").and_then(Value::as_array) {
                Some(items) if (1..=4).contains(&items.len()) => items,
                _ => return Err(format!("`{at}.items` must hold 1 to 4 items.")),
            };
            let mut row = Vec::new();
            for (index, item) in items.iter().enumerate() {
                let at = format!("{at}.items[{index}]");
                match item.get("type").and_then(Value::as_str) {
                    Some("text" | "gauge" | "button") => row.push(leaf(item, &at, links_only)?),
                    _ => return Err(format!("`{at}` must be a text, gauge or button.")),
                }
            }
            Ok(json!({"type": "row", "items": row}))
        }
        Some("counter") => {
            let mut out = Map::from_iter([("type".to_string(), json!("counter"))]);
            out.insert("label".into(), text(fields.get("label").unwrap_or(&Value::Null), &format!("{at}.label"), 200)?.into());
            out.insert("value".into(), integer(fields.get("value").unwrap_or(&Value::Null), &format!("{at}.value"))?.into());
            copy_optional(fields, &mut out, "step", at, |value, at| match integer(value, at) {
                Ok(step) if step > 0 => Ok(step.into()),
                _ => Err(format!("`{at}` must be a whole number above 0.")),
            })?;
            copy_optional(fields, &mut out, "tone", at, |value, at| one_of(value, at, &TONES))?;
            Ok(Value::Object(out))
        }
        _ => Err(format!("`{at}.type` must be one of text, gauge, list, row, button, counter.")),
    }
}

/// A text, gauge or button: the elements a row can hold too.
fn leaf(value: &Value, at: &str, links_only: bool) -> Result<Value, String> {
    let fields = object(value, at)?;
    let field = |key: &str| fields.get(key).unwrap_or(&Value::Null);
    let kind = field("type").as_str().unwrap_or_default();
    let mut out = Map::from_iter([("type".to_string(), json!(kind))]);
    match kind {
        "text" => {
            out.insert("text".into(), text(field("text"), &format!("{at}.text"), 200)?.into());
            copy_optional(fields, &mut out, "style", at, |value, at| one_of(value, at, &STYLES))?;
        }
        "gauge" => {
            out.insert("label".into(), text(field("label"), &format!("{at}.label"), 200)?.into());
            match field("value").as_f64() {
                Some(fill) if (0.0..=1.0).contains(&fill) => out.insert("value".into(), field("value").clone()),
                _ => return Err(format!("`{at}.value` must be a number from 0 to 1.")),
            };
            copy_optional(fields, &mut out, "valueText", at, |value, at| text(value, at, 200).map(Value::from))?;
        }
        _ => {
            out.insert("label".into(), text(field("label"), &format!("{at}.label"), 40)?.into());
            out.insert("action".into(), action(field("action"), &format!("{at}.action"), links_only)?);
        }
    }
    copy_optional(fields, &mut out, "tone", at, |value, at| one_of(value, at, &TONES))?;
    Ok(Value::Object(out))
}

fn action(value: &Value, at: &str, links_only: bool) -> Result<Value, String> {
    let fields = object(value, at)?;
    let field = |key: &str| fields.get(key).unwrap_or(&Value::Null);
    match field("type").as_str() {
        Some("url") => {
            // T3 Code's `^https:\/\/\S+$`, at most 2000 long; never trimmed.
            let url = field("url").as_str().unwrap_or_default();
            let rest = url.strip_prefix("https://").unwrap_or_default();
            if rest.is_empty() || rest.chars().any(js_space) || js_len(url) > 2000 {
                return Err(format!("`{at}.url` must be an https:// address of at most 2000 characters, without spaces."));
            }
            Ok(json!({"type": "url", "url": url}))
        }
        // An app's widget stays on the device after the app loses access: a button that acts would outlive the grant.
        Some("prompt" | "runTask") if links_only => Err(format!("`{at}.type` must be url: an app outside Agent can only link to an https page.")),
        Some("prompt") => Ok(json!({"type": "prompt", "text": prompt_text(field("text"), &format!("{at}.text"))?})),
        Some("runTask") => {
            let task = field("scheduledTaskId").as_str().map(|id| id.trim_matches(js_space)).filter(|id| !id.is_empty());
            let task = task.ok_or_else(|| format!("`{at}.scheduledTaskId` must name a scheduled task."))?;
            Ok(json!({"type": "runTask", "scheduledTaskId": task}))
        }
        _ => Err(format!("`{at}.type` must be one of url, prompt, runTask.")),
    }
}

/// A prompt button's text. A device sends it as the user's prompt, and the client-access gate refuses a command
/// (`/name`, `!shell`) and control characters other than a newline or a tab: such a button could only fail.
fn prompt_text(value: &Value, at: &str) -> Result<String, String> {
    let text = text(value, at, 200)?;
    let command = text.starts_with('!') || text.strip_prefix('/').is_some_and(|rest| rest.starts_with(|c: char| !js_space(c)));
    if command || text.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err(format!("`{at}` must be a plain prompt: a device sends no `/` or `!` command and no control characters."));
    }
    Ok(text)
}

/// A widget id: T3 Code's trimmed, non-empty `HomeWidgetId`.
pub fn id_of(value: &Value) -> Result<String, String> {
    let id = value.as_str().map(|id| id.trim_matches(js_space)).filter(|id| !id.is_empty());
    id.map(String::from).ok_or_else(|| "`id` must name a widget, as the widget list gives it.".into())
}

fn new_id() -> String {
    let mut bytes = [0u8; 16];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes).expect("the system random source works");
    // A version 4 UUID, as T3 Code's `uuidV4`.
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("home-widget:{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

const MS_PER_DAY: u64 = 86_400_000;

/// `2026-12-20T19:48:52.890Z`, as JavaScript's `toISOString` and the CLI's `iso_from_ms` write it.
fn iso(ms: u64) -> String {
    let (days, ms_of_day) = (ms / MS_PER_DAY, ms % MS_PER_DAY);
    // Howard Hinnant's civil_from_days.
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let (h, m, s, milli) = (ms_of_day / 3_600_000, ms_of_day / 60_000 % 60, ms_of_day / 1000 % 60, ms_of_day % 1000);
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}.{milli:03}Z")
}

/// Unix milliseconds of a stored `YYYY-MM-DDTHH:MM:SS(.fff)Z` time.
fn ms_of(iso: &str) -> Option<u64> {
    let (date, time) = iso.strip_suffix('Z')?.split_once('T')?;
    let mut date = date.splitn(3, '-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (date.next()??, date.next()??, date.next()??);
    let (clock, fraction) = time.split_once('.').unwrap_or((time, "0"));
    let mut clock = clock.splitn(3, ':').map(|part| part.parse::<i64>().ok());
    let (hour, minute, second) = (clock.next()??, clock.next()??, clock.next()??);
    let millis: String = fraction.chars().chain("000".chars()).take(3).collect();
    let millis = millis.parse::<i64>().ok()?;
    // Howard Hinnant's days_from_civil.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    u64::try_from((((days * 24 + hour) * 60 + minute) * 60 + second) * 1000 + millis).ok()
}

/// `updatedAt` is a widget's version, so every change moves it forward, by a millisecond when the clock does not.
fn next_updated_at(previous: Option<&str>, now: u64) -> String {
    let now = iso(now);
    match previous {
        Some(previous) if now.as_str() <= previous => ms_of(previous).map_or(now, |ms| iso(ms + 1)),
        _ => now,
    }
}

/// The store as read: the whole file, so keys and widgets this version does not know are written back unchanged.
fn load(path: &Path) -> Result<Value, Error> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(json!({"version": VERSION, "widgets": []})),
        Err(error) => return Err(Error::Store(format!("Cannot read {}: {error}", path.display()))),
    };
    let broken = |why: String| Error::Store(format!("{} is not a widget store this Agent can read ({why}); fix or remove it.", path.display()));
    let store: Value = serde_json::from_str(&text).map_err(|error| broken(error.to_string()))?;
    match &store["version"] {
        Value::Null => {}
        version => match version.as_u64() {
            Some(version) if version <= VERSION => {}
            Some(version) => return Err(Error::Store(format!("{} was written by a newer Agent (store version {version}); update this one to change widgets.", path.display()))),
            None => return Err(broken("`version` is not a number".into())),
        },
    }
    if !store["widgets"].is_array() {
        return Err(broken("`widgets` is not a list".into()));
    }
    Ok(store)
}

/// Holds `widgets.json.lock`, the CLI's lock (`cli/src/api/accounts.rs` `locked`), while `change` reads and writes.
fn locked<T>(path: &Path, change: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    let lock_path = path.with_extension("json.lock");
    let failed = |error: std::io::Error| Error::Store(format!("Cannot lock {}: {error}", lock_path.display()));
    if let Some(dir) = lock_path.parent() {
        std::fs::create_dir_all(dir).map_err(failed)?;
    }
    let lock = private_file().write(true).create(true).truncate(false).open(&lock_path).map_err(failed)?;
    lock.lock().map_err(failed)?;
    change()
}

fn private_file() -> std::fs::OpenOptions {
    #[cfg_attr(windows, allow(unused_mut))]
    let mut options = std::fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// Writes through a temp file private to this user and a rename, as the CLI's `write_private`, so a reader never sees
/// half a file.
fn save(path: &Path, store: &mut Value) -> Result<(), Error> {
    store["version"] = VERSION.into();
    // Renaming over a symlink would replace a dotfiles link with a plain file.
    let path = ade_core::workspace::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let written = (|| {
        let mut out = private_file().write(true).create(true).truncate(true).open(&temp)?;
        #[cfg(unix)]
        out.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
        std::io::Write::write_all(&mut out, format!("{store:#}\n").as_bytes())?;
        out.sync_all()?;
        std::fs::rename(&temp, &path)
    })();
    written.map_err(|error| {
        let _ = std::fs::remove_file(&temp);
        Error::Store(format!("Cannot write {}: {error}", path.display()))
    })
}

/// A stored widget as callers get it: T3 Code's `HomeWidget` plus `threadId` and `clientId` as stored.
fn listed(widget: &Value, index: usize, keep_places: bool) -> Result<Value, Error> {
    let unreadable = |what: &str| Error::Store(format!("Stored Home Screen widgets are unreadable: widgets[{index}] has no {what}."));
    let id = widget["id"].as_str().map(|id| id.trim_matches(js_space)).filter(|id| !id.is_empty()).ok_or_else(|| unreadable("`id`"))?;
    let title = widget["title"].as_str().map(|title| title.trim_matches(js_space)).filter(|title| !title.is_empty()).ok_or_else(|| unreadable("`title`"))?;
    let elements = widget["elements"].as_array().ok_or_else(|| unreadable("`elements` list"))?;
    let created = widget["createdAt"].as_str().ok_or_else(|| unreadable("`createdAt`"))?;
    let updated = widget["updatedAt"].as_str().ok_or_else(|| unreadable("`updatedAt`"))?;
    let drawn = |value: &Value| element(value, "", false).ok();
    let elements: Vec<Value> =
        if keep_places { elements.iter().map(|value| drawn(value).unwrap_or_else(|| json!({"type": "unknown"}))).collect() } else { elements.iter().filter_map(drawn).collect() };
    let mut out = json!({"id": id, "title": title, "elements": elements, "createdAt": created, "updatedAt": updated});
    for key in ["threadId", "clientId"] {
        if let Some(value) = widget[key].as_str() {
            out[key] = value.into();
        }
    }
    Ok(out)
}

/// Every widget as stored, newest change first, with `threadId` (the CLI session that wrote it) and `clientId` (the
/// app that set it) for the caller to map or drop. With `keep_places` an element this version cannot draw stays as
/// `{"type": "unknown"}`, so a device's indices match the file; without it, it is left out, as T3 Code's
/// `ForwardCompatibleArray` leaves it out.
pub fn list(path: &Path, keep_places: bool) -> Result<Vec<Value>, Error> {
    let store = load(path)?;
    let widgets = store["widgets"].as_array().expect("load checks the list");
    let mut widgets = widgets.iter().enumerate().map(|(index, widget)| listed(widget, index, keep_places)).collect::<Result<Vec<_>, _>>()?;
    widgets.sort_by(|a, b| b["updatedAt"].as_str().cmp(&a["updatedAt"].as_str()));
    Ok(widgets)
}

/// An app outside Agent sets a widget: it creates one without `id`, or replaces one it set itself. The widget never
/// links to a session.
pub fn set_by_app(path: &Path, id: Option<&str>, content: Content, client: &str, now: u64) -> Result<Value, Error> {
    locked(path, || {
        let mut store = load(path)?;
        let widgets = store["widgets"].as_array_mut().expect("load checks the list");
        let index = match id {
            Some(id) => widgets
                .iter()
                .position(|widget| widget["id"] == id && widget["clientId"] == client)
                .ok_or_else(|| Error::Invalid(format!("No Home Screen widget has id {id}. Call agent_widget_list.")))?,
            None if widgets.len() >= MAX_WIDGETS => return Err(Error::Invalid(format!("There are already {MAX_WIDGETS} Home Screen widgets. Update or delete one."))),
            None => {
                let now = iso(now);
                widgets.push(json!({"id": new_id(), "clientId": client, "createdAt": now, "updatedAt": now}));
                widgets.len() - 1
            }
        };
        if id.is_some() {
            let updated = next_updated_at(widgets[index]["updatedAt"].as_str(), now);
            widgets[index]["updatedAt"] = updated.into();
        }
        let widget = &mut widgets[index];
        widget["title"] = content.title.into();
        widget["elements"] = content.elements.into();
        let saved = listed(widget, index, false)?;
        save(path, &mut store)?;
        Ok(saved)
    })
}

/// Deletes widget `id` when `allowed` accepts it as stored; one it refuses reads as missing.
pub fn delete(path: &Path, id: &str, allowed: impl Fn(&Value) -> bool) -> Result<(), Error> {
    locked(path, || {
        let mut store = load(path)?;
        let widgets = store["widgets"].as_array_mut().expect("load checks the list");
        let index = widgets.iter().position(|widget| widget["id"] == id && allowed(widget)).ok_or_else(|| Error::Invalid(format!("No Home Screen widget has id {id}.")))?;
        widgets.remove(index);
        save(path, &mut store)
    })
}

/// Taps from a device, as absolute values. Each names the element it was made on, so a tap on an element an agent has
/// moved or renamed since is skipped (T3 Code's `HomeWidgetApplyEditsInput`).
#[derive(Debug, PartialEq)]
pub struct Edits {
    pub items: Vec<ItemEdit>,
    pub counters: Vec<CounterEdit>,
}

#[derive(Debug, PartialEq)]
pub struct ItemEdit {
    pub element: i64,
    pub item: i64,
    pub text: String,
    pub done: bool,
}

#[derive(Debug, PartialEq)]
pub struct CounterEdit {
    pub element: i64,
    pub label: String,
    pub value: i64,
}

/// The widget id and the taps of a `widget_apply_edits` request.
pub fn edits(params: &Value) -> Result<(String, Edits), String> {
    let id = id_of(&params["id"])?;
    let list = |key: &str| match params[key].as_array() {
        Some(list) if list.len() <= MAX_EDITS => Ok(list),
        _ => Err(format!("`{key}` must be a list of at most {MAX_EDITS} taps.")),
    };
    let mut items = Vec::new();
    for (index, edit) in list("items")?.iter().enumerate() {
        let at = format!("items[{index}]");
        let field = |key: &str| edit.get(key).unwrap_or(&Value::Null);
        let text = field("text").as_str().ok_or_else(|| format!("`{at}.text` must be a string."))?;
        let done = field("done").as_bool().ok_or_else(|| format!("`{at}.done` must be true or false."))?;
        items.push(ItemEdit { element: integer(field("element"), &format!("{at}.element"))?, item: integer(field("item"), &format!("{at}.item"))?, text: text.into(), done });
    }
    let mut counters = Vec::new();
    for (index, edit) in list("counters")?.iter().enumerate() {
        let at = format!("counters[{index}]");
        let field = |key: &str| edit.get(key).unwrap_or(&Value::Null);
        let label = field("label").as_str().ok_or_else(|| format!("`{at}.label` must be a string."))?;
        counters.push(CounterEdit { element: integer(field("element"), &format!("{at}.element"))?, label: label.into(), value: integer(field("value"), &format!("{at}.value"))? });
    }
    Ok((id, Edits { items, counters }))
}

/// T3 Code's `applyPhoneEdits` on the stored elements, by index; what this version cannot draw is never touched.
fn bake(elements: &mut [Value], edits: &Edits) -> usize {
    let mut applied = 0;
    for (index, element) in elements.iter_mut().enumerate() {
        let index = index as i64;
        if element["type"] == "list" && element["toggleable"] == true {
            for (position, item) in element["items"].as_array_mut().into_iter().flatten().enumerate() {
                let text = item["text"].as_str().unwrap_or_default().to_string();
                let tap = edits.items.iter().rev().find(|edit| edit.element == index && edit.item == position as i64 && edit.text == text);
                if let (Some(tap), Some(item)) = (tap, item.as_object_mut()) {
                    item.insert("done".into(), tap.done.into());
                    applied += 1;
                }
            }
        } else if element["type"] == "counter" {
            let label = element["label"].as_str().unwrap_or_default().to_string();
            if let Some(tap) = edits.counters.iter().rev().find(|edit| edit.element == index && edit.label == label) {
                element["value"] = tap.value.into();
                applied += 1;
            }
        }
    }
    applied
}

/// Bakes in the taps whose element (and list item) still has the label (or text) it was made on: an item of a
/// `toggleable` list, or a counter. A widget that is gone, or that `allowed` refuses, takes none. Returns how many
/// applied and, when any did, the widget's new version.
pub fn apply_edits(path: &Path, id: &str, edits: &Edits, allowed: impl Fn(&Value) -> bool, now: u64) -> Result<(usize, Option<String>), Error> {
    locked(path, || {
        let mut store = load(path)?;
        let widgets = store["widgets"].as_array_mut().expect("load checks the list");
        let Some(widget) = widgets.iter_mut().find(|widget| widget["id"] == id && allowed(widget)) else {
            return Ok((0, None));
        };
        let Some(elements) = widget["elements"].as_array_mut() else {
            return Ok((0, None));
        };
        let applied = bake(elements, edits);
        if applied == 0 {
            return Ok((0, None));
        }
        let updated = next_updated_at(widget["updatedAt"].as_str(), now);
        widget["updatedAt"] = updated.clone().into();
        save(path, &mut store)?;
        Ok((applied, Some(updated)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(name: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("ade-widgets-{}-{name}", std::process::id()));
        _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".agents")).unwrap();
        home
    }

    fn texts(title: &str, lines: &[&str]) -> Value {
        json!({"title": title, "elements": lines.iter().map(|line| json!({"type": "text", "text": line})).collect::<Vec<_>>()})
    }

    fn write(path: &Path, store: Value) {
        std::fs::write(path, store.to_string()).unwrap();
    }

    fn read(path: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn any(_: &Value) -> bool {
        true
    }

    /// A store as the CLI writes it, with every element kind, a widget of an app and things a newer Agent wrote.
    fn golden() -> Value {
        json!({"version": 1, "future": true, "widgets": [
            {"id": "home-widget:old", "title": "Groceries", "threadId": "cli-1", "createdAt": "2026-12-01T10:00:00.000Z", "updatedAt": "2026-12-01T10:00:00.000Z", "elements": [
                {"type": "chart", "points": [1]},
                {"type": "list", "toggleable": true, "items": [{"text": "milk", "done": false}, {"text": "eggs", "detail": "12", "done": true}]},
                {"type": "list", "items": [{"text": "fixed", "done": false}]},
                {"type": "counter", "label": "Cups", "value": 2, "step": 1},
                {"type": "row", "items": [{"type": "gauge", "label": "Fill", "value": 0.5, "tone": "success"}, {"type": "button", "label": "Go", "action": {"type": "prompt", "text": "next"}}]},
                {"type": "gauge", "label": "bad", "value": 7}
            ]},
            {"id": "home-widget:app", "title": "Feed", "clientId": "client-1", "pinned": true, "createdAt": "2026-12-02T10:00:00.000Z", "updatedAt": "2026-12-02T10:00:00.000Z", "elements": [
                {"type": "button", "label": "Open", "action": {"type": "url", "url": "https://example.com"}, "extra": 1}
            ]}
        ]})
    }

    #[test]
    fn content_follows_t3_codes_limits_as_the_cli_does() {
        let element = |element: Value| json!({"title": "T", "elements": [element]});
        let refused = [
            (json!({"title": "   ", "elements": [{"type": "text", "text": "x"}]}), "`title`"),
            (json!({"title": "x".repeat(61), "elements": [{"type": "text", "text": "x"}]}), "`title`"),
            (json!({"title": "T", "elements": []}), "`elements`"),
            (texts("T", &["x"; 13]), "`elements`"),
            (element(json!({"type": "chart"})), "`elements[0].type`"),
            (element(json!({"type": "text", "text": "x".repeat(201)})), "`elements[0].text`"),
            (element(json!({"type": "gauge", "label": "CPU", "value": 1.5})), "`elements[0].value`"),
            (element(json!({"type": "list", "items": vec![json!({"text": "x"}); 9]})), "`elements[0].items`"),
            (element(json!({"type": "row", "items": [{"type": "counter", "label": "c", "value": 1}]})), "`elements[0].items[0]`"),
            (element(json!({"type": "button", "label": "Go", "action": {"type": "url", "url": "http://a"}})), "`elements[0].action.url`"),
            (element(json!({"type": "button", "label": "Go", "action": {"type": "prompt", "text": "/compact"}})), "`elements[0].action.text`"),
            (element(json!({"type": "counter", "label": "Cups", "value": 1, "step": 0})), "`elements[0].step`"),
        ];
        for (input, at) in refused {
            let error = content(&input, false).unwrap_err();
            assert!(error.starts_with(at), "{input}: {error}");
        }
        let kept =
            content(&json!({"title": " T ", "elements": [{"type": "text", "text": "🙂".repeat(100), "extra": 1}, {"type": "counter", "label": "Laps", "value": 3.0, "tone": null}]}), false).unwrap();
        assert_eq!(kept.title, "T");
        assert_eq!(kept.elements, [json!({"type": "text", "text": "🙂".repeat(100)}), json!({"type": "counter", "label": "Laps", "value": 3})]);
    }

    #[test]
    fn an_app_outside_agent_may_only_link_to_pages() {
        let button = |action: Value| json!({"title": "T", "elements": [{"type": "row", "items": [{"type": "button", "label": "Go", "action": action}]}]});
        assert!(content(&button(json!({"type": "url", "url": "https://example.com"})), true).is_ok());
        for action in [json!({"type": "prompt", "text": "next"}), json!({"type": "runTask", "scheduledTaskId": "t"})] {
            let error = content(&button(action.clone()), true).unwrap_err();
            assert!(error.starts_with("`elements[0].items[0].action.type`"), "{action}: {error}");
            assert!(content(&button(action), false).is_ok());
        }
    }

    #[test]
    fn a_device_keeps_every_place_and_an_app_sees_what_it_can_draw() {
        let home = home("list");
        let file = path(&home);
        assert_eq!(list(&file, true).unwrap(), Vec::<Value>::new(), "no file, no widgets");
        write(&file, golden());
        let device = list(&file, true).unwrap();
        assert_eq!(device.iter().map(|widget| widget["id"].as_str().unwrap()).collect::<Vec<_>>(), ["home-widget:app", "home-widget:old"], "newest change first");
        let groceries = &device[1];
        assert_eq!(groceries["threadId"], "cli-1");
        assert_eq!(groceries["elements"].as_array().unwrap().len(), 6, "indices match the file");
        assert_eq!(groceries["elements"][0], json!({"type": "unknown"}));
        assert_eq!(groceries["elements"][5], json!({"type": "unknown"}), "a known element that is not valid is no element");
        assert_eq!(groceries["elements"][1]["items"][1], json!({"text": "eggs", "detail": "12", "done": true}));
        assert_eq!(device[0]["clientId"], "client-1");
        assert_eq!(device[0]["elements"][0], json!({"type": "button", "label": "Open", "action": {"type": "url", "url": "https://example.com"}}));
        let app = list(&file, false).unwrap();
        assert_eq!(app[1]["elements"].as_array().unwrap().len(), 4);
        assert_eq!(app[1]["elements"][0]["type"], "list");
    }

    #[test]
    fn taps_apply_only_where_the_element_still_matches() {
        let home = home("taps");
        let file = path(&home);
        write(&file, golden());
        let edits = Edits {
            items: vec![
                ItemEdit { element: 1, item: 0, text: "milk".into(), done: false },
                ItemEdit { element: 1, item: 0, text: "milk".into(), done: true },
                ItemEdit { element: 1, item: 1, text: "bread".into(), done: false },
                ItemEdit { element: 2, item: 0, text: "fixed".into(), done: true },
                ItemEdit { element: 0, item: 0, text: "x".into(), done: true },
                ItemEdit { element: 9, item: 0, text: "x".into(), done: true },
            ],
            counters: vec![
                CounterEdit { element: 3, label: "Cups".into(), value: 5 },
                CounterEdit { element: 3, label: "Mugs".into(), value: 9 },
                CounterEdit { element: 1, label: "Cups".into(), value: 1 },
            ],
        };
        let (applied, version) = apply_edits(&file, "home-widget:old", &edits, any, Duration::from_secs(1).as_millis() as u64).unwrap();
        assert_eq!(applied, 2, "the last tap on milk and the counter; eggs was renamed, the fixed list is not toggleable");
        assert_eq!(version.as_deref(), Some("2026-12-01T10:00:00.001Z"), "an older clock still moves the version");
        let stored = read(&file);
        let elements = &stored["widgets"][0]["elements"];
        assert_eq!(elements[1]["items"][0]["done"], true);
        assert_eq!(elements[1]["items"][1]["done"], true, "unchanged");
        assert_eq!(elements[2]["items"][0]["done"], false);
        assert_eq!(elements[3]["value"], 5);
        assert_eq!(elements[0], golden()["widgets"][0]["elements"][0], "an element this version cannot draw is written back as it was");
        assert_eq!(stored["future"], true);
        assert_eq!(stored["widgets"][1], golden()["widgets"][1]);
    }

    #[test]
    fn a_tap_on_a_widget_that_is_gone_or_refused_changes_nothing() {
        let home = home("gone");
        let file = path(&home);
        write(&file, golden());
        let before = std::fs::read_to_string(&file).unwrap();
        let tap = Edits { items: vec![], counters: vec![CounterEdit { element: 3, label: "Cups".into(), value: 5 }] };
        assert_eq!(apply_edits(&file, "home-widget:gone", &tap, any, 1).unwrap(), (0, None));
        assert_eq!(apply_edits(&file, "home-widget:old", &tap, |_| false, 1).unwrap(), (0, None));
        let none = Edits { items: vec![], counters: vec![] };
        assert_eq!(apply_edits(&file, "home-widget:old", &none, any, 1).unwrap(), (0, None));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before, "nothing applied, nothing written");
    }

    #[test]
    fn edits_read_like_t3_codes_input() {
        let (id, edits) =
            edits(&json!({"id": " home-widget:a ", "items": [{"element": 1, "item": 0, "text": " milk", "done": true}], "counters": [{"element": 2.0, "label": "Cups", "value": -1}]})).unwrap();
        assert_eq!(id, "home-widget:a");
        assert_eq!(edits.items, [ItemEdit { element: 1, item: 0, text: " milk".into(), done: true }], "texts compare as sent");
        assert_eq!(edits.counters, [CounterEdit { element: 2, label: "Cups".into(), value: -1 }]);
        for bad in [
            json!({"items": [], "counters": []}),
            json!({"id": "a", "counters": []}),
            json!({"id": "a", "items": [{"element": 1, "item": 0, "text": "x"}], "counters": []}),
            json!({"id": "a", "items": [], "counters": [{"element": 1.5, "label": "c", "value": 1}]}),
            json!({"id": "a", "items": vec![json!({"element": 0, "item": 0, "text": "x", "done": true}); MAX_EDITS + 1], "counters": []}),
        ] {
            assert!(super::edits(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_app_sets_and_replaces_only_its_own_widgets() {
        let home = home("app");
        let file = path(&home);
        write(&file, golden());
        let made = set_by_app(&file, None, content(&texts("Mine", &["x"]), true).unwrap(), "client-2", 5_000).unwrap();
        let id = made["id"].as_str().unwrap().to_string();
        assert!(id.starts_with("home-widget:") && id.len() == "home-widget:".len() + 36, "{id}");
        assert_eq!(made["clientId"], "client-2");
        assert!(made.get("threadId").is_none());
        assert_eq!(made["createdAt"], "1970-01-01T00:00:05.000Z");
        let replaced = set_by_app(&file, Some(&id), content(&texts("Mine", &["y"]), true).unwrap(), "client-2", 5_000).unwrap();
        assert_eq!(replaced["updatedAt"], "1970-01-01T00:00:05.001Z");
        for (other, client) in [("home-widget:app", "client-2"), ("home-widget:old", "client-2"), (id.as_str(), "client-1")] {
            let error = set_by_app(&file, Some(other), content(&texts("T", &["z"]), true).unwrap(), client, 6_000).unwrap_err();
            assert_eq!(error, Error::Invalid(format!("No Home Screen widget has id {other}. Call agent_widget_list.")));
        }
        assert_eq!(read(&file)["widgets"][1]["pinned"], true, "the other app's widget is written back as it was");
    }

    #[test]
    fn fifty_widgets_is_the_limit_for_apps_too() {
        let home = home("limit");
        let file = path(&home);
        for n in 0..MAX_WIDGETS {
            set_by_app(&file, None, content(&texts("T", &["x"]), true).unwrap(), "c", n as u64).unwrap();
        }
        let error = set_by_app(&file, None, content(&texts("T", &["x"]), true).unwrap(), "c", 99).unwrap_err();
        assert_eq!(error, Error::Invalid("There are already 50 Home Screen widgets. Update or delete one.".into()));
    }

    #[test]
    fn delete_asks_whether_the_caller_may_see_the_widget() {
        let home = home("delete");
        let file = path(&home);
        write(&file, golden());
        let refused = delete(&file, "home-widget:old", |widget| widget["clientId"] == "client-1").unwrap_err();
        assert_eq!(refused, Error::Invalid("No Home Screen widget has id home-widget:old.".into()));
        delete(&file, "home-widget:app", |widget| widget["clientId"] == "client-1").unwrap();
        assert_eq!(read(&file)["widgets"].as_array().unwrap().len(), 1);
        assert_eq!(delete(&file, "home-widget:app", any).unwrap_err(), Error::Invalid("No Home Screen widget has id home-widget:app.".into()));
    }

    #[test]
    fn a_broken_or_newer_store_is_never_overwritten() {
        let home = home("broken");
        let file = path(&home);
        for text in ["{not json", r#"{"version": 2, "widgets": []}"#, r#"{"version": 1, "widgets": {}}"#] {
            std::fs::write(&file, text).unwrap();
            assert!(matches!(list(&file, true), Err(Error::Store(_))), "{text}");
            assert!(matches!(set_by_app(&file, None, content(&texts("T", &["x"]), true).unwrap(), "c", 1), Err(Error::Store(_))), "{text}");
            assert!(matches!(delete(&file, "x", any), Err(Error::Store(_))), "{text}");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        }
    }

    #[test]
    fn a_write_waits_for_the_lock_the_cli_holds() {
        let home = home("lock");
        let file = path(&home);
        let lock = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(file.with_extension("json.lock")).unwrap();
        lock.lock().unwrap();
        let started = std::time::Instant::now();
        let holder = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(lock);
        });
        set_by_app(&file, None, content(&texts("T", &["x"]), true).unwrap(), "c", 1).unwrap();
        assert!(started.elapsed() >= Duration::from_millis(250), "{:?}", started.elapsed());
        holder.join().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_store_is_private_to_the_user() {
        use std::os::unix::fs::PermissionsExt;
        let home = home("mode");
        let file = path(&home);
        set_by_app(&file, None, content(&texts("T", &["x"]), true).unwrap(), "c", 1).unwrap();
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }

    use std::time::Duration;
}
