//! What the parts of a provider's page are laid out with, and what its forms keep: a titled part, a card of rows, the
//! quiet lines, and a form that says whether it was saved until it is touched again.

use std::rc::Rc;

use gpui_kit::base::ScrollbarAxis;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, ElementId, Entity, FocusHandle, FontWeight, Keystroke, Role, ScrollHandle, SharedString, Stateful, Subscription, Task, Window, div, px};
use serde::de::DeserializeOwned;

use crate::look::{fade, look, mono_family, radius, text};
use crate::ui::environments::parts::{FOLD, triangle};
use crate::ui::keys::composing;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::Input;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::textarea::TextareaState;
use crate::ui::settings::forms::Draft;
use crate::ui::settings::layout::press;
use crate::ui::tools::layout::prose;

/// What the host answered with, as the type that reads it.
pub fn read<T: DeserializeOwned>(answer: serde_json::Value) -> Result<T, String> {
    serde_json::from_value(answer).map_err(|error| error.to_string())
}

/// A part of the detail: its title, what stands at the end of its line, a line about it and its body.
pub struct Part {
    title: SharedString,
    about: Option<SharedString>,
    action: Option<AnyElement>,
    body: Vec<AnyElement>,
}

impl Part {
    pub fn new(title: impl Into<SharedString>) -> Part {
        Part { title: title.into(), about: None, action: None, body: Vec::new() }
    }

    pub fn about(mut self, about: impl Into<SharedString>) -> Part {
        self.about = Some(about.into());
        self
    }

    pub fn action(mut self, action: impl IntoElement) -> Part {
        self.action = Some(action.into_any_element());
        self
    }

    pub fn build(self, cx: &App) -> AnyElement {
        let head = div().flex().min_h(px(28.)).items_center().gap(px(8.)).child(titled(text(div(), 500, 14., 20.).flex_1(), self.title.clone(), 4)).children(self.action);
        div()
            .id(ElementId::Name(self.title.clone()))
            .role(Role::Region)
            .aria_label(self.title)
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(head)
            .children(self.about.map(|about| quiet(about, cx)))
            .children(self.body)
            .into_any_element()
    }
}

/// `line` as the heading of what follows it.
pub fn titled(line: Div, title: impl Into<SharedString>, level: usize) -> Stateful<Div> {
    let title = title.into();
    line.id("title").role(Role::Heading).aria_level(level).aria_label(title.clone()).child(title)
}

impl ParentElement for Part {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.body.extend(elements);
    }
}

/// A part of its own under a hairline, as each connection of an agent has it. Its text is 14 px.
pub fn ruled(name: impl Into<SharedString>, gap: f32, cx: &App) -> Stateful<Div> {
    let name = name.into();
    text(div(), 400, 14., 20.).id(ElementId::Name(name.clone())).role(Role::Region).aria_label(name).flex().flex_col().gap(px(gap)).border_t_1().border_color(look(cx).border).py(px(12.))
}

pub fn title(words: impl Into<SharedString>) -> Stateful<Div> {
    titled(text(div(), 500, 14., 20.), words, 4)
}

/// T3's settings group: a rounded card whose rows a hairline divides.
pub fn card(rows: Vec<AnyElement>, cx: &App) -> Div {
    let look = look(cx);
    let line = fade(look.border, 0.5);
    let row = move |(at, child): (usize, AnyElement)| div().when(at > 0, |row| row.border_t_1().border_color(line)).child(child);
    div().flex().flex_col().overflow_hidden().rounded(radius::XL).border_1().border_color(fade(look.border, 0.6)).bg(look.surface).children(rows.into_iter().enumerate().map(row))
}

/// A line of 12 px in the secondary colour.
pub fn quiet(words: impl Into<SharedString>, cx: &App) -> Div {
    text(div(), 400, 12., 16.).text_color(look(cx).text_secondary).child(words.into())
}

/// The same with code between backticks.
pub fn quiet_code(words: impl Into<SharedString>, cx: &App) -> Div {
    text(div(), 400, 12., 16.).text_color(look(cx).text_secondary).child(prose(words))
}

