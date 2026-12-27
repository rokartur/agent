//! What the plugins of a session's agent say in the title bar (`plugin-status.tsx`).

use std::collections::BTreeMap;

use ade_core::event::PluginStatus;
use ade_host::ipc::plugin_status::session_plugin_status;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Global, Role, Subscription, WeakEntity, Window, div, px, relative};

use crate::host;
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::ui::kit::tooltip::tip;

const STATUS: &str = "session-plugin-status/";

/// The status of one session, asked for while a view shows it. It holds names of accounts, so nothing keeps it after
/// the view closed.
pub struct Plugins {
    held: Held<Vec<PluginStatus>>,
    /// The thread that shows the session is attached to its server; what was said before it left is not kept.
    fed: bool,
    _heard: [Subscription; 2],
}

#[derive(Default)]
struct Shared(BTreeMap<String, WeakEntity<Plugins>>);

impl Global for Shared {}

impl Plugins {
    pub fn of(id: &str, cx: &mut App) -> Entity<Plugins> {
        if let Some(shown) = cx.default_global::<Shared>().0.get(id).and_then(WeakEntity::upgrade) {
            return shown;
        }
        let made = cx.new(|cx| Plugins::new(id, cx));
        let shared = cx.global_mut::<Shared>();
        shared.0.retain(|_, shown| shown.upgrade().is_some());
        shared.0.insert(id.into(), made.downgrade());
        made
    }

    fn new(id: &str, cx: &mut Context<Plugins>) -> Plugins {
        let (of, own) = (id.to_string(), id.to_string());
        let held = query::blocking(format!("{STATUS}{id}"), move |app| Ok(session_plugin_status(app.state(), app.state(), of.clone())), cx);
        let watched = query::watch(&held, cx);
        let heard = host::on("session-plugin-status", cx, move |this: &mut Plugins, id: String, cx| {
            if id == own {
                this.held.update(cx, |held, cx| held.refetch(cx));
            }
        });
        Plugins { held, fed: true, _heard: [watched, heard] }
    }

    pub fn list<'a>(&self, cx: &'a App) -> &'a [PluginStatus] {
        self.held.data(cx).filter(|_| self.fed).map_or(&[], |list| list.as_slice())
    }

    pub fn feed(&mut self, fed: bool, cx: &mut Context<Plugins>) {
        if std::mem::replace(&mut self.fed, fed) != fed {
            if fed {
                self.held.update(cx, |held, cx| held.refetch(cx));
            }
            cx.notify();
        }
    }
}

/// The names plugins gave the account a provider runs under.
pub fn account_labels(plugins: &[PluginStatus], provider: &str, account: &str) -> Vec<String> {
    let mut labels: Vec<String> = Vec::new();
    for label in plugins.iter().flat_map(|plugin| &plugin.labels).filter(|label| label.provider == provider && label.account == account) {
        if !labels.contains(&label.label) {
            labels.push(label.label.clone());
        }
    }
    labels
}

pub fn indicator(id: &str, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let plugins = window.use_keyed_state(gpui_kit::ElementId::Name(format!("plugins {id}").into()), cx, {
        let id = id.to_string();
        move |_, cx| {
            let plugins = Plugins::of(&id, cx);
            cx.observe(&plugins, |_, _, cx| cx.notify()).detach();
            plugins
        }
    });
    let plugins = plugins.read(cx).read(cx).list(cx).to_vec();
    let shown: Vec<_> = plugins.into_iter().filter(|plugin| !plugin.parts.is_empty()).collect();
    if shown.is_empty() {
        return None;
    }
    let look = look(cx);
    let color = |tone: &str| match tone {
        "error" => look.danger,
        "warn" => look.warning,
        "ok" => look.success,
        _ => look.text_secondary,
    };
    let plugins = shown.into_iter().enumerate().map(|(nth, plugin)| {
        let words: String = plugin.parts.iter().map(|part| part.text.as_str()).collect();
        let title = format!("{} · {words}", plugin.plugin);
        let parts = plugin.parts.iter().map(|part| div().data("tone", &part.tone).flex_none().whitespace_nowrap().text_color(color(&part.tone)).child(part.text.clone()));
        tip(div().id(nth).flex().min_w_0().overflow_hidden().children(parts), title.into())
    });
    let widest = window.viewport_size().width * 0.25;
    Some(
        text(div(), 400, 12., 16.)
            .id("plugin-status")
            .role(Role::Status)
            .aria_label("Plugin status")
            .flex()
            .min_w_0()
            .max_w(widest)
            .items_center()
            .gap(px(8.))
            .line_height(relative(1.33))
            .children(plugins)
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_account_has_each_name_its_plugins_gave_it_once() {
        let plugins: Vec<PluginStatus> = serde_json::from_value(json!([
            {"plugin": "a", "labels": [{"provider": "claude", "account": "work", "label": "Team"}, {"provider": "codex", "account": "work", "label": "Other"}]},
            {"plugin": "b", "labels": [{"provider": "claude", "account": "work", "label": "Team"}, {"provider": "claude", "account": "work", "label": "Lab"}]},
        ]))
        .unwrap();
        assert_eq!(account_labels(&plugins, "claude", "work"), ["Team", "Lab"]);
        assert!(account_labels(&plugins, "claude", "home").is_empty());
    }
}
