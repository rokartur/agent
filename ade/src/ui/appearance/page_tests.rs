//! The appearance page in the settings: what is tried on, kept, undone, edited and brought in.

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{ElementId, Entity, TestAppContext, VisualTestContext, px, size};

use super::*;
use crate::ui::settings::SettingsPage;
use crate::ui::stage::{self, Home};

fn open(cx: &mut TestAppContext) -> (Home, Entity<SettingsPage>, &'static mut VisualTestContext) {
    let (home, page, cx) = stage::open(cx, |window, cx| cx.new(|cx| SettingsPage::new(Some("Appearance".into()), window, cx)));
    // As high as the page: a press reaches only what is in view.
    cx.simulate_resize(size(px(1100.), px(6000.)));
    cx.run_until_parked();
    (home, page, cx)
}

fn click(id: impl Into<ElementId>, cx: &mut VisualTestContext) {
    let id = id.into();
    cx.update(|window, cx| window.click(id, cx));
    cx.run_until_parked();
}

/// The theme in use, and the one that is kept.
fn themes(cx: &mut VisualTestContext) -> (String, String) {
    cx.update(|_, cx| {
        let Appearance { shown, store, .. } = appearance(cx);
        (shown.light_theme.clone(), store.settings().light_theme.clone())
    })
}

fn kept(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| storage::get(model::STORAGE_KEY, cx))
}

#[gpui_kit::test]
fn a_card_under_the_pointer_is_tried_on_and_a_click_keeps_it_until_undone(cx: &mut TestAppContext) {
    let (_home, _, cx) = open(cx);
    let ground = |cx: &mut VisualTestContext| cx.update(|_, cx| look(cx).background);
    let (before, plain) = (themes(cx), ground(cx));
    assert_eq!(kept(cx), None);
    cx.update(|window, cx| window.hover(("theme", 1usize), cx));
    cx.run_until_parked();
    let tried = themes(cx);
    assert!(tried.0 != before.0 && tried.1 == before.1, "{tried:?}");
    assert_ne!(ground(cx), plain);
    assert_eq!(kept(cx), None);
    cx.update(|window, cx| window.hover("title", cx));
    cx.run_until_parked();
    assert_eq!((themes(cx), ground(cx)), (before.clone(), plain));

    click(("theme", 1usize), cx);
    assert_eq!(themes(cx), (tried.0.clone(), tried.0.clone()));
    assert!(kept(cx).unwrap().contains(&tried.0));
    cx.update(|window, cx| window.hover("title", cx));
    click("undo", cx);
    assert_eq!(themes(cx), before);
    click("redo", cx);
    assert_eq!(themes(cx).1, tried.0);
}

#[gpui_kit::test]
fn escape_leaves_the_editor_first_and_the_page_next(cx: &mut TestAppContext) {
    let (home, _, cx) = open(cx);
    click("theme editor", cx);
    assert!(cx.update(|window, _| window.try_find("palette").is_some() || window.try_find("save").is_some()));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.update(|window, _| window.try_find("save").is_none()));
    assert!(home.asked.borrow().is_empty());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(home.asked.take(), [Go::Panes]);
}

#[gpui_kit::test]
fn a_theme_that_is_brought_in_is_used_at_once(cx: &mut TestAppContext) {
    let (_home, _, cx) = open(cx);
    click("import", cx);
    let text = r##"{"name":"Night","mode":"light","colors":{"background":"#ffeedd","foreground":"#221100","primary.background":"#cc3300"}}"##;
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text.into()));
    cx.update(|window, cx| {
        let field = window.within("dialog").find_all("textarea").first().map(|field| field.bounds().center());
        if let Some(at) = field {
            window.click_at("dialog", at - window.find("dialog").bounds().origin, cx);
        }
    });
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" });
    cx.run_until_parked();
    cx.update(|window, cx| window.within("dialog").click("import", cx));
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| appearance(cx).theme_name()), "Night");
    assert_eq!(cx.update(|_, cx| color::hex(color::of(look(cx).background))), "#ffeeddff");
}
