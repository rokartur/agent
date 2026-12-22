//! `ade --device-mcp`: the MCP server an agent session starts for the device tools. It speaks MCP over stdio and hands
//! each call to the running app through `ADE_DEVICE_SOCKET` with the session's `ADE_DEVICE_TOKEN`; the app checks
//! the token and the settings and runs the tool (`agent.rs`). The bridge keeps no state and reads nothing else.

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::agent::SERVER_NAME;

/// The MCP versions this server speaks, newest first.
const VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

const UNREACHABLE: &str = "ADE is not running, or it restarted after this session started. Ask the user to start a new session to use devices.";

const INSTRUCTIONS: &str = "Devices the user watches in ADE's Device panel: iOS Simulators, Android Emulators and connected Android phones, on this computer or a machine over SSH. Call device_list for ids, device_open to show one beside the chat, device_screenshot to look, device_input to tap, swipe and type, and device_close when done.";

/// Serves stdin until it closes.
pub fn run() {
    let socket = std::env::var_os("ADE_DEVICE_SOCKET").filter(|socket| !socket.is_empty()).map(PathBuf::from);
    let token = std::env::var("ADE_DEVICE_TOKEN").unwrap_or_default();
    let call = |tool: &str, input: &Value| forward(socket.as_deref(), &token, tool, input);
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Array(batch)) => {
                let replies: Vec<Value> = batch.iter().filter_map(|message| handle(message, &call)).collect();
                (!replies.is_empty()).then_some(Value::Array(replies))
            }
            Ok(message) => handle(&message, &call),
            Err(_) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "Parse error" } })),
        };
        if let Some(reply) = reply
            && writeln!(out, "{reply}").and_then(|()| out.flush()).is_err()
        {
            break;
        }
    }
}

/// One message's reply; a notification or a response gets none.
fn handle(message: &Value, call: &dyn Fn(&str, &Value) -> Result<Value, String>) -> Option<Value> {
    let id = message.get("id").filter(|id| !id.is_null())?.clone();
    let method = message.get("method").and_then(Value::as_str)?;
    let result = match method {
        "initialize" => Ok(initialize(&message["params"])),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => Ok(call_tool(&message["params"], call)),
        other => Err(format!("Method not found: {other}")),
    };
    Some(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": error } }),
    })
}

fn initialize(params: &Value) -> Value {
    let asked = params["protocolVersion"].as_str().unwrap_or_default();
    let version = VERSIONS.iter().copied().find(|version| *version == asked).unwrap_or(VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": { "name": SERVER_NAME, "title": "ADE devices", "version": env!("CARGO_PKG_VERSION") },
        "instructions": INSTRUCTIONS,
    })
}

fn tool(name: &str, title: &str, description: &str, properties: Value, read_only: bool, destructive: bool, open_world: bool) -> Value {
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "additionalProperties": false },
        "annotations": { "title": title, "readOnlyHint": read_only, "destructiveHint": destructive, "idempotentHint": name != "device_input", "openWorldHint": open_world },
    })
}

