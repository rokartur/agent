//! The tools of an agent's browser: what each is called, takes and says, and what is wrong with a call before it
//! reaches a tab.
//! The names, the inputs, the texts and the limits are T3 Code's, apps/server/src/mcp/toolkits/preview/tools.ts,
//! previewControls/tools.ts and packages/contracts/src/previewAutomation.ts at 3f4e5a218213c8885d9fe10f2c4478829385e5fc;
//! its `t3_preview_list` and `t3_preview_close` carry Agent's name here.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in web/public/licenses/t3-code-MIT.txt.

use crate::shell::Url;
use serde_json::{Map, Value, json};

pub const LIST: &str = "agent_preview_list";
pub const CLOSE: &str = "agent_preview_close";

/// How long a tool waits when the call does not say, and at most.
pub const TIMEOUT_MS: u64 = 15_000;
const MAX_TIMEOUT_MS: u64 = 60_000;
pub const MAX_EXPRESSION: usize = 64_000;
pub const MAX_RECORDING: u64 = 50 << 20;

const URLS: &str = "Absolute http(s) URL, or a bare host (https; http for loopback).";

/// The device presets of `browser-viewport.ts`, upright or not as Chrome DevTools has them.
const PRESETS: [(&str, u32, u32); 17] = [
    ("iphone-se", 375, 667),
    ("iphone-xr", 414, 896),
    ("iphone-12-pro", 390, 844),
    ("iphone-14-pro-max", 430, 932),
    ("pixel-7", 412, 915),
    ("samsung-galaxy-s8-plus", 360, 740),
    ("samsung-galaxy-s20-ultra", 412, 915),
    ("ipad-mini", 768, 1024),
    ("ipad-air", 820, 1180),
    ("ipad-pro", 1024, 1366),
    ("surface-pro-7", 912, 1368),
    ("surface-duo", 540, 720),
    ("galaxy-z-fold-5", 344, 882),
    ("asus-zenbook-fold", 853, 1280),
    ("samsung-galaxy-a51-71", 412, 914),
    ("nest-hub", 1024, 600),
    ("nest-hub-max", 1280, 800),
];

fn schema(fields: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": fields, "required": required, "additionalProperties": false })
}

/// `fields` beside the tab every tool but two may name.
fn of_tab(fields: Value, required: &[&str]) -> Value {
    let mut all = Map::from_iter([("tabId".to_string(), json!({ "type": "string" }))]);
    if let Value::Object(fields) = fields {
        all.extend(fields);
    }
    schema(Value::Object(all), required)
}

/// What a tool does to the world, as MCP's hints say it.
enum Kind {
    Reads,
    /// Changes a tab, and nothing outside it by itself.
    Changes,
    Acts,
}

