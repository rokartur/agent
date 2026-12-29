//! The parts the bots' pages share (`bots-parts.tsx`).

use std::rc::Rc;

use ade_core::bots::{Bot, BotState};
use ade_host::bots::{BotChange, View};
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Context, Div, ElementId, Entity, FocusHandle, PathBuilder, Role, SharedString, Stateful, Subscription, Window, canvas, div, point};

use super::figure::Figure;
use super::state::{Acts, bots};
use crate::look::page::{px, text};
use crate::look::{look, mix_srgb, radius};
use crate::query::{self, Held};
use crate::ui::automations::model::relative_time;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::markdown::Markdown;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::select::{self, Select};
use crate::ui::kit::textarea::TextareaState;
use crate::ui::kit::tooltip::{Keys, Tooltip};
use crate::ui::kit::{focus_ring, focus_visible, part};
use crate::ui::nav::{self, BotPlace, Go, Page};

pub use gpui_kit::base::ScrollbarAxis;

/// What every page of the bots has: the view, and its changes with what is said of them.
pub struct Ctx {
    pub bots: Held<View>,
    pub acts: Entity<Acts>,
    _changes: [Subscription; 2],
}

impl Ctx {
    pub fn new<V: 'static>(cx: &mut Context<V>) -> Ctx {
        let acts = cx.new(|_| Acts::default());
        Ctx::sharing(&acts, cx)
    }

    /// For a part of a page: its changes are said on the page.
    pub fn sharing<V: 'static>(acts: &Entity<Acts>, cx: &mut Context<V>) -> Ctx {
        let (bots, acts) = (bots(cx), acts.clone());
        let _changes = [query::watch(&bots, cx), cx.observe(&acts, |_, _, cx| cx.notify())];
        Ctx { bots, acts, _changes }
    }

    /// The bots, None until they are read the first time.
    pub fn view(&self, cx: &App) -> Option<Rc<View>> {
        self.bots.data(cx).cloned()
    }

    pub fn busy(&self, cx: &App) -> bool {
        self.acts.read(cx).is_busy()
    }
}

pub fn now() -> u64 {
    ade_core::store::now_ms()
}

pub fn go(place: BotPlace, window: &mut Window, cx: &mut App) {
    nav::go(Go::Page(Page::Bots(place)), window, cx);
}

pub fn open_bot(id: &str, window: &mut Window, cx: &mut App) {
    go(BotPlace::Bot(id.into(), None), window, cx);
}

/// Shows a session in the chat, over the bots' page.
pub fn open_session(id: &str, window: &mut Window, cx: &mut App) {
    nav::go(Go::Session(id.into()), window, cx);
}

/// A click that makes a change and then says `note`.
pub fn acts_on(acts: &Entity<Acts>, change: BotChange, note: &'static str) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let acts = acts.clone();
    move |_, _, cx| acts.update(cx, |acts, cx| acts.change(change.clone(), note, cx, |_, _| ()))
}

/// The small button of the bots' cards.
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, variant: Variant) -> Button {
    Button::new(id).size_of(Size::Sm).variant(variant).label(label)
}

/// A list of values under its name, or named for a screen reader alone. The value may be one the list no longer has, a
/// deleted project for one: it still shows.
pub struct Choice {
    id: ElementId,
    label: SharedString,
    value: String,
    options: Vec<(String, String)>,
    hide: bool,
    disabled: bool,
}

/// The kit's select has no empty value.
const NONE: &str = "-";

