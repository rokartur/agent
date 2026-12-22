//! The agents' device tools: T3 Code's `device_list`, `device_open`, `device_screenshot` and `device_close`, with its
//! names, inputs and JSON, and `device_input` for taps, swipes, text, keys and buttons. A local device can also
//! use an existing agent-device installation. ADE never installs or launches it when opening a device.
//!
//! A session gets the tools only when "Use devices" and "Agents can use devices" are both on as it starts, and each
//! call checks both again (`Devices::agent_thread`). The bridge (`mcp.rs`) reaches the app through `devices.sock`
//! in the store, which only this user can open, with the session's token. A token belongs to one thread: an agent
//! lists every host's devices, and opens, looks at and drives only its own thread's.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use serde_json::{Map, Value, json};

use super::control;
use super::model::{DeviceInput, DeviceSession, DeviceState, DeviceSummary, HostStatus, HostSummary, InputSupport, LOCAL, Platform};
use super::{Devices, Env};

/// The MCP server's name, which agents show before each tool: `ade-devices`, `device_list`.
pub const SERVER_NAME: &str = "ade-devices";

pub const ACCESS_OFF: &str =
    "Agent device access is turned off. Ask the user to turn on Use devices and Agents can use devices in Settings → Devices; it applies when the agent session next starts, such as in a new thread.";

/// A request is one line of JSON: a tool's input is small.
const MAX_REQUEST: u64 = 64 << 10;

pub fn socket_path(root: &Path) -> PathBuf {
    root.join("devices.sock")
}

/// The ACP `McpServer` that runs this app as the device tools' bridge for one session.
pub fn mcp_server(exe: &Path, socket: &Path, token: &str) -> Value {
    json!({
        "name": SERVER_NAME,
        "command": exe.to_string_lossy(),
        "args": ["--device-mcp"],
        "env": [
            {"name": "ADE_DEVICE_SOCKET", "value": socket.to_string_lossy()},
            {"name": "ADE_DEVICE_TOKEN", "value": token},
        ],
    })
}

type Handler = dyn Fn(String, String, Value) -> Result<Value, String> + Send + Sync;

/// Answers the bridges on `socket`: one request a connection, `{"token", "tool", "input"}`, and one reply,
/// `{"ok": result}` or `{"error": message}`.
pub fn listen(socket: &Path, handler: impl Fn(String, String, Value) -> Result<Value, String> + Send + Sync + 'static) -> std::io::Result<()> {
    let _ = std::fs::remove_file(socket);
    let listener = ade_core::local_socket::bind(socket)?;
    // Only this user may connect. On Windows the socket takes the ACL of the user's profile it sits in.
    #[cfg(unix)]
    std::fs::set_permissions(socket, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    let handler: Arc<Handler> = Arc::new(handler);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let handler = handler.clone();
            std::thread::spawn(move || serve(stream, &*handler));
        }
    });
    Ok(())
}

fn serve(stream: ade_core::local_socket::Stream, handler: &Handler) {
    // A client that connects and sends nothing must not hold a thread for long.
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let Ok(mut writer) = stream.try_clone() else { return };
    let mut line = String::new();
    if BufReader::new((&stream).take(MAX_REQUEST)).read_line(&mut line).is_err() {
        return;
    }
    let reply = match serde_json::from_str::<Value>(&line) {
        Ok(request) => {
            let field = |key: &str| request[key].as_str().unwrap_or_default().to_string();
            match handler(field("token"), field("tool"), request.get("input").cloned().unwrap_or_else(|| json!({}))) {
                Ok(result) => json!({ "ok": result }),
                Err(error) => json!({ "error": error }),
            }
        }
        Err(_) => json!({ "error": "The request was not one line of JSON." }),
    };
    let _ = writeln!(writer, "{reply}");
}

