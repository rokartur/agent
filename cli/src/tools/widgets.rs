//! Home Screen widgets: small cards an agent keeps up to date for the user's paired phone or tablet, Agent's
//! counterpart of T3 Code's `t3_widget_set`, `t3_widget_list` and `t3_widget_delete`, with the same content rules.
//! They live in `~/.agents/widgets.json`. Agent's app serves that file to paired devices and writes their taps back
//! into it under the same lock (`ade/tauri/src/widgets/store.rs` keeps the format). Offered only when
//! `AGENT_FEATURE_FLAGS` names `home_widgets`, and never to a private session (`--no-session`), which leaves nothing
//! behind.

use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The widget tools, in tools.json order.
pub const NAMES: [&str; 3] = ["WidgetSet", "WidgetList", "WidgetDelete"];
/// Enough for any real Home Screen; stops a looping agent from filling the file.
const MAX_WIDGETS: usize = 50;
/// The store's format. A newer one is never overwritten here.
const VERSION: u64 = 1;
const PLACEMENT: &str = "Saved. On a phone or tablet paired with this computer, the user adds it to Agent's Home from the widget's card in this session or from Settings → Widgets, and finds it by title. It updates whenever the device syncs.";
const TONES: [&str; 6] = ["primary", "secondary", "accent", "success", "warning", "danger"];
const STYLES: [&str; 4] = ["title", "body", "caption", "metric"];
/// JavaScript's largest safe integer: T3 Code's `Schema.Int` takes no other.
const MAX_SAFE: f64 = 9_007_199_254_740_991.0;

pub fn path(home: &Path) -> PathBuf {
    home.join(".agents/widgets.json")
}

/// Read once: the tool list heads the cached prompt, so it must not change while the process runs.
pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| flag_on(std::env::var("AGENT_FEATURE_FLAGS").ok().as_deref()))
}

/// T3 Code's `T3CODE_FEATURE_FLAGS` rule: a comma-separated list in which a bare name turns a flag on and
/// `name=value` sets it, the last entry winning; a value that is not a boolean leaves the flag off.
fn flag_on(list: Option<&str>) -> bool {
    let mut on = false;
    for entry in list.unwrap_or_default().split(',') {
        let (name, value) = match entry.split_once('=') {
            Some((name, value)) => (name, Some(value.trim().to_ascii_lowercase())),
            None => (entry, None),
        };
        if name.trim() == "home_widgets" {
            on = matches!(value.as_deref(), None | Some("true" | "yes" | "on" | "y" | "1"));
        }
    }
    on
}

/// Runs one widget tool. `session` is the calling session's id, None in a private session.
pub fn run(name: &str, input: &Value, home: &Path, session: Option<&str>) -> Result<String, String> {
    run_as(name, input, home, session, enabled())
}

fn run_as(name: &str, input: &Value, home: &Path, session: Option<&str>, enabled: bool) -> Result<String, String> {
    let Some(session) = session else {
        return Err("A private session (--no-session) has no Home Screen widgets.".into());
    };
    if !enabled {
        return Err("Home Screen widgets are off: start Agent with AGENT_FEATURE_FLAGS=home_widgets.".into());
    }
    let path = path(home);
    let output = match name {
        "WidgetSet" => {
            let id = match &input["id"] {
                Value::Null => None,
                id => Some(id_of(id)?),
            };
            let widget = set(&path, id.as_deref(), content(input)?, Some(session), crate::process::now_ms())?;
            json!({"widget": widget, "placement": PLACEMENT})
        }
        "WidgetList" => json!({"widgets": list(&path)?}),
        "WidgetDelete" => {
            let id = id_of(&input["id"])?;
            delete(&path, &id)?;
            json!({"id": id})
        }
        _ => return Err(format!("Tool {name} not found")),
    };
    Ok(output.to_string())
}

/// What an agent writes: the title and the elements, top to bottom, trimmed and checked like T3 Code's
/// `HomeWidgetContent`.
#[derive(Debug, PartialEq)]
struct Content {
    title: String,
    elements: Vec<Value>,
}