impl Choice {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, value: impl Into<String>) -> Choice {
        Choice { id: id.into(), label: label.into(), value: value.into(), options: Vec::new(), hide: false, disabled: false }
    }

    pub fn options<V: Into<String>, L: Into<String>>(mut self, options: impl IntoIterator<Item = (V, L)>) -> Choice {
        self.options.extend(options.into_iter().map(|(value, label)| (value.into(), label.into())));
        self
    }

    /// Only a screen reader hears its label.
    pub fn hide_label(mut self) -> Choice {
        self.hide = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Choice {
        self.disabled = disabled;
        self
    }

    pub fn on_change(mut self, change: impl Fn(String, &mut Window, &mut App) + 'static) -> Div {
        if !self.options.iter().any(|(value, _)| *value == self.value) {
            self.options.push((self.value.clone(), self.value.clone()));
        }
        let kept = |value: String| if value.is_empty() { NONE.to_string() } else { value };
        let select = Select::new(self.id, self.label.clone(), kept(self.value))
            .options(self.options.into_iter().map(|(value, label)| select::Choice::new(kept(value), label)))
            .disabled(self.disabled)
            .on_change(move |value, window, cx| change(if value == NONE { String::new() } else { value.to_string() }, window, cx));
        let field = div().flex().flex_col().min_w_0().gap(px(4.));
        if self.hide { field.child(select) } else { field.child(text(div(), 500, 13., 20.).child(self.label)).child(select) }
    }
}

/// The bots to choose from, those put away left out.
pub fn bot_options(view: &View, first: (&str, &str)) -> Vec<(String, String)> {
    let bots = view.bots.iter().filter(|bot| bot.state != BotState::Archived).map(|bot| (bot.id.clone(), bot.name.clone()));
    std::iter::once((first.0.to_string(), first.1.to_string())).chain(bots).collect()
}

/// `.bots-page`.
pub fn page(id: &'static str, name: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Region)
        .aria_label(name.into())
        .data("class", "bots-page")
        .flex()
        .flex_col()
        .w_full()
        .max_w(px(960.))
        .min_h_0()
        .min_w_0()
        .h_full()
        .gap(px(12.))
        .mx_auto()
        .pt(px(18.))
        .px(px(24.))
}

/// `.bots-scroll`: what of a page scrolls.
pub fn scroll(id: impl Into<ElementId>) -> ScrollArea {
    ScrollArea::plain(id, ScrollbarAxis::Vertical).flex_1()
}

/// The column in it.
pub fn column() -> Div {
    div().flex().flex_col().flex_none().gap(px(12.)).pb(px(32.))
}

/// `.bots-head`, its title and a line under it; what else is in the head comes as children.
pub fn page_head(title: impl Into<SharedString>, note: impl Into<SharedString>, cx: &App) -> Div {
    let note = note.into();
    head().child(div().flex_1().min_w_0().child(text(div(), 600, 18., 26.).child(title.into())).when(!note.is_empty(), |words| words.child(quiet(note, cx))))
}

pub fn head() -> Div {
    div().flex().flex_none().flex_wrap().items_center().gap_x(px(12.)).gap_y(px(8.)).pr(px(32.))
}

/// `.bots-quiet`.
pub fn quiet(words: impl IntoElement, cx: &App) -> Div {
    text(div(), 400, 12., 17.).text_color(look(cx).text_secondary).child(words)
}

/// How long ago, as a card says it.
pub fn when(at: u64, now: u64, cx: &App) -> Div {
    quiet(relative_time(at, now), cx).flex_none()
}

/// What the last change came to, until it is put away.
pub fn notices(acts: &Entity<Acts>, cx: &App) -> Option<impl IntoElement + use<>> {
    let said = acts.read(cx);
    let failed = !said.error.is_empty();
    let words = if failed { said.error.clone() } else { said.note.clone() };
    if words.is_empty() {
        return None;
    }
    let (look, acts) = (look(cx), acts.clone());
    // The danger color alone is too light for small text on this surface.
    let color = if failed { mix_srgb(look.danger, 0.8, look.foreground) } else { look.foreground };
    Some(
        text(div(), 400, 13., 20.)
            .id("bots-notice")
            .role(if failed { Role::Alert } else { Role::Status })
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .p(px(4.))
            .pl(px(12.))
            .rounded(radius::LG)
            .bg(look.surface_muted)
            .text_color(color)
            .child(div().flex_1().min_w_0().child(words))
            .child(button("dismiss-notice", "Dismiss", Variant::Ghost).on_click(move |_, _, cx| acts.update(cx, |acts, cx| acts.dismiss(cx)))),
    )
}

/// `.bots-empty`.
pub fn empty(title: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    div().id("bots-empty").role(Role::Status).flex().flex_none().flex_col().items_center().gap(px(10.)).px(px(16.)).py(px(48.)).text_color(look(cx).text_secondary).child(title.into())
}

