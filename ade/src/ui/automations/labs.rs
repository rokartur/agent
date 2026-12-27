//! Settings → Labs: the switch workflows wait for, and how many skipped runs the list keeps (`WorkflowLabs` of
//! `automations-workflows.tsx`).

use std::rc::Rc;

use ade_host::automations as host_automations;
use ade_host::automations::model::{Settings, SettingsPatch, View};
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Focusable as _, Role, SharedString, Subscription, Window, div, px};

use ade_host::automations::model::MAX_SKIPPED_KEPT;
use super::parts::{self, KEY, quiet};
use crate::host;
use crate::query::{self, Held};
use crate::ui::kit::button::Variant;
use crate::ui::kit::input::Input;
use crate::ui::kit::switch::Switch;
use crate::ui::projects::raw::{Text, alert, small, small_button};

type Opens = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct WorkflowLabs {
    view: Held<View>,
    kept: Text,
    /// The saved count the field was last filled with.
    seen: Option<u32>,
    failure: Option<SharedString>,
    /// Opens the Workflows page, when the settings can.
    opens: Option<Opens>,
    _watching: Subscription,
}

/// The count written in the field, when it is one the host takes.
fn count(written: &str) -> Option<u32> {
    let written = written.trim();
    let digits = !written.is_empty() && written.bytes().all(|byte| byte.is_ascii_digit());
    written.parse().ok().filter(|count| digits && *count <= MAX_SKIPPED_KEPT)
}

impl WorkflowLabs {
    pub fn new(opens: Option<Opens>, window: &mut Window, cx: &mut Context<WorkflowLabs>) -> WorkflowLabs {
        let view = parts::view(cx);
        let kept = Text::new("", "", window, cx, |labs: &mut WorkflowLabs, event, _, window, cx| match event {
            InputEvent::Change => cx.notify(),
            InputEvent::Blur => labs.save(window, cx),
            // Leaving the field saves it.
            InputEvent::PressEnter { .. } => window.blur(),
            _ => {}
        });
        WorkflowLabs { _watching: query::watch(&view, cx), view, kept, seen: None, failure: None, opens }
    }

    fn settings(&self, cx: &App) -> Option<Settings> {
        self.view.data(cx).map(|view| view.settings.clone())
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<WorkflowLabs>) {
        let Some(stored) = self.settings(cx).map(|settings| settings.skipped_runs_kept) else { return };
        match count(&self.kept.value(cx)) {
            None => {
                self.kept.set(stored.to_string(), window, cx);
                cx.notify();
            }
            Some(kept) if kept != stored => self.write(SettingsPatch { skipped_runs_kept: Some(kept), ..SettingsPatch::default() }, cx),
            Some(_) => {}
        }
    }

    fn write(&mut self, patch: SettingsPatch, cx: &mut Context<WorkflowLabs>) {
        self.failure = None;
        cx.notify();
        let writing = host::call(move |app| host_automations::automation_settings(app, patch), cx);
        cx.spawn(async move |this, cx| {
            let written = writing.await;
            let _ = this.update(cx, |labs, cx| {
                query::invalidate(KEY, cx);
                labs.failure = written.err().map(Into::into);
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for WorkflowLabs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<WorkflowLabs>) -> impl IntoElement {
        let Some(settings) = self.settings(cx) else {
            return div().children(self.view.error(cx).cloned().map(|error| small(div()).id("unread").role(Role::Alert).child(error)));
        };
        let stored = settings.skipped_runs_kept;
        if self.seen != Some(stored) {
            self.seen = Some(stored);
            self.kept.set(stored.to_string(), window, cx);
        }
        let written = self.kept.value(cx);
        let error = (count(&written).is_none() && *written != stored.to_string()).then(|| format!("A whole number up to {MAX_SKIPPED_KEPT}."));
        let switch = Switch::new("workflows", settings.workflows).name("Workflows").on_change(cx.processor(|labs, on, _, cx| {
            labs.write(SettingsPatch { workflows: Some(on), ..SettingsPatch::default() }, cx);
        }));
        let about = "Saved scripts that run several agents in order, on the Workflows page. While this is off no run starts.";
        let kept = Input::new(&self.kept.state, "Skipped runs kept")
            .labelled()
            .disabled(!settings.workflows)
            .description("A scheduled run that was missed by too long is listed as skipped. Older ones past this count are dropped.")
            .error(error);
        let open = self.opens.clone().map(|opens| div().flex().child(small_button("open-workflows", "Open Workflows", Variant::Secondary).on_click(move |_, window, cx| opens(window, cx))));
        div().child(
            div()
                .id("workflow-labs")
                .role(Role::Group)
                .aria_label("Workflows")
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(div().flex().items_center().gap(px(12.)).child(switch).child(quiet(about, cx).flex_1()))
                .child(kept)
                .children(open)
                .children(self.failure.clone().map(|failure| alert("not-written", failure, cx))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_count_is_a_whole_number_the_host_takes() {
        assert_eq!(count(" 25 "), Some(25));
        assert_eq!(count("10000"), Some(10_000));
        for bad in ["", "10001", "-1", "+5", "1.5", "many"] {
            assert_eq!(count(bad), None, "{bad}");
        }
    }
}