fn content(input: &Value) -> Result<Content, String> {
    let title = text(&input["title"], "title", 60)?;
    let elements = match input["elements"].as_array() {
        Some(elements) if (1..=12).contains(&elements.len()) => elements,
        _ => return Err("`elements` must hold 1 to 12 elements.".into()),
    };
    let elements = elements.iter().enumerate().map(|(index, value)| element(value, &format!("elements[{index}]"))).collect::<Result<_, _>>()?;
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

/// A key the model may leave out; null counts as left out.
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
fn element(value: &Value, at: &str) -> Result<Value, String> {
    let fields = object(value, at)?;
    match fields.get("type").and_then(Value::as_str) {
        Some("text" | "gauge" | "button") => leaf(value, at),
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
                    Some("text" | "gauge" | "button") => row.push(leaf(item, &at)?),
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
fn leaf(value: &Value, at: &str) -> Result<Value, String> {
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
            out.insert("action".into(), action(field("action"), &format!("{at}.action"))?);
        }
    }
    copy_optional(fields, &mut out, "tone", at, |value, at| one_of(value, at, &TONES))?;
    Ok(Value::Object(out))
}

fn action(value: &Value, at: &str) -> Result<Value, String> {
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
        Some("prompt") => Ok(json!({"type": "prompt", "text": prompt_text(field("text"), &format!("{at}.text"))?})),
        Some("runTask") => {
            let task = field("scheduledTaskId").as_str().map(|id| id.trim_matches(js_space)).filter(|id| !id.is_empty());
            let task = task.ok_or_else(|| format!("`{at}.scheduledTaskId` must name a scheduled task."))?;
            Ok(json!({"type": "runTask", "scheduledTaskId": task}))
        }
        _ => Err(format!("`{at}.type` must be one of url, prompt, runTask.")),
    }
}

/// A prompt button's text. Agent's paired devices send it as the user's prompt, and their gate refuses a command
/// (`/name`, `!shell`) and control characters other than a newline or a tab: such a button could only fail.
fn prompt_text(value: &Value, at: &str) -> Result<String, String> {
    let text = text(value, at, 200)?;
    let command = text.starts_with('!') || text.strip_prefix('/').is_some_and(|rest| rest.starts_with(|c: char| !js_space(c)));
    if command || text.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err(format!("`{at}` must be a plain prompt: a device sends no `/` or `!` command and no control characters."));
    }
    Ok(text)
}

fn has_prompt_button(elements: &[Value]) -> bool {
    let prompts = |element: &Value| element["type"] == "button" && element["action"]["type"] == "prompt";
    elements.iter().any(|element| prompts(element) || (element["type"] == "row" && element["items"].as_array().is_some_and(|items| items.iter().any(prompts))))
}

/// A widget id: T3 Code's trimmed, non-empty `HomeWidgetId`.
fn id_of(value: &Value) -> Result<String, String> {
    let id = value.as_str().map(|id| id.trim_matches(js_space)).filter(|id| !id.is_empty());
    id.map(String::from).ok_or_else(|| "`id` must name a widget, as WidgetList gives it.".into())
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

fn iso(ms: u64) -> String {
    crate::tools::web::providers::iso_from_ms(ms)
}

/// Unix milliseconds of a stored time, fraction included.
fn ms_of(iso: &str) -> Option<u64> {
    let whole = crate::api::accounts::iso_ms(iso)?;
    let millis = match iso.split_once('.') {
        Some((_, fraction)) => fraction.chars().take_while(char::is_ascii_digit).chain("000".chars()).take(3).collect::<String>().parse::<u64>().ok()?,
        None => 0,
    };
    Some(whole + millis)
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
fn load(path: &Path) -> Result<Value, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(json!({"version": VERSION, "widgets": []})),
        Err(error) => return Err(format!("Cannot read {}: {error}", path.display())),
    };
    let broken = |why: String| format!("{} is not a widget store this Agent can read ({why}); fix or remove it.", path.display());
    let store: Value = serde_json::from_str(&text).map_err(|error| broken(error.to_string()))?;
    match &store["version"] {
        Value::Null => {}
        version => match version.as_u64() {
            Some(version) if version <= VERSION => {}
            Some(version) => return Err(format!("{} was written by a newer Agent (store version {version}); update this one to change widgets.", path.display())),
            None => return Err(broken("`version` is not a number".into())),
        },
    }
    if !store["widgets"].is_array() {
        return Err(broken("`widgets` is not a list".into()));
    }
    Ok(store)
}

