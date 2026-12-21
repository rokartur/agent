//! The client-access methods of Agent's Home Screen widgets, without Tauri: who may call which, and what a caller
//! sees of a widget's session link. A device (the owner's phone or tablet) lists, taps and deletes widgets, like T3
//! Code's `homeWidgets.subscribe`, `applyEdits` and `delete`; an app outside Agent, paired as an agent, sets, lists and
//! deletes its own widgets, like `t3_widget_*`, behind the `home_widgets` flag. `device.rs` plugs this into
//! `client_access::extend`, whose gate has already checked the caller's kind and scope.

use super::store::{self, Error};
use serde_json::{Value, json};
use std::path::Path;

/// The event a device's stream gets when the store changes; its data is always `{}`.
pub const EVENT: &str = "widgets";
/// What `widget_set` tells an app, as T3 Code's `t3_widget_set` tells an agent where its widget shows.
pub const PLACEMENT: &str =
    "Saved. On a phone or tablet paired with this computer, the user adds it to Agent's Home Screen from Settings → Widgets and finds it by title. It updates whenever the device syncs.";

/// Who calls, by the kind the gate recorded when it paired the client.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// The owner's phone or tablet.
    Device,
    /// An app outside Agent, paired as an agent (external MCP).
    App,
}

pub struct Caller<'a> {
    pub kind: Kind,
    /// The paired client's id, given by the gate: the author of what an app sets.
    pub client: &'a str,
}

/// How the CLI session a widget links to (`threadId`) looks to the caller.
#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    /// The window's session of this id, which the caller may see.
    Shared(String),
    /// A session the caller may not see, such as a private one: the widget is hidden from it.
    Hidden,
    /// No session of the window: the widget shows without a link.
    Unknown,
}

/// Why a call failed: the caller's input (400 invalid), or a store this version cannot write (409).
#[derive(Debug, PartialEq)]
pub enum Fail {
    Params(String),
    Refused(String),
}

/// One method and who may call it.
#[derive(Debug, PartialEq)]
pub struct Row {
    pub name: &'static str,
    /// `orchestration:operate`; otherwise `orchestration:read`.
    pub operate: bool,
    pub device: bool,
    pub agent: bool,
}

/// The methods. A device's are always there, as T3 Code's RPC is; `home_widgets` adds an app's, as T3 Code's flag adds
/// the `t3_widget_*` tools.
pub fn rows(flag: bool) -> Vec<Row> {
    let mut rows = vec![
        Row { name: "widgets_list", operate: false, device: true, agent: flag },
        Row { name: "widget_apply_edits", operate: true, device: true, agent: false },
        Row { name: "widget_delete", operate: true, device: true, agent: flag },
    ];
    if flag {
        rows.push(Row { name: "widget_set", operate: true, device: false, agent: true });
    }
    rows
}

/// T3 Code's `T3CODE_FEATURE_FLAGS` rule, as the CLI reads `AGENT_FEATURE_FLAGS`: a comma-separated list in which a
/// bare name turns a flag on and `name=value` sets it, the last entry winning; a value that is not a boolean leaves
/// the flag off.
pub fn flag_on(list: Option<&str>) -> bool {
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

/// Whether the answer of `method` says the store changed, so devices should read the list again: a tap on a widget
/// that is gone, or on an element that changed, applies nothing.
pub fn changed(method: &str, answer: &Value) -> bool {
    match method {
        "widget_set" | "widget_delete" => true,
        "widget_apply_edits" => answer["applied"].as_u64().is_some_and(|applied| applied > 0),
        _ => false,
    }
}

/// The link of CLI session `cli` among the window's sessions, as (window id, the agent's own session id), where
/// `shared` is the gate's rule for whether the caller may see a window session. A CLI session two window sessions
/// share is hidden when the caller may not see either.
pub fn link_of<'a>(sessions: impl IntoIterator<Item = (&'a str, &'a str)>, cli: &str, shared: impl Fn(&str) -> bool) -> Link {
    if cli.is_empty() {
        return Link::Unknown;
    }
    let mut link = Link::Unknown;
    for (window, agent) in sessions {
        if agent != cli {
            continue;
        }
        if !shared(window) {
            return Link::Hidden;
        }
        if link == Link::Unknown {
            link = Link::Shared(window.to_string());
        }
    }
    link
}

