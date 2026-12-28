//! The pieces the forge views share: an action that may ask for confirmation first, the bar that asks, a field with its
//! button, and text someone else wrote, of which only web links open (`forge-parts.tsx`).

use std::rc::Rc;

use ade_host::forge::{ForgeConfirm, ForgeOutcome};
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, ElementId, Entity, FocusHandle, Pixels, Role, SharedString, Subscription, Task, Window, div, px};

use super::data;
use super::model::is_web;
use crate::i18n::tr;
use crate::look::elements::Asks;
use crate::look::{duration, fade, look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::markdown::Markdown;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::{focus_ring, focus_visible, part};

type Call = Rc<dyn Fn(Option<String>, &mut App) -> Task<Result<ForgeOutcome, String>>>;
type After = Rc<dyn Fn(&ForgeOutcome, &mut Window, &mut App)>;

/// One action at a time: its busy state, its error or message, and the confirmation the host asked for.
#[derive(Default)]
pub struct Confirmed {
    pub busy: bool,
    pub error: SharedString,
    /// What the last action said it did.
    pub message: SharedString,
    /// The question the host asked; nothing was done yet.
    pub ask: Option<ForgeConfirm>,
    pending: Option<(Call, After)>,
    running: Option<Task<()>>,
    /// Escape cancels while the question is asked, wherever the keyboard is.
    escape: Option<Subscription>,
}

impl Confirmed {
    /// Runs `call`; when the host asks first, the bar shows and `confirm` runs it again with the token. `after` hears
    /// of what was done, in whole or in part.
    pub fn run(
        &mut self,
        call: impl Fn(Option<String>, &mut App) -> Task<Result<ForgeOutcome, String>> + 'static,
        after: impl Fn(&ForgeOutcome, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pending = Some((Rc::new(call), Rc::new(after)));
        self.message = SharedString::default();
        self.perform(None, window, cx);
    }

    pub fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let token = self.ask.as_ref().map(|ask| ask.token.clone());
        self.perform(token, window, cx);
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        (self.pending, self.ask, self.escape) = (None, None, None);
        cx.notify();
    }

    /// Shows what went wrong elsewhere where an action's error shows.
    pub fn fail(&mut self, error: impl Into<SharedString>, cx: &mut Context<Self>) {
        (self.pending, self.ask, self.busy) = (None, None, false);
        (self.error, self.message) = (error.into(), SharedString::default());
        cx.notify();
    }

    fn perform(&mut self, token: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((call, after)) = self.pending.clone() else { return };
        (self.busy, self.error) = (true, SharedString::default());
        cx.notify();
        let answer = call(token, cx);
        self.running = Some(cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match answer {
                    Ok(ForgeOutcome { confirm: Some(ask), .. }) => {
                        this.ask = Some(ask);
                        this.escape = Some(on_escape(window, cx, |this, _, cx| {
                            if this.ask.is_some() {
                                this.cancel(cx)
                            }
                        }));
                    }
                    Ok(outcome) => {
                        (this.pending, this.ask) = (None, None);
                        // What the host took only in part is still to be finished, so it reads as the failure it is.
                        let said = outcome.message.clone().into();
                        if outcome.posted > 0 {
                            this.error = said
                        } else {
                            this.message = said
                        }
                        window.defer(cx, move |window, cx| after(&outcome, window, cx));
                    }
                    Err(error) => {
                        (this.pending, this.ask) = (None, None);
                        (this.message, this.error) = (SharedString::default(), error.into());
                    }
                }
                cx.notify();
            });
        }));
    }
}

/// Hears an Escape in this window that nothing else took, wherever the keyboard is.
pub fn on_escape<V: 'static>(window: &Window, cx: &mut Context<V>, act: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static) -> Subscription {
    let own = window.window_handle();
    cx.observe_keystrokes(move |view, event, window, cx| {
        if event.keystroke.key == "escape" && event.action.is_none() && window.window_handle() == own {
            act(view, window, cx);
        }
    })
}

