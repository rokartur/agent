//! One message to several models, each in a worktree of its own (`parallel-models.tsx`).

use std::sync::Arc;

use ade_core::event::ConfigOption;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, SharedString, Task, div, px};

use super::models;
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{look, text};
use crate::ui::kit::button::{Button, Size};
use crate::ui::kit::tooltip::tip;

pub struct Parallel {
    session: String,
    /// A new local Git thread that no turn runs in.
    pub enabled: bool,
    /// The models picked, for as long as the session stays on the model they were picked beside.
    picked: Option<(String, Vec<String>)>,
    pub running: bool,
}

/// The models after a press on `value`: the first one joins the current model.
fn toggled(current: &str, selected: &[String], value: &str) -> Vec<String> {
    let mut values = if selected.is_empty() { vec![current.to_string()] } else { selected.to_vec() };
    match values.iter().position(|known| known == value) {
        Some(at) => drop(values.remove(at)),
        None => values.push(value.into()),
    }
    values
}

impl Parallel {
    pub fn new(session: &str) -> Parallel {
        Parallel { session: session.into(), enabled: false, picked: None, running: false }
    }

    pub fn values(&self, config: &[ConfigOption]) -> &[String] {
        let current = config.iter().find(|option| option.category == "model").map(|option| &option.current);
        self.picked.as_ref().filter(|(picked, _)| Some(picked) == current).map_or(&[], |(_, values)| values)
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        if self.picked.take().is_some() {
            cx.notify();
        }
    }

    /// Adds a model or takes it out. With one left it is that session's model again: then it is returned when the session
    /// has to change to it.
    pub fn toggle(&mut self, config: &[ConfigOption], value: &str, cx: &mut Context<Self>) -> Option<String> {
        let option = config.iter().find(|option| option.category == "model").filter(|_| self.enabled && !self.running)?;
        let mut next = toggled(&option.current, self.values(config), value);
        cx.notify();
        if next.len() > 1 {
            self.picked = Some((option.current.clone(), next));
            return None;
        }
        self.picked = None;
        next.pop().filter(|last| *last != option.current)
    }

    /// Starts one new thread per model. Answers what to say about it.
    pub fn submit(&mut self, config: &[ConfigOption], message: String, attachments: Vec<String>, cx: &mut Context<Self>) -> Task<Result<SharedString, SharedString>> {
        let refuse = |words: &str, cx: &Context<Self>| Task::ready(Err(tr(words, cx)));
        let Some(option) = config.iter().find(|option| option.category == "model").filter(|_| self.enabled && !self.running).cloned() else {
            return refuse("Choose multiple models in a new local Git thread.", cx);
        };
        let values = self.values(config).to_vec();
        if values.iter().any(|value| !option.choices.iter().any(|choice| choice.value == *value)) {
            return refuse("A selected model is no longer available. Review the model list.", cx);
        }
        if message.trim().is_empty() && attachments.is_empty() {
            return refuse("Write a message before starting worktrees.", cx);
        }
        self.running = true;
        cx.notify();
        let message = Arc::new((message, attachments));
        let sent: Vec<_> = values
            .iter()
            .map(|value| {
                let (session, option, value, message) = (self.session.clone(), option.clone(), value.clone(), message.clone());
                host::call(move |app| ade_host::ipc::send_to_model(app, session, option, value, message.0.clone(), message.1.clone()), cx)
            })
            .collect();
        cx.spawn(async move |this, cx| {
            // They run beside each other; only their answers are read one by one.
            let mut errors = Vec::new();
            for (sent, value) in sent.into_iter().zip(&values) {
                if let Err(error) = sent.await {
                    errors.push(format!("{value}: {error}"));
                }
            }
            this.update(cx, |this, cx| {
                this.running = false;
                // With every one refused the choice stays for another try.
                if errors.len() != values.len() {
                    this.picked = None;
                }
                cx.notify();
                if errors.is_empty() {
                    Ok(tr_with("Sent to {count} models in separate worktrees.", &[("count", &values.len())], cx))
                } else {
                    Err(format!("{} {}", tr("Check the new threads before retrying.", cx), errors.join(" · ")).into())
                }
            })
            .unwrap_or_else(|_| Err("The composer closed.".into()))
        })
    }

    /// The models a message will go to, over the message field.
    pub fn summary(&self, config: &[ConfigOption], cx: &mut Context<Self>) -> Option<AnyElement> {
        let option = config.iter().find(|option| option.category == "model")?;
        let values = self.values(config);
        if values.is_empty() {
            return None;
        }
        let names: Vec<&str> = values.iter().map(|value| option.choices.iter().find(|choice| choice.value == *value).map_or(value.as_str(), models::label)).collect();
        let names = SharedString::from(names.join(", "));
        let state = tr(if self.running { "Running" } else { "Separate worktrees" }, cx);
        let words = div().id("models").role(gpui_kit::Role::Status).flex_1().min_w_0().truncate().child(format!("{state} · {names}"));
        let row = text(div(), 400, 12., 16.).data("parallel-models", "").flex().items_center().gap(px(8.)).px(px(12.)).py(px(4.)).text_color(look(cx).text_secondary);
        let clear = Button::new("clear-models").size_of(Size::Sm).disabled(self.running).label(tr("Clear selection", cx)).on_click(cx.listener(|this, _, _, cx| this.clear(cx)));
        Some(row.child(tip(words, names)).child(clear).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::toggled;

    #[test]
    fn the_first_pick_joins_the_current_model() {
        assert_eq!(toggled("a", &[], "b"), ["a", "b"]);
        assert_eq!(toggled("a", &["a".into(), "b".into()], "c"), ["a", "b", "c"]);
        assert_eq!(toggled("a", &["a".into(), "b".into()], "a"), ["b"]);
        assert!(toggled("a", &[], "a").is_empty());
    }
}