/// The same a shade weaker.
pub fn muted(words: impl Into<SharedString>, cx: &App) -> Div {
    text(div(), 400, 12., 16.).text_color(look(cx).text_muted).child(words.into())
}

/// Code of 12 px.
pub fn code(words: impl Into<SharedString>, cx: &App) -> Div {
    text(div(), 400, 12., 16.).font_family(mono_family(cx)).child(words.into())
}

/// Words a screen reader says at once.
pub fn alert(words: impl Into<SharedString>) -> Stateful<Div> {
    let words = words.into();
    text(div(), 400, 14., 20.).id("alert").role(Role::Alert).aria_label(words.clone()).child(words)
}

/// What went wrong, in red.
pub fn failed(words: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    alert(words).text_color(look(cx).danger)
}

pub fn status(words: impl Into<SharedString>) -> Stateful<Div> {
    let words = words.into();
    text(div(), 400, 14., 20.).id("status").role(Role::Status).aria_label(words.clone()).child(words)
}

pub fn small(id: impl Into<ElementId>, label: impl Into<SharedString>, variant: Variant) -> Button {
    Button::new(id).variant(variant).size_of(Size::Sm).label(label)
}

/// A button at the start of its line.
pub fn start(button: impl IntoElement) -> Div {
    div().flex().child(button)
}

pub fn line(children: impl IntoIterator<Item = AnyElement>) -> Div {
    div().flex().flex_wrap().gap(px(8.)).children(children)
}

/// A list of `count` rows of `height` px each, up to `most` px high, which draws those in view and five beside them.
/// The rows of a `ListBox` are its options.
#[allow(clippy::too_many_arguments)]
pub fn long_list(id: &'static str, role: Role, count: usize, height: f32, most: f32, row: impl Fn(usize, &mut Window, &mut App) -> AnyElement, window: &mut Window, cx: &mut App) -> ScrollArea {
    let handle = window.use_keyed_state(ElementId::Name(format!("{id} place").into()), cx, |_, _| ScrollHandle::new()).read(cx).clone();
    let (total, view) = (count as f32 * height, (count as f32 * height).min(most));
    let top = (-f32::from(handle.offset().y)).clamp(0., total - view);
    let first = ((top / height) as usize).saturating_sub(5);
    let last = count.min(((top + view) / height).ceil() as usize + 5);
    let rows: Vec<_> = (first..last)
        .map(|at| {
            let place = div().id(at).when(role == Role::List, |place| place.role(Role::ListItem));
            place.absolute().left_0().right_0().top(px(at as f32 * height)).h(px(height)).child(row(at, window, cx))
        })
        .collect();
    ScrollArea::plain(id, ScrollbarAxis::Vertical).track_scroll(&handle).h(px(view)).child(div().id("list").role(role).relative().flex_none().h(px(total)).children(rows))
}

/// Brings the row `at` of the [`long_list`] of these sizes into view whenever it is another one than before.
pub fn bring(id: &'static str, at: usize, height: f32, view: f32, window: &mut Window, cx: &mut App) {
    let handle = window.use_keyed_state(ElementId::Name(format!("{id} place").into()), cx, |_, _| ScrollHandle::new()).read(cx).clone();
    let last = window.use_keyed_state(ElementId::Name(format!("{id} chosen").into()), cx, |_, _| at);
    if *last.read(cx) == at {
        return;
    }
    last.update(cx, |last, _| *last = at);
    let (top, offset) = (at as f32 * height, handle.offset());
    let shown = -f32::from(offset.y);
    handle.set_offset(gpui_kit::point(offset.x, -px(shown.clamp((top + height - view).max(0.), top))));
}