/// T3 Code's four device tools, as its `mcp/toolkits/device/tools.ts` describes them, and `device_input`.
fn tools() -> Vec<Value> {
    let host = json!({ "type": "string", "description": "Host from `device_list`. Default local." });
    let target = json!({
        "deviceId": { "type": "string", "description": "Device. Default: the last one opened here." },
        "hostId": { "type": "string" },
    });
    let pixels = |what: &str| json!({ "type": "number", "description": format!("{what}, in pixels of the last device_screenshot.") });
    let mut input = target.clone();
    let fields = input.as_object_mut().expect("an object");
    fields.insert("action".into(), json!({ "type": "string", "enum": ["tap", "press", "swipe", "text", "key", "button"], "description": "tap, press (held for ms) or swipe at x, y (to toX, toY); text types `text`; key presses `key`; button presses `button`." }));
    fields.insert("x".into(), pixels("From the left"));
    fields.insert("y".into(), pixels("From the top"));
    fields.insert("toX".into(), pixels("Where a swipe ends, from the left"));
    fields.insert("toY".into(), pixels("Where a swipe ends, from the top"));
    fields.insert("ms".into(), json!({ "type": "integer", "minimum": 0, "maximum": 10000, "description": "How long a press or swipe lasts. Default 800 for press, 300 for swipe." }));
    fields.insert("text".into(), json!({ "type": "string", "maxLength": 2000 }));
    fields.insert("key".into(), json!({ "type": "string", "enum": ["enter", "backspace", "delete", "tab", "escape", "space", "up", "down", "left", "right"] }));
    fields.insert("button".into(), json!({ "type": "string", "enum": ["home", "back", "recents", "lock", "volume_up", "volume_down"], "description": "back and recents are Android only." }));
    let mut input_tool = tool(
        "device_input",
        "Use device",
        "Tap, press, swipe, type, press a key or a hardware button on an open device, in the pixels of its last screenshot. The user watches it in the Device panel.",
        input,
        false,
        false,
        true,
    );
    input_tool["inputSchema"]["required"] = json!(["action"]);
    vec![
        tool(
            "device_list",
            "List devices",
            "List iOS Simulators and Android Emulators on every device host, what each host can run, and what is open in this thread's Device panel. Call before `device_open` when you do not know a device id.",
            json!({ "hostId": { "type": "string", "description": "Limit to one device host. Defaults to all hosts." } }),
            true,
            false,
            false,
        ),
        tool(
            "device_open",
            "Open device",
            "Open a simulator or emulator for this thread. Pass `deviceId` and `hostId` from `device_list`. Boots it if needed and shows it in the user's Device panel. Returns input support and, when agent-device is installed locally, its command and targetArgs for the opened local device.",
            json!({
                "deviceId": { "type": "string", "description": "Device id from `device_list`. Default: the booted or last used device." },
                "platform": { "type": "string", "enum": ["ios", "android"], "description": "Needed with no `deviceId` when both platforms exist." },
                "hostId": host,
            }),
            false,
            false,
            true,
        ),
        tool("device_screenshot", "Screenshot device", "Get a PNG of an open device's screen. For taps and text, use `device_input`.", target.clone(), true, false, true),
        input_tool,
        tool(
            "device_close",
            "Close device",
            "Remove a device from this thread's Device panel. `shutdown=true` also turns it off.",
            json!({
                "deviceId": { "type": "string", "description": "Device to close. None: close all here." },
                "hostId": { "type": "string" },
                "shutdown": { "type": "boolean", "description": "Also turn it off. Default false." },
            }),
            false,
            true,
            true,
        ),
    ]
}

fn call_tool(params: &Value, call: &dyn Fn(&str, &Value) -> Result<Value, String>) -> Value {
    let name = params["name"].as_str().unwrap_or_default();
    if !tools().iter().any(|tool| tool["name"] == name) {
        return failure(format!("No device tool {name}."));
    }
    let arguments = params.get("arguments").filter(|arguments| arguments.is_object()).cloned().unwrap_or_else(|| json!({}));
    match call(name, &arguments) {
        Ok(mut result) if name == "device_screenshot" => {
            let data = result["screenshot"]["data"].take();
            if let Some(screenshot) = result["screenshot"].as_object_mut() {
                screenshot.remove("data");
            }
            json!({ "content": [{ "type": "image", "data": data, "mimeType": "image/png" }, { "type": "text", "text": result.to_string() }], "isError": false })
        }
        Ok(result) => json!({ "content": [{ "type": "text", "text": result.to_string() }], "isError": false }),
        Err(error) => failure(error),
    }
}

fn failure(message: String) -> Value {
    json!({ "content": [{ "type": "text", "text": message }], "isError": true })
}