/// Runs `method` for `caller`. `link` says how a CLI session looks to the caller; `now` is Unix milliseconds.
pub fn call(path: &Path, method: &str, params: &Value, caller: &Caller, link: &dyn Fn(&str) -> Link, now: u64) -> Result<Value, Fail> {
    // A widget's link as stored; one to a session the caller may not see hides the widget.
    let visible = |widget: &Value| widget["threadId"].as_str().is_none_or(|cli| link(cli) != Link::Hidden);
    let own = |widget: &Value| widget["clientId"] == caller.client;
    match (method, caller.kind) {
        ("widgets_list", kind) => {
            let widgets = store::list(path, kind == Kind::Device)?;
            let widgets: Vec<Value> = widgets.into_iter().filter(|widget| visible(widget)).map(|widget| shown(widget, link)).collect();
            Ok(json!({"widgets": widgets}))
        }
        ("widget_apply_edits", Kind::Device) => {
            let (id, edits) = store::edits(params).map_err(Fail::Params)?;
            let (applied, version) = store::apply_edits(path, &id, &edits, visible, now)?;
            Ok(match version {
                Some(version) => json!({"applied": applied, "updatedAt": version}),
                None => json!({"applied": applied}),
            })
        }
        ("widget_delete", kind) => {
            let id = store::id_of(&params["id"]).map_err(Fail::Params)?;
            match kind {
                Kind::Device => store::delete(path, &id, visible)?,
                Kind::App => store::delete(path, &id, own)?,
            }
            Ok(json!({"id": id}))
        }
        ("widget_set", Kind::App) => {
            let id = match &params["id"] {
                Value::Null => None,
                id => Some(store::id_of(id).map_err(Fail::Params)?),
            };
            let content = store::content(params, true).map_err(Fail::Params)?;
            let widget = store::set_by_app(path, id.as_deref(), content, caller.client, now)?;
            Ok(json!({"widget": shown(widget, link), "placement": PLACEMENT}))
        }
        (method, _) => Err(Fail::Params(format!("{method} is not a widget method this client may call."))),
    }
}

/// A widget as a caller gets it: the window's id for its session, and nothing about who set it.
fn shown(mut widget: Value, link: &dyn Fn(&str) -> Link) -> Value {
    let linked = widget["threadId"].as_str().map(link);
    if let Some(fields) = widget.as_object_mut() {
        fields.remove("clientId");
        fields.remove("threadId");
        if let Some(Link::Shared(window)) = linked {
            fields.insert("threadId".into(), window.into());
        }
    }
    widget
}

impl From<Error> for Fail {
    fn from(error: Error) -> Fail {
        match error {
            Error::Invalid(message) => Fail::Params(message),
            Error::Store(message) => Fail::Refused(message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn store_at(name: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("ade-widget-methods-{}-{name}", std::process::id()));
        _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".agents")).unwrap();
        let path = store::path(&home);
        std::fs::write(
            &path,
            json!({"version": 1, "widgets": [
                {"id": "home-widget:shared", "title": "Build", "threadId": "cli-shared", "createdAt": "2026-12-01T00:00:00.000Z", "updatedAt": "2026-12-03T00:00:00.000Z",
                 "elements": [{"type": "chart"}, {"type": "counter", "label": "Runs", "value": 1}, {"type": "button", "label": "Again", "action": {"type": "prompt", "text": "run it again"}}]},
                {"id": "home-widget:private", "title": "Secret", "threadId": "cli-private", "createdAt": "2026-12-01T00:00:00.000Z", "updatedAt": "2026-12-02T00:00:00.000Z",
                 "elements": [{"type": "counter", "label": "Runs", "value": 1}]},
                {"id": "home-widget:gone", "title": "Old", "threadId": "cli-gone", "createdAt": "2026-12-01T00:00:00.000Z", "updatedAt": "2026-12-01T00:00:00.000Z",
                 "elements": [{"type": "text", "text": "x"}]},
                {"id": "home-widget:app", "title": "Feed", "clientId": "app-1", "createdAt": "2026-12-01T00:00:00.000Z", "updatedAt": "2026-11-30T00:00:00.000Z",
                 "elements": [{"type": "button", "label": "Open", "action": {"type": "url", "url": "https://example.com"}}]}
            ]})
            .to_string(),
        )
        .unwrap();
        path
    }