/// The words over a fold with its triangle, `<summary>`. Answers whether it is open.
pub fn summary(id: &'static str, words: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> (Div, bool) {
    let words = words.into();
    let open = window.use_keyed_state(id, cx, |_, _| false);
    let shown = *open.read(cx);
    let button = press(ElementId::Name(format!("{id} summary").into()), words.clone(), radius::SM, 1., window, cx);
    let button = button.text_size(px(14.)).line_height(px(20.)).min_w_0().data("tag", "summary").pl(px(FOLD)).aria_expanded(shown).child(triangle(shown)).child(div().min_w_0().child(words)).on_click(
        move |_, _, cx| {
            open.update(cx, |open, cx| {
                *open = !*open;
                cx.notify();
            })
        },
    );
    (div().font_weight(FontWeight::MEDIUM).flex().child(button), shown)
}

/// `value` as the view's own state, drawn again when it changes.
pub fn put<T: 'static>(state: &Entity<T>, value: T, cx: &mut App) {
    state.update(cx, |state, cx| {
        *state = value;
        cx.notify();
    });
}

/// What a form's last save came to, until the form is touched again.
#[derive(Default)]
pub struct Told {
    pub busy: bool,
    said: Option<Result<(), SharedString>>,
    /// What stood in the form when that was said first.
    of: Option<String>,
    /// The fields' ids have it, so that they start again from what was kept.
    pub saves: usize,
}

impl Told {
    pub fn of(window: &mut Window, cx: &mut App) -> Entity<Told> {
        window.use_keyed_state("told", cx, |_, _| Told::default())
    }

    /// Waits for `change` unless another one is on its way; `done` gets what it answered.
    pub fn save<T: 'static>(told: &Entity<Told>, change: impl FnOnce(&mut App) -> Task<Result<T, String>>, done: impl FnOnce(T, &mut App) + 'static, cx: &mut App) {
        if told.read(cx).busy {
            return;
        }
        told.update(cx, |told, cx| {
            (told.busy, told.said, told.of) = (true, None, None);
            cx.notify();
        });
        let (told, change) = (told.clone(), change(cx));
        cx.spawn(async move |cx| {
            let answer = change.await;
            cx.update(|cx| {
                let said = answer.map(|answer| done(answer, cx)).map_err(SharedString::from);
                told.update(cx, |told, cx| {
                    told.busy = false;
                    told.saves += usize::from(said.is_ok());
                    told.said = Some(said);
                    cx.notify();
                });
            });
        })
        .detach();
    }

    /// A refusal the form itself has, before anything is sent.
    pub fn refuse(told: &Entity<Told>, why: impl Into<SharedString>, cx: &mut App) {
        told.update(cx, |told, cx| {
            (told.said, told.of) = (Some(Err(why.into())), None);
            cx.notify();
        });
    }

    /// What to say under a form in which `form` stands now.
    pub fn said(told: &Entity<Told>, form: String, cx: &mut App) -> Option<Result<(), SharedString>> {
        told.update(cx, |told, _| {
            if told.of.as_ref().is_some_and(|of| *of != form) {
                told.said = None;
            }
            if told.said.is_some() {
                told.of = Some(form);
            }
            told.said.clone()
        })
    }
}

/// The lines under a form: what went wrong, or that it was kept.
pub fn verdict(said: Option<Result<(), SharedString>>, kept: &str, cx: &App) -> Option<AnyElement> {
    Some(match said? {
        Ok(()) => status(kept.to_string()).into_any_element(),
        Err(error) => failed(error, cx).into_any_element(),
    })
}

/// A field of a form that starts as `stored`, and starts again with each save of `told`.
pub fn field(id: &str, stored: &str, placeholder: &str, told: &Entity<Told>, window: &mut Window, cx: &mut App) -> Entity<Draft> {
    let id = format!("{id} {}", told.read(cx).saves);
    Draft::of(&id, stored, placeholder.to_string(), window, cx)
}

pub fn text_in(draft: &Entity<Draft>, cx: &App) -> String {
    Draft::text(draft, cx)
}

/// What is typed in `draft`, trimmed.
pub fn typed(draft: &Entity<Draft>, cx: &App) -> String {
    Draft::text(draft, cx).trim().to_string()
}

