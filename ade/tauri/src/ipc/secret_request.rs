//! `request_secret`: the agent asks for a value only the person has. A card takes it, it goes into a file only this
//! user can read, and the agent hears the file's name. The value is in no event, log or reply.
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ade_core::event::Event;
use ade_core::store::{SessionMeta, Store};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tauri::{AppHandle, Manager};

use super::Sessions;
use super::app_approval::{self, Ended};

pub(super) const TOOL: &str = "request_secret";
/// The one field of a card without `fields`.
const VALUE: &str = "value";
/// Holds a 1Password reference in place of the value.
const REFERENCE: &str = "reference";
const MINUTES: u64 = 60_000;

pub(super) fn tool() -> Value {
    let text = |what: &str| json!({"type": "string", "minLength": 1, "description": what});
    json!({
        "name": TOOL,
        "description": "Ask for secrets in a private card, one value per single-line input; never combine values in one. Open it, don't offer it. Returns a file to read only inside a command, e.g. `adb pair <ip:port> \"$(cat <file>)\"`. Asked how: call now. Sign-in link: `url`. Pasted secret for a command: `value`. Never from an old thread.",
        "annotations": {"title": "Request a secret from the user", "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false},
        "_meta": {"anthropic/alwaysLoad": true},
        "inputSchema": {"type": "object", "additionalProperties": false, "required": ["label", "reason"], "properties": {
            "label": text("Card title, such as 'GitHub webhook secret'."),
            "reason": text("What it is for and where to get it. A link goes in `url`."),
            "url": text("Sign-in or setup page for the value. Shown as a button."),
            "placeholder": {"type": "string"},
            "delivery": {"type": "string", "enum": ["file"]},
            "fields": {"type": "array", "minItems": 1, "maxItems": 8, "description": "Values only the user has, in one card, e.g. email + password. Returns `files` by name.", "items": {
                "type": "object", "additionalProperties": false, "required": ["name", "label"], "properties": {
                    "name": {"type": "string", "pattern": "^[A-Za-z][A-Za-z0-9_]{0,31}$"},
                    "label": text("Shown above the input."),
                    "placeholder": {"type": "string"},
                    "secret": {"type": "boolean", "description": "false shows the typed value, e.g. an email."},
                    "optional": {"type": "boolean", "description": "true: may be left empty, then missing from `files`."}}}},
            "value": text("Pasted in this thread; no card."),
            "timeoutMs": {"type": "integer", "minimum": 1000, "maximum": 60 * MINUTES, "description": "Default 10 minutes."},
        }},
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    label: String,
    reason: String,
    url: Option<String>,
    placeholder: Option<String>,
    delivery: Option<String>,
    fields: Option<Vec<Field>>,
    value: Option<String>,
    timeout_ms: Option<u64>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Field {
    name: String,
    label: String,
    placeholder: Option<String>,
    secret: Option<bool>,
    #[serde(default)]
    optional: bool,
}

impl Input {
    fn read(input: Value) -> Result<Self, String> {
        // The error of a wrong type would quote what was sent, and `value` is a secret.
        let input: Self = serde_json::from_value(input).map_err(|_| "Invalid input: check the names and types in this tool's schema.")?;
        let say = |what: &str| Err(what.to_string());
        if input.label.trim().is_empty() || input.reason.trim().is_empty() {
            return say("`label` and `reason` cannot be empty.");
        }
        if input.delivery.as_deref().is_some_and(|delivery| delivery != "file") {
            return say("Agent saves secrets as files only. Leave out `delivery` or pass \"file\".");
        }
        if let Some(url) = &input.url
            && !tauri::Url::parse(url).is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some() && url.username().is_empty() && url.password().is_none())
        {
            return say("`url` must be an http(s) address without a login in it.");
        }
        if input.timeout_ms.is_some_and(|limit| !(1000..=60 * MINUTES).contains(&limit)) {
            return say("`timeoutMs` must be between 1000 and 3600000.");
        }
        if let Some(fields) = &input.fields {
            let named = |name: &str| name.len() <= 32 && name.starts_with(|c: char| c.is_ascii_alphabetic()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            let unique = fields.iter().map(|field| &field.name).collect::<std::collections::HashSet<_>>().len() == fields.len();
            if fields.is_empty() || fields.len() > 8 || !unique || !fields.iter().all(|field| named(&field.name) && !field.label.trim().is_empty()) {
                return say("`fields` takes 1 to 8 fields with labels and different names of letters, digits and underscores.");
            }
            if input.value.is_some() {
                return say("Pass `fields` or `value`, not both.");
            }
        }
        Ok(input)
    }

    /// The card, as the schema of a question. Every property is `writeOnly`, so the log keeps no answer.
    fn schema(&self, references: bool) -> Value {
        let single = [Field { name: VALUE.into(), label: self.label.clone(), placeholder: self.placeholder.clone(), secret: Some(true), optional: false }];
        let fields = self.fields.as_deref().unwrap_or(&single);
        let mut properties: Map<String, Value> = fields.iter().map(|field| (field.name.clone(), json!({"type": "string", "title": field.label, "format": "password", "writeOnly": true}))).collect();
        let references = references && self.fields.is_none();
        if references {
            properties.insert(REFERENCE.into(), json!({"type": "string", "format": "password", "writeOnly": true}));
        }
        let shown: Vec<Value> = fields
            .iter()
            .map(|field| json!({"name": field.name, "label": field.label, "placeholder": field.placeholder, "secret": field.secret.unwrap_or(true), "optional": field.optional}))
            .collect();
        json!({
            "type": "object",
            "properties": properties,
            "x-ade-secret": {"label": self.label, "url": self.url, "fields": shown, "single": self.fields.is_none(), "references": references},
        })
    }

    /// Saves what the card was answered with; the files by field name, or None when it was declined. A value that cannot
    /// be saved takes the ones before it along.
    fn save(&self, answer: &Value, save: impl Fn(&str) -> Result<String, String>, resolve: impl Fn(&str) -> Result<String, String>) -> Result<Option<Map<String, Value>>, String> {
        if answer["action"] != "accept" {
            return Ok(None);
        }
        let given = |name: &str| answer["content"][name].as_str().filter(|value| !value.is_empty());
        let mut values = Vec::new();
        match &self.fields {
            None => values.push((VALUE.to_string(), if let Some(reference) = given(REFERENCE) { resolve(reference)? } else { given(VALUE).ok_or("Enter the value.")?.to_string() })),
            Some(fields) => {
                for field in fields {
                    match given(&field.name) {
                        Some(value) => values.push((field.name.clone(), value.to_string())),
                        None if field.optional => {}
                        None => return Err(format!("Enter {}.", field.label)),
                    }
                }
                if values.is_empty() {
                    return Err("Enter at least one value.".into());
                }
            }
        }
        let mut files = Map::new();
        for (name, value) in values {
            match save(&value) {
                Ok(file) => _ = files.insert(name, json!(file)),
                Err(error) => {
                    for file in files.values().filter_map(Value::as_str) {
                        _ = std::fs::remove_file(file);
                    }
                    return Err(error);
                }
            }
        }
        Ok(Some(files))
    }

    fn result(&self, mut files: Map<String, Value>) -> Value {
        let note = "Read it only inside a command and never print it. It is deleted after 24 hours.";
        match &self.fields {
            None => json!({"status": "saved", "file": files.remove(VALUE), "note": note}),
            Some(_) => json!({"status": "saved", "files": files, "note": note}),
        }
    }
}

fn save(root: &Path, value: &str) -> Result<String, String> {
    crate::pasted_keys::save(root, value.as_bytes()).map_err(|_| "Could not save this privately on this computer. Use one line of at most 16 KB.".to_string())
}

pub(super) fn call(app: &AppHandle, meta: &SessionMeta, input: Value) -> Result<Value, String> {
    if !cfg!(unix) {
        return Err("Agent cannot save secrets privately on Windows yet. Ask the user to set the value themselves; never ask for it in chat.".into());
    }
    let input = Arc::new(Input::read(input)?);
    let (root, references) = {
        let store = app.state::<Mutex<Store>>();
        let store = store.lock().unwrap();
        (store.root.clone(), crate::secret_provider::connected(&store))
    };
    if let Some(value) = &input.value {
        let file = save(&root, value)?;
        return Ok(input.result(Map::from_iter([(VALUE.to_string(), json!(file))])));
    }
    let saved = Arc::new(Mutex::new(None));
    let take = {
        let (input, saved) = (input.clone(), saved.clone());
        move |answer: &Value| {
            *saved.lock().unwrap() = input.save(answer, |value| save(&root, value), crate::secret_provider::resolve)?;
            Ok(())
        }
    };
    let event = |request| Event::Question { request, message: input.reason.clone(), schema: input.schema(references) };
    let limit = Duration::from_millis(input.timeout_ms.unwrap_or(10 * MINUTES));
    let ended = app_approval::open(&app.state::<Sessions>(), &meta.id, event, Box::new(take), Some(limit));
    let files = saved.lock().unwrap().take();
    Ok(match (ended, files) {
        (Ended::Answered, Some(files)) => input.result(files),
        (Ended::Answered, None) => json!({"status": "declined", "note": "The user chose not to give it. Do not ask again; go on without it or say what you cannot do."}),
        (Ended::Stopped, _) => json!({"status": "cancelled", "note": "The card closed with the run. Ask again only if it is still needed."}),
        (Ended::TimedOut, _) => json!({"status": "timed_out", "note": "Nobody answered in time. Ask again only if it is still needed."}),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(more: Value) -> Result<Input, String> {
        let mut input = json!({"label": "Token", "reason": "To deploy."});
        input.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        Input::read(input)
    }

    #[test]
    fn bad_input_is_refused_without_repeating_the_secret() {
        for (more, says) in [
            (json!({"label": " "}), "label"),
            (json!({"delivery": "secretRef"}), "files only"),
            (json!({"url": "javascript:alert(1)"}), "http(s)"),
            (json!({"url": "https://ann:pw@example.com"}), "without a login"),
            (json!({"timeoutMs": 5}), "timeoutMs"),
            (json!({"fields": []}), "1 to 8"),
            (json!({"fields": [{"name": "a b", "label": "A"}]}), "1 to 8"),
            (json!({"fields": [{"name": "a", "label": "A"}, {"name": "a", "label": "B"}]}), "1 to 8"),
            (json!({"fields": [{"name": "a", "label": "A"}], "value": "x"}), "not both"),
            (json!({"value": ["hunter2"]}), "Invalid input"),
        ] {
            let error = input(more.clone()).err().unwrap();
            assert!(error.contains(says) && !error.contains("hunter2"), "{more}: {error}");
        }
    }

    #[test]
    fn the_log_keeps_no_part_of_an_answer() {
        let fields = json!([{"name": "email", "label": "Email", "secret": false}, {"name": "pass", "label": "Password"}]);
        for (more, content) in
            [(json!({"fields": fields}), json!({"email": "ann@example.com", "pass": "hunter2"})), (json!({}), json!({"value": "hunter2"})), (json!({}), json!({"reference": "op://vault/item/field"}))]
        {
            let schema = input(more).unwrap().schema(true);
            let kept = ade_core::event::without_secrets(&schema, json!({"action": "accept", "content": content}));
            assert!(kept["content"].as_object().unwrap().values().all(|value| value == ade_core::event::SECRET), "{kept}");
        }
    }

    #[test]
    fn values_are_saved_by_field_and_a_failure_takes_all_of_them_back() {
        let root = tempfile::tempdir().unwrap();
        let input = input(json!({"fields": [{"name": "user", "label": "User"}, {"name": "pass", "label": "Password"}, {"name": "code", "label": "Code", "optional": true}]})).unwrap();
        let answer = |content: Value| json!({"action": "accept", "content": content});
        let keep = |value: &str| {
            if value == "bad" {
                return Err("Could not save.".to_string());
            }
            let file = root.path().join(value);
            std::fs::write(&file, value).unwrap();
            Ok(file.to_string_lossy().into_owned())
        };
        let none = |_: &str| -> Result<String, String> { panic!("fields take no reference") };
        assert!(input.save(&json!({"action": "decline"}), keep, none).unwrap().is_none());
        assert_eq!(input.save(&answer(json!({"user": "ann"})), keep, none).unwrap_err(), "Enter Password.");
        assert!(input.save(&answer(json!({"user": "ann", "pass": "bad"})), keep, none).is_err());
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
        let files = input.save(&answer(json!({"user": "ann", "pass": "hunter2", "code": ""})), keep, none).unwrap().unwrap();
        let result = input.result(files);
        assert_eq!((result["files"].as_object().unwrap().len(), result.to_string().contains("\"code\"")), (2, false));
    }

    #[test]
    fn a_single_value_can_come_from_1password() {
        let input = input(json!({})).unwrap();
        let answer = json!({"action": "accept", "content": {"reference": "op://v/i/f"}});
        let files = input.save(&answer, |value| Ok(format!("/files/{value}")), |reference| Ok(format!("of-{}", &reference[5..6]))).unwrap().unwrap();
        assert_eq!(input.result(files)["file"], "/files/of-v");
        assert!(input.save(&json!({"action": "accept", "content": {}}), |_| Ok(String::new()), |_| Ok(String::new())).is_err());
    }
}
