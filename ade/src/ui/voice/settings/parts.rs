//! The parts the lists of the Voice page share (`voice-settings-parts.tsx`): its lines of text, a labelled choice, and a
//! local model with what can be done with it.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, FocusHandle, Role, SharedString, Stateful, Subscription, Task, Window, div, px};

use crate::i18n::tr;
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::markdown::prose;
use crate::ui::kit::select::{self, Select};
use crate::ui::kit::tabular;
use crate::ui::kit::tooltip::tip;
use crate::ui::voice::settings_model::{Choice, ModelAction, ModelRow, meter, model_languages, model_size};

pub fn line(words: impl Into<SharedString>) -> Div {
    text(div(), 400, 14., 20.).child(words.into())
}

/// A line of the second rank.
pub fn quiet(words: impl Into<SharedString>, cx: &App) -> Div {
    text(div(), 400, 14., 20.).child(prose(words, 14., 20., look(cx).text_secondary).pretty())
}

/// A note in small letters.
pub fn small(words: impl Into<SharedString>, cx: &App) -> Div {
    text(div(), 400, 12., 16.).child(prose(words, 12., 16., look(cx).text_secondary).pretty())
}

/// What went wrong; a screen reader says it at once.
pub fn alert(id: &'static str, words: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    line(words).text_color(look(cx).danger).id(id).role(Role::Alert)
}

pub fn status(id: &'static str, words: impl Into<SharedString>) -> Stateful<Div> {
    line(words).id(id).role(Role::Status)
}

pub fn heading(words: impl Into<SharedString>) -> Stateful<Div> {
    text(div(), 500, 14., 20.).id("heading").role(Role::Heading).aria_level(2).child(words.into())
}

/// A part of the page under its name, its lines `gap` apart.
pub fn section(id: &'static str, name: impl Into<SharedString>, gap: f32) -> Stateful<Div> {
    div().id(id).role(Role::Region).aria_label(name.into()).flex().flex_col().gap(px(gap))
}

pub fn button(id: impl Into<gpui_kit::ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).size_of(Size::Sm).variant(Variant::Secondary).label(label)
}

/// A button as wide as its label in a column.
pub fn alone(button: Button) -> Div {
    div().flex().child(button)
}

/// Why something could not be read, and a way to try again.
pub fn failed(words: impl Into<SharedString>, retry: SharedString, again: impl Fn(&mut App) + 'static, cx: &App) -> AnyElement {
    let retry = button("retry", retry).on_click(move |_, _, cx| again(cx));
    div().flex().flex_col().items_start().gap(px(8.)).child(alert("unread", words, cx)).child(retry).into_any_element()
}

pub fn choose(
    id: &'static str,
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    choices: impl IntoIterator<Item = Choice>,
    change: impl Fn(&str, &mut Window, &mut App) + 'static,
) -> Select {
    let options = choices.into_iter().map(|choice| select::Choice::new(choice.value, choice.label).disabled(choice.disabled));
    Select::new(id, label, value).labelled().options(options).on_change(move |value, window, cx| change(value, window, cx))
}

/// An answer of the host, kept and watched for as long as what shows it is drawn.
pub fn held<T: 'static>(id: &'static str, ask: impl FnOnce(&mut App) -> Held<T>, window: &mut Window, cx: &mut App) -> Held<T> {
    struct Watched<T: 'static>(Held<T>, #[expect(dead_code, reason = "it draws the view again")] Subscription);
    let state = window.use_keyed_state(id, cx, |_, cx| {
        let held = ask(cx);
        let watch = query::watch(&held, cx);
        Watched(held, watch)
    });
    state.read(cx).0.clone()
}

/// Asks for `held` again; nothing while it is being asked for.
pub fn ask_again<T: Send + 'static>(held: &Held<T>, cx: &mut App) {
    held.update(cx, |query, cx| {
        if !query.loading {
            query.refetch(cx);
        }
    });
}

/// Asks for `held` again in a second: a model is on its way.
pub fn soon<T: Send + 'static, V: 'static>(held: &Held<T>, cx: &mut Context<V>) -> Task<()> {
    let held = held.clone();
    cx.spawn(async move |_, cx| {
        cx.background_executor().timer(Duration::from_secs(1)).await;
        cx.update(|cx| ask_again(&held, cx));
    })
}

