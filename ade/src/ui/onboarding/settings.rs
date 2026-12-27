//! Settings' ways back to the welcome page (`onboarding-settings.tsx`): About → Welcome page, and Projects → Import
//! projects and their threads. The page takes the workspace's place, so both save the composers' drafts first and stay
//! put when that fails.

use gpui_kit::prelude::*;
use gpui_kit::{App, IntoElement, SharedString, Window, div, px};

use crate::look::{look, text};
use crate::ui::drafts;
use crate::ui::environments::parts::{about, problem, small};
use crate::ui::kit::button::Variant;

#[derive(Default)]
struct Opening {
    busy: bool,
    error: Option<SharedString>,
}

/// Settings → About: opens the welcome page again (`WelcomePageSetting`).
pub fn welcome_page_setting(window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    row("Welcome page", "See your agents and import projects.", false, window, cx)
}

/// Settings → Projects: opens the welcome page with every project found listed for review (`ImportProjectsSetting`).
pub fn import_projects_setting(window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    row("Import projects and their threads", "This computer", true, window, cx)
}

fn row(title: &'static str, description: &'static str, review: bool, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let opening = window.use_keyed_state(title, cx, |_, _| Opening::default());
    let (busy, error) = (opening.read(cx).busy, opening.read(cx).error.clone());
    let open = small("open", Variant::Secondary, "Open").name(format!("Open: {title}")).disabled(busy).on_click(move |_, window, cx| {
        opening.update(cx, |opening, cx| {
            *opening = Opening { busy: true, error: None };
            cx.notify();
        });
        let (saved, opening) = (drafts::flush(cx), opening.clone());
        window
            .spawn(cx, async move |cx| {
                let saved = saved.await;
                let _ = cx.update(|window, cx| {
                    opening.update(cx, |opening, cx| {
                        opening.busy = false;
                        opening.error = saved.as_ref().err().map(|error| format!("Could not save your drafts ({error}). They are still in the composer; try again.").into());
                        cx.notify();
                    });
                    if saved.is_ok() {
                        super::open(review, None, window, cx);
                    }
                });
            })
            .detach();
    });
    let foreground = look(cx).foreground;
    let words = div().flex().flex_col().gap(px(2.)).min_w_0().child(text(div(), 500, 14., 20.).text_color(foreground).child(title)).child(about(description, cx));
    div()
        .id(title)
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().flex().items_start().justify_between().gap(px(16.)).child(words).child(open))
        .children(error.map(|error| problem("problem", error, cx)))
}