/// `.bots-card`.
pub fn card(id: impl Into<ElementId>, name: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let look = look(cx);
    div()
        .id(id)
        .role(Role::Article)
        .aria_label(name.into())
        .flex()
        .flex_col()
        .flex_none()
        .min_w_0()
        .gap(px(8.))
        .px(px(14.))
        .py(px(12.))
        .rounded(px(10.))
        .border_1()
        .border_color(look.border)
        .bg(look.surface_raised)
}

/// The first and the last line of a card.
pub fn line() -> Div {
    div().flex().flex_wrap().items_center().gap_x(px(8.)).gap_y(px(6.))
}

pub fn heading(words: impl Into<SharedString>) -> Div {
    text(div(), 600, 14., 20.).child(words.into())
}

/// `.bots-subhead`, the heading of a part of a page.
pub fn subhead(words: impl Into<SharedString>) -> Div {
    div().flex().flex_none().items_center().justify_between().gap(px(8.)).pt(px(8.)).child(heading(words))
}

pub fn stacked() -> Div {
    div().flex().flex_col().flex_none().gap(px(8.))
}

/// `blockquote` of a card.
pub fn quote(words: impl Into<SharedString>, cx: &App) -> Div {
    let look = look(cx);
    div().pl(px(10.)).border_l_2().border_color(look.border_strong).text_color(look.text_secondary).child(words.into())
}

/// `.bots-line-row`.
pub fn line_row(cx: &App) -> Div {
    div().flex().items_center().gap(px(10.)).px(px(4.)).py(px(6.)).border_b_1().border_color(look(cx).border_subtle)
}

pub fn spacer() -> Div {
    div().flex_1()
}

/// `.bots-dot`.
pub fn dot(id: impl Into<ElementId>) -> Stateful<Div> {
    div().id(id).role(Role::Image).aria_label("Unread").flex_none().size(px(8.)).rounded_full().bg(gpui_kit::rgb(0x3d7dea))
}

/// What a bot wrote, or was told: Markdown, 22rem high at most, in an entry of a list.
pub fn written(id: impl Into<ElementId>, words: &str) -> Option<gpui_kit::AnyElement> {
    boxed(id.into(), words, Markdown::in_item)
}

/// The same outside a list.
pub fn summary(id: impl Into<ElementId>, words: &str) -> Option<gpui_kit::AnyElement> {
    boxed(id.into(), words, |words| words)
}

fn boxed(id: ElementId, words: &str, stands: fn(Markdown) -> Markdown) -> Option<gpui_kit::AnyElement> {
    (!words.trim().is_empty()).then(|| ScrollArea::plain(part(&id, "scroll"), ScrollbarAxis::Vertical).max_h(px(352.)).child(stands(markdown(id, words))).into_any_element())
}

/// Markdown of a bot, whose links to a session lead there and whose others open in the browser.
pub fn markdown(id: impl Into<ElementId>, words: &str) -> Markdown {
    Markdown::new(id, words.to_string()).on_link(|target, _, window, cx| match target.href.strip_prefix("ade://session/") {
        Some(session) => open_session(session, window, cx),
        None if ["https://", "http://", "mailto:"].iter().any(|scheme| target.href.starts_with(scheme)) => cx.open_url(&target.href),
        None => {}
    })
}

/// `button.bots-link`: words that lead somewhere, underlined under the pointer.
pub fn link(id: impl Into<ElementId>, words: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let words = words.into();
    pressable(id, words.clone(), radius::SM, window, cx).min_w_0().hover(|link| link.underline()).child(div().truncate().child(words))
}

/// A thing of the bots' own to press: with the keyboard's focus and its ring, and pressed by Enter and Space.
pub fn pressable(id: impl Into<ElementId>, name: impl Into<SharedString>, corners: impl Into<gpui_kit::Pixels>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let id = id.into();
    let focus: FocusHandle = window.use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone();
    let ring = focus_visible(&focus, window).then(|| focus_ring(corners, 0., 1., cx));
    div().id(id).role(Role::Button).aria_label(name.into()).track_focus(&focus).relative().cursor_pointer().children(ring)
}