/// What was pressed once and waits for the second press, or what the last key had to say: it holds until the keyboard's
/// focus moves on.
#[derive(Clone, Default)]
pub struct Pressed {
    pub what: Option<(SharedString, ModelAction)>,
    pub notice: SharedString,
    focus: Option<FocusHandle>,
}

impl Pressed {
    pub fn new(what: Option<(SharedString, ModelAction)>, notice: impl Into<SharedString>, window: &Window, cx: &App) -> Pressed {
        Pressed { what, notice: notice.into(), focus: window.focused(cx) }
    }

    /// It, unless the focus has moved since.
    pub fn now(&self, window: &Window, cx: &App) -> Pressed {
        if self.focus == window.focused(cx) { self.clone() } else { Pressed::default() }
    }

    pub fn is(&self, name: &str, action: ModelAction) -> bool {
        self.what.as_ref().is_some_and(|(pressed, kind)| pressed == name && *kind == action)
    }
}

/// What an action of a model's row does.
pub type Act = Rc<dyn Fn(ModelAction, &mut Window, &mut App)>;

/// A model with its state and actions. `note` is what to know before fetching it; with `confirming`, its Delete was
/// pressed once and the next press deletes.
pub fn model_line(row: &ModelRow, note: Option<SharedString>, confirming: bool, focus: Option<&FocusHandle>, act: Act, window: &Window, cx: &App) -> Stateful<Div> {
    let model = &row.model;
    let (secondary, muted) = (look(cx).text_secondary, look(cx).surface_muted);
    let part = |words: SharedString| text(div(), 400, 12., 16.).text_color(secondary).child(words);
    let marks = (model.known && model.speed > 0).then(|| {
        part(format!("speed {} accuracy {}", meter(model.speed), meter(model.accuracy)).into())
            .id("marks")
            .role(Role::Image)
            .aria_label(format!("Speed {} of 5, accuracy {} of 5", model.speed, model.accuracy))
            .whitespace_nowrap()
    });
    let size = model_size(model.bytes.into());
    let actions = row.actions.iter().map(|&action| {
        let (label, act) = (action.label(confirming), act.clone());
        let first = matches!(action, ModelAction::Use | ModelAction::Download | ModelAction::Resume);
        // Its id stays while its label asks for the second press, and so does the focus on it.
        let button = Button::new(action.label(false)).size_of(Size::Sm).variant(if first { Variant::Secondary } else { Variant::Ghost });
        button.label(label).name(format!("{label} {}", model.name)).on_click(move |_, window, cx| act(action, window, cx))
    });
    let state = model.state;
    let line = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(12.))
        .gap_y(px(4.))
        .child(text(div(), 400, 12., 16.).min_w(px(176.)).flex_1().font_family(look(cx).mono.family.clone()).child(model.name.clone()))
        .children(model_languages(&model.languages, cx).map(|(short, all)| tip(part(short.into()).id("languages"), all.into())))
        .children((!model.license.is_empty()).then(|| part(model.license.clone().into())))
        .children(marks)
        .children((!size.is_empty()).then(|| part(size.into()).w(px(64.)).text_right().font_features(tabular())))
        .children((!row.status.is_empty()).then(|| {
            let state = match state {
                ade_host::speech::ModelState::Installed => "installed",
                ade_host::speech::ModelState::Downloading => "downloading",
                ade_host::speech::ModelState::Partial => "partial",
                ade_host::speech::ModelState::Missing => "missing",
            };
            text(div(), 500, 12., 16.).id("state").data("model-state", state).whitespace_nowrap().child(tr(&row.status, cx))
        }))
        .children(actions);
    let focused = focus.is_some_and(|focus| focus.is_focused(window));
    div()
        .id(SharedString::from(model.name.clone()))
        .role(Role::ListItem)
        .aria_label(model.name.clone())
        .when_some(focus, |item, focus| item.track_focus(&focus.clone().tab_stop(false)))
        .flex()
        .flex_col()
        .gap(px(4.))
        .rounded(radius::MD)
        .px(px(8.))
        .py(px(6.))
        .hover(move |item| item.bg(muted))
        .when(focused, |item| item.bg(muted))
        .child(line)
        .children(note.map(|note| small(note, cx)))
        .children(model.problem.clone().map(|problem| text(div(), 400, 12., 16.).id("problem").role(Role::Alert).text_color(look(cx).danger).child(problem)))
}