/// Runs one tool for `thread`, whose token the caller checked.
pub fn call(devices: &Devices, env: &Env, thread: &str, tool: &str, input: &Value) -> Result<Value, String> {
    let empty = Map::new();
    let input = input.as_object().unwrap_or(&empty);
    match tool {
        "device_list" => list(devices, env, thread, input),
        "device_open" => open(devices, env, thread, input),
        "device_screenshot" => screenshot(devices, env, thread, input),
        "device_input" => send_input(devices, env, thread, input),
        "device_close" => close(devices, env, thread, input),
        other => Err(format!("No device tool {}.", prefix(other, 64))),
    }
}

fn text(input: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match input.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if !value.trim().is_empty() && value.len() <= 256 => Ok(Some(value.trim().to_string())),
        Some(_) => Err(format!("{key} must be a non-empty string.")),
    }
}

/// The first `max` characters.
fn prefix(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// A host by id, or by a label only one host has.
fn resolve_host(hosts: &[HostSummary], selector: Option<&str>) -> Result<Option<String>, String> {
    let Some(selector) = selector else { return Ok(None) };
    if let Some(host) = hosts.iter().find(|host| host.id == selector) {
        return Ok(Some(host.id.clone()));
    }
    let named: Vec<&HostSummary> = hosts.iter().filter(|host| host.label.to_lowercase() == selector.to_lowercase()).collect();
    if let [host] = named.as_slice() {
        return Ok(Some(host.id.clone()));
    }
    let candidates: Vec<&HostSummary> = if named.len() > 1 { named.clone() } else { hosts.iter().collect() };
    let mut listed: Vec<String> = candidates.iter().take(10).map(|host| format!("{} ({})", prefix(&host.label, 64), host.id)).collect();
    if candidates.len() > 10 {
        listed.push(format!("{} more", candidates.len() - 10));
    }
    let (selector, listed) = (prefix(selector, 128), listed.join(", "));
    Err(if named.len() > 1 {
        format!("Several device hosts are named {selector}; pass one id: {listed}.")
    } else {
        format!("No device host {selector}. Known hosts: {}.", if listed.is_empty() { "none" } else { &listed })
    })
}

fn host_name(state: &DeviceState, id: &str) -> String {
    match state.hosts.iter().find(|host| host.id == id) {
        Some(host) => format!("'{}' (hostId {id})", host.label),
        None => format!("hostId {id}"),
    }
}

fn device_json(device: &DeviceSummary) -> Value {
    json!({
        "hostId": device.host,
        "id": device.id,
        "platform": device.platform,
        "name": device.name,
        "version": device.version,
        "booted": device.booted,
        "physical": device.physical,
    })
}

fn host_json(host: &HostSummary) -> Value {
    let platforms: Vec<Value> = host
        .platforms
        .iter()
        .map(|availability| {
            let mut entry = json!({ "platform": availability.platform, "available": availability.available });
            if let Some(reason) = &availability.reason {
                entry["reason"] = reason.clone().into();
            }
            entry
        })
        .collect();
    json!({ "id": host.id, "label": host.label, "kind": host.kind, "platforms": platforms, "iosInput": host.ios_input })
}

fn host_status(host: &HostSummary) -> Value {
    let mut status = json!({ "status": host.status });
    if let Some(detail) = &host.detail {
        status["detail"] = detail.clone().into();
    }
    if !host.incomplete.is_empty() {
        status["incompletePlatforms"] = json!(host.incomplete);
    }
    status
}

fn list(devices: &Devices, env: &Env, thread: &str, input: &Map<String, Value>) -> Result<Value, String> {
    let host = resolve_host(&devices.state(env).hosts, text(input, "hostId")?.as_deref())?;
    let state = devices.refresh(env, host.as_deref())?;
    let keep = |id: &str| host.as_deref().is_none_or(|host| host == id);
    let statuses: Map<String, Value> = state.hosts.iter().filter(|known| keep(&known.id)).map(|known| (known.id.clone(), host_status(known))).collect();
    let hosts: Vec<Value> = state.hosts.iter().filter(|known| keep(&known.id)).map(host_json).collect();
    let listed: Vec<Value> = state.devices.iter().filter(|device| keep(&device.host)).map(device_json).collect();
    let open: Vec<Value> =
        state.sessions.iter().filter(|session| session.thread == thread && keep(&session.host)).map(|session| json!({ "hostId": session.host, "deviceId": session.device })).collect();
    Ok(json!({ "hostStatuses": statuses, "hosts": hosts, "devices": listed, "open": open }))
}

/// The device `device_open` means: the one named, or on the host (this computer by default) the booted one of the
/// platform asked for, else the first.
fn pick(state: &DeviceState, id: Option<&str>, platform: Option<Platform>, host: Option<&str>) -> Result<DeviceSummary, String> {
    let failed = |hosts: Vec<&str>| -> Vec<String> {
        hosts
            .into_iter()
            .filter_map(|id| state.hosts.iter().find(|known| known.id == id && known.status == HostStatus::Failed))
            .filter_map(|known| known.detail.as_ref().map(|detail| format!("{} failed to start: {detail}", host_name(state, &known.id))))
            .collect()
    };
    if let Some(id) = id {
        let found: Vec<&DeviceSummary> = state.devices.iter().filter(|device| device.id == id && host.is_none_or(|host| device.host == host)).collect();
        return match found.as_slice() {
            [device] => Ok((*device).clone()),
            [] => {
                let elsewhere: Vec<String> = state.devices.iter().filter(|device| device.id == id).map(|device| host_name(state, &device.host)).collect();
                if let Some(host) = host.filter(|_| !elsewhere.is_empty()) {
                    return Err(format!("Device {id} is not on {}. It is on {}; pass that hostId.", host_name(state, host), elsewhere.join(", ")));
                }
                let hosts = match host {
                    Some(host) => vec![host],
                    None => state.hosts.iter().map(|known| known.id.as_str()).collect(),
                };
                let target = host.map(|host| host_name(state, host)).unwrap_or_else(|| "any host".into());
                let mut words = vec![format!("No device {} on {target}.", prefix(id, 128))];
                words.extend(failed(hosts));
                words.push("Call device_list for current ids.".into());
                Err(words.join(" "))
            }
            several => Err(format!("Device {id} is on more than one host: {}. Pass hostId.", several.iter().map(|device| host_name(state, &device.host)).collect::<Vec<_>>().join(", "))),
        };
    }
    let host = host.unwrap_or(LOCAL);
    let candidates: Vec<&DeviceSummary> = state.devices.iter().filter(|device| device.host == host && platform.is_none_or(|platform| device.platform == platform)).collect();
    if candidates.is_empty() {
        return Err(failed(vec![host]).into_iter().next().unwrap_or_else(|| match platform {
            None => "No simulators or emulators were found. Call device_list to see why.".into(),
            Some(platform) => format!("No {} devices were found on host {host}. Call device_list to see why.", platform_word(platform)),
        }));
    }
    if platform.is_none() && candidates.iter().any(|device| device.platform != candidates[0].platform) {
        return Err("Both iOS and Android devices are available; pass platform or deviceId.".into());
    }
    Ok(candidates.iter().find(|device| device.booted).unwrap_or(&candidates[0]).to_owned().clone())
}

fn platform_word(platform: Platform) -> &'static str {
    match platform {
        Platform::Ios => "ios",
        Platform::Android => "android",
    }
}

