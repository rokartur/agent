//! The status bar along the window's bottom. Each segment comes with its feature's milestone: M7 brings keep-awake
//! and the attention pill.

use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::status_bar::StatusBar;
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::session::Attention;

/// A session waiting on the user: its id, its title and why.
pub type Waiting = (String, SharedString, Attention);

/// `keep_awake` is the setting, `awake` whether `caffeinate` runs now.
pub fn status_bar(
    waiting: Vec<Waiting>,
    keep_awake: bool,
    awake: bool,
    open: impl Fn(&str, &mut Window, &mut App) + 'static,
    toggle_awake: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> StatusBar {
    let tooltip = match (keep_awake, awake) {
        (true, true) => "Keeping the Mac awake while agents work. Click to let it sleep.",
        (true, false) => "Keeps the Mac awake while agents work. Click to let it sleep.",
        (false, _) => "The Mac may sleep while agents work. Click to keep it awake.",
    };
    let awake_button = Button::new("keep-awake")
        .ghost()
        .xsmall()
        .icon(IconName::Sun)
        .map(|this| if awake { this.label("Awake").text_color(cx.theme().foreground) } else { this.accessibility_label("Keep awake") })
        .when(!keep_awake, |this| this.opacity(0.5))
        .tooltip(tooltip)
        .on_click(move |_, window, cx| toggle_awake(window, cx));
    StatusBar::new().right(awake_button).when(!waiting.is_empty(), |bar| bar.right(attention_pill(waiting, open, cx)))
}

/// The count of sessions waiting on the user; a click lists them, those that need an answer first, and a pick opens one.
fn attention_pill(waiting: Vec<Waiting>, open: impl Fn(&str, &mut Window, &mut App) + 'static, cx: &App) -> impl IntoElement {
    let open = Rc::new(open);
    let needs_you = waiting.iter().any(|(_, _, attention)| *attention == Attention::NeedsYou);
    Button::new("attention").ghost().xsmall().icon(IconName::Bell).label(format!("{} waiting", waiting.len())).when(needs_you, |this| this.text_color(cx.theme().warning)).dropdown_menu_with_anchor(
        Anchor::BottomRight,
        move |mut menu, _, _| {
            for (heading, wanted) in [("Needs you", Attention::NeedsYou), ("Finished", Attention::Finished)] {
                let mut rows = waiting.iter().filter(|(_, _, attention)| *attention == wanted).peekable();
                if rows.peek().is_none() {
                    continue;
                }
                menu = menu.label(heading);
                for (id, title, _) in rows {
                    let (open, id) = (open.clone(), id.clone());
                    menu = menu.item(PopupMenuItem::new(title.clone()).on_click(move |_, window, cx| open(&id, window, cx)));
                }
            }
            menu
        },
    )
}
