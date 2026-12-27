//! The sheet in a window: a key recorded there is saved, one that is taken is refused, and escape stops the recording
//! before it closes the sheet.

use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;

use super::super::tests::kit_window;
use super::*;

const MOD: &str = if MAC { "cmd" } else { "ctrl" };

fn button(id: &'static str, name: &'static str) -> ElementId {
    (ElementId::from(SharedString::from(id)), name).into()
}

#[gpui_kit::test]
async fn a_key_is_recorded_refused_removed_and_reset(cx: &mut TestAppContext) {
    let fixture = kit_window(cx, |_, cx| cx.new(|_| gpui_kit::Empty).into());
    let window = fixture.window;
    let update = |cx: &mut TestAppContext, act: &dyn Fn(&mut Window, &mut App)| {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            act(window, cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    let said = |id: &'static str, cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.find(button(id, "keys")).label().unwrap_or_default().to_string()
        })
        .unwrap()
    };
    update(cx, &|window, cx| {
        super::super::sheet(window, cx);
        super::super::sheet(window, cx);
    });
    update(cx, &|window, cx| window.click(button("ade::ToggleSidebar", "keys"), cx));
    assert_eq!(said("ade::ToggleSidebar", cx), "Press a key...");
    update(cx, &|window, cx| window.press(&format!("{MOD}-n"), cx));
    assert_eq!(said("ade::ToggleSidebar", cx), "Press a key...", "a taken key leaves it recording");
    update(cx, &|window, cx| window.press("escape", cx));
    assert!(!said("ade::ToggleSidebar", cx).starts_with("Press"), "escape stops the recording and leaves the sheet open");

    update(cx, &|window, cx| window.click(button("ade::ToggleSidebar", "keys"), cx));
    update(cx, &|window, cx| window.press("ctrl-shift-u", cx));
    fixture.saved(r#"{"ade::ToggleSidebar":"ctrl-shift-u"}"#, cx);
    update(cx, &|window, cx| window.click(button("ade::ToggleSidebar", "Remove"), cx));
    fixture.saved(r#"{"ade::ToggleSidebar":null}"#, cx);
    assert_eq!(said("ade::ToggleSidebar", cx), "None");
    update(cx, &|window, cx| window.click(button("ade::ToggleSidebar", "Reset"), cx));
    fixture.saved("{}", cx);
}