fn open(devices: &Devices, env: &Env, thread: &str, input: &Map<String, Value>) -> Result<Value, String> {
    let known = devices.state(env);
    let host = resolve_host(&known.hosts, text(input, "hostId")?.as_deref())?;
    let platform = match text(input, "platform")?.as_deref() {
        None => None,
        Some("ios") => Some(Platform::Ios),
        Some("android") => Some(Platform::Android),
        Some(other) => return Err(format!("platform must be ios or android, not {}.", prefix(other, 32))),
    };
    let id = text(input, "deviceId")?;
    let state = if known.listed_at.is_none() { devices.refresh(env, None)? } else { known };
    let target = pick(&state, id.as_deref(), platform, host.as_deref())?;
    let session = devices.open(env, thread, &target.host, &target.id, true, true)?;
    let after = devices.state(env);
    let device = after.devices.iter().find(|device| device.host == session.host && device.id == session.device).cloned().unwrap_or(target);
    let ios_input = after.hosts.iter().find(|known| known.id == device.host).and_then(|known| known.ios_input.clone());
    let support = control::input_support(&device, ios_input.as_deref());
    let mut quick = quick_start(&device, &support);
    let mut result = json!({ "device": device_json(&device), "input": support_json(&support) });
    if let Some(target) = agent_device(env, &session) {
        quick.push_str("\nFor local app automation, agentDevice.command is the installed agent-device executable. Pass every entry of agentDevice.targetArgs as a separate argument on each call. Start with open <bundle-or-package-id>, then snapshot -i. Use only while this device is open and agent device access is enabled.");
        result["agentDevice"] = target;
    }
    result["quickStart"] = quick.into();
    Ok(result)
}