pub fn sm<E: Styled>(element: E) -> E {
    text(element, 400, 14., 20.)
}

pub fn xs<E: Styled>(element: E) -> E {
    text(element, 400, 12., 16.)
}

/// A line that says what went wrong, `role="alert"`.
pub fn alert(id: impl Into<ElementId>, line: impl Into<SharedString>, cx: &App) -> AnyElement {
    let line = line.into();
    sm(div()).id(id).role(Role::Alert).aria_label(line.clone()).text_color(look(cx).danger).child(line).into_any_element()
}

/// A line that says how things stand, `role="status"`.
pub fn status(id: impl Into<ElementId>, line: impl Into<SharedString>, cx: &App) -> gpui_kit::Stateful<Div> {
    let line = line.into();
    sm(div()).id(id).role(Role::Status).aria_label(line.clone()).text_color(look(cx).text_secondary).child(line)
}

/// A box with a border, as a form, a comment or a question has it.
pub fn boxed(cx: &App) -> Div {
    div().rounded(radius::MD).border_1().border_color(look(cx).border).p(px(8.))
}

/// The question an action asks before it merges, closes, deletes or publishes, or what the last one said.
pub fn confirm_bar(id: &'static str, state: &Entity<Confirmed>, cx: &mut App) -> Vec<AnyElement> {
    let this = state.read(cx);
    let (error, message, ask, busy) = (this.error.clone(), this.message.clone(), this.ask.clone(), this.busy);
    let id = ElementId::from(id);
    let mut shown = Vec::new();
    if !error.is_empty() {
        shown.push(alert(part(&id, "error"), error, cx));
    }
    if !message.is_empty() && ask.is_none() {
        shown.push(status(part(&id, "message"), message, cx).aria_label("Result").into_any_element());
    }
    if let Some(ask) = ask {
        let secondary = look(cx).text_secondary;
        let words = div().flex().min_w_0().flex_1().flex_col().child(text(div(), 500, 14., 20.).child(ask.title.clone())).child(xs(div()).text_color(secondary).child(ask.detail.clone()));
        let (yes, no) = (state.clone(), state.clone());
        let bar = boxed(cx)
            .id(part(&id, "ask"))
            .role(Role::AlertDialog)
            .aria_label(ask.title)
            .child(Asks)
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(words)
            .child(Button::new("confirm").label(tr("Confirm", cx)).disabled(busy).on_click(move |_, window, cx| yes.update(cx, |state, cx| state.confirm(window, cx))))
            .child(Button::new("cancel").variant(Variant::Ghost).label(tr("Cancel", cx)).on_click(move |_, _, cx| no.update(cx, |state, cx| state.cancel(cx))));
        shown.push(bar.into_any_element());
    }
    shown
}

/// A one-line text a view keeps, which draws the view again as it changes.
pub fn input<V: 'static>(
    window: &mut Window,
    cx: &mut Context<V>,
    placeholder: Option<SharedString>,
    entered: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
) -> (Entity<InputState>, Subscription) {
    let state = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder.unwrap_or_default()));
    let heard = cx.subscribe_in(&state, window, move |view, _, event: &InputEvent, window, cx| match event {
        InputEvent::Change => cx.notify(),
        InputEvent::PressEnter { .. } => entered(view, window, cx),
        _ => {}
    });
    (state, heard)
}

/// A text of many lines a view keeps, `rows` high.
pub fn area<V: 'static>(rows: usize, window: &mut Window, cx: &mut Context<V>, placeholder: Option<SharedString>) -> (Entity<TextareaState>, Subscription) {
    let state = cx.new(|cx| TextareaState::new(window, cx).rows(rows).placeholder(placeholder.unwrap_or_default()));
    let heard = cx.subscribe(&state, |_, _, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            cx.notify();
        }
    });
    (state, heard)
}

/// Says that the text was taken.
pub type Taken = Rc<dyn Fn(&mut Window, &mut App)>;

