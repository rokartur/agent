//! An agent's question (`elicitation/create` in form mode) as the questions the composer asks one at a time, and the
//! answers as the content the agent reads. The schemas are the ones `agent acp` and `agent serve` send for AskUserQuestion
//! and a plan decision (cli/src/acp.rs), the ones ade-core folds Codex's questions into (ade/core/src/agents/codex.rs), and
//! MCP's and ACP's flat forms. The mapping follows T3 Code's packages/provider-acp/src/server/elicitationForm.ts. Copyright
//! (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::sync::LazyLock;

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use onig::Regex;
use serde_json::{Map, Value, json};

use super::tokens::regex;

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub value: String,
    pub label: String,
    pub description: String,
    pub preview: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Choice,
    Multi,
    Boolean,
    Text,
    Number,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Email,
    Uri,
    Date,
    DateTime,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    /// The schema property the answer goes to.
    pub id: String,
    pub kind: Kind,
    pub header: String,
    /// Markdown.
    pub text: String,
    pub choices: Vec<Choice>,
    /// The property typed text goes to: the field itself, a choice's `<id>_typed` companion, or None when only the offered
    /// choices answer.
    pub typed: Option<String>,
    /// Typed text is masked, kept out of the shared drafts and stored by ade-core as a placeholder.
    pub secret: bool,
    pub required: bool,
    pub format: Option<Format>,
    integer: bool,
    /// The least and most characters, the least and most of a number, the least and most options.
    length: (Option<usize>, Option<usize>),
    range: (Option<f64>, Option<f64>),
    items: (Option<usize>, Option<usize>),
    /// The schema's default for plain text and numbers. A default never picks a choice, fills a secret or a date.
    initial: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub questions: Vec<Question>,
    /// The agent's message, when not every question shows it as its own text.
    pub context: String,
    /// The fields the form cannot show, each as `name (type)`: such a form is declined, never answered.
    pub unsupported: Vec<String>,
}

/// One question's answer while the user works on it. `aside` is typed text a pick replaced, until it is restored. No
/// `Debug`: it may be a secret.
#[derive(Clone, Default, PartialEq)]
pub struct Draft {
    pub picked: Vec<String>,
    pub text: String,
    pub aside: String,
}

/// The optional text field a choice `<id>` takes an answer of the user's own in: `agent`'s and ade-core's `_typed`, and the
/// two names T3 Code folds.
const COMPANIONS: [&str; 3] = ["_typed", "__other", "_other"];

/// How a schema property is asked; None for one the form cannot show.
fn kind_of(property: &Value) -> Option<Kind> {
    let offers = ["oneOf", "anyOf", "enum"].iter().map(|name| &property[name]).find(|offers| !offers.is_null());
    match property["type"].as_str() {
        Some("string") => Some(if offers.is_some() { Kind::Choice } else { Kind::Text }),
        None if property["type"].is_null() && offers.is_some() => Some(Kind::Choice),
        Some("array") => Some(Kind::Multi),
        Some("boolean") => Some(Kind::Boolean),
        Some("number" | "integer") => Some(Kind::Number),
        _ => None,
    }
}

fn trimmed(value: &Value) -> &str {
    value.as_str().unwrap_or_default().trim()
}

/// A field's options; None when it should have some and any of them cannot be offered.
fn choices_of(kind: Kind, property: &Value) -> Option<Vec<Choice>> {
    let choice = |value: &str, label: &str| Choice { value: value.into(), label: label.into(), description: String::new(), preview: String::new() };
    match kind {
        Kind::Boolean => return Some(vec![choice("true", "Yes"), choice("false", "No")]),
        Kind::Text | Kind::Number => return Some(Vec::new()),
        Kind::Choice | Kind::Multi => {}
    }
    // A list's options are its items': plain values in `enum`, titled ones in `anyOf`.
    let source = if kind == Kind::Multi { &property["items"] } else { property };
    let titled = ["oneOf", "anyOf"].iter().map(|name| &source[name]).find(|titled| !titled.is_null()).and_then(Value::as_array);
    let entries: Vec<Value> = match titled {
        Some(titled) => titled.clone(),
        None => source["enum"].as_array()?.iter().enumerate().map(|(at, value)| json!({ "const": value, "title": source["enumNames"][at] })).collect(),
    };
    let choices: Option<Vec<Choice>> = entries
        .iter()
        .map(|entry| {
            let value = entry["const"].as_str()?;
            let label = [trimmed(&entry["title"]), value.trim()].into_iter().find(|label| !label.is_empty()).map_or_else(|| format!("{value:?}"), String::from);
            let description = Some(trimmed(&entry["description"])).filter(|description| *description != label).unwrap_or_default().into();
            Some(Choice { value: value.into(), label, description, preview: trimmed(&entry["x-agent-preview"]).into() })
        })
        .collect();
    choices.filter(|choices| !choices.is_empty())
}