/// Resolve the *running* device, not the AVD name supplied before boot. A remote serial can
/// match an unrelated local device, so SSH devices must always use the host-aware MCP tools.
fn agent_device(env: &Env, opened: &DeviceSession) -> Option<Value> {
    if opened.host != LOCAL || !opened.by_agent {
        return None;
    }
    let flag = match opened.platform {
        Platform::Ios if super::discover::valid_udid(&opened.device) && !opened.device.starts_with('-') => "--udid",
        Platform::Android if super::discover::valid_serial(&opened.device) => "--serial",
        _ => return None,
    };
    let command = env.local.which("agent-device")?;
    if !command.is_absolute() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if command.metadata().ok()?.permissions().mode() & 0o111 == 0 {
            return None;
        }
    }
    // A stable CLI session for each thread and device without exposing the thread id as an argument.
    let platform = platform_word(opened.platform);
    let key = serde_json::to_vec(&(&env.root, &opened.thread, platform, &opened.device)).ok()?;
    let hash = ring::digest::digest(&ring::digest::SHA256, &key);
    let session = format!("ade-{:032x}", u128::from_be_bytes(hash.as_ref()[..16].try_into().ok()?));
    Some(json!({
        "command": command.to_str()?,
        "session": session,
        "targetArgs": ["--platform", platform, flag, opened.device, "--session", session]
    }))
}

fn support_json(support: &InputSupport) -> Value {
    json!({ "touch": support.touch, "text": support.text, "buttons": support.buttons, "reason": support.reason })
}

/// What the agent reads after `device_open`: how to look at and drive this device.
fn quick_start(device: &DeviceSummary, support: &InputSupport) -> String {
    let version = if device.version.is_empty() { String::new() } else { format!(" {}", device.version) };
    let mut lines = vec![
        format!("The user is watching {} ({}{version}) in the Device panel.", device.name, device.platform.name()),
        "Look at it with device_screenshot: a PNG in the device's pixels.".to_string(),
    ];
    if support.touch {
        let buttons: Vec<String> = support.buttons.iter().filter_map(|button| serde_json::to_value(button).ok()).filter_map(|value| value.as_str().map(String::from)).collect();
        lines.push(format!(
            "Drive it with device_input: action tap, press or swipe at x and y (and toX, toY) in the pixels of the last screenshot; text to type{}; key (enter, backspace, delete, tab, escape, space, up, down, left, right); button ({}).",
            if support.text { "" } else { " (not on this device)" },
            buttons.join(", ")
        ));
        lines.push("Take a new screenshot after each step to see what changed.".into());
    } else {
        lines.push(format!("Taps and typing do not reach this device from here: {} device_screenshot still works.", support.reason.clone().unwrap_or_default()));
    }
    lines.push("simctl and adb stay fine for builds, installs, logs and test runners; use device_input for taps and typing so the user can watch.".into());
    lines.push("Each device_open returns its own device; opening another one does not retarget this one. Pass deviceId to device_screenshot and device_input when several are open.".into());
    lines.push(if device.physical {
        "This is a real device. Call device_close when you are done; it is never powered off or wiped from here.".into()
    } else {
        "Call device_close when you are done; shutdown: true also turns it off.".into()
    });
    lines.join("\n")
}

