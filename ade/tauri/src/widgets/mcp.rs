//! The Home Screen widget tools of Agent's MCP server (`external_mcp`): their titles, descriptions and argument
//! schemas. An app outside Agent sets widgets of its own whose buttons open https pages: it has no session a prompt
//! could go to and no scheduled task to run. Client access checks every argument again (`methods::call`), so a
//! schema here only tells a model what to send.

use serde_json::{Value, json};

pub(crate) const SET_TITLE: &str = "Set a Home Screen widget";
pub(crate) const SET_DESCRIPTION: &str = "Create or update a widget the user can place on Agent's Home Screen on a paired phone or tablet. Without `id`, creates one; with `id`, replaces the title and elements of a widget you set. Gather the data first: text, gauges and lists are fixed until you set them again. Buttons open an https page. A `toggleable` list and a `counter` change on the device and sync back, so call agent_widget_list before rewriting one.";
pub(crate) const LIST_TITLE: &str = "List Home Screen widgets";
pub(crate) const LIST_DESCRIPTION: &str = "List the Home Screen widgets of this computer you may see, with their ids and content.";
pub(crate) const DELETE_TITLE: &str = "Delete a Home Screen widget";
pub(crate) const DELETE_DESCRIPTION: &str = "Delete a Home Screen widget you set, only when the user asks.";

const TONES: [&str; 6] = ["primary", "secondary", "accent", "success", "warning", "danger"];

/// An object with these properties and no other key.
fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "additionalProperties": false, "properties": properties, "required": required})
}

fn text(max: usize) -> Value {
    json!({"type": "string", "minLength": 1, "maxLength": max})
}

fn kind(name: &str) -> Value {
    json!({"type": "string", "enum": [name]})
}

fn tone() -> Value {
    json!({"type": "string", "enum": TONES})
}

fn text_element() -> Value {
    let style = json!({"type": "string", "enum": ["title", "body", "caption", "metric"], "description": "`metric` is a large number or short value. Default `body`."});
    object(json!({"type": kind("text"), "text": text(200), "style": style, "tone": tone()}), &["type", "text"])
}

fn gauge() -> Value {
    let value = json!({"type": "number", "minimum": 0, "maximum": 1, "description": "Fill from 0 to 1."});
    let value_text = json!({"type": "string", "minLength": 1, "maxLength": 200, "description": "Shown instead of a percent."});
    object(json!({"type": kind("gauge"), "label": text(200), "value": value, "valueText": value_text, "tone": tone()}), &["type", "label", "value"])
}

fn button() -> Value {
    let url = json!({"type": "string", "maxLength": 2000, "description": "https:// only."});
    let action = object(json!({"type": kind("url"), "url": url}), &["type", "url"]);
    object(json!({"type": kind("button"), "label": text(40), "action": action, "tone": tone()}), &["type", "label", "action"])
}

fn list() -> Value {
    let done = json!({"type": "boolean", "description": "Draws a checkbox."});
    let item = object(json!({"text": text(200), "detail": text(200), "done": done}), &["text"]);
    let toggleable = json!({"type": "boolean", "description": "Tapping an item on the device checks it off; the change syncs back."});
    object(json!({"type": kind("list"), "items": {"type": "array", "maxItems": 8, "items": item}, "toggleable": toggleable}), &["type", "items"])
}

fn row() -> Value {
    let items = json!({"type": "array", "minItems": 1, "maxItems": 4, "description": "Side by side, equal widths.", "items": {"anyOf": [text_element(), gauge(), button()]}});
    object(json!({"type": kind("row"), "items": items}), &["type", "items"])
}

fn counter() -> Value {
    let step = json!({"type": "integer", "minimum": 1, "description": "How much a tap adds or takes. Default 1."});
    let counter = json!({"type": kind("counter"), "label": text(200), "value": {"type": "integer"}, "step": step, "tone": tone()});
    object(counter, &["type", "label", "value"])
}

pub(crate) fn set_schema() -> Value {
    let id = json!({"type": "string", "minLength": 1, "description": "Update this widget, one you set, by its id from agent_widget_list."});
    let elements = json!({
        "type": "array",
        "minItems": 1,
        "maxItems": 12,
        "description": "Top to bottom.",
        "items": {"anyOf": [text_element(), gauge(), list(), row(), button(), counter()]},
    });
    object(json!({"id": id, "title": text(60), "elements": elements}), &["title", "elements"])
}

pub(crate) fn list_schema() -> Value {
    object(json!({}), &[])
}

pub(crate) fn delete_schema() -> Value {
    object(json!({"id": {"type": "string", "minLength": 1, "description": "The widget's id, from agent_widget_list."}}), &["id"])
}

#[cfg(test)]
mod tests {
    use super::super::store;
    use super::*;