fn save(path: &Path, store: &mut Value) -> Result<(), String> {
    store["version"] = VERSION.into();
    crate::api::accounts::write_private(path, &format!("{store:#}\n"))
}

/// A stored widget as the tools give it: T3 Code's `HomeWidget`, with elements this version cannot draw left out.
fn listed(widget: &Value, index: usize) -> Result<Value, String> {
    let unreadable = |what: &str| format!("Stored Home Screen widgets are unreadable: widgets[{index}] has no {what}.");
    let id = widget["id"].as_str().map(|id| id.trim_matches(js_space)).filter(|id| !id.is_empty()).ok_or_else(|| unreadable("`id`"))?;
    let title = widget["title"].as_str().map(|title| title.trim_matches(js_space)).filter(|title| !title.is_empty()).ok_or_else(|| unreadable("`title`"))?;
    let elements = widget["elements"].as_array().ok_or_else(|| unreadable("`elements` list"))?;
    let created = widget["createdAt"].as_str().ok_or_else(|| unreadable("`createdAt`"))?;
    let updated = widget["updatedAt"].as_str().ok_or_else(|| unreadable("`updatedAt`"))?;
    let elements: Vec<Value> = elements.iter().filter_map(|element| self::element(element, "").ok()).collect();
    let mut out = json!({"id": id, "title": title, "elements": elements, "createdAt": created, "updatedAt": updated});
    if let Some(thread) = widget["threadId"].as_str() {
        out["threadId"] = thread.into();
    }
    Ok(out)
}

/// Creates the widget without an `id`, otherwise replaces that widget's title and elements. `thread` links it to
/// the session that set it; a replacement without one keeps the old link.
fn set(path: &Path, id: Option<&str>, content: Content, thread: Option<&str>, now: u64) -> Result<Value, String> {
    crate::api::accounts::locked(path, || {
        let mut store = load(path)?;
        let widgets = store["widgets"].as_array_mut().expect("load checks the list");
        let index = match id {
            Some(id) => widgets.iter().position(|widget| widget["id"] == id).ok_or_else(|| format!("No Home Screen widget has id {id}. Call WidgetList."))?,
            None => widgets.len(),
        };
        let linked = thread.or_else(|| widgets.get(index).and_then(|widget| widget["threadId"].as_str())).map(String::from);
        if has_prompt_button(&content.elements) && linked.is_none() {
            return Err("A prompt button sends to the session that set the widget. Set it from a session, or use another action.".into());
        }
        if id.is_none() {
            if widgets.len() >= MAX_WIDGETS {
                return Err(format!("There are already {MAX_WIDGETS} Home Screen widgets. Update or delete one."));
            }
            let now = iso(now);
            widgets.push(json!({"id": new_id(), "createdAt": now, "updatedAt": now}));
        } else {
            let updated = next_updated_at(widgets[index]["updatedAt"].as_str(), now);
            widgets[index]["updatedAt"] = updated.into();
        }
        let widget = &mut widgets[index];
        // A session that rewrites a widget an outside app set (`clientId`, written by Agent's app) takes it over.
        if let Some(fields) = widget.as_object_mut() {
            fields.remove("clientId");
        }
        widget["title"] = content.title.into();
        widget["elements"] = content.elements.into();
        if let Some(thread) = linked {
            widget["threadId"] = thread.into();
        }
        let saved = listed(widget, index)?;
        save(path, &mut store)?;
        Ok(saved)
    })
}