/// Hides what is typed in `draft`, from its first drawing on.
pub fn mask(draft: &Entity<Draft>, window: &mut Window, cx: &mut App) {
    let input = draft.read(cx).input.clone();
    window.use_keyed_state(("masked", input.entity_id()), cx, |window, cx| {
        input.update(cx, |input, cx| input.set_masked(true, window, cx));
    });
}

pub struct Lines {
    pub input: Entity<TextareaState>,
    _typed: Subscription,
}

/// A field of several lines, `rows` of them shown, kept as [`field`] is.
pub fn lines(id: &str, stored: &str, placeholder: &'static str, rows: usize, told: &Entity<Told>, window: &mut Window, cx: &mut App) -> Entity<Lines> {
    let id = format!("lines {id} {} {stored}", told.read(cx).saves);
    let stored: SharedString = stored.to_string().into();
    window.use_keyed_state(ElementId::Name(id.into()), cx, move |window, cx| {
        let input = cx.new(|cx| TextareaState::new(window, cx).rows(rows).default_value(stored).placeholder(placeholder));
        let _typed = cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Lines { input, _typed }
    })
}

pub fn text_of(lines: &Entity<Lines>, cx: &App) -> String {
    lines.read(cx).input.read(cx).value().to_string()
}

/// The lines of `text` that say something, as they are.
pub fn arguments(text: &str) -> Vec<String> {
    text.split('\n').filter(|line| !line.is_empty()).map(str::to_string).collect()
}

/// The lines of `text` that say something, trimmed.
pub fn names(text: &str) -> Vec<String> {
    text.split('\n').map(str::trim).filter(|line| !line.is_empty()).map(str::to_string).collect()
}

/// Whether `text` names a secret kept elsewhere: a secret itself never goes to the host.
pub fn reference(text: &str) -> bool {
    let rest = text.strip_prefix("keychain:").or_else(|| text.strip_prefix("op://"));
    rest.is_some_and(|rest| rest.starts_with(|first: char| !first.is_whitespace())) && !text.contains(['\r', '\n'])
}

type Pressed = Rc<dyn Fn(&Keystroke, &mut Window, &mut App) -> bool>;

struct Keys {
    pressed: Pressed,
    _heard: Subscription,
}

/// Hands the keys pressed inside `root` to `pressed` before a field there takes them; it answers whether the key was
/// its own.
pub fn keys(root: &FocusHandle, pressed: impl Fn(&Keystroke, &mut Window, &mut App) -> bool + 'static, window: &mut Window, cx: &mut App) {
    let pressed: Pressed = Rc::new(pressed);
    let (root, first) = (root.clone(), pressed.clone());
    let keys = window.use_keyed_state("keys", cx, |_, cx| {
        let this = cx.weak_entity();
        let heard = cx.intercept_keystrokes(move |event, window, cx| {
            let Some(pressed) = this.read_with(cx, |keys: &Keys, _| keys.pressed.clone()).ok() else { return };
            if !composing(&event.keystroke) && root.contains_focused(window, cx) && pressed(&event.keystroke, window, cx) {
                cx.stop_propagation();
            }
        });
        Keys { pressed: first, _heard: heard }
    });
    keys.update(cx, |keys, _| keys.pressed = pressed);
}

/// A field without the look of a form's (`rounded-md border p-2`).
pub fn plain(state: &Entity<InputState>, label: impl Into<SharedString>, cx: &App) -> Input {
    Input::new(state, label).rounded(radius::MD).border_color(look(cx).border).bg(gpui_kit::transparent_black()).p(px(8.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_reference_passes_for_a_secret() {
        assert!(["keychain:grok", "op://vault/item/field"].iter().all(|text| reference(text)));
        assert!(["", "keychain:", "op://", "keychain: x", "sk-123", "keychain:a\nb"].iter().all(|text| !reference(text)));
    }

    #[test]
    fn lines_keep_their_spaces_as_arguments_and_lose_them_as_names() {
        assert_eq!(arguments("--a\n two words \n\n"), ["--a", " two words "]);
        assert_eq!(names(" gpt \n\n  \nother"), ["gpt", "other"]);
    }
}
