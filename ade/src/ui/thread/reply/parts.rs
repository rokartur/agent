//! What the panels of private replies are made of: their way back to the message field, a list of rows the keyboard
//! walks, a pane of plain text, and their small lines and buttons.

use std::rc::Rc;

use ade_host::ipc::{SessionAction, SessionReply, session_action};
use ade_host::thread::open_link;
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ClipboardItem, Div, ElementId, Entity, FocusHandle, Global, KeyBinding, KeyDownEvent, ListAlignment, ListSizingBehavior, ListState, Pixels, Role, ScrollHandle, SharedString, Stateful, Task,
    Window, actions, div, list, point, px,
};

use crate::host;
use crate::look::{look, mono_family, radius, text};
use crate::ui::keys::composing;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::scroll_area::{Kind, Scrollbars};
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::kit::{focus_ring, focus_visible};
use crate::ui::thread::controls::plain_button;
use crate::ui::thread::prose::OnLink;

// A panel in which Tab goes to the next group of rows, as in the terminal, and not to the next control.
actions!(reply, [NextGroup, PreviousGroup]);

/// The key context of what [`NextGroup`] is for.
pub const GROUPS: &str = "ReplyGroups";

struct Bound;

impl Global for Bound {}

pub fn bind_groups(cx: &mut App) {
    if !cx.has_global::<Bound>() {
        cx.set_global(Bound);
        cx.bind_keys([KeyBinding::new("tab", NextGroup, Some(GROUPS)), KeyBinding::new("shift-tab", PreviousGroup, Some(GROUPS))]);
    }
}

pub type Run = Rc<dyn Fn(String, &mut Window, &mut App)>;
pub type Close = Rc<dyn Fn(&mut Window, &mut App)>;

/// How the command last run goes.
#[derive(Default)]
pub struct Wait {
    pub pending: bool,
    pub error: SharedString,
}

/// What every panel has from the message field that opened it.
#[derive(Clone)]
pub struct Desk {
    pub session: SharedString,
    pub wait: Entity<Wait>,
    pub run: Run,
    pub close: Close,
}

impl Desk {
    pub fn pending(&self, cx: &App) -> bool {
        self.wait.read(cx).pending
    }

    pub fn error(&self, cx: &App) -> SharedString {
        self.wait.read(cx).error.clone()
    }

    /// Runs a command of the session, whose answer takes the place of this one. Later, for the message field may answer
    /// into the panel that asks.
    pub fn run(&self, command: impl Into<String>, window: &mut Window, cx: &mut App) {
        let (run, command) = (self.run.clone(), command.into());
        window.defer(cx, move |window, cx| run(command, window, cx));
    }

    pub fn close(&self, window: &mut Window, cx: &mut App) {
        let close = self.close.clone();
        window.defer(cx, move |window, cx| close(window, cx));
    }

    /// Asks the session without showing the answer as a reply.
    pub fn ask(&self, command: impl Into<String>, cx: &App) -> Task<Result<SessionReply, String>> {
        let (id, command) = (self.session.to_string(), command.into());
        host::call(move |app| session_action(app, id, SessionAction::Command, command), cx)
    }
}

/// How wide the content of a dialog of `width` is.
pub fn inner(width: f32, window: &Window) -> Pixels {
    outer(width, window) - px(34.)
}

pub fn outer(width: f32, window: &Window) -> Pixels {
    px(width).min(window.viewport_size().width * 0.94)
}

/// The rows of a list, of which each can have the focus; the one that has it stays drawn out of sight too.
pub struct Rows {
    pub list: ListState,
    focus: Vec<FocusHandle>,
}

impl Rows {
    pub fn new(count: usize, cx: &App) -> Rows {
        let mut rows = Rows { list: ListState::new(0, ListAlignment::Top, px(480.)), focus: Vec::new() };
        rows.reset(count, cx);
        rows
    }

    /// Other rows, shown from the first.
    pub fn reset(&mut self, count: usize, cx: &App) {
        self.focus = (0..count).map(|_| cx.focus_handle()).collect();
        self.list.splice_focusable(0..self.list.item_count(), self.focus.iter().cloned().map(Some));
    }

    /// The rows that stand have changed what they say.
    pub fn redraw(&self) {
        self.list.splice_focusable(0..self.list.item_count(), self.focus.iter().cloned().map(Some));
    }

    pub fn len(&self) -> usize {
        self.focus.len()
    }

    pub fn handle(&self, ix: usize) -> Option<FocusHandle> {
        self.focus.get(ix).cloned()
    }

    /// The row that has the focus.
    pub fn at(&self, window: &Window) -> Option<usize> {
        self.focus.iter().position(|focus| focus.is_focused(window))
    }

    pub fn go(&self, ix: usize, window: &mut Window, cx: &mut App) {
        if let Some(focus) = self.focus.get(ix) {
            self.list.scroll_to_reveal_item(ix);
            focus.focus(window, cx);
        }
    }