/// The thread's open device the input names, by default the last one opened.
fn session_of(devices: &Devices, env: &Env, thread: &str, input: &Map<String, Value>) -> Result<DeviceSession, String> {
    let state = devices.state(env);
    let host = resolve_host(&state.hosts, text(input, "hostId")?.as_deref())?;
    let id = text(input, "deviceId")?;
    let mut mine: Vec<&DeviceSession> = state.sessions.iter().filter(|session| session.thread == thread && host.as_deref().is_none_or(|host| session.host == host)).collect();
    mine.sort_by_key(|session| session.opened_at);
    let found = match id.as_deref() {
        None => mine.last().copied(),
        Some(id) => {
            let named: Vec<&DeviceSession> = mine.iter().copied().filter(|session| session.device == id || session.opened_as.as_deref() == Some(id)).collect();
            if named.len() > 1 {
                return Err(format!("Device {id} is open here on more than one host: {}. Pass hostId.", named.iter().map(|session| host_name(&state, &session.host)).collect::<Vec<_>>().join(", ")));
            }
            named.last().copied()
        }
    };
    found.cloned().ok_or_else(|| match id {
        None => "No device is open in this thread. Call device_open first.".into(),
        Some(id) => format!("Device {} is not open in this thread. Call device_open first.", prefix(&id, 128)),
    })
}

fn screenshot(devices: &Devices, env: &Env, thread: &str, input: &Map<String, Value>) -> Result<Value, String> {
    let session = session_of(devices, env, thread, input)?;
    let shot = devices.screenshot_png(env, &session.host, &session.device)?;
    Ok(json!({
        "device": device_json(&shot.device),
        "screenshot": { "mimeType": "image/png", "data": base64::engine::general_purpose::STANDARD.encode(&shot.png), "width": shot.width, "height": shot.height },
    }))
}

fn send_input(devices: &Devices, env: &Env, thread: &str, input: &Map<String, Value>) -> Result<Value, String> {
    let session = session_of(devices, env, thread, input)?;
    let action = text(input, "action")?.ok_or("action is required: tap, press, swipe, text, key or button.")?;
    let pixels = |key: &str| input.get(key).and_then(Value::as_f64).filter(|value| value.is_finite()).ok_or_else(|| format!("{key} is required for {action}: pixels of the last screenshot."));
    let ms = |default: u32| input.get("ms").and_then(Value::as_u64).map(|ms| ms.min(10_000) as u32).unwrap_or(default);
    let gesture = match action.as_str() {
        "tap" | "press" | "swipe" => {
            let (width, height) = devices.screen_of(env, &session.host, &session.device)?;
            let (x, y) = (pixels("x")? / f64::from(width), pixels("y")? / f64::from(height));
            match action.as_str() {
                "tap" => DeviceInput::Tap { x, y },
                "press" => DeviceInput::Press { x, y, ms: ms(800) },
                _ => DeviceInput::Swipe { from_x: x, from_y: y, to_x: pixels("toX")? / f64::from(width), to_y: pixels("toY")? / f64::from(height), ms: ms(300) },
            }
        }
        "text" => DeviceInput::Text { text: input.get("text").and_then(Value::as_str).ok_or("text is required for text.")?.to_string() },
        "key" => DeviceInput::Key {
            key: serde_json::from_value(input.get("key").cloned().unwrap_or_default()).map_err(|_| "key must be one of enter, backspace, delete, tab, escape, space, up, down, left, right.")?,
        },
        "button" => DeviceInput::Button {
            button: serde_json::from_value(input.get("button").cloned().unwrap_or_default()).map_err(|_| "button must be one of home, back, recents, lock, volume_up, volume_down.")?,
        },
        other => return Err(format!("action must be tap, press, swipe, text, key or button, not {}.", prefix(other, 32))),
    };
    devices.input(env, &session.host, &session.device, &gesture)?;
    Ok(json!({}))
}

