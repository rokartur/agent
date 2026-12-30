//! A tab's page driven over DevTools for an agent, away from the page's own scripts: a bot's in `bots::computer` and a
//! session's in `automation`.

use std::time::{Duration, Instant};

use crate::shell::AppHandle;
use crate::shell::task::block_on;
use serde_json::{Value, json};

/// A page has this long to load before a read goes on without it.
const LOAD: Duration = Duration::from_secs(15);

pub(crate) struct Page<'a> {
    app: &'a AppHandle,
    id: String,
    /// The world its functions run in, which the page's own scripts do not see.
    world: &'static str,
    /// Why nothing may be done to the page any more, asked before each request.
    guard: Option<Box<dyn Fn() -> Result<(), String> + 'a>>,
}

/// The modifier keys as `Input` counts them.
pub(crate) const ALT: u8 = 1;
pub(crate) const CONTROL: u8 = 2;
pub(crate) const META: u8 = 4;
pub(crate) const SHIFT: u8 = 8;

impl<'a> Page<'a> {
    pub(crate) fn new(app: &'a AppHandle, id: String, world: &'static str) -> Page<'a> {
        Page { app, id, world, guard: None }
    }

    /// The same page for as long as `guard` lets it be driven.
    pub(crate) fn guarded(self, guard: impl Fn() -> Result<(), String> + 'a) -> Page<'a> {
        Page { guard: Some(Box::new(guard)), ..self }
    }

    pub(crate) fn allowed(&self) -> Result<(), String> {
        self.guard.as_ref().map_or(Ok(()), |guard| guard())
    }

    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn cdp(&self, method: &str, params: Value) -> Result<Value, String> {
        self.allowed()?;
        self.settling(method, params)
    }

    /// `cdp` for what ends something begun in the page, which is due whoever has the tab by now.
    pub(crate) fn settling(&self, method: &str, params: Value) -> Result<Value, String> {
        block_on(super::call_page(self.app, &self.id, method, params, super::cdp::TIMEOUT))
    }

    pub(crate) fn cdp_within(&self, method: &str, params: Value, limit: Duration) -> Result<Value, String> {
        self.allowed()?;
        block_on(super::call_page(self.app, &self.id, method, params, limit))
    }

    /// Calls `function` in a world of the page the page's scripts cannot reach.
    pub(crate) fn run(&self, function: &str, arguments: &[Value]) -> Result<Value, String> {
        Ok(self.call(function, arguments, true)?["value"].clone())
    }

    /// `run` for a function that gives an element: the object DevTools knows it by.
    pub(crate) fn object(&self, function: &str, arguments: &[Value]) -> Result<Option<String>, String> {
        Ok(self.call(function, arguments, false)?["objectId"].as_str().map(str::to_string))
    }

    fn call(&self, function: &str, arguments: &[Value], by_value: bool) -> Result<Value, String> {
        let tree = self.cdp("Page.getFrameTree", json!({}))?;
        let frame = tree["frameTree"]["frame"]["id"].as_str().ok_or("The page has no frame.")?;
        let world = self.cdp("Page.createIsolatedWorld", json!({ "frameId": frame, "worldName": self.world }))?;
        let context = world["executionContextId"].as_i64().ok_or("The page cannot be read.")?;
        let arguments: Vec<Value> = arguments.iter().map(|value| json!({ "value": value })).collect();
        let called = self.cdp("Runtime.callFunctionOn", json!({ "functionDeclaration": function, "executionContextId": context, "arguments": arguments, "returnByValue": by_value }))?;
        if called.get("exceptionDetails").is_some() {
            return Err("The page changed meanwhile. Read it again.".into());
        }
        Ok(called["result"].clone())
    }

    /// Waits for the page to load, at most `LOAD`.
    pub(crate) fn settle(&self) {
        let until = Instant::now() + LOAD;
        // A click's navigation starts a moment after it.
        std::thread::sleep(Duration::from_millis(300));
        while Instant::now() < until {
            // WebView2 stands at a blank page, which is complete, until the first one comes.
            if !super::loading(self.app, &self.id) && self.run("function () { return document.readyState; }", &[]).is_ok_and(|state| state == "complete") {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    /// Moves the pointer to `at`, in the page's own pixels, so the user's zoom changes nothing.
    pub(crate) fn hover(&self, at: &Value) -> Result<(), String> {
        self.mouse("mouseMoved", at, "none", 0, 0)
    }

    pub(crate) fn mouse(&self, kind: &str, at: &Value, button: &str, buttons: u8, clicks: u64) -> Result<(), String> {
        self.cdp("Input.dispatchMouseEvent", self.pointer(kind, at, button, buttons, clicks)).map(drop)
    }

    /// Lets go of `button`.
    pub(crate) fn release(&self, at: &Value, button: &str, clicks: u64) -> Result<(), String> {
        self.settling("Input.dispatchMouseEvent", self.pointer("mouseReleased", at, button, 0, clicks)).map(drop)
    }

    fn pointer(&self, kind: &str, at: &Value, button: &str, buttons: u8, clicks: u64) -> Value {
        // DevTools counts the zoom in, but not that a device's size is drawn smaller.
        let drawn = super::drawn(self.app, &self.id);
        let place = |side: &str| at[side].as_f64().unwrap_or_default() * drawn;
        json!({ "type": kind, "x": place("x"), "y": place("y"), "button": button, "buttons": buttons, "clickCount": clicks })
    }

    /// What follows a press: letting go, unless a dialog of the page came of the press and holds it. A tab that
    /// changed hands meanwhile is not left with a button or a key held.
    pub(crate) fn let_go(&self, pressed: Result<(), String>, up: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        if pressed.is_ok() || self.allowed().is_err() {
            return pressed.and(up());
        }
        pressed
    }

    pub(crate) fn click(&self, at: &Value, button: &str, clicks: u64) -> Result<(), String> {
        let held = match button {
            "right" => 2,
            "middle" => 4,
            _ => 1,
        };
        self.hover(at)?;
        for click in 1..=clicks {
            self.allowed()?;
            self.let_go(self.mouse("mousePressed", at, button, held, click), || self.release(at, button, click))?;
        }
        Ok(())
    }

    /// Presses and lets go of `key`, by its `KeyboardEvent.key` name, with `modifiers` held.
    pub(crate) fn key(&self, key: &str, modifiers: u8) -> Result<(), String> {
        let [down, up] = strokes(key, modifiers).ok_or("This key cannot be pressed.")?;
        self.allowed()?;
        self.let_go(self.cdp("Input.dispatchKeyEvent", down).map(drop), || self.settling("Input.dispatchKeyEvent", up).map(drop))
    }
}

/// The two events of a key press; None for a name no key has.
fn strokes(key: &str, modifiers: u8) -> Option<[Value; 2]> {
    let named = match key {
        "Enter" => (13, "\r"),
        "Escape" => (27, ""),
        "Tab" => (9, ""),
        "Backspace" => (8, ""),
        "Delete" => (46, ""),
        "Insert" => (45, ""),
        "ArrowUp" => (38, ""),
        "ArrowDown" => (40, ""),
        "ArrowLeft" => (37, ""),
        "ArrowRight" => (39, ""),
        "PageUp" => (33, ""),
        "PageDown" => (34, ""),
        "Home" => (36, ""),
        "End" => (35, ""),
        "Space" => (32, " "),
        "Shift" => (16, ""),
        "Control" => (17, ""),
        "Alt" => (18, ""),
        "Meta" => (91, ""),
        _ => (0, ""),
    };
    let mut characters = key.chars();
    let (code, name, number, text) = if named.0 != 0 {
        (key.to_string(), if key == "Space" { " " } else { key }.to_string(), named.0, named.1.to_string())
    } else if let Some(number) = key.strip_prefix('F').and_then(|number| number.parse::<u32>().ok()).filter(|number| (1..=12).contains(number)) {
        (key.to_string(), key.to_string(), 111 + number, String::new())
    } else if let (Some(character), None) = (characters.next(), characters.next()) {
        let upper = character.to_ascii_uppercase();
        let code = match upper {
            'A'..='Z' => format!("Key{upper}"),
            '0'..='9' => format!("Digit{upper}"),
            ' ' => "Space".to_string(),
            _ => String::new(),
        };
        (code, key.to_string(), if upper.is_ascii_alphanumeric() || upper == ' ' { u32::from(upper) } else { 0 }, key.to_string())
    } else {
        return None;
    };
    // A shortcut types nothing.
    let text = if modifiers & (CONTROL | META | ALT) != 0 { "" } else { text.as_str() };
    let mut down = json!({ "type": if text.is_empty() { "rawKeyDown" } else { "keyDown" }, "key": name, "code": code, "windowsVirtualKeyCode": number, "modifiers": modifiers });
    if !text.is_empty() {
        down["text"] = json!(text);
    }
    // On macOS the system turns these into commands before a page sees the key; one pressed here says so itself.
    if cfg!(target_os = "macos") && modifiers & META != 0 {
        let command = match (key.to_ascii_lowercase().as_str(), modifiers & SHIFT != 0) {
            ("a", _) => "selectAll",
            ("c", _) => "copy",
            ("x", _) => "cut",
            ("v", _) => "paste",
            ("z", false) => "undo",
            ("z", true) => "redo",
            _ => "",
        };
        if !command.is_empty() {
            down["commands"] = json!([command]);
        }
    }
    let up = json!({ "type": "keyUp", "key": name, "code": code, "windowsVirtualKeyCode": number, "modifiers": modifiers });
    Some([down, up])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_types_what_it_is_unless_a_shortcut_is_held() {
        let down = |key: &str, modifiers: u8| strokes(key, modifiers).unwrap()[0].clone();
        assert_eq!((down("a", 0)["text"].clone(), down("a", 0)["code"].clone(), down("a", 0)["type"].clone()), (json!("a"), json!("KeyA"), json!("keyDown")));
        assert_eq!((down("a", CONTROL).get("text"), down("a", CONTROL)["type"].clone()), (None, json!("rawKeyDown")));
        assert_eq!((down("Enter", 0)["text"].clone(), down("Enter", 0)["windowsVirtualKeyCode"].clone()), (json!("\r"), json!(13)));
        assert_eq!((down("F5", 0)["windowsVirtualKeyCode"].clone(), down(" ", 0)["code"].clone(), down("Space", 0)["key"].clone()), (json!(116), json!("Space"), json!(" ")));
        assert_eq!(down("ł", 0)["text"], "ł");
        assert!(strokes("Hyper", 0).is_none() && strokes("F13", 0).is_none() && strokes("", 0).is_none());
        #[cfg(target_os = "macos")]
        assert_eq!(down("a", META)["commands"], json!(["selectAll"]));
    }
}