/// One request to the app and its reply.
pub fn forward(socket: Option<&Path>, token: &str, tool: &str, input: &Value) -> Result<Value, String> {
    let socket = socket.ok_or(UNREACHABLE)?;
    let mut stream = ade_core::local_socket::connect(socket).map_err(|_| UNREACHABLE.to_string())?;
    writeln!(stream, "{}", json!({ "token": token, "tool": tool, "input": input })).map_err(|_| UNREACHABLE.to_string())?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line).map_err(|error| format!("ADE did not answer: {error}."))?;
    let reply: Value = serde_json::from_str(&line).map_err(|_| "ADE closed the connection before it answered.".to_string())?;
    match reply.get("ok") {
        Some(result) => Ok(result.clone()),
        None => Err(reply["error"].as_str().unwrap_or("The device tool failed.").to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(message: Value, call: &dyn Fn(&str, &Value) -> Result<Value, String>) -> Option<Value> {
        handle(&message, call)
    }

    fn never(_: &str, _: &Value) -> Result<Value, String> {
        unreachable!("no tool runs")
    }

    #[test]
    fn it_speaks_the_clients_version_and_answers_no_notification() {
        let reply = ask(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}}), &never).unwrap();
        assert_eq!(reply["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(reply["result"]["serverInfo"]["name"], "ade-devices");
        let reply = ask(json!({"jsonrpc": "2.0", "id": 2, "method": "initialize", "params": {"protocolVersion": "1999-01-01"}}), &never).unwrap();
        assert_eq!(reply["result"]["protocolVersion"], VERSIONS[0]);
        assert_eq!(ask(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), &never), None);
        assert_eq!(ask(json!({"jsonrpc": "2.0", "id": 3, "method": "resources/list"}), &never).unwrap()["error"]["code"], -32601);
        assert_eq!(ask(json!({"jsonrpc": "2.0", "id": 4, "method": "ping"}), &never).unwrap()["result"], json!({}));
    }

    #[test]
    fn it_lists_t3_codes_device_tools_and_device_input() {
        let reply = ask(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}), &never).unwrap();
        let names: Vec<&str> = reply["result"]["tools"].as_array().unwrap().iter().map(|tool| tool["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["device_list", "device_open", "device_screenshot", "device_input", "device_close"]);
        let close = &reply["result"]["tools"][4];
        assert_eq!(close["annotations"]["destructiveHint"], true);
        assert_eq!(reply["result"]["tools"][3]["inputSchema"]["required"], json!(["action"]));
    }

    #[test]
    fn a_call_goes_to_the_app_and_a_screenshot_comes_back_as_an_image() {
        let call = |tool: &str, input: &Value| -> Result<Value, String> {
            match tool {
                "device_screenshot" => Ok(json!({"device": {"id": "d"}, "screenshot": {"mimeType": "image/png", "data": "iVBORw0K", "width": 6, "height": 12}})),
                "device_close" => Err(format!("refused {input}")),
                _ => Ok(json!({"echo": input})),
            }
        };
        let reply = ask(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "device_screenshot", "arguments": {}}}), &call).unwrap();
        let content = &reply["result"]["content"];
        assert_eq!(content[0], json!({"type": "image", "data": "iVBORw0K", "mimeType": "image/png"}));
        assert!(!content[1]["text"].as_str().unwrap().contains("iVBORw0K"));
        let reply = ask(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "device_list", "arguments": {"hostId": "local"}}}), &call).unwrap();
        assert_eq!(reply["result"]["content"][0]["text"], json!({"echo": {"hostId": "local"}}).to_string());
        let reply = ask(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "device_close", "arguments": {"shutdown": true}}}), &call).unwrap();
        assert_eq!(reply["result"]["isError"], true);
        let reply = ask(json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "rm_rf"}}), &never).unwrap();
        assert_eq!(reply["result"]["isError"], true);
    }

    #[test]
    fn without_the_app_a_call_says_to_start_a_new_session() {
        assert_eq!(forward(None, "t", "device_list", &json!({})).unwrap_err(), UNREACHABLE);
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(forward(Some(&dir.path().join("none.sock")), "t", "device_list", &json!({})).unwrap_err(), UNREACHABLE);
    }
}