    fn links(cli: &str) -> Link {
        match cli {
            "cli-shared" => Link::Shared("window-1".into()),
            "cli-private" => Link::Hidden,
            _ => Link::Unknown,
        }
    }

    const DEVICE: Caller = Caller { kind: Kind::Device, client: "phone-1" };
    const APP: Caller = Caller { kind: Kind::App, client: "app-1" };
    const OTHER_APP: Caller = Caller { kind: Kind::App, client: "app-2" };

    fn ids(listed: &Value) -> Vec<&str> {
        listed["widgets"].as_array().unwrap().iter().map(|widget| widget["id"].as_str().unwrap()).collect()
    }

    #[test]
    fn a_device_has_its_methods_always_and_an_app_only_behind_the_flag() {
        let row = |name, operate, device, agent| Row { name, operate, device, agent };
        assert_eq!(rows(false), [row("widgets_list", false, true, false), row("widget_apply_edits", true, true, false), row("widget_delete", true, true, false)]);
        assert_eq!(rows(true), [row("widgets_list", false, true, true), row("widget_apply_edits", true, true, false), row("widget_delete", true, true, true), row("widget_set", true, false, true)]);
        let id = json!({"id": "home-widget:1"});
        assert!(changed("widget_set", &json!({"widget": id, "placement": PLACEMENT})) && changed("widget_delete", &id));
        assert!(changed("widget_apply_edits", &json!({"applied": 2, "updatedAt": "2026-12-03T00:00:00.001Z"})));
        assert!(!changed("widget_apply_edits", &json!({"applied": 0})) && !changed("widgets_list", &json!({"widgets": []})));
        assert!(flag_on(Some("secret_providers,home_widgets")) && !flag_on(Some("home_widgets=off")) && !flag_on(None));
    }

    #[test]
    fn a_window_session_links_only_when_the_caller_may_see_it() {
        let sessions = [("window-1", "cli-1"), ("window-2", "cli-2"), ("window-3", "cli-2")];
        let shared = |id: &str| id != "window-3";
        assert_eq!(link_of(sessions, "cli-1", shared), Link::Shared("window-1".into()));
        assert_eq!(link_of(sessions, "cli-2", shared), Link::Hidden, "one of the two is not the caller's to see");
        assert_eq!(link_of(sessions, "cli-9", shared), Link::Unknown);
        assert_eq!(link_of(sessions, "", shared), Link::Unknown, "a session the agent never named matches nothing");
    }

    #[test]
    fn a_device_lists_what_it_may_see_with_window_links_and_every_place() {
        let path = store_at("device-list");
        let listed = call(&path, "widgets_list", &json!({}), &DEVICE, &links, 1).unwrap();
        assert_eq!(ids(&listed), ["home-widget:shared", "home-widget:gone", "home-widget:app"], "newest first, without the private session's");
        let widgets = listed["widgets"].as_array().unwrap();
        assert_eq!(widgets[0]["threadId"], "window-1", "the window's id, not the CLI's");
        assert_eq!(widgets[0]["elements"][0], json!({"type": "unknown"}), "indices match the file");
        assert!(widgets[1].get("threadId").is_none(), "a session the window does not have is no link");
        assert!(widgets.iter().all(|widget| widget.get("clientId").is_none()), "who set a widget is not shown");
        assert!(!listed.to_string().contains("cli-"), "no CLI session id reaches a device");
    }

    #[test]
    fn an_app_lists_what_it_may_see_and_what_it_can_draw() {
        let path = store_at("app-list");
        let listed = call(&path, "widgets_list", &json!({}), &APP, &links, 1).unwrap();
        assert_eq!(ids(&listed), ["home-widget:shared", "home-widget:gone", "home-widget:app"]);
        assert_eq!(listed["widgets"][0]["elements"].as_array().unwrap().len(), 2, "T3 Code leaves out what it cannot draw");
        assert!(!listed.to_string().contains("clientId") && !listed.to_string().contains("cli-"));
    }

