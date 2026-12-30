//! What stands in place of a view that failed to draw (`render-error-boundary.tsx`): the other panels, the drafts and the
//! menu go on, and "Try again" draws the view anew.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, EntityId, Role, SharedString, Window, canvas, div, point, px};

use super::kit::button::{Button, Size};
use crate::i18n::tr;
use crate::look::{look, text};

pub fn install(cx: &mut App) {
    // A panic outside of a view's drawing still ends the app at once, as a release without unwinding would.
    let told = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        told(panic);
        if !gpui_kit::panics_are_caught() {
            std::process::abort();
        }
    }));
    cx.on_render_failure(show);
}

/// The message shows only on request: it can include the user's own file names and text.
fn show(view: EntityId, message: SharedString, window: &mut Window, cx: &mut App) -> AnyElement {
    let details = window.use_keyed_state(("failure-details", view), cx, |_, _| false);
    let open = *details.read(cx);
    let (secondary, color) = (look(cx).text_secondary, look(cx).foreground);
    let mark = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            // Blink's disclosure triangle, in a square of 0.66 em.
            let mut path = gpui_kit::PathBuilder::fill();
            let at = |x: f32, y: f32| bounds.origin + point(bounds.size.width * x, bounds.size.height * y);
            let corners = if open { [at(0., 0.0667), at(1., 0.0667), at(0.5, 0.9333)] } else { [at(0.0667, 0.), at(0.9333, 0.5), at(0.0667, 1.)] };
            path.add_polygon(&corners, true);
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    );
    let summary = div()
        .id("summary")
        .data("tag", "summary")
        .role(Role::Button)
        .aria_label(tr("Error details", cx))
        .aria_expanded(open)
        .tab_index(0)
        .flex()
        .items_center()
        .gap(px(2.8))
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            details.update(cx, |open, cx| {
                *open = !*open;
                cx.notify();
            })
        })
        .child(mark.flex_none().mt(px(1.4)).size(px(9.24)))
        .child(tr("Error details", cx));
    let said = (!message.is_empty()).then(|| {
        div().id("details").data("tag", "details").w_full().child(summary).children(open.then(|| {
            let message = div().id("message").data("tag", "pre").mt(px(8.)).max_h(px(192.)).overflow_y_scroll().font_family(crate::look::mono_family(cx)).child(message);
            text(message, 400, 14., 20.)
        }))
    });
    text(div(), 400, 14., 20.)
        .id(("failure", view))
        .role(Role::Alert)
        .flex()
        .flex_col()
        .size_full()
        .items_start()
        .justify_center()
        .gap(px(12.))
        .overflow_y_scroll()
        .p(px(20.))
        .child(div().id("title").role(Role::Heading).aria_level(2).font_weight(gpui_kit::FontWeight::MEDIUM).child(tr("Could not display this view", cx)))
        .child(div().text_color(secondary).child(tr("Try opening this view again. You can still use the other panels.", cx)))
        .children(said)
        .child(Button::new("retry").size_of(Size::Sm).label(tr("Try again", cx)).on_click(move |_, _, cx| cx.retry_render(view)))
        .into_any_element()
}
