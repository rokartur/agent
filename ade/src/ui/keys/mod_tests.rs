//! Key presses in a window: what the focused view, the window's root and the recorder hear of them.

use std::cell::RefCell;
use std::sync::Mutex;

use ade_core::store::Store;
use gpui_kit::{Context, FocusHandle, TestAppContext, VisualTestContext, div};

use super::*;

const MOD: &str = if MAC { "cmd" } else { "ctrl" };

/// A view with the focus inside the contexts of `inside`, outermost first.
struct Pane {
    focus: FocusHandle,
    inside: &'static [&'static str],
    heard: Rc<RefCell<Vec<String>>>,
}

impl Render for Pane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Pane>) -> impl IntoElement {
        let heard = self.heard.clone();
        let field = div().track_focus(&self.focus).on_key_down(move |event, _, cx| heard.borrow_mut().push(event.keystroke.unparse(cx.platform_info().os)));
        self.inside.iter().rev().fold(field.into_any_element(), |inner, name| div().key_context(*name).child(inner).into_any_element())
    }
}

struct Fixture {
    ran: Rc<RefCell<Vec<String>>>,
    heard: Rc<RefCell<Vec<String>>>,
    root: tempfile::TempDir,
    app: ade_host::shell::AppHandle,
}

impl Fixture {
    /// What ran and what the view heard since the last time.
    fn take(&self) -> (Vec<String>, Vec<String>) {
        (self.ran.take(), self.heard.take())
    }
}

fn window<'a>(cx: &'a mut TestAppContext, inside: &'static [&'static str]) -> (Fixture, &'a mut VisualTestContext) {
    // The host reads keybindings.json on a thread of its own, and its answer may come at any time of the test.
    cx.executor().allow_parking();
    let root = tempfile::tempdir().unwrap();
    let app = crate::host::tests::host(cx, |app| {
        app.manage(Mutex::new(Store::open(root.path()).unwrap()));
    });
    let (ran, heard) = (Rc::<RefCell<Vec<String>>>::default(), Rc::<RefCell<Vec<String>>>::default());
    let (runs, hears) = (ran.clone(), heard.clone());
    let (_, cx) = cx.add_window_view(move |window, cx| {
        install(window, cx);
        let shown = cx.new(|_| nav::Shown::default());
        nav::serve(window, shown, cx, move |to, _, _| {
            if let Go::Command(command) = to {
                runs.borrow_mut().push(command.to_string());
            }
        });
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Pane { focus, inside, heard: hears }
    });
    cx.run_until_parked();
    (Fixture { ran, heard, root, app }, cx)
}

fn strings(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|text| text.to_string()).collect()
}

#[gpui_kit::test]
fn a_commands_key_runs_it_and_goes_no_further_and_every_other_press_goes_on(cx: &mut TestAppContext) {
    let (keys, cx) = window(cx, &["Workspace", "Composer", "Input"]);
    cx.simulate_keystrokes(&format!("{MOD}-b a"));
    assert_eq!(keys.take(), (strings(&["ade::ToggleSidebar"]), strings(&["a"])));
    cx.simulate_keystrokes(&format!("{MOD}-shift-]"));
    assert_eq!(keys.take().0, ["ade::NextTab"]);
}

#[gpui_kit::test]
fn what_the_window_says_and_skips_decides(cx: &mut TestAppContext) {
    let (keys, cx) = window(cx, &["Workspace"]);
    cx.update(|window, cx| {
        values(window, [("multipleThreads", true)], cx);
        values(window, [("rightPanelOpen", true)], cx);
        skip(window, ["ade::Quit"], cx);
    });
    cx.simulate_keystrokes(&format!("{MOD}-shift-]"));
    assert_eq!(keys.take().0, ["ade::NextThread"]);
    cx.simulate_keystrokes(&format!("{MOD}-q"));
    assert_eq!(keys.take(), (Vec::new(), vec![format!("{MOD}-q")]));
    assert!(cx.update(|_, cx| pressing("ade::Quit", cx) && !pressing("ade::ToggleSidebar", cx)));
}

#[gpui_kit::test]
fn a_held_key_runs_a_toggle_once(cx: &mut TestAppContext) {
    let (keys, cx) = window(cx, &["Workspace"]);
    let press = Press { place: "b".into(), typed: "b".into(), ctrl: !MAC, meta: MAC, ..Press::default() };
    for held in [false, true, true] {
        press::next(Press { held, ..press.clone() });
        cx.simulate_keystrokes(&format!("{MOD}-b"));
    }
    assert_eq!(keys.take(), (strings(&["ade::ToggleSidebar"]), Vec::new()));
    // A letter of another layout on the key does not move the command.
    press::next(Press { typed: "и".into(), ..press });
    cx.simulate_keystrokes(&format!("{MOD}-и"));
    assert_eq!(keys.take().0, ["ade::ToggleSidebar"]);
}