struct FieldText {
    input: Entity<InputState>,
    initial: SharedString,
    _typed: Subscription,
}

/// A field whose text goes through `send` on its button. It empties once `send` says it was taken, unless it started
/// with `initial`; a send that failed leaves the text to try again.
#[allow(clippy::too_many_arguments)]
pub fn field(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    initial: impl Into<SharedString>,
    action: impl Into<SharedString>,
    busy: bool,
    send: impl Fn(String, Taken, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (id, label, initial): (ElementId, SharedString, SharedString) = (id.into(), label.into(), initial.into());
    let kept = {
        let initial = initial.clone();
        window.use_keyed_state(part(&id, "text"), cx, |window, cx| {
            let input = cx.new(|cx| InputState::new(window, cx).default_value(initial.clone()));
            let typed = cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            });
            FieldText { input, initial, _typed: typed }
        })
    };
    if kept.read(cx).initial != initial {
        let input = kept.read(cx).input.clone();
        kept.update(cx, |kept, _| kept.initial = initial.clone());
        input.update(cx, |input, cx| input.set_value(initial.clone(), window, cx));
    }
    let input = kept.read(cx).input.clone();
    let empty = input.read(cx).value().trim().is_empty();
    let sent = input.clone();
    let press = move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
        let text = sent.read(cx).value();
        let (trimmed, clears, input) = (text.trim().to_string(), initial.is_empty(), sent.clone());
        let taken: Taken = Rc::new(move |window, cx| {
            if clears && input.read(cx).value() == text {
                input.update(cx, |input, cx| input.set_value("", window, cx));
            }
        });
        send(trimmed, taken, window, cx);
    };
    div()
        .id(id)
        .data("field", &label)
        .flex()
        .gap(px(8.))
        .child(beside(Input::new(&input, label)))
        .child(Button::new("send").variant(Variant::Secondary).label(action).disabled(busy || empty).on_click(press))
        .into_any_element()
}

/// A field in a row of others with its label over it: as wide as a page's own `<input>`, for it does not grow.
pub fn beside(input: Input) -> Div {
    div().flex_none().w(px(182.)).child(input.labelled())
}

/// A pull request's or issue's text, which anyone can write on a public repository: only its web links open.
pub fn body(id: impl Into<ElementId>, session: &str, source: &str) -> Option<AnyElement> {
    let session = session.to_string();
    (!source.is_empty()).then(|| {
        Markdown::new(id, source.to_string())
            .on_link(move |target, _, window, cx| {
                if is_web(&target.href) {
                    data::open_link(&session, &target.href, window, cx);
                }
            })
            .into_any_element()
    })
}