/// `writeOnly` is how ade-core marks Codex's secret questions, and the field its log redacts.
fn is_secret(property: &Value) -> bool {
    property["writeOnly"] == true || property["format"] == "password"
}

pub fn ask(message: &str, schema: &Value) -> Asked {
    let none = Map::new();
    let properties = schema["properties"].as_object().unwrap_or(&none);
    let required = |name: &str| schema["required"].as_array().is_some_and(|names| names.iter().any(|other| other == name));
    let plain = |name: &String| properties.get(name).is_some_and(|property| kind_of(property) == Some(Kind::Text)) && !required(name);
    // A choice's companion is part of its question, wherever the schema lists it.
    let companion = |id: &str| COMPANIONS.iter().map(|suffix| format!("{id}{suffix}")).find(plain);
    let folded: Vec<String> = properties.iter().filter(|(_, property)| matches!(kind_of(property), Some(Kind::Choice | Kind::Multi))).filter_map(|(id, _)| companion(id)).collect();

    let (mut questions, mut unsupported) = (Vec::<Question>::new(), Vec::new());
    for (id, property) in properties.iter().filter(|(id, _)| !folded.contains(id)) {
        let Some((kind, choices)) = kind_of(property).and_then(|kind| Some((kind, choices_of(kind, property)?))) else {
            unsupported.push(format!("{id} ({})", property["type"].as_str().unwrap_or("unknown")));
            continue;
        };
        let typed = match kind {
            Kind::Text | Kind::Number => Some(id.clone()),
            Kind::Choice | Kind::Multi => companion(id),
            Kind::Boolean => None,
        };
        let secret = is_secret(property) || typed.as_ref().is_some_and(|typed| is_secret(&properties[typed]));
        let format = match property["format"].as_str() {
            Some("email") => Some(Format::Email),
            Some("uri") => Some(Format::Uri),
            Some("date") => Some(Format::Date),
            Some("date-time") => Some(Format::DateTime),
            _ => None,
        };
        let initial = match &property["default"] {
            // A date's default would be sent unseen where the field cannot show it.
            _ if secret || !matches!(kind, Kind::Text | Kind::Number) || matches!(format, Some(Format::Date | Format::DateTime)) => String::new(),
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            _ => String::new(),
        };
        let or = |text: &str, other: String| if text.is_empty() { other } else { text.into() };
        let count = |name: &str| property[name].as_f64().filter(|count| *count >= 0. && count.fract() == 0.).map(|count| count as usize);
        questions.push(Question {
            id: id.clone(),
            kind,
            header: or(trimmed(&property["title"]), format!("Question {}", questions.len() + 1)),
            text: or(trimmed(&property["description"]), message.into()),
            choices,
            typed,
            secret,
            required: required(id),
            format,
            integer: property["type"] == "integer",
            length: (count("minLength"), count("maxLength")),
            range: (property["minimum"].as_f64(), property["maximum"].as_f64()),
            items: (count("minItems"), count("maxItems")),
            initial,
        });
    }
    let shown = questions.iter().all(|question| question.text == message);
    let repeated = message.trim() == questions.iter().map(|question| question.text.as_str()).collect::<Vec<_>>().join("\n");
    let context = if !questions.is_empty() && (shown || repeated) { String::new() } else { message.into() };
    Asked { questions, context, unsupported }
}

