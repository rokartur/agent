//! `@rokartur/ui/textarea`: a text of many lines. Its [`TextareaState`] says how many it shows (`rows`), or how it grows
//! with its text (`auto_grow`). Its corner drags it higher and lower, as every text area of a page has it, unless it is
//! `fixed`.

use gpui_kit::component::input as kit;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, CursorStyle, Edges, Entity, Focusable as _, Hitbox, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, SharedString, Window,
    black, canvas, point, px, white,
};
pub use kit::TextareaState;

use super::input::{Field, field_methods, frame, inner_style};
use super::placeholder::tinted;
use crate::look::{fade, look};

#[derive(IntoElement)]
pub struct Textarea {
    state: Entity<TextareaState>,
    field: Field,
    fixed: bool,
    over: Pixels,
    plain: Option<Pixels>,
}

field_methods!(Textarea);

impl Textarea {
    pub fn new(state: &Entity<TextareaState>, label: impl Into<SharedString>) -> Textarea {
        Textarea { state: state.clone(), field: Field { label: label.into(), ..Field::default() }, fixed: false, over: OVER, plain: None }
    }

    /// Without the corner that drags it: `resize-none`.
    pub fn fixed(mut self) -> Textarea {
        self.fixed = true;
        self
    }

    /// The room over and under the text, 8 px by default.
    pub fn over(mut self, over: Pixels) -> Textarea {
        self.over = over;
        self
    }

    /// A page's own `<textarea>`: `pad` around the text on all sides, and a placeholder of half the text's color.
    pub fn plain(mut self, pad: Pixels) -> Textarea {
        (self.over, self.plain) = (pad, Some(pad));
        self
    }

    /// Draws no box of its own, as the panel around it is one.
    pub fn bare(mut self) -> Textarea {
        self.field.bare = true;
        self
    }

    pub fn read_only(mut self, read_only: bool) -> Textarea {
        self.field.read_only = read_only;
        self
    }
}

/// What the engine keeps over and under the text.
const OVER: Pixels = px(8.);

/// What it keeps beside the text.
const BESIDE: Pixels = px(10.);

/// The border over and under the text's box.
const BORDERS: Pixels = px(2.);

/// How high a text area was dragged, and how far under the pointer its end is while it is.
#[derive(Default)]
struct Dragged {
    tall: Option<Pixels>,
    held: Option<Pixels>,
}

/// The corner that drags a text area higher, as Chromium draws it for `resize: vertical`.
fn grip(state: &Entity<TextareaState>, dragged: &Entity<Dragged>, disabled: bool, cx: &App) -> AnyElement {
    let color = fade(if look(cx).dark { white() } else { black() }, if disabled { 0.3 } else { 0.6 });
    let (state, held, moved, let_go) = (state.clone(), dragged.clone(), dragged.clone(), dragged.clone());
    let corner = |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
        window.insert_hitbox(Bounds::from_corners(bounds.bottom_right() - point(px(15.), px(15.)), bounds.bottom_right()), HitboxBehavior::BlockMouseExceptScroll)
    };
    let follow = move |bounds: Bounds<Pixels>, corner: Hitbox, window: &mut Window, _: &mut App| {
        window.set_cursor_style(CursorStyle::ResizeUpDown, &corner);
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase.bubble() && event.button == MouseButton::Left && corner.is_hovered(window) {
                // It may be lower than its rows from now on.
                state.update(cx, |state, cx| state.set_rows(1, cx));
                held.update(cx, |dragged, _| (dragged.tall, dragged.held) = (Some(bounds.size.height + BORDERS), Some(bounds.bottom() - event.position.y)));
                window.prevent_default();
                cx.stop_propagation();
            }
        });
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            if let (true, Some(under)) = (phase.bubble(), moved.read(cx).held) {
                moved.update(cx, |dragged, cx| {
                    dragged.tall = Some(event.position.y + under - bounds.top() + BORDERS);
                    cx.notify();
                });
            }
        });
        window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| let_go.update(cx, |dragged, _| dragged.held = None));
        // Two strokes across the corner.
        let at = |x: f32, y: f32| bounds.bottom_right() - point(px(x), px(y));
        for (from, to) in [((8.8, 2.), (1.8, 9.)), ((5.3, 2.), (1.8, 5.5))] {
            let mut path = PathBuilder::stroke(px(0.7));
            path.move_to(at(from.0, from.1));
            path.line_to(at(to.0, to.1));
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        }
    };
    canvas(corner, follow).absolute().inset_0().into_any_element()
}

impl RenderOnce for Textarea {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.state.focus_handle(cx);
        if !self.fixed {
            let dragged = window.use_keyed_state(("dragged", self.state.entity_id()), cx, |_, _| Dragged::default());
            if let Some(tall) = dragged.read(cx).tall {
                self = self.h(tall);
            }
            self.field.over = Some(grip(&self.state, &dragged, self.field.disabled, cx));
        }
        // The engine keeps 10 px beside the text and 8 over it, so that a drag from its edge still selects.
        let beside = if self.plain.is_some() { px(0.) } else { px(2.) };
        let edges = Edges { left: beside, right: beside, ..Edges::default() };
        let mut inside = kit::Textarea::new(&self.state).appearance(false).bordered(false).disabled(self.field.disabled).readonly(self.field.read_only).aria_label(self.field.label.clone());
        let style = inner_style(&self.field, edges, cx).my(self.over - OVER);
        let style = match self.plain {
            Some(pad) => {
                self.field.muted = Some(fade(look(cx).foreground, 0.5));
                style.mx(pad - BESIDE)
            }
            None => style,
        };
        gpui_kit::Styled::style(&mut inside).refine(&style);
        let inside = tinted(inside, &self.state, self.field.muted);
        // Tab goes on to the next control, as it does from the web's: a field that took it would hold the keyboard for good.
        let leaves = |to: &'static str| {
            move |window: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                if let Ok(to) = cx.build_action(to, None) {
                    window.dispatch_action(to, cx);
                }
            }
        };
        let (next, before) = (leaves("root::Tab"), leaves("root::TabPrev"));
        frame(self.state.entity_id(), self.field, &focus, 80., inside, window, cx)
            .capture_action(move |_: &kit::IndentInline, window, cx| next(window, cx))
            .capture_action(move |_: &kit::OutdentInline, window, cx| before(window, cx))
    }
}