    fn schemas() -> [(&'static str, Value); 3] {
        [("set", set_schema()), ("list", list_schema()), ("delete", delete_schema())]
    }

    /// Every object schema inside `schema`, with where it is.
    fn objects<'a>(schema: &'a Value, at: String, out: &mut Vec<(String, &'a Value)>) {
        match schema {
            Value::Object(fields) => {
                if fields.get("type") == Some(&json!("object")) {
                    out.push((at.clone(), schema));
                }
                for (key, value) in fields {
                    objects(value, format!("{at}.{key}"), out);
                }
            }
            Value::Array(values) => values.iter().enumerate().for_each(|(index, value)| objects(value, format!("{at}[{index}]"), out)),
            _ => {}
        }
    }

    #[test]
    fn every_schema_is_closed_and_names_what_it_requires() {
        for (name, schema) in schemas() {
            let mut found = Vec::new();
            objects(&schema, name.into(), &mut found);
            assert!(!found.is_empty());
            for (at, object) in found {
                assert_eq!(object["additionalProperties"], false, "{at} is open");
                let properties = object["properties"].as_object().unwrap_or_else(|| panic!("{at} has no properties"));
                for key in object["required"].as_array().unwrap() {
                    assert!(properties.contains_key(key.as_str().unwrap()), "{at} requires {key}, which it does not describe");
                }
            }
        }
        assert_eq!(list_schema(), json!({"type": "object", "additionalProperties": false, "properties": {}, "required": []}));
        assert_eq!(delete_schema()["required"], json!(["id"]));
        assert_eq!(set_schema()["required"], json!(["title", "elements"]));
    }

    #[test]
    fn an_app_is_offered_only_buttons_that_open_a_page() {
        let schema = set_schema().to_string();
        assert!(!schema.contains("prompt") && !schema.contains("runTask") && !schema.contains("scheduledTaskId"), "{schema}");
        let set = set_schema();
        let mut found = Vec::new();
        objects(&set, "set".into(), &mut found);
        let actions: Vec<_> = found.iter().filter(|(at, _)| at.ends_with(".action")).collect();
        assert_eq!(actions.len(), 2, "a button stands alone or in a row");
        for (_, action) in actions {
            assert_eq!(action["properties"]["type"]["enum"], json!(["url"]));
        }
    }

    #[test]
    fn nothing_offered_to_an_app_speaks_of_a_session_of_its_own() {
        let words = [SET_TITLE, SET_DESCRIPTION, LIST_TITLE, LIST_DESCRIPTION, DELETE_TITLE, DELETE_DESCRIPTION].join(" ");
        let schemas = schemas().map(|(_, schema)| schema.to_string()).join(" ");
        for said in [words, schemas] {
            let said = said.to_lowercase();
            for word in ["session", "thread", "t3", "prompt", "scheduled"] {
                assert!(!said.contains(word), "`{word}` in {said}");
            }
        }
    }

    #[test]
    fn the_set_tool_fits_one_tool_search_answer() {
        // external_mcp's `tool_search` answers within 8000 bytes, each tool found with its schema; one past that is
        // never found.
        let found = json!({"tools": [{"name": "agent_widget_set", "description": SET_DESCRIPTION, "inputSchema": set_schema()}]});
        assert!(found.to_string().len() < 6000, "{} bytes", found.to_string().len());
    }

    #[test]
    fn the_schemas_limits_are_the_ones_client_access_checks() {
        let schema = set_schema();
        let elements = &schema["properties"]["elements"];
        let title = schema["properties"]["title"]["maxLength"].as_u64().unwrap() as usize;
        let most = elements["maxItems"].as_u64().unwrap() as usize;
        let element = json!({"type": "text", "text": "x"});
        let widget = |title: usize, elements: usize| json!({"title": "t".repeat(title), "elements": vec![element.clone(); elements]});
        assert!(store::content(&widget(title, most), true).is_ok());
        assert!(store::content(&widget(title + 1, most), true).is_err());
        assert!(store::content(&widget(title, most + 1), true).is_err());
        assert!(store::content(&widget(title, 0), true).is_err());

        // Every kind of element the schema describes, at its limits, is one an app may set.
        let label = |max: usize| "l".repeat(max);
        let link = json!({"type": "url", "url": format!("https://{}", "e".repeat(2000 - 8))});
        let full = json!({"title": "Build", "elements": [
            {"type": "text", "text": label(200), "style": "metric", "tone": "danger"},
            {"type": "gauge", "label": label(200), "value": 1, "valueText": label(200), "tone": "success"},
            {"type": "list", "items": vec![json!({"text": label(200), "detail": label(200), "done": true}); 8], "toggleable": true},
            {"type": "row", "items": [
                {"type": "text", "text": "a"},
                {"type": "gauge", "label": "b", "value": 0},
                {"type": "button", "label": label(40), "action": link},
                {"type": "button", "label": "d", "action": {"type": "url", "url": "https://example.com"}},
            ]},
            {"type": "button", "label": label(40), "action": {"type": "url", "url": "https://example.com/a"}},
            {"type": "counter", "label": label(200), "value": -3, "step": 2, "tone": "accent"},
        ]});
        assert!(store::content(&full, true).is_ok(), "{:?}", store::content(&full, true));
        let kinds: Vec<_> = elements["items"]["anyOf"].as_array().unwrap().iter().map(|element| element["properties"]["type"]["enum"][0].clone()).collect();
        assert_eq!(kinds, full["elements"].as_array().unwrap().iter().map(|element| element["type"].clone()).collect::<Vec<_>>());
        let row = &elements["items"]["anyOf"][3]["properties"]["items"];
        assert_eq!((row["minItems"].as_u64(), row["maxItems"].as_u64()), (Some(1), Some(4)));
        assert_eq!(elements["items"]["anyOf"][2]["properties"]["items"]["maxItems"], 8);
    }
}
