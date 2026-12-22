//! The browser and the device a bot has to itself. The browser is a tab of the main window in a profile of the bot's
//! own, so its sign-ins meet neither the user's nor another bot's; the device is the one the user chose on the bot's
//! page, on this computer or on a device host. The user watches both there, and takes them over: from then on the
//! bot's tools are refused until the user hands them back.

use std::time::Duration;

use ade_core::bots::Bot;
use serde_json::{Value, json};
use tauri::AppHandle;
use tauri::async_runtime::block_on;

use super::state;
use crate::{browser, devices};

const TAKEN: &str = "The user has taken over the browser and the device. End your turn, or do what needs neither; the user hands them back when done.";
/// The longest page text one read gives.
const MAX_TEXT: usize = 30_000;
/// A page has this long to load before a read goes on without it.
const LOAD: Duration = Duration::from_secs(15);
/// The world the page's own scripts do not see.
const WORLD: &str = "ade-bot";

/// Lists what can be used on the page and keeps the elements for `POINT`.
const READ: &str = r#"function () {
  const shown = (e) => { const r = e.getBoundingClientRect(); const s = getComputedStyle(e); return r.width > 0 && r.height > 0 && s.visibility !== "hidden" && s.display !== "none"; };
  const name = (e) => (e.getAttribute("aria-label") || (e.labels && e.labels[0] && e.labels[0].innerText) || e.innerText || e.getAttribute("placeholder") || e.getAttribute("title") || e.getAttribute("alt") || e.name || "").trim().replace(/\s+/g, " ").slice(0, 160);
  const found = [...document.querySelectorAll("a[href],button,input,textarea,select,summary,[role=button],[role=link],[role=tab],[role=menuitem],[role=checkbox],[role=option],[role=combobox],[contenteditable=true]")].filter((e) => shown(e) && e.type !== "hidden").slice(0, 300);
  globalThis.__adeElements = found;
  return {
    url: location.href, title: document.title, text: (document.body ? document.body.innerText : "").slice(0, 200000),
    elements: found.map((e, i) => {
      const it = { element: i + 1, tag: e.tagName.toLowerCase(), name: name(e) };
      if (e.type) it.type = e.type;
      if (e.disabled) it.disabled = true;
      if (e.type === "checkbox" || e.type === "radio") it.checked = e.checked;
      else if (e.type !== "password" && typeof e.value === "string" && e.value) it.value = e.value.slice(0, 200);
      return it;
    }),
  };
}"#;

/// Where an element is, once it is scrolled into sight; `focus` also puts the cursor in it with its text selected.
const POINT: &str = r#"function (n, focus) {
  const e = (globalThis.__adeElements || [])[n - 1];
  if (!e || !e.isConnected) return { gone: true };
  e.scrollIntoView({ block: "center", inline: "center" });
  if (focus) {
    e.focus();
    if (e.select) e.select();
    else if (e.isContentEditable) getSelection().selectAllChildren(e);
  }
  const r = e.getBoundingClientRect();
  return { x: r.left + r.width / 2, y: r.top + r.height / 2, secret: e.type === "password", select: e.tagName === "SELECT", field: e.isContentEditable || e.tagName === "TEXTAREA" || (e.tagName === "INPUT" && !["button", "submit", "checkbox", "radio", "file", "image", "reset"].includes(e.type)) };
}"#;

/// Chooses the option of a list by its text or value.
const SELECT: &str = r#"function (n, wanted) {
  const e = (globalThis.__adeElements || [])[n - 1];
  const option = [...e.options].find((o) => o.value === wanted || o.text.trim().toLowerCase() === wanted.trim().toLowerCase());
  if (!option) return { options: [...e.options].slice(0, 50).map((o) => o.text.trim()) };
  e.value = option.value;
  e.dispatchEvent(new Event("input", { bubbles: true }));
  e.dispatchEvent(new Event("change", { bubbles: true }));
  return {};
}"#;

