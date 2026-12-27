//! The page in a window: a key recorded in a row and a condition typed there are saved with the row's Save, a new
//! keybinding too, and the search keeps the rows it names.

use std::cell::RefCell;

use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;

use super::super::tests::kit_window;
use super::*;

fn part(id: &SharedString, name: &'static str) -> ElementId {
    (ElementId::from(id.clone()), name).into()
}

#[gpui_kit::test]
async fn a_row_is_edited_in_place_and_a_new_one_is_added(cx: &mut TestAppContext) {
    let made: Rc<RefCell<Option<Entity<KeysPage>>>> = Rc::default();
    let keeps = made.clone();
    let fixture = kit_window(cx, move |window, cx| {
        let page = cx.new(|cx| KeysPage::new(window, cx));
        *keeps.borrow_mut() = Some(page.clone());
        page.into()
    });
    let page = made.take().unwrap();
    let act = |cx: &mut TestAppContext, act: &dyn Fn(&mut KeysPage, &mut Window, &mut Context<KeysPage>)| {
        cx.update_window(fixture.window, |_, window, cx| {
            window.render_frame(cx);
            page.update(cx, |page, cx| act(page, window, cx));
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    let press = |cx: &mut TestAppContext, key: &str| {
        cx.update_window(fixture.window, |_, window, cx| window.press(key, cx)).unwrap();
        cx.run_until_parked();
    };
    let click = |cx: &mut TestAppContext, id: ElementId| {
        cx.update_window(fixture.window, |_, window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    let row = |cx: &mut TestAppContext, command: &str| page.read_with(cx, |page, _| page.rows.iter().find(|row| row.command == command).unwrap().id.clone());

    // The one modifier is the platform's own away from macOS.
    let control = if cfg!(target_os = "macos") { "ctrl" } else { "mod" };
    act(cx, &|_, _, _| {});
    let palette = row(cx, "ade::CommandPalette");
    click(cx, part(&palette, "key"));
    press(cx, "ctrl-shift-u");
    act(cx, &|page, _, cx| {
        let id = page.rows.iter().find(|row| row.command == "ade::CommandPalette").unwrap().id.clone();
        assert_eq!(page.drafts[&id].key, format!("{control}+shift+u"));
        page.change(&id, |draft| draft.when = "!terminalFocus".into(), cx);
    });
    click(cx, part(&palette, "save"));
    fixture.saved(r#"{"ade::CommandPalette":[{"key":"ctrl-shift-u","when":"!terminalFocus"}]}"#, cx);
    page.read_with(cx, |page, _| assert!(page.drafts.is_empty() && page.saving.is_none()));

    // Escape puts the row's own key back.
    let palette = row(cx, "ade::CommandPalette");
    click(cx, part(&palette, "key"));
    press(cx, "escape");
    page.read_with(cx, |page, _| assert!(page.recording.is_none() && page.drafts[&palette].key == format!("{control}+shift+u")));

    act(cx, &|page, _, _| {
        page.drafts.clear();
        page.adding = Some("ade::ToggleBroadcast".into());
    });
    click(cx, part(&NEW.into(), "key"));
    press(cx, "ctrl-shift-y");
    click(cx, part(&NEW.into(), "save"));
    // The host writes the file on a thread of its own.
    for _ in 0..500 {
        if page.read_with(cx, |page, _| page.saving.is_none()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(4));
        cx.run_until_parked();
    }
    page.read_with(cx, |page, _| assert_eq!(page.adding, None));
    act(cx, &|page, _, _| assert!(page.rows.iter().any(|row| row.command == "ade::ToggleBroadcast" && row.key == format!("{control}+shift+y"))));

    act(cx, &|page, window, cx| {
        page.search.update(cx, |search, cx| {
            search.focus(window, cx);
            search.set_value("broadcast", window, cx);
        })
    });
    press(cx, "escape");
    page.read_with(cx, |page, cx| assert_eq!(page.search.read(cx).value(), ""));
}
