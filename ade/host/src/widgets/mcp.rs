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