/// The bot's tab: an id made from the bot's, in the form the window's page makes them.
fn tab_id(bot: &str) -> String {
    let hash = ring::digest::digest(&ring::digest::SHA256, format!("ade-bot:{bot}").as_bytes());
    let hex: String = hash.as_ref()[..16].iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

fn profile(bot: &str) -> String {
    format!("bot-{}", bot.to_ascii_lowercase())
}

/// The id of the bot's tab, for the bot's page to place. The user may open `url` there, to sign in for the bot.
pub fn tab(app: &AppHandle, bot: &str, url: &str) -> Result<String, String> {
    state(app).load()?.bot(bot)?;
    let id = tab_id(bot);
    if !url.is_empty() {
        block_on(browser::open_for_bot(app, &id, url.into(), profile(bot)))?;
    }
    Ok(if browser::has_bot_tab(app, &id) { id } else { String::new() })
}

pub fn call(app: &AppHandle, bot: &Bot, tool: &str, input: &Value) -> Result<Value, String> {
    if bot.computer.taken {
        return Err(TAKEN.into());
    }
    if tool.starts_with("device_") {
        return device(app, bot, tool, input);
    }
    let page = Page { app, id: tab_id(&bot.id) };
    if tool == "browser_open" {
        let url = input["url"].as_str().unwrap_or_default().trim().to_string();
        if !url.starts_with("https://") && !url.starts_with("http://") {
            return Err("Give an http or https address.".into());
        }
        block_on(browser::open_for_bot(app, &page.id, url, profile(&bot.id)))?;
        page.settle();
        let seen = page.run(READ, &[])?;
        return Ok(json!({ "url": seen["url"], "title": seen["title"], "message": "Opened. Read it with browser_read." }));
    }
    if !browser::has_bot_tab(app, &page.id) {
        return Err("No page is open. Open one with browser_open.".into());
    }
    match tool {
        "browser_read" => {
            page.settle();
            let mut seen = page.run(READ, &[])?;
            let text = seen["text"].as_str().unwrap_or_default();
            if text.len() > MAX_TEXT {
                seen["text"] = json!(format!("{}\n[cut]", &text[..text.floor_char_boundary(MAX_TEXT)]));
            }
            Ok(seen)
        }
        "browser_screenshot" => {
            page.settle();
            let shot = page.cdp("Page.captureScreenshot", json!({ "format": "png", "fromSurface": true }))?;
            Ok(json!({ "image": { "data": shot["data"], "mimeType": "image/png" } }))
        }
        "browser_click" => {
            let at = page.point(input, false)?;
            page.click(&at)?;
            page.settle();
            page.after("Clicked.")
        }
        "browser_type" => {
            let at = page.point(input, true)?;
            if at["secret"] == true {
                return Err("This is a password field. Ask the user to take over the browser and sign in.".into());
            }
            let text = input["text"].as_str().unwrap_or_default();
            if at["select"] == true {
                let chosen = page.run(SELECT, &[input["element"].clone(), json!(text)])?;
                if chosen["options"].is_array() {
                    return Err(format!("The list has no \"{text}\". It has: {}.", chosen["options"]));
                }
                return page.after("Chosen.");
            }
            if at["field"] != true {
                return Err("This element takes no text.".into());
            }
            if text.is_empty() {
                page.key("Backspace")?;
            } else {
                page.cdp("Input.insertText", json!({ "text": text }))?;
            }
            if input["submit"] == true {
                page.key("Enter")?;
                page.settle();
            }
            page.after("Typed.")
        }
        "browser_key" => {
            page.key(input["key"].as_str().unwrap_or_default())?;
            page.settle();
            page.after("Pressed.")
        }
        other => Err(format!("No tool {other}.")),
    }
}

struct Page<'a> {
    app: &'a AppHandle,
    id: String,
}

