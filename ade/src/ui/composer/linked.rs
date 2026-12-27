//! What a prompt link brings to its session's composer (`LinkedPromptInbox` of `desktop-linked-prompt.tsx`): the prompt
//! goes into the draft, at once or after a question, and the model it asks for is picked when the agent offers it.

use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Subscription, Window};

use super::view::Composer;
use crate::host;
use crate::ui::desktop::linked::{ComposerDraft, PendingPrompt, PendingPrompts, hidden_characters_notice, placed_notice, places_at_once, register_composer, replace_question, take};
use crate::ui::desktop::links::{model_choice_for, model_note};
use crate::ui::kit::toast_stack::{self, Toast};

/// The model a link asked for, and the provider it named.
pub(super) type Asked = (String, String);

/// Enters the composer for "Copy prompt link", and hears of the prompts that wait for it.
pub(super) fn listen(id: &str, window: &mut Window, cx: &mut Context<Composer>) -> Subscription {
    let this = cx.weak_entity();
    register_composer(id, move |cx| this.read_with(cx, |this, cx| this.written(cx)).ok(), cx);
    // One may wait already: the link opened this session.
    cx.defer_in(window, |this, window, cx| this.take_linked(window, cx));
    cx.observe_global_in::<PendingPrompts>(window, |_, window, cx| cx.defer_in(window, |this, window, cx| this.take_linked(window, cx)))
}

impl Composer {
    fn written(&self, cx: &App) -> ComposerDraft {
        ComposerDraft {
            text: self.field.read(cx).full(cx),
            provider: self.pickers.read(cx).agent_name(),
            model: self.facts.config.iter().find(|option| option.category == "model").map(|option| option.current.clone()),
            place: self.place,
        }
    }

    fn take_linked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(waiting) = take(&self.id, cx) else { return };
        if waiting.prompt.hidden_characters > 0 {
            toast_stack::show(hidden_characters_notice(&waiting.prompt), window, cx);
        }
        let draft = self.field.read(cx).full(cx);
        if places_at_once(&draft, self.files.read(cx).list.len(), &waiting.prompt.text) {
            return self.put_linked(&waiting, window, cx);
        }
        let this = cx.weak_entity();
        let replace = move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.files.update(cx, |files, cx| drop(files.take_all(cx)));
                this.put_linked(&waiting, window, cx);
            });
        };
        toast_stack::show(replace_question(replace), window, cx);
    }

    fn put_linked(&mut self, waiting: &PendingPrompt, window: &mut Window, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.set(waiting.prompt.text.clone(), window, cx));
        toast_stack::show(placed_notice(&waiting.notes), window, cx);
        self.linked = waiting.model.clone().zip(waiting.provider.clone());
        self.follow_linked(window, cx);
    }

    /// Picks the model a link asked for once the agent has said which it offers. Only the model is touched: a link never
    /// changes the permission mode.
    pub(super) fn follow_linked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.facts.config.is_empty() {
            return;
        }
        let Some((model, provider)) = self.linked.take() else { return };
        let picker = self.facts.config.iter().find(|option| option.category == "model").cloned();
        let choice = picker.and_then(|picker| {
            let value = model_choice_for(&model, &picker.choices, |choice| (&choice.value, &choice.name))?.value.clone();
            Some((picker, value))
        });
        match choice {
            None => drop(toast_stack::show(Toast::info("The link's model is not used").description(model_note(&model, &provider)), window, cx)),
            Some((picker, value)) if picker.current != value => {
                let id = self.id.clone();
                let set = host::call(move |app| ade_host::ipc::set_option(app, id, picker, value, None), cx);
                cx.spawn_in(window, async move |_, cx| {
                    if let Err(error) = set.await {
                        let failed = Toast::error("Could not pick the link's model").description(format!("{error} The session keeps the model it had."));
                        let _ = cx.update(|window, cx| toast_stack::show(failed, window, cx));
                    }
                })
                .detach();
            }
            Some(_) => {}
        }
    }
}