static EMAIL: LazyLock<Regex> = LazyLock::new(|| regex(r"\A[^\s@]+@[^\s@]+\.[^\s@]+\z"));
static URI: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\A(?:(?:https?|wss?|ftp):/*[^\s/?#]+\S*|(?!(?:https?|wss?|ftp):)[a-z][a-z0-9+.\-]*:.*)\z"));
static DATE_TIME: LazyLock<Regex> = LazyLock::new(|| regex(r"\A[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}"));
static NUMBER: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\A[+\-]?(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:e[+\-]?[0-9]+)?\z"));
/// Past 2^53 a JSON number no longer holds the integer that was typed.
const SAFE_INTEGER: f64 = 9007199254740991.;

fn at_least(count: usize) -> String {
    format!("Choose at least {count} option{}.", if count == 1 { "" } else { "s" })
}

fn parse_number(typed: &str) -> Option<f64> {
    NUMBER.find(typed)?;
    typed.parse().ok().filter(|number: &f64| number.is_finite())
}

/// The local time that was typed as the instant the schema's format asks for.
fn instant(typed: &str) -> Option<String> {
    DATE_TIME.find(typed)?;
    let zoned = typed.parse::<DateTime>().ok()?.to_zoned(TimeZone::system()).ok()?;
    Some(format!("{:.3}", zoned.timestamp()))
}

impl Question {
    pub fn draft(&self) -> Draft {
        Draft { text: self.initial.clone(), ..Draft::default() }
    }

    /// `draft` after a press on the option `value`: a multi-select toggles it, a single choice takes it in place of typed
    /// text, which is set aside. A value the question does not offer changes nothing.
    pub fn pick(&self, draft: &mut Draft, value: &str) {
        if !self.choices.iter().any(|choice| choice.value == value) {
            return;
        }
        if self.kind != Kind::Multi {
            draft.picked = vec![value.into()];
            let text = std::mem::take(&mut draft.text);
            if !text.trim().is_empty() {
                draft.aside = text;
            }
        } else if let Some(at) = draft.picked.iter().position(|other| other == value) {
            draft.picked.remove(at);
        } else {
            draft.picked.push(value.into());
        }
    }

    /// `draft` with `text` typed. Text of the user's own replaces a single choice's pick, as the CLI reads it.
    pub fn write(&self, draft: &mut Draft, text: String) {
        if self.typed.is_none() {
            return;
        }
        if self.kind == Kind::Choice && !text.trim().is_empty() {
            *draft = Draft { text, ..Draft::default() };
        } else {
            draft.text = text;
        }
    }

    /// The typed answer as it is sent: a secret exactly as typed, anything else without the spaces around it.
    fn typed_value<'a>(&self, draft: &'a Draft) -> &'a str {
        match self.typed {
            None => "",
            Some(_) if self.secret => &draft.text,
            Some(_) => draft.text.trim(),
        }
    }

    pub fn answered(&self, draft: &Draft) -> bool {
        !draft.picked.is_empty() || !self.typed_value(draft).is_empty()
    }

    /// A required question still has no answer: the form does not move past it.
    pub fn missing(&self, draft: &Draft) -> bool {
        // A required list without a minimum is answered by picking nothing.
        let open = self.kind == Kind::Multi && self.items.0.unwrap_or(0) == 0;
        !open && self.required && !self.answered(draft)
    }

    /// What stops `draft` from being sent, as a sentence for the user. It never quotes the answer.
    pub fn problem(&self, draft: &Draft) -> Option<String> {
        if self.missing(draft) {
            return Some(match self.kind {
                Kind::Multi => at_least(self.items.0.unwrap_or(1)),
                Kind::Text | Kind::Number => "Answer this question to continue.".into(),
                Kind::Choice | Kind::Boolean => "Choose an option to continue.".into(),
            });
        }
        if !self.answered(draft) {
            return None;
        }
        if self.kind == Kind::Multi {
            let picked = draft.picked.len();
            // The CLI's multi-select also takes typed text alone.
            return match self.items {
                (Some(min), _) if picked < min && (picked > 0 || self.required) => Some(at_least(min)),
                (_, Some(max)) if picked > max => Some(format!("Choose at most {max} option{}.", if max == 1 { "" } else { "s" })),
                _ => None,
            };
        }
        let value = self.typed_value(draft);
        match self.kind {
            _ if value.is_empty() || self.typed.as_ref() != Some(&self.id) => None,
            Kind::Number => self.number_problem(value),
            _ => self.text_problem(value),
        }
    }

    fn text_problem(&self, value: &str) -> Option<String> {
        let length = value.chars().count();
        let characters = |count: usize| format!("{count} character{}", if count == 1 { "" } else { "s" });
        match self.length {
            (Some(min), _) if length < min => return Some(format!("Use at least {}.", characters(min))),
            (_, Some(max)) if length > max => return Some(format!("Use at most {}.", characters(max))),
            _ => {}
        }
        let (valid, problem) = match self.format? {
            Format::Email => (EMAIL.find(value).is_some(), "Enter an email address, such as name@example.com."),
            Format::Uri => (URI.find(value).is_some(), "Enter a full URL, such as https://example.com."),
            Format::Date => (value.len() == 10 && value.parse::<Date>().is_ok(), "Enter a date as YYYY-MM-DD."),
            Format::DateTime => (instant(value).is_some(), "Enter a date and time."),
        };
        (!valid).then(|| problem.into())
    }

    fn number_problem(&self, value: &str) -> Option<String> {
        let Some(number) = parse_number(value) else { return Some("Enter a number.".into()) };
        match self.range {
            _ if self.integer && (number.fract() != 0. || number.abs() > SAFE_INTEGER) => Some("Enter a whole number.".into()),
            (Some(min), _) if number < min => Some(format!("Enter {min} or more.")),
            (_, Some(max)) if number > max => Some(format!("Enter {max} or less.")),
            _ => None,
        }
    }

    /// The answer in the words the review shows; empty for a question left empty. A secret is only shown to be there.
    pub fn summary(&self, draft: &Draft) -> String {
        let typed = self.typed_value(draft);
        let typed = if self.secret && !typed.is_empty() { "Hidden" } else { typed };
        let picked = self.choices.iter().filter(|choice| draft.picked.contains(&choice.value)).map(|choice| choice.label.as_str());
        picked.chain((!typed.is_empty()).then_some(typed)).collect::<Vec<_>>().join(", ")
    }

    /// What the question puts into the content of an accepted form. A question left empty has no entry.
    fn entries(&self, draft: &Draft, content: &mut Map<String, Value>) {
        let typed = self.typed_value(draft);
        let picked: Vec<&str> = self.choices.iter().map(|choice| choice.value.as_str()).filter(|value| draft.picked.iter().any(|picked| picked == value)).collect();
        let own = self.typed.as_ref().filter(|_| !typed.is_empty());
        let mut add = |id: &str, value: Value| drop(content.insert(id.into(), value));
        match (self.kind, own) {
            (Kind::Boolean, _) => {
                if let Some(picked) = picked.first() {
                    add(&self.id, json!(*picked == "true"));
                }
            }
            (Kind::Choice, Some(own)) => add(own, json!(typed)),
            (Kind::Choice, None) => {
                if let Some(picked) = picked.first() {
                    add(&self.id, json!(picked));
                }
            }
            (Kind::Multi, own) => {
                if !picked.is_empty() || self.required {
                    add(&self.id, json!(picked));
                }
                if let Some(own) = own {
                    add(own, json!(typed));
                }
            }
            (Kind::Number, Some(_)) => {
                let Some(number) = parse_number(typed) else { return };
                let whole = number.fract() == 0. && number.abs() <= SAFE_INTEGER;
                add(&self.id, if whole { json!(number as i64) } else { json!(number) });
            }
            (Kind::Text, Some(_)) => {
                let sent = if self.format == Some(Format::DateTime) { instant(typed) } else { None };
                add(&self.id, json!(sent.as_deref().unwrap_or(typed)));
            }
            (Kind::Number | Kind::Text, None) => {}
        }
    }
}

impl Draft {
    /// The text a pick set aside back as the answer.
    pub fn restore(&mut self) {
        *self = Draft { text: std::mem::take(&mut self.aside), ..Draft::default() };
    }
}

/// The answers as an accepted form; `drafts` are in the order of the questions.
pub fn reply(questions: &[Question], drafts: &[Draft]) -> Value {
    let mut content = Map::new();
    questions.iter().zip(drafts).for_each(|(question, draft)| question.entries(draft, &mut content));
    json!({ "action": "accept", "content": content })
}

/// The user refused to answer.
pub fn decline() -> Value {
    json!({ "action": "decline" })
}

/// The user closed the question without a decision.
pub fn cancel() -> Value {
    json!({ "action": "cancel" })
}

pub const UNCONFIRMED_FILES: &str = "The agent did not confirm your answer. Check the connection and the attached files.";
/// Only these complete local messages are safe to show when an answer contains a secret: a provider can echo private input
/// even in an error. A lost acknowledgement also means the agent may already have the answer.
const UNCONFIRMED: [&str; 3] = [
    "The connection was lost before the agent confirmed your answer. Check whether the question is still open before trying again.",
    "Agent did not confirm the answer in time. Check whether the question is still open before trying again.",
    UNCONFIRMED_FILES,
];

pub fn answer_failure(failed: &str, reason: &str, secret: bool) -> String {
    if UNCONFIRMED.contains(&reason) {
        return format!("{reason} Your answers are kept.");
    }
    let why = if secret { "" } else { reason.trim_end_matches(|end: char| end == '.' || end.is_whitespace()) };
    format!("{failed}{} Your answers are kept. Try again.", if why.is_empty() { String::new() } else { format!(" {why}.") })
}

#[derive(Clone, Debug, PartialEq)]
pub struct SecretField {
    pub name: String,
    pub label: String,
    pub placeholder: String,
    pub secret: bool,
    pub optional: bool,
}

/// The card Agent's `request_secret` tool asks for, read from the question it comes as.
#[derive(Clone, Debug, PartialEq)]
pub struct SecretRequest {
    pub label: String,
    pub url: String,
    pub fields: Vec<SecretField>,
    /// One value, labelled by the card's title.
    pub single: bool,
    /// The value may be given as a 1Password reference.
    pub references: bool,
}

/// The card of a question; None for any other question.
pub fn secret_request(schema: &Value) -> Option<SecretRequest> {
    let asked = &schema["x-ade-secret"];
    let fields = asked["fields"].as_array().filter(|fields| !fields.is_empty())?;
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let url = text(&asked["url"]);
    let web = ["http://", "https://"].iter().any(|scheme| url.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme)));
    let field = |field: &Value| SecretField {
        name: text(&field["name"]),
        label: text(&field["label"]),
        placeholder: text(&field["placeholder"]),
        secret: field["secret"] != false,
        optional: field["optional"] == true,
    };
    Some(SecretRequest {
        label: text(&asked["label"]),
        url: if web { url } else { String::new() },
        fields: fields.iter().map(field).collect(),
        single: asked["single"] == true,
        references: asked["references"] == true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn option(label: &str, description: &str) -> Value {
        json!({ "const": label, "title": label, "description": description })
    }

    enum Do<'a> {
        Pick(&'a [&'a str]),
        Type(&'a str),
    }
    use Do::*;

    /// The drafts of `questions` after the steps ran on the question each one names.
    fn fill(questions: &[Question], steps: &[(&str, Do)]) -> Vec<Draft> {
        let mut drafts: Vec<Draft> = questions.iter().map(Question::draft).collect();
        for (id, step) in steps {
            let at = questions.iter().position(|question| question.id == *id).unwrap();
            match step {
                Pick(values) => values.iter().for_each(|value| questions[at].pick(&mut drafts[at], value)),
                Type(text) => questions[at].write(&mut drafts[at], text.to_string()),
            }
        }
        drafts
    }

    #[test]
    fn codexs_questions_keep_their_order_and_their_secrets() {
        let schema = json!({ "properties": {
            "color_typed": { "type": "string" },
            "color": { "type": "string", "title": "Color", "description": "Which color?", "oneOf": [option("red", "warm")] },
            "token": { "type": "string", "writeOnly": true, "title": "Token", "description": "Paste the token.", "minLength": 40 },
            "pin": { "type": "string", "writeOnly": true, "title": "PIN", "description": "PIN?", "oneOf": [option("skip", "")] },
            "pin_typed": { "type": "string", "writeOnly": true },
        } });
        let Asked { questions, context, .. } = ask("Codex asks 3 questions.", &schema);
        let shown: Vec<_> = questions.iter().map(|question| (question.id.as_str(), question.typed.as_deref().unwrap(), question.secret)).collect();
        assert_eq!(shown, [("color", "color_typed", false), ("token", "token", true), ("pin", "pin_typed", true)]);
        assert_eq!(context, "Codex asks 3 questions.");
        let drafts = fill(&questions, &[("token", Type(" s3cret value ")), ("pin", Type("0042"))]);
        assert_eq!(reply(&questions, &drafts)["content"], json!({ "token": " s3cret value ", "pin_typed": "0042" }));
        assert_eq!(questions[1].summary(&drafts[1]), "Hidden");
        assert_eq!(questions[1].problem(&drafts[1]).unwrap(), "Use at least 40 characters.");
    }

    fn form() -> Asked {
        let schema = json!({ "properties": {
            "email": { "type": "string", "title": "Email", "format": "email" },
            "site": { "type": "string", "title": "Site", "format": "uri" },
            "day": { "type": "string", "title": "Day", "format": "date", "default": "tomorrow" },
            "at": { "type": "string", "title": "At", "format": "date-time" },
            "name": { "type": "string", "title": "Name", "minLength": 2, "maxLength": 5, "default": "Ada" },
            "seats": { "type": "integer", "title": "Seats", "minimum": 1, "maximum": 10 },
            "ratio": { "type": "number", "title": "Ratio", "description": "Between 0 and 1.", "minimum": 0, "maximum": 1 },
            "share": { "type": "boolean", "title": "Share", "description": "Share crash reports?", "default": true },
            "tier": { "type": "string", "title": "Tier", "enum": ["free", "pro"], "enumNames": ["Free", "Pro"], "default": "pro" },
            "tags": { "type": "array", "title": "Tags", "minItems": 1, "maxItems": 2, "default": ["a"], "items": { "anyOf": [{ "const": "a", "title": "Alpha" }, { "const": "b", "title": "Beta" }, { "const": "c", "title": "Gamma" }] } },
            "langs": { "type": "array", "title": "Langs", "items": { "type": "string", "enum": ["rust", "ts"] } },
            "key": { "type": "string", "title": "API key", "format": "password", "default": "never shown" },
        }, "required": ["email", "seats", "share", "tags"] });
        ask("Set up the workspace.", &schema)
    }

    #[test]
    fn each_answer_goes_in_the_type_its_field_declares() {
        let questions = form().questions;
        let steps = [
            ("email", Type("ada@example.com")),
            ("day", Type("2026-01-31")),
            ("at", Type("2026-01-31T14:30")),
            ("name", Type("")),
            ("seats", Type(" 7 ")),
            ("ratio", Type("0.25")),
            ("share", Pick(&["false"])),
            ("tier", Pick(&["pro"])),
            ("tags", Pick(&["c", "a"])),
            ("key", Type("hunter2")),
        ];
        let mut sent = reply(&questions, &fill(&questions, &steps));
        let at = sent["content"].as_object_mut().unwrap().remove("at").unwrap();
        assert_eq!(sent["content"], json!({ "email": "ada@example.com", "day": "2026-01-31", "seats": 7, "ratio": 0.25, "share": false, "tier": "pro", "tags": ["a", "c"], "key": "hunter2" }));
        // The local time the field shows, as the RFC 3339 instant the schema's format asks for.
        assert!(at.as_str().unwrap().ends_with(":00.000Z"), "{at}");
    }

    #[test]
    fn only_agents_own_question_is_a_secret_card() {
        let card = |url: &str| json!({ "x-ade-secret": { "label": "Token", "url": url, "fields": [{ "name": "value", "label": "Token" }], "single": true } });
        let read = secret_request(&card("https://example.com")).unwrap();
        assert_eq!((read.url.as_str(), read.single, read.references), ("https://example.com", true, false));
        assert_eq!(read.fields, [SecretField { name: "value".into(), label: "Token".into(), placeholder: String::new(), secret: true, optional: false }]);
        assert_eq!(secret_request(&card("javascript:alert(1)")).unwrap().url, "");
        for schema in [Value::Null, json!({}), json!({ "x-ade-secret": { "fields": [] } })] {
            assert_eq!(secret_request(&schema), None);
        }
    }
}