#[gpui_kit::test]
async fn a_change_of_the_file_works_on_the_next_press(cx: &mut TestAppContext) {
    let (keys, cx) = window(cx, &["Workspace"]);
    cx.update(|_, cx| assert_eq!(hint("ade::ToggleSidebar", cx).as_deref(), Some(if MAC { "⌘B" } else { "Ctrl+B" })));
    std::fs::write(keys.root.path().join("keybindings.json"), r#"{"ade::ToggleSidebar": "ctrl-shift-u", "ade::CommandPalette": null}"#).unwrap();
    keys.app.emit("keybindings-changed", ()).unwrap();
    for _ in 0..500 {
        cx.run_until_parked();
        if cx.update(|_, cx| hint("ade::CommandPalette", cx).is_none()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    cx.simulate_keystrokes(&format!("{MOD}-b {MOD}-k ctrl-shift-u"));
    assert_eq!(keys.take(), (strings(&["ade::ToggleSidebar"]), vec![format!("{MOD}-b"), format!("{MOD}-k")]));
    cx.update(|_, cx| assert_eq!(hint("ade::ToggleSidebar", cx).as_deref(), Some(if MAC { "⌃⇧U" } else { "Ctrl+Shift+U" })));
    cx.update(|_, cx| assert_eq!(signs("ade::ToggleSidebar", cx), if MAC { ["⌃", "⇧", "U"] } else { ["Ctrl", "Shift", "U"] }));
    cx.update(|_, cx| assert!(signs("ade::CommandPalette", cx).is_empty()));
}

#[gpui_kit::test]
fn the_undo_key_is_the_notices_right_after_the_action_and_then_the_fields(cx: &mut TestAppContext) {
    let (keys, cx) = window(cx, &["Workspace", "Composer", "Input"]);
    let undo = format!("{MOD}-z");
    cx.update(|window, cx| offer_undo(window, true, cx));
    cx.simulate_keystrokes(&undo);
    assert_eq!(keys.take().0, [dispatch::UNDO]);
    cx.simulate_keystrokes(&format!("a {undo}"));
    assert_eq!(keys.take(), (Vec::new(), strings(&["a", &undo])));
    cx.update(|window, cx| {
        offer_undo(window, true, cx);
        release_undo(window, cx);
    });
    cx.simulate_keystrokes(&undo);
    assert_eq!(keys.take(), (Vec::new(), vec![undo]));
}

#[gpui_kit::test]
fn the_recorder_hears_a_key_instead_of_its_command_until_it_is_dropped(cx: &mut TestAppContext) {
    let (keys, cx) = window(cx, &["Workspace", "Overlay"]);
    let recorded = Rc::<RefCell<Vec<Recorded>>>::default();
    let hears = recorded.clone();
    let recording = cx.update(|window, cx| record(window, cx, move |key, _, _| hears.borrow_mut().push(key)));
    cx.simulate_keystrokes("ctrl-shift-u backspace escape");
    assert_eq!(recorded.take(), [Recorded::Key("ctrl-shift-u".into()), Recorded::Cleared, Recorded::Cancelled]);
    assert_eq!(keys.take(), (Vec::new(), Vec::new()));
    // Tab moves on to the next control.
    cx.simulate_keystrokes("tab");
    assert_eq!((recorded.take(), keys.take().1), (vec![Recorded::Cancelled], strings(&["tab"])));
    drop(recording);
    cx.simulate_keystrokes(&format!("{MOD}-b"));
    assert_eq!((recorded.take().len(), keys.take().0), (0, strings(&["ade::ToggleSidebar"])));
}

#[gpui_kit::test]
fn ctrl_c_is_escape_in_a_dialog_and_the_views_own_elsewhere(cx: &mut TestAppContext) {
    let (keys, cx) = window(cx, &["Workspace", "Overlay"]);
    cx.simulate_keystrokes("ctrl-c");
    assert_eq!(keys.take(), (Vec::new(), strings(&["escape"])));
}

#[gpui_kit::test]
fn a_window_without_the_keymap_keeps_its_keys(cx: &mut TestAppContext) {
    let (keys, _) = window(cx, &["Workspace"]);
    let heard = keys.heard.clone();
    let (_, other) = cx.add_window_view(move |window, cx| {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Pane { focus, inside: &["Workspace"], heard }
    });
    other.simulate_keystrokes(&format!("{MOD}-b"));
    assert_eq!(keys.take(), (Vec::new(), vec![format!("{MOD}-b")]));
}

/// A window with the kit's dialogs over `view`, and the keymap over a file of its own.
pub struct Kit {
    pub window: AnyWindowHandle,
    root: tempfile::TempDir,
    _app: ade_host::shell::AppHandle,
}

impl Kit {
    /// Waits until keybindings.json holds this document and the window shows it.
    pub fn saved(&self, document: &str, cx: &mut TestAppContext) {
        let wanted: serde_json::Value = serde_json::from_str(document).unwrap();
        let path = self.root.path().join("keybindings.json");
        let mut text = String::new();
        for _ in 0..500 {
            cx.run_until_parked();
            text = std::fs::read_to_string(&path).unwrap_or_default();
            let shown = cx.update(|cx| cx.global::<Keys>().read.as_ref().and_then(|file| file.text.clone()));
            if shown.as_deref() == Some(&text) && serde_json::from_str::<serde_json::Value>(&text).is_ok_and(|now| now == wanted) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        panic!("keybindings.json holds {text}, not {document}");
    }
}

pub fn kit_window(cx: &mut TestAppContext, view: impl FnOnce(&mut Window, &mut App) -> gpui_kit::AnyView) -> Kit {
    cx.executor().allow_parking();
    // The host reads the keys on a thread of its own.
    cx.executor().allow_parking();
    let root = tempfile::tempdir().unwrap();
    let app = crate::host::tests::host(cx, |app| {
        app.manage(Mutex::new(Store::open(root.path()).unwrap()));
    });
    cx.update(crate::ui::kit::install);
    let window = cx.open_window(gpui_kit::size(gpui_kit::px(960.), gpui_kit::px(6000.)), |window, cx| {
        crate::look::install(crate::look::Choice { reduced_motion: true, ..Default::default() }, window, cx);
        install(window, cx);
        let view = view(window, cx);
        Root::new(view, window, cx)
    });
    cx.run_until_parked();
    Kit { window: window.into(), root, _app: app }
}
