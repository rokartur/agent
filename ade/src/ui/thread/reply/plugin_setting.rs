//! One setting of a plugin, of `/plugins edit` (`session-plugin-setting.tsx`).

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, FocusHandle, Focusable as _, Render, SharedString, Subscription, Window, div, px};
use serde_json::json;

use super::Page;
use super::parts::{Desk, alert};
use crate::ui::keys;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::input::Input;
use crate::ui::kit::overlay::Reason;

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub plugin: String,
    pub name: String,
    pub value: String,
}

/// The field an answer to `/plugins edit` asks for. The agent answers with a command to finish; it counts only for the
/// very setting that was asked for, so an answer cannot quietly edit another one.
pub fn field(command: &str, draft: Option<&str>) -> Option<Field> {
    let target: [String; 2] = serde_json::from_str(command.strip_prefix("/plugins edit ")?).ok()?;
    let [plugin, name, value]: [String; 3] = serde_json::from_str(draft?.strip_prefix("/plugins set ")?).ok()?;
    (target == [plugin.clone(), name.clone()]).then_some(Field { plugin, name, value })
}

pub struct PluginSetting {
    desk: Desk,
    field: Field,
    value: Entity<InputState>,
    _heard: Subscription,
}

impl PluginSetting {
    pub fn new(desk: Desk, field: Field, window: &mut Window, cx: &mut Context<PluginSetting>) -> PluginSetting {
        let value = cx.new(|cx| InputState::new(window, cx).default_value(field.value.clone()));
        let heard = cx.subscribe_in(&value, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) && !keys::held(cx) {
                this.save(window, cx);
            }
        });
        PluginSetting { desk, field, value, _heard: heard }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<PluginSetting>) {
        if !self.desk.pending(cx) {
            let value = self.value.read(cx).value().to_string();
            self.desk.run(format!("/plugins set {}", json!([self.field.plugin, self.field.name, value])), window, cx);
        }
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<PluginSetting>) {
        if !self.desk.pending(cx) {
            self.desk.run(format!("/plugins settings {}", self.field.plugin), window, cx);
        }
    }
}

impl Page for PluginSetting {
    const WIDTH: f32 = 440.;

    fn title(&self) -> SharedString {
        self.field.plugin.clone().into()
    }

    fn description(&self) -> Option<SharedString> {
        Some("Use the terminal for private settings.".into())
    }

    fn first(&self, cx: &App) -> Option<FocusHandle> {
        Some(self.value.focus_handle(cx))
    }

    fn ask(&mut self, _: Reason, window: &mut Window, cx: &mut Context<PluginSetting>) -> bool {
        self.cancel(window, cx);
        false
    }
}

impl Render for PluginSetting {
    fn render(&mut self, _: &mut Window, cx: &mut Context<PluginSetting>) -> impl IntoElement {
        let pending = self.desk.pending(cx);
        let cancel = Button::new("cancel").variant(Variant::Secondary).label("Cancel").disabled(pending).on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx)));
        let save = Button::new("save").label("Save").disabled(pending).on_click(cx.listener(|this, _, window, cx| this.save(window, cx)));
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(Input::new(&self.value, self.field.name.clone()).labelled().disabled(pending))
            .children(alert(self.desk.error(cx), cx))
            .child(div().flex().justify_end().gap(px(8.)).child(cancel).child(save))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_edits_only_the_setting_that_was_asked_for() {
        let command = r#"/plugins edit ["notes","folder"]"#;
        assert_eq!(field(command, Some(r#"/plugins set ["notes","folder","~/notes"]"#)), Some(Field { plugin: "notes".into(), name: "folder".into(), value: "~/notes".into() }));
        assert_eq!(field(command, Some(r#"/plugins set ["notes","token","x"]"#)), None);
        assert_eq!(field(command, Some(r#"/plugins set ["notes","folder"]"#)), None);
        assert_eq!(field(command, Some(r#"/plugins set ["notes","folder",1]"#)), None);
        assert_eq!((field(command, None), field("/plugins", Some("/plugins set []"))), (None, None));
    }
}