/// A bot's figure and name in a line of text, which opens its page with `opens`.
pub fn bot_name(id: impl Into<ElementId>, bot: Option<&Bot>, opens: bool, window: &mut Window, cx: &mut App) -> gpui_kit::AnyElement {
    let Some(bot) = bot else { return quiet("A removed bot", cx).into_any_element() };
    let of = bot.id.clone();
    let named = if opens { pressable(id, bot.name.clone(), radius::SM, window, cx).hover(|name| name.underline()).on_click(move |_, window, cx| open_bot(&of, window, cx)) } else { div().id(id) };
    text(named, 500, 14., 20.)
        .flex()
        .min_w_0()
        .max_w(px(256.))
        .items_center()
        .gap(px(6.))
        .child(Figure::new(bot.avatar, 14.))
        .child(div().truncate().child(SharedString::from(bot.name.clone())))
        .into_any_element()
}

/// `IconButton` of the window: a sign of 16 px with its name and its key in a tooltip.
pub fn icon_button(id: impl Into<ElementId>, name: &'static str, sign: &str, keys: &'static str, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let (back, over, color) = (look(cx).surface_muted, look(cx).foreground, look(cx).text_secondary);
    let button = pressable(id, name, radius::MD, window, cx).p(px(6.)).rounded(radius::MD).text_color(color).hover(move |button| button.bg(back).text_color(over)).child(icon(sign, 16.));
    Tooltip::text(name).keys(Keys::Pressed(keys.into())).on(button)
}

/// `<details>`: closed until its summary is pressed.
pub fn details(id: impl Into<ElementId>, summary: impl Into<SharedString>, gap: f32, window: &mut Window, cx: &mut App, content: impl FnOnce(&mut Window, &mut App) -> gpui_kit::AnyElement) -> Div {
    let (id, summary) = (id.into(), summary.into());
    let open = open_state(&id, window, cx);
    let shown = *open.read(cx);
    let head = pressable(id, summary.clone(), radius::SM, window, cx)
        .aria_expanded(shown)
        .flex()
        .items_center()
        .on_click(move |_, _, cx| {
            open.update(cx, |open, cx| {
                *open = !*open;
                cx.notify();
            });
        })
        .child(disclosure(shown))
        .child(summary);
    div().flex().flex_col().gap(px(gap)).child(div().flex().child(head)).when(shown, |details| details.child(content(window, cx)))
}

fn open_state(id: &ElementId, window: &mut Window, cx: &mut App) -> Entity<bool> {
    window.use_keyed_state(part(id, "open"), cx, |_, _| false)
}

/// Whether the `details` of that id, drawn in the same place, is open.
pub fn is_unfolded(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> bool {
    *open_state(&id.into(), window, cx).read(cx)
}

/// The browser's own triangle of a `summary` at 14 px, in the color of its words.
fn disclosure(open: bool) -> impl IntoElement {
    const SIDE: f32 = 9.24;
    const TIP: f32 = 0.86 * SIDE;
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y + 5.38));
            let corners = if open { [at(0., 0.), at(SIDE, 0.), at(SIDE / 2., TIP)] } else { [at(0., 0.), at(TIP, SIDE / 2.), at(0., SIDE)] };
            let mut path = PathBuilder::fill();
            path.add_polygon(&corners, true);
            if let Ok(path) = path.build() {
                window.paint_path(path, window.text_style().color);
            }
        },
    )
    .flex_none()
    .w(px(12.))
    .h(px(20.))
}

/// A field with `value` in it.
pub fn field<V: 'static>(value: impl Into<SharedString>, window: &mut Window, cx: &mut Context<V>) -> Entity<InputState> {
    let value = value.into();
    let field = cx.new(|cx| InputState::new(window, cx).default_value(value));
    cx.observe(&field, |_, _, cx| cx.notify()).detach();
    field
}

/// A field of `rows` lines with `value` in it.
pub fn area<V: 'static>(value: impl Into<SharedString>, rows: usize, window: &mut Window, cx: &mut Context<V>) -> Entity<TextareaState> {
    let value = value.into();
    let field = cx.new(|cx| TextareaState::new(window, cx).rows(rows).default_value(value));
    cx.observe(&field, |_, _, cx| cx.notify()).detach();
    field
}
