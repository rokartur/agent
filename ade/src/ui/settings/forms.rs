//! Small forms of the settings: a text on its way with a button that saves it, and the question before a change that
//! cannot be taken back.

use std::rc::Rc;

use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Entity, FocusHandle, SharedString, Subscription, Task, Window, div, px};

use super::layout::problem;
use crate::i18n::tr;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Header, body};
use crate::ui::kit::input::{Input, InputState};

pub type Submit = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// What a button of a form does.
pub type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// The focus starts at `focus`, once: a form that comes into a dialog takes it in its first frame.
pub fn starts_at(focus: &FocusHandle, window: &mut Window, cx: &mut App) {
    let started = window.use_keyed_state("started", cx, |_, _| false);
    if !*started.read(cx) {
        started.update(cx, |started, _| *started = true);
        focus.focus(window, cx);
    }
}

/// What is typed in a field that a button saves.
pub struct Draft {
    pub input: Entity<InputState>,
    /// What Enter does now.
    submit: Option<Submit>,
    _typed: Subscription,
}

impl Draft {
    /// The draft `id`, which starts as `stored`; a new `stored` starts it again.
    pub fn of(id: &str, stored: &str, placeholder: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> Entity<Draft> {
        let (stored, placeholder): (SharedString, SharedString) = (stored.to_string().into(), placeholder.into());
        window.use_keyed_state(ElementId::Name(format!("draft {id} {stored}").into()), cx, move |window, cx| {
            let input = cx.new(|cx| InputState::new(window, cx).default_value(stored).placeholder(placeholder));
            let typed = cx.subscribe_in(&input, window, |this: &mut Draft, input, event: &InputEvent, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => {
                    if let Some(submit) = this.submit.clone() {
                        let typed = input.read(cx).value().to_string();
                        window.defer(cx, move |window, cx| submit(typed, window, cx));
                    }
                }
                _ => {}
            });
            Draft { input, submit: None, _typed: typed }
        })
    }

    pub fn text(draft: &Entity<Draft>, cx: &App) -> String {
        draft.read(cx).input.read(cx).value().to_string()
    }

    pub fn clear(draft: &Entity<Draft>, window: &mut Window, cx: &mut App) {
        let input = draft.read(cx).input.clone();
        input.update(cx, |input, cx| input.set_value("", window, cx));
        draft.update(cx, |_, cx| cx.notify());
    }

    /// Empties the field once `sent` is kept, unless something else was typed since.
    pub fn sent(draft: &Entity<Draft>, sent: &str, window: &mut Window, cx: &mut App) {
        if Draft::text(draft, cx).trim() == sent.trim() {
            Draft::clear(draft, window, cx);
        }
    }

    /// What Enter in the field does; nothing while there is nothing to save.
    pub fn on_submit(draft: &Entity<Draft>, submit: Option<Submit>, cx: &mut App) {
        draft.update(cx, |draft, _| draft.submit = submit);
    }
}

/// One line with its button.
pub struct Line {
    pub id: SharedString,
    pub name: SharedString,
    pub stored: SharedString,
    pub placeholder: SharedString,
    pub button: SharedString,
    /// What the button is called to a screen reader.
    pub says: SharedString,
    pub disabled: bool,
}

/// A field and its button. `ready` says whether what is typed can be saved, and `valid` whether it may stand there.
pub fn line(
    line: Line,
    valid: impl Fn(&str) -> bool,
    ready: impl Fn(&str) -> bool,
    save: impl Fn(String, &Entity<Draft>, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let draft = Draft::of(&line.id, &line.stored, line.placeholder, window, cx);
    let typed = Draft::text(&draft, cx);
    let (valid, able) = (valid(&typed), !line.disabled && ready(&typed));
    let held = draft.clone();
    let save: Submit = Rc::new(move |typed, window, cx| save(typed, &held, window, cx));
    Draft::on_submit(&draft, able.then(|| save.clone()), cx);
    let input = draft.read(cx).input.clone();
    div()
        .id(ElementId::Name(line.id))
        .flex()
        .items_center()
        .gap(px(8.))
                // As wide as the page's own field for words.
        .child(div().min_w_0().w(px(182.)).child(Input::new(&input, line.name).invalid(!valid).disabled(line.disabled).w_full()))
        .child(Button::new("save").variant(Variant::Secondary).size_of(Size::Sm).label(line.button).name(line.says).disabled(!able).on_click(move |_, window, cx| save(typed.clone(), window, cx)))
        .into_any_element()
}

/// Asks before `act`, `ConfirmDialog`: it stays open with what went wrong until `act` answers that it is done.
pub struct Confirm {
    pub title: SharedString,
    pub description: SharedString,
    pub button: SharedString,
    pub danger: bool,
}

pub fn confirm(ask: Confirm, act: impl Fn(&mut Window, &mut App) -> Task<Result<(), String>> + 'static, window: &mut Window, cx: &mut App) {
    #[derive(Default)]
    struct Asking {
        busy: bool,
        error: SharedString,
    }
    let asking = cx.new(|_| Asking::default());
    let (act, busy) = (Rc::new(act), asking.clone());
    let ask = Rc::new(ask);
    Dialog::new(move |dialog, _, cx| {
        let Asking { busy, error } = asking.read(cx);
        let (busy, error) = (*busy, (!error.is_empty()).then(|| problem(error.clone(), cx)));
        let (cancel, done, asking, act) = (dialog.clone(), dialog.clone(), asking.clone(), act.clone());
        let confirm = Button::new("confirm").variant(if ask.danger { Variant::Danger } else { Variant::Primary }).label(ask.button.clone()).loading(busy).on_click(move |_, window, cx| {
            asking.update(cx, |asking, cx| {
                *asking = Asking { busy: true, error: SharedString::default() };
                cx.notify();
            });
            let (answer, asking, done) = (act(window, cx), asking.clone(), done.clone());
            window
                .spawn(cx, async move |cx| {
                    let answer = answer.await;
                    let _ = cx.update(|window, cx| {
                        let error = answer.err();
                        if error.is_none() {
                            done.close(window, cx);
                        }
                        asking.update(cx, |asking, cx| {
                            *asking = Asking { busy: false, error: error.unwrap_or_default().into() };
                            cx.notify();
                        });
                        window.refresh();
                    });
                })
                .detach();
        });
        let buttons = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .pt(px(4.))
            .child(Button::new("cancel").variant(Variant::Ghost).label(tr("Cancel", cx)).disabled(busy).on_click(move |_, window, cx| cancel.close(window, cx)))
            .child(confirm);
        div().child(Header::new(dialog).title(ask.title.clone()).description(ask.description.clone())).child(body().flex().flex_col().gap(px(12.)).children(error).child(buttons))
    })
    .on_ask(move |_, _, cx| !busy.read(cx).busy)
    .w(px(512.))
    .open(window, cx);
}