fn close(devices: &Devices, env: &Env, thread: &str, input: &Map<String, Value>) -> Result<Value, String> {
    let state = devices.state(env);
    let host = resolve_host(&state.hosts, text(input, "hostId")?.as_deref())?;
    let id = text(input, "deviceId")?;
    let shutdown = match input.get("shutdown") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(shutdown)) => *shutdown,
        Some(_) => return Err("shutdown must be true or false.".into()),
    };
    // A device named without its host is closed on the host this thread opened it on.
    let host = match (&id, host) {
        (Some(id), None) => {
            state.sessions.iter().filter(|session| session.thread == thread && (&session.device == id || session.opened_as.as_ref() == Some(id))).map(|session| session.host.clone()).next_back()
        }
        (_, host) => host,
    };
    devices.close(env, thread, host.as_deref(), id.as_deref(), shutdown)?;
    Ok(json!({}))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::devices::model::DeviceConfigure;
    use crate::devices::tests::fixture;

    fn on(fixture: &crate::devices::tests::Fixture) -> Devices {
        let devices = Devices::default();
        devices.configure(&fixture.env, &DeviceConfigure { enabled: Some(true), agent_access: Some(true), ..Default::default() }).unwrap();
        devices
    }

    #[test]
    fn installed_cli_targets_only_the_open_local_device_and_separates_threads() {
        let mut fixture = fixture();
        let devices = on(&fixture);
        let opened = call(&devices, &fixture.env, "t1", "device_open", &json!({"platform":"android"})).unwrap();
        assert!(opened.get("agentDevice").is_none());
        let (_dir, cli) = super::super::exec::tests::fake_tools(&[("agent-device", "exit 0")]);
        fixture.env.local.path.extend(cli.path);
        let mut session = devices.state(&fixture.env).sessions.remove(0);
        session.opened_as = Some("old-avd".into());
        let first = agent_device(&fixture.env, &session).unwrap();
        assert_eq!(first["targetArgs"], json!(["--platform", "android", "--serial", "emulator-5554", "--session", first["session"]]));
        assert_eq!(first, agent_device(&fixture.env, &session).unwrap());
        session.thread = "t2".into();
        assert_ne!(first["session"], agent_device(&fixture.env, &session).unwrap()["session"]);
        session.host = "lab".into();
        assert!(agent_device(&fixture.env, &session).is_none());
        session.host = LOCAL.into();
        session.device = "--serial".into();
        assert!(agent_device(&fixture.env, &session).is_none());
        session.platform = Platform::Ios;
        session.device = "ABCDEF12-3456-7890-ABCD-EF1234567890".into();
        assert_eq!(agent_device(&fixture.env, &session).unwrap()["targetArgs"][2], "--udid");
        session.by_agent = false;
        assert!(agent_device(&fixture.env, &session).is_none());
    }

    #[test]
    fn the_tools_keep_t3_codes_names_and_shapes() {
        let fixture = fixture();
        let devices = on(&fixture);
        let listed = call(&devices, &fixture.env, "t1", "device_list", &json!({})).unwrap();
        assert_eq!(listed["hostStatuses"]["local"]["status"], "ready");
        assert_eq!(listed["hosts"][0]["kind"], "local");
        let pixel = listed["devices"].as_array().unwrap().iter().find(|device| device["id"] == "emulator-5554").unwrap();
        assert_eq!(*pixel, json!({"hostId": "local", "id": "emulator-5554", "platform": "android", "name": "Pixel 9", "version": "15", "booted": true, "physical": false}));
        assert_eq!(listed["open"], json!([]));
        let opened = call(&devices, &fixture.env, "t1", "device_open", &json!({"platform": "android"})).unwrap();
        assert_eq!(opened["device"]["id"], "emulator-5554", "the booted device of the platform");
        assert!(opened["quickStart"].as_str().unwrap().contains("device_input"));
        let state = devices.state(&fixture.env);
        assert!(state.sessions.iter().any(|session| session.by_agent && session.thread == "t1"), "the panel floats what an agent opened");
        let listed = call(&devices, &fixture.env, "t1", "device_list", &json!({"hostId": "This machine"})).unwrap();
        assert_eq!(listed["open"], json!([{"hostId": "local", "deviceId": "emulator-5554"}]));
        let shot = call(&devices, &fixture.env, "t1", "device_screenshot", &json!({})).unwrap();
        assert_eq!((shot["screenshot"]["width"].as_u64(), shot["screenshot"]["height"].as_u64()), (Some(6), Some(12)));
        assert_eq!(shot["screenshot"]["mimeType"], "image/png");
        call(&devices, &fixture.env, "t1", "device_input", &json!({"action": "tap", "x": 3, "y": 6})).unwrap();
        assert!(std::fs::read_to_string(&fixture.log).unwrap().contains("adb -s emulator-5554 shell input tap 3 6\n"));
        assert_eq!(call(&devices, &fixture.env, "t1", "device_close", &json!({"deviceId": "emulator-5554"})).unwrap(), json!({}));
        assert!(!std::fs::read_to_string(&fixture.log).unwrap().contains("emu kill"), "closing keeps it running");
    }

    #[test]
    fn an_agent_sees_and_drives_only_its_own_threads_devices() {
        let fixture = fixture();
        let devices = on(&fixture);
        call(&devices, &fixture.env, "t1", "device_open", &json!({"deviceId": "R5CT1234"})).unwrap();
        let error = call(&devices, &fixture.env, "t2", "device_screenshot", &json!({})).unwrap_err();
        assert_eq!(error, "No device is open in this thread. Call device_open first.");
        let error = call(&devices, &fixture.env, "t2", "device_input", &json!({"deviceId": "R5CT1234", "action": "tap", "x": 1, "y": 1})).unwrap_err();
        assert!(error.contains("is not open in this thread"));
        call(&devices, &fixture.env, "t1", "device_close", &json!({"shutdown": true})).unwrap();
        assert!(!std::fs::read_to_string(&fixture.log).unwrap().contains("R5CT1234 emu"), "a phone is never powered off");
    }

    #[test]
    fn unclear_requests_say_what_to_pass() {
        let fixture = fixture();
        let devices = on(&fixture);
        call(&devices, &fixture.env, "t1", "device_list", &json!({})).unwrap();
        assert_eq!(call(&devices, &fixture.env, "t1", "device_list", &json!({"hostId": "nowhere"})).unwrap_err(), "No device host nowhere. Known hosts: This machine (local).");
        assert!(call(&devices, &fixture.env, "t1", "device_open", &json!({"deviceId": "gone"})).unwrap_err().ends_with("Call device_list for current ids."));
        assert!(call(&devices, &fixture.env, "t1", "device_open", &json!({"platform": "windows"})).is_err());
        if cfg!(target_os = "macos") {
            assert_eq!(call(&devices, &fixture.env, "t1", "device_open", &json!({})).unwrap_err(), "Both iOS and Android devices are available; pass platform or deviceId.");
        }
        call(&devices, &fixture.env, "t1", "device_open", &json!({"deviceId": "emulator-5554"})).unwrap();
        assert!(call(&devices, &fixture.env, "t1", "device_input", &json!({"action": "tap", "x": 30, "y": 6})).is_err(), "a point off the screen");
        assert!(call(&devices, &fixture.env, "t1", "device_input", &json!({"action": "shake"})).is_err());
        assert!(call(&devices, &fixture.env, "t1", "device_reboot", &json!({})).is_err());
    }

    #[test]
    fn the_socket_answers_one_request_a_connection() {
        let dir = tempfile::tempdir().unwrap();
        let socket = socket_path(dir.path());
        listen(&socket, |token, tool, input| if token == "right" { Ok(json!({"tool": tool, "input": input})) } else { Err(ACCESS_OFF.into()) }).unwrap();
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&socket).unwrap().permissions()) & 0o777, 0o600);
        assert_eq!(super::super::mcp::forward(Some(&socket), "right", "device_list", &json!({"hostId": "local"})).unwrap(), json!({"tool": "device_list", "input": {"hostId": "local"}}));
        assert_eq!(super::super::mcp::forward(Some(&socket), "wrong", "device_list", &json!({})).unwrap_err(), ACCESS_OFF);
    }
}
