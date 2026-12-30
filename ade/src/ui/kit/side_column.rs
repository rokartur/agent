//! The column of files at the right of a file or a diff, which a person drags wider at its left edge.

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, CursorStyle, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Render, Role, Window, div, px};

use super::{focus_ring, focus_visible, press};
use crate::i18n::tr;
use crate::look::{fade, look, radius};

const LEAST: f32 = 160.;
const MOST: f32 = 560.;
/// What the file keeps beside the tree.
const CONTENT: f32 = 256.;

type Inside = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// A column of files, as wide as this computer had it last.
pub struct SideColumn {
    /// Where its width is kept.
    key: &'static str,
    resize: &'static str,
    inside: Inside,
    /// None until a person drags it: `usual` of the row then.
    preferred: Option<f32>,
    usual: f32,
    /// The pointer and the width where a drag of its edge began.
    drag: Option<(Pixels, f32)>,
    /// The width of the row it stands in, with the file.
    pub room: f32,
    focus: FocusHandle,
}

fn most(room: f32) -> f32 {
    if room > 0. { (room - CONTENT).clamp(LEAST, MOST) } else { MOST }
}

impl SideColumn {
    /// `usual` is the part of the row it takes until it is dragged, up to 256 px.
    pub fn new(key: &'static str, resize: &'static str, usual: f32, inside: impl Fn(&mut Window, &mut App) -> AnyElement + 'static, cx: &mut Context<SideColumn>) -> SideColumn {
        let preferred = crate::storage::get(key, cx).and_then(|width| width.parse::<f32>().ok()).filter(|width| width.is_finite() && *width >= LEAST);
        SideColumn { key, resize, inside: Rc::new(inside), preferred, usual, drag: None, room: 0., focus: cx.focus_handle().tab_stop(true) }
    }

    pub fn width(&self) -> f32 {
        let usual = if self.room > 0. { (self.room * self.usual).min(256.) } else { 256. };
        self.preferred.unwrap_or(usual).min(most(self.room)).max(LEAST)
    }

    fn resize(&mut self, width: f32, cx: &mut Context<SideColumn>) {
        let width = width.min(most(self.room)).max(LEAST).round();
        self.preferred = Some(width);
        crate::storage::set(self.key, width.to_string(), cx);
        cx.notify();
    }
}

impl Render for SideColumn {
    fn render(&mut self, window: &mut Window, cx: &mut Context<SideColumn>) -> impl IntoElement {
        let width = self.width();
        let inside = (self.inside)(window, cx);
        let look = look(cx);
        let (over, strong) = (fade(look.border, 0.6), fade(look.accent, 0.4));
        let focused = focus_visible(&self.focus, window);
        let ring = focused.then(|| focus_ring(radius::MD, 0., 1., cx));
        let edge = div()
            .id("edge")
            .role(Role::Splitter)
            .aria_label(tr(self.resize, cx))
            .aria_numeric_value(f64::from(width))
            .aria_min_numeric_value(f64::from(LEAST))
            .aria_max_numeric_value(f64::from(most(self.room)))
            .track_focus(&self.focus)
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .w(px(4.))
            .cursor(CursorStyle::ResizeLeftRight)
            .hover(move |style| style.bg(over))
            .when(focused, |edge| edge.bg(strong))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.drag = Some((event.position.x, this.width()));
                    window.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let keys = &event.keystroke;
                if keys.modifiers.alt || keys.modifiers.control || keys.modifiers.platform {
                    return;
                }
                let next = match keys.key.as_str() {
                    "left" => this.width() + 16.,
                    "right" => this.width() - 16.,
                    "home" => LEAST,
                    "end" => most(this.room),
                    _ => return,
                };
                this.resize(next, cx);
                cx.stop_propagation();
                window.prevent_default();
            }))
            .children(ring);
        let follow = self.drag.map(|(start, from)| {
            let (moved, ended) = (cx.weak_entity(), cx.weak_entity());
            press::follow(
                CursorStyle::ResizeLeftRight,
                move |at, _, cx| drop(moved.update(cx, |column, cx| column.resize(from + f32::from(start - at.x), cx))),
                move |_, _, cx| {
                    let _ = ended.update(cx, |column, cx| {
                        column.drag = None;
                        cx.notify();
                    });
                },
            )
        });
        div()
            .relative()
            .flex()
            .flex_none()
            .h_full()
            .min_h_0()
            .w(px(width))
            .border_l_1()
            .border_color(fade(look.border, 0.6))
            .bg(look.background)
            .child(div().flex_1().min_w_0().child(inside))
            .child(edge)
            .children(follow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tree_leaves_the_file_its_room() {
        assert_eq!([most(0.), most(2000.), most(600.), most(300.)], [MOST, MOST, 344., LEAST]);
    }
}