impl Page<'_> {
    fn cdp(&self, method: &str, params: Value) -> Result<Value, String> {
        block_on(browser::call_bot_tab(self.app, &self.id, method, params))
    }

    /// Calls `function` in a world of the page the page's scripts cannot reach.
    fn run(&self, function: &str, arguments: &[Value]) -> Result<Value, String> {
        let tree = self.cdp("Page.getFrameTree", json!({}))?;
        let frame = tree["frameTree"]["frame"]["id"].as_str().ok_or("The page has no frame.")?;
        let world = self.cdp("Page.createIsolatedWorld", json!({ "frameId": frame, "worldName": WORLD }))?;
        let context = world["executionContextId"].as_i64().ok_or("The page cannot be read.")?;
        let arguments: Vec<Value> = arguments.iter().map(|value| json!({ "value": value })).collect();
        let called = self.cdp("Runtime.callFunctionOn", json!({ "functionDeclaration": function, "executionContextId": context, "arguments": arguments, "returnByValue": true }))?;
        if called.get("exceptionDetails").is_some() {
            return Err("The page changed meanwhile. Read it again.".into());
        }
        Ok(called["result"]["value"].clone())
    }

    /// Waits for the page to load, at most `LOAD`.
    fn settle(&self) {
        let until = std::time::Instant::now() + LOAD;
        // A click's navigation starts a moment after it.
        std::thread::sleep(Duration::from_millis(300));
        while std::time::Instant::now() < until {
            if self.run("function () { return document.readyState; }", &[]).is_ok_and(|state| state == "complete") {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    fn point(&self, input: &Value, focus: bool) -> Result<Value, String> {
        let at = self.run(POINT, &[input["element"].clone(), json!(focus)])?;
        if at["gone"] == true || !at["x"].is_number() { Err("This element is gone. Read the page again.".into()) } else { Ok(at) }
    }

    fn click(&self, at: &Value) -> Result<(), String> {
        // Both sides count in the page's own pixels, so the user's zoom changes nothing.
        for (kind, buttons) in [("mouseMoved", 0), ("mousePressed", 1), ("mouseReleased", 0)] {
            let button = if kind == "mouseMoved" { "none" } else { "left" };
            self.cdp("Input.dispatchMouseEvent", json!({ "type": kind, "x": at["x"], "y": at["y"], "button": button, "buttons": buttons, "clickCount": u8::from(kind != "mouseMoved") }))?;
        }
        Ok(())
    }

    fn key(&self, key: &str) -> Result<(), String> {
        let (code, text) = match key {
            "Enter" => (13, "\r"),
            "Escape" => (27, ""),
            "Tab" => (9, ""),
            "Backspace" => (8, ""),
            "ArrowUp" => (38, ""),
            "ArrowDown" => (40, ""),
            "PageUp" => (33, ""),
            "PageDown" => (34, ""),
            _ => return Err("This key cannot be pressed.".into()),
        };
        let mut down = json!({ "type": if text.is_empty() { "rawKeyDown" } else { "keyDown" }, "key": key, "code": key, "windowsVirtualKeyCode": code });
        if !text.is_empty() {
            down["text"] = json!(text);
        }
        self.cdp("Input.dispatchKeyEvent", down)?;
        self.cdp("Input.dispatchKeyEvent", json!({ "type": "keyUp", "key": key, "code": key, "windowsVirtualKeyCode": code })).map(drop)
    }

    /// Where the page is after an action.
    fn after(&self, message: &str) -> Result<Value, String> {
        let at = self.run("function () { return { url: location.href, title: document.title }; }", &[]).unwrap_or_default();
        Ok(json!({ "message": message, "url": at["url"], "title": at["title"] }))
    }
}

fn device(app: &AppHandle, bot: &Bot, tool: &str, input: &Value) -> Result<Value, String> {
    if bot.computer.device.is_empty() {
        return Err("The user has given you no device. Ask for one: it is chosen on your page in Agent.".into());
    }
    // Whatever the call names, it reaches this one device.
    let mut input = input.clone();
    input["deviceId"] = json!(bot.computer.device);
    if !bot.computer.host.is_empty() {
        input["hostId"] = json!(bot.computer.host);
    }
    let mut result = devices::call_for_bot(app, &format!("bot-{}", bot.id), tool, &input)?;
    if let Some(shot) = result.get_mut("screenshot").map(Value::take) {
        result = json!({ "width": shot["width"], "height": shot["height"], "image": { "data": shot["data"], "mimeType": shot["mimeType"] } });
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_bot_has_a_tab_and_a_profile_of_its_own() {
        let id = tab_id("one");
        assert_eq!((id.len(), id.matches('-').count()), (36, 4));
        assert_eq!(id, tab_id("one"));
        assert_ne!(id, tab_id("two"));
        assert_ne!(profile("one"), profile("two"));
    }
}