pub fn listed() -> Vec<Value> {
    let timeout = json!({ "type": "integer", "minimum": 1, "maximum": MAX_TIMEOUT_MS, "description": "Default 15000." });
    let url = |text: &str| json!({ "type": "string", "maxLength": 2048, "description": text });
    let port = json!({
        "type": "object",
        "properties": {
            "kind": { "const": "environment-port" },
            "port": { "type": "integer", "minimum": 1, "maximum": 65535, "description": "Dev-server port here." },
            "protocol": { "enum": ["http", "https"], "description": "Default http." },
            "path": { "type": "string", "description": "Path, query, and fragment, such as /settings?tab=account." },
        },
        "required": ["kind", "port"],
        "additionalProperties": false,
    });
    let site = json!({
        "type": "object",
        "properties": { "kind": { "const": "url" }, "url": url(&format!("Website URL. {URLS}")) },
        "required": ["kind", "url"],
        "additionalProperties": false,
    });
    let text = json!({ "type": "string" });
    let number = json!({ "type": "number" });
    let presets: Vec<&str> = PRESETS.iter().map(|(id, ..)| *id).collect();
    let tool = |name: &str, title: &str, description: &str, input: Value, kind: Kind| {
        json!({
            "name": name,
            "title": title,
            "description": description,
            "inputSchema": input,
            "annotations": {
                "title": title,
                "readOnlyHint": matches!(kind, Kind::Reads),
                "destructiveHint": matches!(kind, Kind::Acts),
                "idempotentHint": matches!(kind, Kind::Reads),
                "openWorldHint": true,
            },
        })
    };
    vec![
        tool(
            "preview_status",
            "Get preview status",
            "Report tab state: owner, dialog, URL, title, loading and viewport. No tab (`tabId:null`): try `preview_open`. `tabs`: this session's tabs, the user's beside this conversation included; `profiles`: logins. Read any tab; act on yours or unclaimed tabs without human control.",
            of_tab(json!({}), &[]),
            Kind::Reads,
        ),
        tool(
            "preview_open",
            "Open browser preview",
            "Open a preview tab in this session and show it. For a dev server, pass `target` instead of `url`. `open=false` keeps it in the background. Reuses your current tab unless `tabId` or `reuseExistingTab=false` says otherwise. Parallel subagents in one session must each use `reuseExistingTab=false`, then their own returned `tabId`.",
            of_tab(
                json!({
                    "url": url(&format!("First page URL. {URLS} Omit to open a blank tab.")),
                    "target": port,
                    "open": { "type": "boolean", "description": "Show the preview to the user. Default true. False for background only." },
                    "show": { "type": "boolean", "description": "Old alias for `open`." },
                    "reuseExistingTab": { "type": "boolean", "description": "Reuse `tabId`, or your current tab. Default true. False makes a new tab." },
                    "profileId": { "type": "string", "maxLength": 64, "description": "Profile id or name from preview_status, for a new tab. Default: the user's. A tab keeps its profile." },
                }),
                &[],
            ),
            Kind::Changes,
        ),
        tool(
            "preview_dialog",
            "Resolve browser dialog",
            "Answer `preview_status` dialogs, with `promptText` for prompts.",
            of_tab(json!({ "accept": { "type": "boolean" }, "promptText": text }), &["accept"]),
            Kind::Acts,
        ),
        tool(
            "preview_navigate",
            "Navigate browser preview",
            "Navigate the chosen tab. Pass `url` for a website, or `target:{kind:'environment-port',port}` for a dev server. Exactly one of `url` and `target`.",
            of_tab(
                json!({
                    "url": url(&format!("Website URL. {URLS} For public pages.")),
                    "target": { "anyOf": [site, port] },
                    "readiness": { "enum": ["load", "domContentLoaded", "none"], "description": "Default 'load'. 'none': return at once." },
                    "timeoutMs": timeout,
                }),
                &[],
            ),
            Kind::Changes,
        ),
        tool(
            "preview_resize",
            "Resize browser viewport",
            "Resize the chosen tab: {mode:'fill'}, {mode:'freeform',width,height}, or {mode:'preset',preset,orientation}. Changes CSS size only, not the user agent.",
            of_tab(
                json!({
                    "mode": { "enum": ["fill", "freeform", "preset"] },
                    "preset": { "enum": presets },
                    "width": { "type": "integer", "minimum": 240, "maximum": 3840 },
                    "height": { "type": "integer", "minimum": 240, "maximum": 3840 },
                    "orientation": { "enum": ["portrait", "landscape"] },
                    "timeoutMs": timeout,
                }),
                &["mode"],
            ),
            Kind::Changes,
        ),
        tool(
            "preview_set_appearance",
            "Set preview appearance",
            "Set `prefers-color-scheme` for the chosen tab: 'dark', 'light', or 'system' to clear the override.",
            of_tab(json!({ "colorScheme": { "enum": ["system", "light", "dark"] } }), &["colorScheme"]),
            Kind::Changes,
        ),
        tool(
            "preview_snapshot",
            "Inspect browser page",
            "Use it only when the current request asks for browser work, including checking an edit in the browser. Never use it unasked to verify your own edit, or to repeat a snapshot from an earlier turn. Works on a tab the user is driving. Returns page state, elements, diagnostics, and screenshot size. Target one element with `locator='aria-ref=<ref>'` from `accessibilityTree`. Refs die on navigation, a new snapshot, or handoff. Text caps near 20 KB; on your own tab, `preview_evaluate` reads more. To show a screenshot when asked: `save=true`, then embed ![alt](screenshotPath).",
            of_tab(
                json!({
                    "includeImage": { "type": "boolean", "description": "Default false. True only to see the page." },
                    "save": { "type": "boolean", "description": "Write PNG, return `screenshotPath`." },
                }),
                &[],
            ),
            Kind::Changes,
        ),
        tool(
            "preview_act",
            "Act in preview page",
            "Act on the chosen tab. Target with `locator='aria-ref=<ref>'` from `preview_snapshot`, `role=button[name=\"Save\"]` or `text=Save`, or with CSS in `selector`; `x` and `y` go together. `timeoutMs` defaults to 15000. click: `button`, `clickCount` 1 to 3. type: literal `text`, `clear=true` replaces it. hover: shows menus or tooltips. select: `values` in one native <select>, by value or label; for a custom dropdown, click it open, then click the option. drag: `source` onto `target`. upload: absolute `paths` answer the file picker `preview_status` reports, [] cancels it, or a `locator` sets an <input type=file>. press: one `key`, such as 'Enter', with `modifiers`, to the focused element; click a field first to focus it. scroll: the tab, or one container with a locator; positive `deltaY` scrolls down, positive `deltaX` right.",
            of_tab(
                json!({
                    "action": { "enum": ["click", "type", "hover", "select", "drag", "upload", "press", "scroll"] },
                    "locator": text,
                    "selector": text,
                    "x": number,
                    "y": number,
                    "button": { "enum": ["left", "right", "middle"] },
                    "clickCount": { "type": "integer", "minimum": 1, "maximum": 3 },
                    "text": text,
                    "clear": { "type": "boolean" },
                    "values": { "type": "array", "items": text, "maxItems": 100 },
                    "source": text,
                    "target": text,
                    "paths": { "type": "array", "items": text, "maxItems": 20 },
                    "key": text,
                    "modifiers": { "type": "array", "items": { "enum": ["Alt", "Control", "Meta", "Shift"] } },
                    "deltaX": number,
                    "deltaY": number,
                    "timeoutMs": timeout,
                }),
                &["action"],
            ),
            Kind::Acts,
        ),
        tool(
            "preview_evaluate",
            "Evaluate JavaScript in preview",
            "Run JavaScript in the page. It can change page state. Returns `{value}`, up to 64 KB. To read a tab the user drives, use `preview_snapshot`. Page tools write only on user request.",
            of_tab(json!({ "expression": { "type": "string", "maxLength": MAX_EXPRESSION }, "awaitPromise": { "type": "boolean", "description": "Default true." } }), &["expression"]),
            Kind::Acts,
        ),
        tool(
            "preview_wait_for",
            "Wait for preview page condition",
            "Wait until all given locator, selector, text, and URL conditions match in the chosen tab.",
            of_tab(json!({ "selector": text, "locator": text, "text": { "type": "string", "description": "Case counts." }, "urlIncludes": text, "timeoutMs": timeout }), &[]),
            Kind::Reads,
        ),
        tool("preview_recording_start", "Start browser recording", "Start recording the chosen tab.", of_tab(json!({}), &[]), Kind::Changes),
        tool("preview_recording_stop", "Stop browser recording", "Stop recording the chosen tab. Returns a local path to the recording file (max 50 MiB).", of_tab(json!({}), &[]), Kind::Changes),
        tool(
            LIST,
            "List preview tabs",
            "List this session's preview tabs, the user's beside this conversation included.",
            schema(json!({ "cursor": { "type": "integer", "minimum": 0 }, "limit": { "type": "integer", "minimum": 1, "maximum": 50, "description": "Default 20." } }), &[]),
            Kind::Reads,
        ),
        tool(
            CLOSE,
            "Close a preview tab",
            "Close one preview tab this session owns. Use it on a tab you opened for your own check when you finish.",
            schema(json!({ "tabId": { "type": "string" } }), &["tabId"]),
            Kind::Acts,
        ),
    ]
}