/// Every widget, newest change first. Elements this version cannot draw are left out, as T3 Code's
/// `ForwardCompatibleArray` leaves them out; the file keeps them.
fn list(path: &Path) -> Result<Vec<Value>, String> {
    let store = load(path)?;
    let mut widgets = store["widgets"].as_array().expect("load checks the list").iter().enumerate().map(|(index, widget)| listed(widget, index)).collect::<Result<Vec<_>, _>>()?;
    widgets.sort_by(|a, b| b["updatedAt"].as_str().cmp(&a["updatedAt"].as_str()));
    Ok(widgets)
}

fn delete(path: &Path, id: &str) -> Result<(), String> {
    crate::api::accounts::locked(path, || {
        let mut store = load(path)?;
        let widgets = store["widgets"].as_array_mut().expect("load checks the list");
        let before = widgets.len();
        widgets.retain(|widget| widget["id"] != id);
        if widgets.len() == before {
            return Err(format!("No Home Screen widget has id {id}."));
        }
        save(path, &mut store)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(name: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("agent-widgets-{}-{name}", std::process::id()));
        _ = std::fs::remove_dir_all(&home);
        home
    }

    fn call(home: &Path, name: &str, input: Value) -> Result<Value, String> {
        run_as(name, &input, home, Some("session-1"), true).map(|text| serde_json::from_str(&text).unwrap())
    }

    fn texts(title: &str, lines: &[&str]) -> Value {
        json!({"title": title, "elements": lines.iter().map(|line| json!({"type": "text", "text": line})).collect::<Vec<_>>()})
    }

    fn uuid_v4(id: &str) -> bool {
        let Some(uuid) = id.strip_prefix("home-widget:") else { return false };
        let groups: Vec<&str> = uuid.split('-').collect();
        let sizes: Vec<usize> = groups.iter().map(|group| group.len()).collect();
        sizes == [8, 4, 4, 4, 12] && uuid.chars().all(|c| c == '-' || c.is_ascii_digit() || ('a'..='f').contains(&c)) && groups[2].starts_with('4') && groups[3].starts_with(['8', '9', 'a', 'b'])
    }

    #[test]
    fn the_flag_list_reads_like_t3_codes() {
        assert!(!flag_on(None));
        assert!(!flag_on(Some("")));
        assert!(flag_on(Some("home_widgets")));
        assert!(flag_on(Some(" secret_providers , home_widgets ")));
        assert!(flag_on(Some("home_widgets=true")));
        assert!(flag_on(Some("home_widgets=1")));
        assert!(!flag_on(Some("home_widgets=0")));
        assert!(!flag_on(Some("home_widgets=false")));
        assert!(!flag_on(Some("home_widgets=maybe")));
        assert!(!flag_on(Some("home_widgetsx,xhome_widgets")));
        assert!(!flag_on(Some("home_widgets,home_widgets=off")), "the last entry wins");
    }

    #[test]
    fn widgets_are_off_without_the_flag_and_in_a_private_session() {
        let home = home("refused");
        let off = run_as("WidgetList", &json!({}), &home, Some("s"), false).unwrap_err();
        assert!(off.contains("AGENT_FEATURE_FLAGS=home_widgets"), "{off}");
        for name in NAMES {
            let private = run_as(name, &texts("T", &["x"]), &home, None, true).unwrap_err();
            assert!(private.contains("private session"), "{name}: {private}");
        }
        assert!(!path(&home).exists(), "a refused call writes nothing");
    }

    #[test]
    fn set_creates_a_widget_that_list_returns_and_set_replaces() {
        let home = home("set");
        let made = call(&home, "WidgetSet", texts("  Build ", &["green"])).unwrap();
        assert_eq!(made["placement"], PLACEMENT);
        let widget = &made["widget"];
        let id = widget["id"].as_str().unwrap().to_string();
        assert!(uuid_v4(&id), "{id}");
        assert_eq!(widget["title"], "Build", "titles are trimmed");
        assert_eq!(widget["threadId"], "session-1");
        assert_eq!(widget["createdAt"], widget["updatedAt"]);
        assert_eq!(widget["elements"], json!([{"type": "text", "text": "green"}]));

        let listed = call(&home, "WidgetList", json!({})).unwrap();
        assert_eq!(listed["widgets"], json!([widget.clone()]));

        let mut input = texts("Build", &["red"]);
        input["id"] = id.clone().into();
        let replaced = run_as("WidgetSet", &input, &home, Some("session-2"), true).unwrap();
        let replaced: Value = serde_json::from_str(&replaced).unwrap();
        assert_eq!(replaced["widget"]["id"], id.as_str());
        assert_eq!(replaced["widget"]["createdAt"], widget["createdAt"]);
        assert_eq!(replaced["widget"]["threadId"], "session-2", "the session that wrote it last owns the link");
        assert_eq!(replaced["widget"]["elements"][0]["text"], "red");
        assert_eq!(call(&home, "WidgetList", json!({})).unwrap()["widgets"].as_array().unwrap().len(), 1);

        let missing = call(&home, "WidgetSet", json!({"id": "home-widget:gone", "title": "T", "elements": [{"type": "text", "text": "x"}]})).unwrap_err();
        assert_eq!(missing, "No Home Screen widget has id home-widget:gone. Call WidgetList.");
    }

    #[test]
    fn every_change_moves_the_version_forward() {
        let home = home("version");
        let file = path(&home);
        let content = || content(&texts("T", &["x"])).unwrap();
        let made = set(&file, None, content(), Some("s"), 1_000).unwrap();
        assert_eq!(made["updatedAt"], "1970-01-01T00:00:01.000Z");
        let id = made["id"].as_str().unwrap().to_string();
        // The same millisecond, then a clock that went back: the version still moves.
        assert_eq!(set(&file, Some(&id), content(), None, 1_000).unwrap()["updatedAt"], "1970-01-01T00:00:01.001Z");
        let back = set(&file, Some(&id), content(), None, 500).unwrap();
        assert_eq!(back["updatedAt"], "1970-01-01T00:00:01.002Z");
        assert_eq!(back["createdAt"], "1970-01-01T00:00:01.000Z");
        assert_eq!(back["threadId"], "s", "a replacement without a session keeps the link");
        assert_eq!(set(&file, Some(&id), content(), None, 9_000).unwrap()["updatedAt"], "1970-01-01T00:00:09.000Z");
    }

    #[test]
    fn list_puts_the_newest_change_first() {
        let home = home("order");
        let file = path(&home);
        let content = |title: &str| content(&texts(title, &["x"])).unwrap();
        let old = set(&file, None, content("old"), Some("s"), 1_000).unwrap();
        set(&file, None, content("new"), Some("s"), 2_000).unwrap();
        let titles = |list: Vec<Value>| list.iter().map(|widget| widget["title"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(titles(list(&file).unwrap()), ["new", "old"]);
        set(&file, Some(old["id"].as_str().unwrap()), content("old"), None, 3_000).unwrap();
        assert_eq!(titles(list(&file).unwrap()), ["old", "new"]);
    }

    #[test]
    fn content_follows_t3_codes_limits() {
        let element = |element: Value| json!({"title": "T", "elements": [element]});
        let refused = [
            (json!({"title": "   ", "elements": [{"type": "text", "text": "x"}]}), "`title`"),
            (json!({"title": "x".repeat(61), "elements": [{"type": "text", "text": "x"}]}), "`title`"),
            (json!({"title": "T", "elements": []}), "`elements`"),
            (texts("T", &["x"; 13]), "`elements`"),
            (json!({"title": "T"}), "`elements`"),
            (element(json!({"type": "chart"})), "`elements[0].type`"),
            (element(json!("text")), "`elements[0]`"),
            (element(json!({"type": "text", "text": "x".repeat(201)})), "`elements[0].text`"),
            (element(json!({"type": "text", "text": "x", "style": "huge"})), "`elements[0].style`"),
            (element(json!({"type": "text", "text": "x", "tone": "blue"})), "`elements[0].tone`"),
            (element(json!({"type": "gauge", "label": "CPU", "value": 1.5})), "`elements[0].value`"),
            (element(json!({"type": "gauge", "label": "CPU", "value": "0.5"})), "`elements[0].value`"),
            (element(json!({"type": "gauge", "value": 0.5})), "`elements[0].label`"),
            (element(json!({"type": "list", "items": vec![json!({"text": "x"}); 9]})), "`elements[0].items`"),
            (element(json!({"type": "list", "items": [{"text": "x", "done": "yes"}]})), "`elements[0].items[0].done`"),
            (element(json!({"type": "list", "items": [], "toggleable": 1})), "`elements[0].toggleable`"),
            (element(json!({"type": "row", "items": []})), "`elements[0].items`"),
            (element(json!({"type": "row", "items": vec![json!({"type": "text", "text": "x"}); 5]})), "`elements[0].items`"),
            (element(json!({"type": "row", "items": [{"type": "list", "items": []}]})), "`elements[0].items[0]`"),
            (element(json!({"type": "button", "label": "x".repeat(41), "action": {"type": "url", "url": "https://a"}})), "`elements[0].label`"),
            (element(json!({"type": "button", "label": "Go", "action": {"type": "url", "url": "http://a"}})), "`elements[0].action.url`"),
            (element(json!({"type": "button", "label": "Go", "action": {"type": "url", "url": "https://a b"}})), "`elements[0].action.url`"),
            (element(json!({"type": "button", "label": "Go", "action": {"type": "url", "url": "https://"}})), "`elements[0].action.url`"),
            (element(json!({"type": "button", "label": "Go", "action": {"type": "url", "url": format!("https://{}", "a".repeat(1993))}})), "`elements[0].action.url`"),
            (element(json!({"type": "button", "label": "Go", "action": {"type": "prompt", "text": " "}})), "`elements[0].action.text`"),
            (element(json!({"type": "button", "label": "Go", "action": {"type": "prompt", "text": " /compact"}})), "`elements[0].action.text`"),
            (element(json!({"type": "button", "label": "Go", "action": {"type": "prompt", "text": "!rm -rf build"}})), "`elements[0].action.text`"),
            (element(json!({"type": "button", "label": "Go", "action": {"type": "prompt", "text": "ring\u{7}"}})), "`elements[0].action.text`"),
            (element(json!({"type": "button", "label": "Go", "action": {"type": "runTask"}})), "`elements[0].action.scheduledTaskId`"),
            (element(json!({"type": "button", "label": "Go", "action": {"type": "call"}})), "`elements[0].action.type`"),
            (element(json!({"type": "button", "label": "Go"})), "`elements[0].action`"),
            (element(json!({"type": "counter", "label": "Cups", "value": 1.5})), "`elements[0].value`"),
            (element(json!({"type": "counter", "label": "Cups", "value": 9_007_199_254_740_992_u64})), "`elements[0].value`"),
            (element(json!({"type": "counter", "label": "Cups", "value": 1, "step": 0})), "`elements[0].step`"),
        ];
        for (input, at) in refused {
            let error = content(&input).unwrap_err();
            assert!(error.starts_with(at), "{input}: {error}");
        }
        let longest_url = format!("https://{}", "a".repeat(1992));
        let kept = content(&json!({"title": "x".repeat(60), "elements": [
            {"type": "text", "text": " 42 ", "style": "metric", "tone": "success", "extra": true},
            {"type": "gauge", "label": "CPU", "value": 0, "valueText": "idle"},
            {"type": "gauge", "label": "Disk", "value": 1},
            {"type": "list", "items": [{"text": "milk", "detail": "2l", "done": false}], "toggleable": true},
            {"type": "list", "items": []},
            {"type": "row", "items": [{"type": "text", "text": "a"}, {"type": "gauge", "label": "b", "value": 0.5}, {"type": "button", "label": "c", "action": {"type": "prompt", "text": "go"}}]},
            {"type": "button", "label": "x".repeat(40), "action": {"type": "url", "url": longest_url}, "tone": "danger"},
            {"type": "button", "label": "Run", "action": {"type": "runTask", "scheduledTaskId": " task-1 "}},
            {"type": "button", "label": "Ask", "action": {"type": "prompt", "text": "/ is the root\nsummarise\tit"}},
            {"type": "counter", "label": "Cups", "value": -3.0, "step": 2},
            {"type": "counter", "label": "Laps", "value": 0, "tone": null},
        ]}))
        .unwrap();
        assert_eq!(kept.title, "x".repeat(60));
        assert_eq!(kept.elements[0], json!({"type": "text", "text": "42", "style": "metric", "tone": "success"}), "trimmed, unknown keys dropped");
        assert_eq!(kept.elements[1], json!({"type": "gauge", "label": "CPU", "value": 0, "valueText": "idle"}));
        assert_eq!(kept.elements[3], json!({"type": "list", "items": [{"text": "milk", "detail": "2l", "done": false}], "toggleable": true}));
        assert_eq!(kept.elements[7]["action"], json!({"type": "runTask", "scheduledTaskId": "task-1"}));
        assert_eq!(kept.elements[8]["action"]["text"], "/ is the root\nsummarise\tit", "a slash before a space is no command");
        assert_eq!(kept.elements[9], json!({"type": "counter", "label": "Cups", "value": -3, "step": 2}));
        assert_eq!(kept.elements[10], json!({"type": "counter", "label": "Laps", "value": 0}), "null is no value");
    }

    #[test]
    fn lengths_and_trimming_match_javascript() {
        // Lengths count UTF-16 units, as `.length` does: 100 emoji fill 200 of them, 101 do not fit.
        let emoji = |n: usize| "🙂".repeat(n);
        assert!(content(&texts("T", &[&emoji(100)])).is_ok());
        assert!(content(&texts("T", &[&emoji(101)])).is_err());
        // `String.prototype.trim` strips U+FEFF but not U+0085.
        assert_eq!(content(&texts("\u{feff}T\u{3000}", &["x"])).unwrap().title, "T");
        assert_eq!(content(&texts("\u{85}", &["x"])).unwrap().title, "\u{85}");
    }

    #[test]
    fn a_prompt_button_needs_a_session_to_send_to() {
        let home = home("prompt");
        let file = path(&home);
        let prompt = || content(&json!({"title": "T", "elements": [{"type": "row", "items": [{"type": "button", "label": "Go", "action": {"type": "prompt", "text": "next"}}]}]})).unwrap();
        let unlinked = set(&file, None, prompt(), None, 1).unwrap_err();
        assert_eq!(unlinked, "A prompt button sends to the session that set the widget. Set it from a session, or use another action.");
        let linked = set(&file, None, prompt(), Some("s"), 1).unwrap();
        assert!(set(&file, Some(linked["id"].as_str().unwrap()), prompt(), None, 2).is_ok(), "the widget keeps its session");
        let plain = set(&file, None, content(&texts("T", &["x"])).unwrap(), None, 3).unwrap();
        assert!(plain.get("threadId").is_none());
        assert!(set(&file, Some(plain["id"].as_str().unwrap()), prompt(), None, 4).is_err());
    }

    #[test]
    fn fifty_widgets_is_the_limit() {
        let home = home("limit");
        let file = path(&home);
        let content = || content(&texts("T", &["x"])).unwrap();
        let first = set(&file, None, content(), Some("s"), 1).unwrap();
        for n in 1..MAX_WIDGETS {
            set(&file, None, content(), Some("s"), n as u64 + 1).unwrap();
        }
        assert_eq!(set(&file, None, content(), Some("s"), 99).unwrap_err(), "There are already 50 Home Screen widgets. Update or delete one.");
        assert!(set(&file, Some(first["id"].as_str().unwrap()), content(), Some("s"), 100).is_ok(), "replacing one still works");
    }

    #[test]
    fn delete_removes_a_widget_and_names_a_missing_one() {
        let home = home("delete");
        let id = call(&home, "WidgetSet", texts("T", &["x"])).unwrap()["widget"]["id"].as_str().unwrap().to_string();
        assert_eq!(call(&home, "WidgetDelete", json!({"id": id})).unwrap(), json!({"id": id}));
        assert_eq!(call(&home, "WidgetList", json!({})).unwrap(), json!({"widgets": []}));
        assert_eq!(call(&home, "WidgetDelete", json!({"id": id})).unwrap_err(), format!("No Home Screen widget has id {id}."));
        assert!(call(&home, "WidgetDelete", json!({"id": " "})).unwrap_err().starts_with("`id`"));
    }

    #[test]
    fn a_missing_store_lists_nothing_and_a_broken_or_newer_one_is_left_alone() {
        let home = home("broken");
        let file = path(&home);
        assert_eq!(list(&file).unwrap(), Vec::<Value>::new());
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        for text in ["{not json", r#"{"version": 2, "widgets": []}"#, r#"{"version": 1, "widgets": {}}"#, "[]"] {
            std::fs::write(&file, text).unwrap();
            let error = set(&file, None, content(&texts("T", &["x"])).unwrap(), Some("s"), 1).unwrap_err();
            assert!(error.contains("widgets.json"), "{text}: {error}");
            assert!(list(&file).is_err(), "{text}");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text, "never overwritten");
        }
        std::fs::write(&file, r#"{"version": 1, "widgets": [{"title": "no id"}]}"#).unwrap();
        assert!(list(&file).unwrap_err().contains("widgets[0]"));
    }

    #[test]
    fn what_a_newer_agent_wrote_survives_and_list_skips_what_it_cannot_draw() {
        let home = home("forward");
        let file = path(&home);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let stored = json!({"version": 1, "future": {"keep": true}, "widgets": [{
            "id": "home-widget:a", "title": "Mixed", "pinned": true, "createdAt": "2026-01-01T00:00:00.000Z", "updatedAt": "2026-01-01T00:00:00.000Z",
            "elements": [{"type": "chart", "points": [1, 2]}, {"type": "text", "text": "kept"}, {"type": "gauge", "label": "bad", "value": 7}]
        }]});
        std::fs::write(&file, stored.to_string()).unwrap();
        assert_eq!(list(&file).unwrap()[0]["elements"], json!([{"type": "text", "text": "kept"}]));
        set(&file, None, content(&texts("Other", &["x"])).unwrap(), Some("s"), 1).unwrap();
        let after: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(after["future"], json!({"keep": true}));
        assert_eq!(after["widgets"][0], stored["widgets"][0], "a neighbour is written back as it was");
        set(&file, Some("home-widget:a"), content(&texts("Mixed", &["y"])).unwrap(), None, 2).unwrap();
        let after: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(after["widgets"][0]["pinned"], true, "fields this version does not know stay");
    }

    #[test]
    fn a_session_takes_over_a_widget_an_outside_app_set() {
        let home = home("takeover");
        let file = path(&home);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let by_app = json!({"id": "home-widget:b", "title": "Feed", "clientId": "client-1", "createdAt": "2026-01-01T00:00:00.000Z", "updatedAt": "2026-01-01T00:00:00.000Z", "elements": [{"type": "text", "text": "x"}]});
        std::fs::write(&file, json!({"version": 1, "widgets": [by_app]}).to_string()).unwrap();
        assert!(list(&file).unwrap()[0].get("clientId").is_none(), "the tools never show who set a widget");
        set(&file, Some("home-widget:b"), content(&texts("Feed", &["y"])).unwrap(), Some("s"), 1).unwrap();
        let after: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert!(after["widgets"][0].get("clientId").is_none());
        assert_eq!(after["widgets"][0]["threadId"], "s");
    }

    #[cfg(unix)]
    #[test]
    fn the_store_is_private_to_the_user() {
        use std::os::unix::fs::PermissionsExt;
        let home = home("mode");
        call(&home, "WidgetSet", texts("T", &["x"])).unwrap();
        assert_eq!(std::fs::metadata(path(&home)).unwrap().permissions().mode() & 0o777, 0o600);
    }
}