    /// The list, as high as its rows and at most `most`. A row is as wide as the list, `width`.
    pub fn draw(&self, id: &'static str, name: &'static str, least: f32, most: Pixels, width: Pixels, mut row: impl FnMut(usize, &mut Window, &mut App) -> AnyElement + 'static) -> Stateful<Div> {
        let rows = list(self.list.clone(), move |ix, window, cx| div().w(width).child(row(ix, window, cx)).into_any_element()).with_sizing_behavior(ListSizingBehavior::Infer).w(width).max_h(most);
        div()
            .id(id)
            .role(Role::List)
            .aria_label(name)
            .relative()
            .flex_none()
            .min_h(px(least))
            .max_h(most)
            .when(self.len() > 0, |list| list.child(rows).child(Scrollbars::new((id, 1usize), &self.list, ScrollbarAxis::Vertical, Kind::System)))
    }
}

/// A row that is a button: `rounded-md p-2 hover:bg-surface-muted focus-visible:bg-surface-muted`.
pub fn choice(id: impl Into<ElementId>, name: impl Into<SharedString>, focus: &FocusHandle, disabled: bool, window: &Window, cx: &App) -> gpui_kit::base::Button {
    let lit = look(cx).surface_muted;
    plain_button(id, name)
        .track_focus(focus)
        .disabled(disabled)
        .flex()
        .flex_wrap()
        .flex_1()
        .min_w_0()
        .rounded(radius::MD)
        .p(px(8.))
        .when(!disabled, |row| row.cursor_pointer().hover(move |row| row.bg(lit)))
        .when(focus_visible(focus, window), |row| row.bg(lit))
}

/// Where a key moves text that shows `view` px of itself, as the browser does.
fn step(key: &str, view: f32) -> Option<f32> {
    Some(match key {
        "up" => -40.,
        "down" => 40.,
        "pageup" => -view * 0.875,
        "pagedown" | "space" => view * 0.875,
        "home" => f32::MIN,
        "end" => f32::MAX,
        _ => return None,
    })
}

/// Moves a pane by `by` px and says whether it could.
pub fn scroll(pane: &ScrollHandle, by: f32) -> bool {
    let (at, most) = (-f32::from(pane.offset().y), f32::from(pane.max_offset().y));
    let to = (at + by).clamp(0., most.max(0.));
    pane.set_offset(point(pane.offset().x, px(-to)));
    to != at
}

/// Text that scrolls in a place of its own and can have the focus; `wide` text scrolls sideways too.
pub fn pane(id: &'static str, wide: bool, focus: &FocusHandle, handle: &ScrollHandle, window: &Window, cx: &App, child: impl IntoElement) -> Div {
    let ring = focus_visible(focus, window).then(|| focus_ring(radius::MD, 0., 1., cx));
    let (focused, scrolled) = (focus.clone(), handle.clone());
    let area = div()
        .id(id)
        .data("tag", "pre")
        .track_focus(&focus.clone().tab_stop(true))
        .min_h_0()
        .flex_shrink(1.)
        .map(|area| if wide { area.overflow_scroll() } else { area.overflow_y_scroll() })
        .track_scroll(handle)
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            let keys = &event.keystroke;
            if !focused.is_focused(window) || keys.modifiers.modified() {
                return;
            }
            if let Some(by) = step(&keys.key, scrolled.bounds().size.height.into()) {
                scroll(&scrolled, by);
                cx.stop_propagation();
                window.refresh();
            }
        })
        .child(child);
    div().relative().flex().flex_col().min_h_0().child(area).child(Scrollbars::new((id, 1usize), handle, if wide { ScrollbarAxis::Both } else { ScrollbarAxis::Vertical }, Kind::System)).children(ring)
}

/// Text as a terminal shows it, 12 px.
pub fn mono(cx: &App) -> Div {
    text(div(), 400, 12., 20.).min_w_0().font_family(mono_family(cx))
}

/// What a click on an address in a reply does: the host opens it for this session.
pub fn opens(session: &SharedString) -> OnLink {
    let session = session.to_string();
    Rc::new(move |url, _, window, cx| {
        let (id, url) = (session.clone(), url.to_string());
        let opened = host::call(move |app| async move { open_link(app.state(), id, url).await }, cx);
        window
            .spawn(cx, async move |cx| {
                if opened.await.is_err() {
                    let _ = cx.update(|window, cx| toast_stack::show(Toast::warning("Could not open this link."), window, cx));
                }
            })
            .detach();
    })
}

pub fn status(id: &'static str, words: impl Into<SharedString>) -> Stateful<Div> {
    div().id(id).role(Role::Status).child(words.into())
}

/// What went wrong, or nothing.
pub fn alert(words: impl Into<SharedString>, cx: &App) -> Option<Stateful<Div>> {
    let (words, danger) = (words.into(), look(cx).danger);
    (!words.is_empty()).then(|| div().id("problem").role(Role::Alert).text_color(danger).child(words))
}

pub fn small(id: impl Into<ElementId>, variant: Variant, label: impl Into<SharedString>, disabled: bool, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Button {
    Button::new(id).size_of(Size::Sm).variant(variant).label(label).disabled(disabled).on_click(click)
}

pub fn copy(words: impl Into<String>, cx: &App) {
    cx.write_to_clipboard(ClipboardItem::new_string(words.into()));
}

/// Whether a key is one the panel may take: none is held with it, and it does not write a letter of another script.
pub fn plain_key(event: &KeyDownEvent) -> bool {
    !event.keystroke.modifiers.modified() && !composing(&event.keystroke)
}