/// One of the tabs over a page or a pull request.
pub fn kind_tab(id: impl Into<ElementId>, label: impl Into<SharedString>, selected: bool, select: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> AnyElement {
    let (id, label): (ElementId, SharedString) = (id.into(), label.into());
    let focus = window.use_keyed_state(part(&id, "focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let look = look(cx);
    sm(div())
        .id(id)
        .role(Role::Tab)
        .aria_selected(selected)
        .aria_label(label.clone())
        .track_focus(&focus.clone().tab_stop(true))
        .relative()
        .rounded(radius::MD)
        .px(px(8.))
        .py(px(4.))
        .cursor_pointer()
        .text_color(if selected { look.foreground } else { look.text_secondary })
        .when(selected, |tab| tab.bg(look.surface_muted))
        .on_click(move |_, window, cx| select(window, cx))
        .when(focus_visible(&focus, window), |tab| tab.child(focus_ring(radius::MD, 0., -2., cx)))
        .child(label)
        .into_any_element()
}

/// A plain button of the page: its text or row, without a look of its own.
pub fn plain(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> gpui_kit::Stateful<Div> {
    pressable(id, name, (radius::SM, 2.), false, click, window, cx).0
}

/// A button without a look, whose ring has this radius and stands this far off its edge; and its focus.
pub fn pressable(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    (round, off): (impl Into<Pixels>, f32),
    disabled: bool,
    click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> (gpui_kit::Stateful<Div>, FocusHandle) {
    let id: ElementId = id.into();
    let focus = window.use_keyed_state(part(&id, "focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let ring = focus_visible(&focus, window);
    let button = div()
        .id(id)
        .role(Role::Button)
        .aria_label(name)
        .aria_disabled(disabled)
        .track_focus(&focus.clone().tab_stop(!disabled))
        .relative()
        .when(!disabled, |button| button.cursor_pointer().on_click(click))
        .when(ring, |button| button.child(focus_ring(round, 0., off, cx)));
    (button, focus)
}

/// A `<select>` as the page's filters are: its text and an arrow, without a box.
pub fn pick(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    choices: impl IntoIterator<Item = Choice>,
    change: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
) -> Select {
    Select::new(id, label, value).options(choices).on_change(change).bare().h(px(21.)).min_h(px(21.)).rounded(px(0.)).text_size(px(16.)).line_height(px(21.))
}

/// Choices whose value is their label.
pub fn named<S: AsRef<str>>(names: impl IntoIterator<Item = S>) -> impl Iterator<Item = Choice> {
    names.into_iter().map(|name| Choice::new(name.as_ref().to_string(), name.as_ref().to_string()))
}

/// The system's checkbox in the page, 13 px wide.
pub fn check(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    checked: bool,
    disabled: bool,
    change: impl Fn(bool, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> gpui_kit::Stateful<Div> {
    let id: ElementId = id.into();
    let focus = window.use_keyed_state(part(&id, "focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let ring = focus_visible(&focus, window);
    let look = look(cx);
    let hex = |hex: u32| gpui_kit::Hsla::from(gpui_kit::rgb(hex));
    let (fill, edge, mark) = match (checked, look.dark) {
        (true, false) => (hex(0x0075ff), hex(0x0075ff), hex(0xffffff)),
        (true, true) => (hex(0x99c8ff), hex(0x99c8ff), hex(0x3b3b3b)),
        (false, false) => (hex(0xffffff), hex(0x767676), hex(0xffffff)),
        (false, true) => (hex(0x3b3b3b), hex(0x858585), hex(0x3b3b3b)),
    };
    let faded = |color| if disabled { fade(color, 0.3) } else { color };
    div()
        .id(id)
        .role(Role::CheckBox)
        .aria_label(name)
        .aria_toggled(if checked { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False })
        .aria_disabled(disabled)
        .track_focus(&focus.tab_stop(!disabled))
        .relative()
        .flex_none()
        .size(px(13.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(2.5))
        .border_1()
        .border_color(faded(edge))
        .bg(faded(fill))
        .transition_colors(duration::INSTANT)
        .when(!disabled, |check| {
            check.on_click(move |_, window, cx| {
                // The label around it takes a press too.
                cx.stop_propagation();
                change(!checked, window, cx)
            })
        })
        .when(ring, |check| check.child(focus_ring(px(2.5), 1., 1., cx)))
        .when(checked, |check| check.child(icon("check", 11.).text_color(mark)))
}

/// A checkbox with its text beside it, both of which take the press.
#[allow(clippy::too_many_arguments)]
pub fn labelled_check(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    checked: bool,
    disabled: bool,
    label: impl IntoElement,
    change: impl Fn(bool, &mut Window, &mut App) + Clone + 'static,
    window: &mut Window,
    cx: &mut App,
) -> gpui_kit::Stateful<Div> {
    let id: ElementId = id.into();
    let pressed = change.clone();
    div()
        .id(part(&id, "label"))
        .flex()
        .items_center()
        .child(check(id, name, checked, disabled, change, window, cx))
        .when(!disabled, |row| row.on_click(move |_, window, cx| pressed(!checked, window, cx)))
        .child(label)
}