    #[test]
    fn a_device_taps_only_widgets_it_may_see() {
        let path = store_at("taps");
        let tap = |id: &str| json!({"id": id, "items": [], "counters": [{"element": 1, "label": "Runs", "value": 4}]});
        assert_eq!(call(&path, "widget_apply_edits", &tap("home-widget:shared"), &DEVICE, &links, 1).unwrap(), json!({"applied": 1, "updatedAt": "2026-12-03T00:00:00.001Z"}));
        let private = tap("home-widget:private");
        let private = json!({"id": private["id"], "items": [], "counters": [{"element": 0, "label": "Runs", "value": 4}]});
        assert_eq!(call(&path, "widget_apply_edits", &private, &DEVICE, &links, 1).unwrap(), json!({"applied": 0}), "a hidden widget takes no taps");
        assert_eq!(call(&path, "widget_apply_edits", &tap("home-widget:none"), &DEVICE, &links, 1).unwrap(), json!({"applied": 0}));
        assert!(matches!(call(&path, "widget_apply_edits", &json!({"id": "home-widget:shared"}), &DEVICE, &links, 1), Err(Fail::Params(_))));
        assert!(matches!(call(&path, "widget_apply_edits", &tap("home-widget:app"), &APP, &links, 1), Err(Fail::Params(_))), "taps are a device's");
    }

    #[test]
    fn a_device_deletes_any_widget_it_may_see_and_an_app_only_its_own() {
        let path = store_at("delete");
        let delete = |id: &str, caller: &Caller| call(&path, "widget_delete", &json!({"id": id}), caller, &links, 1);
        assert_eq!(delete("home-widget:private", &DEVICE), Err(Fail::Params("No Home Screen widget has id home-widget:private.".into())));
        assert_eq!(delete("home-widget:shared", &APP), Err(Fail::Params("No Home Screen widget has id home-widget:shared.".into())));
        assert_eq!(delete("home-widget:app", &OTHER_APP), Err(Fail::Params("No Home Screen widget has id home-widget:app.".into())));
        assert_eq!(delete("home-widget:app", &APP), Ok(json!({"id": "home-widget:app"})));
        assert_eq!(delete("home-widget:shared", &DEVICE), Ok(json!({"id": "home-widget:shared"})));
        assert_eq!(ids(&call(&path, "widgets_list", &json!({}), &DEVICE, &links, 1).unwrap()), ["home-widget:gone"]);
    }

    #[test]
    fn an_app_sets_only_links_and_never_a_session() {
        let path = store_at("set");
        let widget = |action: Value| json!({"title": "Status", "elements": [{"type": "button", "label": "Open", "action": action}], "threadId": "cli-shared", "clientId": "app-9"});
        let made = call(&path, "widget_set", &widget(json!({"type": "url", "url": "https://example.com/status"})), &APP, &links, 1_000).unwrap();
        assert_eq!(made["placement"], PLACEMENT);
        let id = made["widget"]["id"].as_str().unwrap().to_string();
        assert!(made["widget"].get("threadId").is_none() && made["widget"].get("clientId").is_none(), "{made}");
        let stored: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let mine = stored["widgets"].as_array().unwrap().iter().find(|widget| widget["id"] == id.as_str()).unwrap();
        assert_eq!(mine["clientId"], "app-1", "the gate's client, never the one in the params");
        assert!(mine.get("threadId").is_none());
        let prompt = call(&path, "widget_set", &widget(json!({"type": "prompt", "text": "next"})), &APP, &links, 2_000).unwrap_err();
        assert!(matches!(&prompt, Fail::Params(message) if message.contains("only link")), "{prompt:?}");
        let mut replace = widget(json!({"type": "url", "url": "https://example.com/other"}));
        replace["id"] = id.clone().into();
        assert!(call(&path, "widget_set", &replace, &OTHER_APP, &links, 3_000).is_err(), "another app's widget reads as missing");
        assert_eq!(call(&path, "widget_set", &replace, &APP, &links, 3_000).unwrap()["widget"]["id"], id.as_str());
        assert!(matches!(call(&path, "widget_set", &widget(json!({"type": "url", "url": "https://a"})), &DEVICE, &links, 1), Err(Fail::Params(_))), "a device sets nothing");
    }

    #[test]
    fn an_unknown_method_or_a_broken_store_fails_plainly() {
        let path = store_at("broken");
        assert!(matches!(call(&path, "widget_rename", &json!({}), &DEVICE, &links, 1), Err(Fail::Params(_))));
        std::fs::write(&path, "{not json").unwrap();
        assert!(matches!(call(&path, "widgets_list", &json!({}), &DEVICE, &links, 1), Err(Fail::Refused(_))));
        assert!(matches!(call(&path, "widget_delete", &json!({"id": "x"}), &DEVICE, &links, 1), Err(Fail::Refused(_))));
    }
}
