//! The window of a store that cannot be read: it says so and offers the details, and nothing else of Agent runs.

use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, ClipboardItem, Context, FocusHandle, FontWeight, Menu, MenuItem, Role, SharedString, StyledText, TextRun, Window, WindowAppearance, WindowBounds, WindowOptions, div, font, px, rgb,
    size,
};

const MONO: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(windows) {
    "Consolas"
} else {
    "monospace"
};
const TITLE: &str = "Agent couldn’t open your session index";
const FOUND: [&str; 3] = ["The format of ", "~/.agents/app/index.log", " is unrecognized or the first record is incomplete. Agent left the file unchanged."];
const ADVICE: &str = "Quit Agent and open the file with a compatible version of Agent. If the file is damaged, keep a copy before restoring a backup.";

fn details() -> String {
    format!("{TITLE}\n\n{}\n\n{ADVICE}", FOUND.concat())
}

pub fn open(cx: &mut App) {
    // The menu of an app with nothing to do: ⌘Q is bound with the others.
    cx.set_menus(vec![Menu::new("Agent").items([MenuItem::action("Quit Agent", crate::host::Quit)])]);
    let bounds = Bounds::centered(None, size(px(560.), px(390.)), cx);
    let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..crate::window_options(cx) };
    gpui_kit::open_window(options, cx, |window, cx| {
        crate::host::opened("main", window, cx);
        window.set_window_title("Agent recovery");
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.new(|cx| Recovery { focus: cx.focus_handle(), copied: false })
    })
    .detach_and_log_err(cx);
}

struct Recovery {
    focus: FocusHandle,
    copied: bool,
}

impl Render for Recovery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Recovery>) -> impl IntoElement {
        let dark = matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark);
        let (page, ink, face, edge) = if dark { (0x121212, 0xffffff, 0x6b6b6b, 0x858585) } else { (0xffffff, 0x000000, 0xefefef, 0x767676) };
        let [before, file, after] = FOUND;
        let found = SharedString::from(FOUND.concat());
        let mono = TextRun { len: file.len(), font: font(MONO), color: rgb(ink).into(), ..TextRun::default() };
        let plain = |text: &str| TextRun { len: text.len(), font: font(".SystemUIFont"), ..mono.clone() };
        let runs = vec![plain(before), mono.clone(), plain(after)];
        div().size_full().bg(rgb(page)).text_color(rgb(ink)).font_family(".SystemUIFont").text_size(px(14.)).line_height(px(21.)).child(
            div()
                .max_w(px(532.))
                .mx_auto()
                .pt(px(49.))
                .px(px(28.))
                .pb(px(14.))
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(div().id("title").role(Role::Heading).aria_level(1).text_size(px(17.5)).line_height(px(22.75)).font_weight(FontWeight::BOLD).child(TITLE))
                .child(StyledText::new(found).with_runs(runs))
                .child(ADVICE)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .child(
                            div()
                                .id("copy")
                                .role(Role::Button)
                                .aria_label("Copy details")
                                .track_focus(&self.focus)
                                .tab_index(0)
                                .px(px(11.2))
                                .py(px(4.2))
                                .bg(rgb(face))
                                .border_1()
                                .border_color(rgb(edge))
                                .rounded(px(3.))
                                .focus_visible(|style| style.border_color(rgb(0x4d90fe)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(details()));
                                    this.copied = true;
                                    cx.notify();
                                }))
                                .child("Copy details"),
                        )
                        .child(div().id("status").role(Role::Status).child(if self.copied { "Details copied." } else { "" })),
                ),
        )
    }
}
