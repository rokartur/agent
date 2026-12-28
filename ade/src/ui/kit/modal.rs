//! A page over the window that asked for it, as the settings and the usage are: a large panel over the dimmed rest,
//! which stays as it is below. No [`super::dialog::Dialog`]: the window's shortcuts go on in it, and dialogs, toasts and
//! the lists of ctrl-tab open above it.

use std::time::Duration;

use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, FocusHandle, Pixels, Role, SharedString, Window, div, px};

use super::overlay::Motion;
use crate::look::{fade, look, page_width, radius, shadow, text, title_height};
use crate::ui::workspace::controls::drags_window;

/// Where the panel stands in its window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub top: Pixels,
    pub left: Pixels,
    pub width: Pixels,
    pub height: Pixels,
    /// A narrow window is filled: no edge, and at its top the strip of the title bar stays free.
    pub fills: bool,
}

const WIDEST: Pixels = px(1280.);
const HIGHEST: Pixels = px(960.);

impl Place {
    pub fn of(window: &Window, cx: &App) -> Place {
        // The panel leaves the window's own buttons free where they lie on the page.
        let strip = if cfg!(target_os = "macos") { title_height() } else { px(0.) };
        Place::new(window.viewport_size().width, window.viewport_size().height, page_width(window, cx), strip)
    }

    /// `seen` is the width of the window in the page's pixels, `strip` the height of what lies over its top.
    fn new(width: Pixels, height: Pixels, seen: f32, strip: Pixels) -> Place {
        if seen < 640. {
            return Place { top: px(0.), left: px(0.), width, height, fills: true };
        }
        let beside = px(if seen >= 1024. { 40. } else { 24. });
        let above = beside.max(strip);
        let (free, room) = (width - beside * 2., height - above - beside);
        let (wide, high) = (free.min(WIDEST), room.max(px(0.)).min(HIGHEST));
        Place { top: above + (room - high) / 2., left: beside + (free - wide) / 2., width: wide, height: high, fills: false }
    }

    /// The width of what is in it, inside its border.
    pub fn inner(&self) -> Pixels {
        if self.fills { self.width } else { self.width - px(2.) }
    }

    /// The corners of what is at the panel's edges, which it does not cut.
    pub fn corners(&self) -> Pixels {
        if self.fills { px(0.) } else { Pixels::from(radius::SURFACE) - px(1.) }
    }
}

const PANEL: Motion =
    Motion { enter: Duration::from_millis(150), exit: Duration::from_millis(150), slide: Duration::ZERO, from: 0., to: 0., grow: Duration::from_millis(150), small: 0.985, shrunk: 0.985 };
const BACKDROP: Motion = Motion { enter: Duration::from_millis(200), exit: Duration::from_millis(200), slide: Duration::ZERO, from: 0., to: 0., grow: Duration::ZERO, small: 1., shrunk: 1. };

/// The panel with `page` over its backdrop, or none once it is gone. `focus` holds the keyboard inside it, and `close` is
/// asked for by a press beside it.
pub fn modal(
    id: impl Into<ElementId>,
    name: SharedString,
    open: bool,
    focus: &FocusHandle,
    page: impl IntoElement,
    close: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let id = id.into();
    let pose = PANEL.sample_out(&super::part(&id, "panel"), open, window, cx)?;
    let dim = BACKDROP.sample_out(&super::part(&id, "backdrop"), open, window, cx).map_or(0., |pose| pose.opacity);
    let (at, look) = (Place::of(window, cx), look(cx));
    let backdrop = div()
        .id("modal-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .bg(fade(look.background, 0.46))
        .backdrop_blur(px(7.), 1.)
        .opacity(dim)
        .when(open, |backdrop| backdrop.on_click(move |_, window, cx| close(window, cx)));
    let strip = at.fills.then(|| drags_window(div().id("modal-strip")).flex_none().w_full().h(if cfg!(target_os = "macos") { title_height() } else { px(0.) }));
    let panel = text(div(), 400, 14., 20.)
        .id(id.clone())
        .role(Role::Dialog)
        .aria_label(name)
        .data("class", "page-modal")
        .when(!open, |panel| panel.data("closing", ""))
        .track_focus(focus)
        .occlude()
        .absolute()
        .top(at.top)
        .left(at.left)
        .w(at.width)
        .h(at.height)
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(look.background)
        .text_color(look.foreground)
        .when(!at.fills, |panel| panel.rounded(radius::SURFACE).border_1().border_color(look.border).shadow(vec![shadow(0.4, 25., 50., -12.)]))
        .fade(pose.opacity)
        .scale(pose.scale)
        .children(strip)
        .child(div().flex().flex_1().min_h_0().w_full().child(page))
        .focus_trap(id, focus);
    Some(div().absolute().inset_0().child(backdrop).child(panel).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_keeps_clear_of_the_window_and_its_buttons() {
        let at = |width: f32, height: f32| Place::new(px(width), px(height), width, px(52.));
        // Small windows are filled, larger ones show what is below at their edges.
        assert_eq!(at(600., 700.), Place { top: px(0.), left: px(0.), width: px(600.), height: px(700.), fills: true });
        assert_eq!(at(800., 700.), Place { top: px(52.), left: px(24.), width: px(752.), height: px(624.), fills: false });
        assert_eq!(at(1200., 800.), Place { top: px(52.), left: px(40.), width: px(1120.), height: px(708.), fills: false });
        // And it does not grow past its size.
        assert_eq!(at(2000., 1400.), Place { top: px(226.), left: px(360.), width: px(1280.), height: px(960.), fills: false });
        assert_eq!(at(1200., 800.).inner(), px(1118.));
    }
}