fn has(input: &Value, key: &str) -> bool {
    !input[key].is_null()
}

fn count(input: &Value, keys: &[&str]) -> usize {
    keys.iter().filter(|key| has(input, key)).count()
}

/// What is wrong with a call, whatever its tab. An agent may send what its schema forbids, so the shape is checked too.
pub fn check(tool: &str, input: &Value) -> Result<(), String> {
    let listed = listed();
    let Some(tool_schema) = listed.iter().find(|known| known["name"] == tool) else { return Err(format!("No tool {tool}.")) };
    shape(&tool_schema["inputSchema"], input)?;
    let one_of = |keys: &[&str], message: &str| if count(input, keys) == 1 { Ok(()) } else { Err(message.to_string()) };
    let at_most = |keys: &[&str], message: &str| if count(input, keys) <= 1 { Ok(()) } else { Err(message.to_string()) };
    match tool {
        "preview_open" if has(input, "tabId") && input["reuseExistingTab"] == false => Err("tabId cannot be combined with reuseExistingTab=false.".into()),
        "preview_navigate" => one_of(&["url", "target"], "Provide exactly one of url or target."),
        "preview_resize" => viewport(input).map(drop),
        "preview_act" => act(input),
        "preview_evaluate" if input["expression"].as_str().unwrap_or_default().trim().is_empty() => Err("Provide an expression.".into()),
        "preview_wait_for" => {
            at_most(&["selector", "locator"], "Provide at most one of selector or locator.")?;
            let blank = |key: &str| input[key].as_str().is_some_and(|text| text.trim().is_empty());
            if count(input, &["selector", "locator", "text", "urlIncludes"]) == 0 || ["selector", "locator", "text", "urlIncludes"].into_iter().any(blank) {
                return Err("Provide at least one wait condition.".into());
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// The part of JSON Schema `listed` uses: required and unknown keys, types, enums and bounds.
fn shape(schema: &Value, input: &Value) -> Result<(), String> {
    let fields = &schema["properties"];
    for key in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if !has(input, key) {
            return Err(format!("Provide {key}."));
        }
    }
    for (key, value) in input.as_object().ok_or("Provide an object.")?.iter().filter(|(_, value)| !value.is_null()) {
        let Some(field) = fields.get(key) else { return Err(format!("There is no {key}.")) };
        fits(key, field, value)?;
    }
    Ok(())
}

fn fits(key: &str, field: &Value, value: &Value) -> Result<(), String> {
    if let Some(choices) = field["anyOf"].as_array() {
        // The one with the kind the value names says best what is wrong with it.
        let named = choices.iter().find(|choice| choice["properties"]["kind"]["const"] == value["kind"]);
        return named.map_or_else(|| Err(format!("{key} needs a known kind.")), |choice| fits(key, choice, value));
    }
    if let Some(choices) = field["enum"].as_array() {
        return if choices.contains(value) { Ok(()) } else { Err(format!("{key} is one of {}.", choices.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))) };
    }
    if let Some(only) = field.get("const") {
        return if only == value { Ok(()) } else { Err(format!("{key} must be {only}.")) };
    }
    let number = value.as_f64().filter(|number| number.is_finite());
    let bounded = |number: f64| field["minimum"].as_f64().is_none_or(|least| number >= least) && field["maximum"].as_f64().is_none_or(|most| number <= most);
    let right = match field["type"].as_str().unwrap_or_default() {
        "string" => value.as_str().is_some_and(|text| field["maxLength"].as_u64().is_none_or(|most| text.chars().count() as u64 <= most)),
        "boolean" => value.is_boolean(),
        "integer" => value.is_i64() && number.is_some_and(bounded),
        "number" => number.is_some(),
        "array" => {
            for item in value.as_array().ok_or_else(|| format!("{key} must be a list."))? {
                fits(key, &field["items"], item)?;
            }
            field["maxItems"].as_u64().is_none_or(|most| value.as_array().is_some_and(|items| items.len() as u64 <= most))
        }
        "object" => return shape(field, value),
        _ => true,
    };
    if right { Ok(()) } else { Err(format!("{key} is not a value this tool takes.")) }
}

fn act(input: &Value) -> Result<(), String> {
    let action = input["action"].as_str().unwrap_or_default();
    let targets = count(input, &["selector", "locator"]);
    if action != "press" && has(input, "modifiers") {
        return Err(format!("`{action}` does not take modifiers; only press does."));
    }
    let need = |key: &str| if has(input, key) { Ok(()) } else { Err(format!("`{action}` needs {key}.")) };
    match action {
        "click" | "hover" => {
            if has(input, "x") != has(input, "y") {
                return Err("Coordinates require both x and y.".into());
            }
            if targets + usize::from(has(input, "x")) != 1 {
                return Err("Provide exactly one target.".into());
            }
            Ok(())
        }
        "select" => {
            need("values")?;
            if targets == 1 { Ok(()) } else { Err("Provide exactly one of selector or locator.".into()) }
        }
        "drag" => need("source").and_then(|()| need("target")),
        _ if targets > 1 => Err("Provide at most one of selector or locator.".into()),
        "type" => need("text"),
        "upload" => need("paths"),
        "press" => {
            need("key")?;
            let key = input["key"].as_str().unwrap_or_default();
            if key == " " || (!key.is_empty() && key.trim() == key) { Ok(()) } else { Err("Provide one key.".into()) }
        }
        _ if !has(input, "deltaX") && !has(input, "deltaY") => Err("Provide deltaX or deltaY.".into()),
        _ => Ok(()),
    }
}

/// The viewport setting `preview_resize` asks for, in the form the window's device toolbar has it.
pub fn viewport(input: &Value) -> Result<Value, String> {
    let (width, height) = (has(input, "width"), has(input, "height"));
    if width != height {
        return Err("Custom dimensions require both width and height.".into());
    }
    match input["mode"].as_str().unwrap_or_default() {
        "fill" => {
            if width || has(input, "preset") || has(input, "orientation") {
                return Err("Fill mode does not accept a preset, dimensions, or orientation.".into());
            }
            Ok(json!({ "kind": "fill" }))
        }
        "freeform" => {
            if !width || has(input, "preset") || has(input, "orientation") {
                return Err("Freeform mode requires width and height and does not accept a preset or orientation.".into());
            }
            let setting = json!({ "kind": "freeform", "width": input["width"], "height": input["height"] });
            if size(&setting).is_none() { Err("Custom viewport area must not exceed 8294400 pixels.".into()) } else { Ok(setting) }
        }
        _ => {
            let preset = PRESETS.iter().find(|(id, ..)| input["preset"] == *id).filter(|_| !width);
            let Some((id, width, height)) = preset else { return Err("Preset mode requires a preset and does not accept custom dimensions.".into()) };
            let turned = match input["orientation"].as_str() {
                Some("landscape") => height >= width,
                Some("portrait") => height < width,
                _ => false,
            };
            let (width, height) = if turned { (height, width) } else { (width, height) };
            Ok(json!({ "kind": "preset", "preset": id, "width": width, "height": height }))
        }
    }
}

/// The size of a viewport setting; None for one that fills its tab and for one no page may have.
pub fn size(setting: &Value) -> Option<(u32, u32)> {
    let side = |key: &str| setting[key].as_u64().filter(|side| (240..=3840).contains(side)).and_then(|side| u32::try_from(side).ok());
    let (width, height) = (side("width")?, side("height")?);
    (setting["kind"] != "fill" && width * height <= 3840 * 2160).then_some((width, height))
}

/// The address a call means: a dev server's port here, or `url`. None when it names none.
pub fn address(input: &Value) -> Result<Option<Url>, String> {
    let target = &input["target"];
    if target["kind"] == "environment-port" {
        let path = target["path"].as_str().unwrap_or("/");
        let path = if path.starts_with(['/', '?', '#']) { path.to_string() } else { format!("/{path}") };
        let base = format!("{}://localhost:{}", target["protocol"].as_str().unwrap_or("http"), target["port"]);
        return Url::parse(&format!("{base}{path}")).map(Some).map_err(|_| "This is not a web address.".into());
    }
    let Some(text) = target["url"].as_str().or_else(|| input["url"].as_str()).map(str::trim) else { return Ok(None) };
    if text.is_empty() {
        return Err("Provide an http or https address.".into());
    }
    let absolute = text.to_ascii_lowercase();
    if absolute.starts_with("http://") || absolute.starts_with("https://") {
        return Url::parse(text).map(Some).map_err(|_| "This is not a web address.".into());
    }
    let mut url = Url::parse(&format!("https://{text}")).ok().filter(|_| !text.contains("://") && !text.starts_with('/')).ok_or("Give an absolute http or https URL, or a bare host.")?;
    if matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")) || url.host_str().is_some_and(|host| host.ends_with(".localhost")) {
        let _ = url.set_scheme("http");
    }
    Ok(Some(url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fourteen_tools_of_t3_code_are_offered_with_their_hints() {
        let tools = listed();
        let names: Vec<&str> = tools.iter().filter_map(|tool| tool["name"].as_str()).collect();
        assert_eq!(
            names,
            [
                "preview_status",
                "preview_open",
                "preview_dialog",
                "preview_navigate",
                "preview_resize",
                "preview_set_appearance",
                "preview_snapshot",
                "preview_act",
                "preview_evaluate",
                "preview_wait_for",
                "preview_recording_start",
                "preview_recording_stop",
                "agent_preview_list",
                "agent_preview_close",
            ]
        );
        let hint = |name: &str, key: &str| tools.iter().find(|tool| tool["name"] == name).unwrap()["annotations"][key] == true;
        assert!(hint("preview_status", "readOnlyHint") && hint("preview_wait_for", "readOnlyHint"));
        assert!(!hint("preview_snapshot", "readOnlyHint"), "it may write a picture");
        assert!(hint("preview_act", "destructiveHint") && hint("preview_evaluate", "destructiveHint") && !hint("preview_navigate", "destructiveHint"));
        for tool in &tools {
            assert_eq!(tool["inputSchema"]["type"], "object", "{tool}");
        }
    }

    #[test]
    fn a_call_that_cannot_be_meant_is_refused_as_t3_code_refuses_it() {
        let refused = |tool: &str, input: Value| check(tool, &input).unwrap_err();
        for (tool, input, message) in [
            ("preview_open", json!({"tabId": "a", "reuseExistingTab": false}), "tabId cannot be combined with reuseExistingTab=false."),
            ("preview_navigate", json!({}), "Provide exactly one of url or target."),
            ("preview_navigate", json!({"url": "a.test", "target": {"kind": "environment-port", "port": 1}}), "Provide exactly one of url or target."),
            ("preview_navigate", json!({"target": {"kind": "environment-port", "port": 70000}}), "port is not a value this tool takes."),
            ("preview_resize", json!({"mode": "fill", "width": 400, "height": 400}), "Fill mode does not accept a preset, dimensions, or orientation."),
            ("preview_resize", json!({"mode": "freeform", "width": 400}), "Custom dimensions require both width and height."),
            ("preview_resize", json!({"mode": "freeform", "width": 3840, "height": 3840}), "Custom viewport area must not exceed 8294400 pixels."),
            ("preview_resize", json!({"mode": "preset"}), "Preset mode requires a preset and does not accept custom dimensions."),
            ("preview_act", json!({"action": "click"}), "Provide exactly one target."),
            ("preview_act", json!({"action": "click", "x": 1}), "Coordinates require both x and y."),
            ("preview_act", json!({"action": "click", "locator": "a", "x": 1, "y": 1}), "Provide exactly one target."),
            ("preview_act", json!({"action": "click", "locator": "a", "modifiers": ["Shift"]}), "`click` does not take modifiers; only press does."),
            ("preview_act", json!({"action": "scroll"}), "Provide deltaX or deltaY."),
            ("preview_act", json!({"action": "select", "values": []}), "Provide exactly one of selector or locator."),
            ("preview_act", json!({"action": "press", "key": "a "}), "Provide one key."),
            ("preview_wait_for", json!({"timeoutMs": 5}), "Provide at least one wait condition."),
            ("preview_wait_for", json!({"text": "a", "timeoutMs": 60_001}), "timeoutMs is not a value this tool takes."),
            ("preview_set_appearance", json!({"colorScheme": "sepia"}), "colorScheme is one of system, light, dark."),
            ("preview_status", json!({"tab": "a"}), "There is no tab."),
            ("preview_open", json!({"url": 5}), "url is not a value this tool takes."),
            ("t3_preview_list", json!({}), "No tool t3_preview_list."),
        ] {
            assert_eq!(refused(tool, input.clone()), message, "{tool} {input}");
        }
        for (tool, input) in [
            ("preview_open", json!({})),
            ("preview_act", json!({"action": "press", "key": " ", "modifiers": ["Shift"]})),
            ("preview_act", json!({"action": "click", "x": 1.5, "y": 2})),
            ("preview_act", json!({"action": "type", "text": ""})),
            ("preview_act", json!({"action": "upload", "paths": []})),
            ("preview_resize", json!({"mode": "preset", "preset": "pixel-7", "orientation": "landscape"})),
        ] {
            check(tool, &input).unwrap();
        }
    }

    #[test]
    fn an_address_is_absolute_or_a_bare_host_and_a_port_is_a_dev_server_here() {
        let of = |input: Value| address(&input).unwrap().unwrap().to_string();
        assert_eq!(of(json!({"url": "example.com/a?b"})), "https://example.com/a?b");
        assert_eq!(of(json!({"url": "localhost:3000/x"})), "http://localhost:3000/x");
        assert_eq!(of(json!({"url": " HTTP://127.0.0.1:1/ "})), "http://127.0.0.1:1/");
        assert_eq!(of(json!({"target": {"kind": "url", "url": "example.com"}})), "https://example.com/");
        assert_eq!(of(json!({"url": "a.test", "target": {"kind": "environment-port", "port": 5173, "path": "settings?tab=a"}})), "http://localhost:5173/settings?tab=a");
        assert_eq!(address(&json!({})), Ok(None));
        for text in ["", "file:///etc/passwd", "javascript:alert(1)", "/etc/passwd", "about:blank", "data:text/html,a", "ftp://a.test"] {
            assert!(address(&json!({ "url": text })).is_err(), "{text}");
        }
    }

    #[test]
    fn a_preset_turns_to_the_orientation_asked_for() {
        assert_eq!(viewport(&json!({"mode": "preset", "preset": "pixel-7", "orientation": "landscape"})).unwrap(), json!({"kind": "preset", "preset": "pixel-7", "width": 915, "height": 412}));
        assert_eq!(viewport(&json!({"mode": "preset", "preset": "nest-hub"})).unwrap(), json!({"kind": "preset", "preset": "nest-hub", "width": 1024, "height": 600}));
        assert_eq!(size(&json!({"kind": "freeform", "width": 800, "height": 600})), Some((800, 600)));
        assert_eq!(size(&json!({"kind": "fill"})), None);
        assert_eq!(size(&json!({"kind": "freeform", "width": 100, "height": 600})), None);
    }
}
