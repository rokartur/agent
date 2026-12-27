//! Terminals in a window, over real programs of the host.

use std::cell::Cell;
use std::collections::HashSet;
use std::sync::Mutex;

use ade_core::store::Store;
use ade_host::providers::TerminalCommand;
use ade_host::term::Terminals;
use gpui_kit::base::{Root, TestSupportExt as _};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, Empty, TestAppContext, size};

use super::*;
use crate::host::tests::host;
use crate::look::{self, Choice};

/// An empty window over a host with a throwaway home.
fn window(cx: &mut TestAppContext) -> (AnyWindowHandle, tempfile::TempDir) {
    cx.executor().allow_parking();
    let root = tempfile::tempdir().unwrap();
    host(cx, |app| {
        app.manage(Mutex::new(Store::open(root.path()).unwrap()));
        app.manage(Terminals::default());
    });
    cx.update(ui::kit::install);
    let window = cx.open_window(size(px(900.), px(700.)), |window, cx| {
        look::install(Choice { reduced_motion: true, ..Choice::default() }, window, cx);
        crate::host::opened("main", window, cx);
        let view = cx.new(|_| Empty);
        Root::new(view, window, cx)
    });
    (window.into(), root)
}

/// What program `id` wrote on its screen.
fn text_of(id: &str, cx: &App) -> String {
    let Some(program) = program::find(id, cx) else { return String::new() };
    let program = program.read(cx);
    let mut formatter = Formatter::new(&program.vt).unwrap();
    formatter.set_format(Format::Plain).unwrap().set_trim(true).unwrap();
    String::from_utf8_lossy(&formatter.format_alloc(None).unwrap()).into_owned()
}

/// Draws the window until `done`; a program of the system answers in its own time.
fn until(window: AnyWindowHandle, cx: &mut TestAppContext, what: &str, mut done: impl FnMut(&mut Window, &mut App) -> bool) {
    for _ in 0..1000 {
        cx.run_until_parked();
        let ready = cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            done(window, cx)
        });
        if ready.unwrap() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("never: {what}");
}

fn script(text: &str) -> Vec<String> {
    vec!["/bin/sh".into(), "-c".into(), text.into()]
}

/// Reads one key as it comes and says its code.
const ONE_KEY: &str = r#"stty -icanon -echo min 1; echo ready; k=$(dd bs=1 count=1 2>/dev/null | od -An -tx1 | tr -d ' '); echo "key:$k""#;

#[gpui_kit::test]
fn a_prepared_command_runs_once_and_hears_what_is_typed(cx: &mut TestAppContext) {
    let (handle, _root) = window(cx);
    let started = Rc::new(Cell::new(0));
    let counts = started.clone();
    let shown = cx
        .update_window(handle, |_, window, cx| {
            let run = Prepared {
                cwd: "/".into(),
                command: script("echo ready; pwd; read line; echo \"got:$line\""),
                stop_on_settle: Some("dev".into()),
                started: Some(Box::new(move |_, _| counts.set(counts.get() + 1))),
            };
            prepare("s1-t".into(), run, cx);
            let terminal = cx.new(|cx| Terminal::new("s1-t".into(), None, window, cx));
            terminal.update(cx, |terminal, cx| terminal.show(true, window, cx));
            let shown = terminal.clone();
            dialog::Dialog::new(move |_, _, _| div().h(px(300.)).child(shown.clone())).initial_focus(dialog::Initial::This(terminal.focus_handle(cx))).open(window, cx);
            terminal
        })
        .unwrap();
    until(handle, cx, "the script starts", |_, cx| text_of("s1-t", cx).contains("ready\n/"));
    cx.update(|cx| {
        let (owners, scripts) = (HashSet::from(["s1".to_string()]), HashSet::from(["dev".to_string()]));
        assert_eq!(program::running_scripts(&owners, &scripts, cx), ["s1-t"]);
    });
    cx.update_window(handle, |_, window, cx| {
        for key in ["a", "b", "enter"] {
            window.press(key, cx);
        }
    })
    .unwrap();
    until(handle, cx, "the script ends", |_, cx| shown.read(cx).exited(cx).is_some());
    cx.update(|cx| {
        assert!(text_of("s1-t", cx).contains("got:ab"), "{}", text_of("s1-t", cx));
        assert_eq!(shown.read(cx).exited(cx).as_deref(), Some("Exited with code 0."));
        assert!(!shown.read(cx).status.read(cx).running);
    });
    assert_eq!(started.get(), 1);
    // A restart is a shell, not the repository's command again.
    cx.update_window(handle, |_, window, cx| window.click("restart", cx)).unwrap();
    until(handle, cx, "a shell runs", |_, cx| shown.read(cx).exited(cx).is_none());
    cx.update(|cx| {
        assert!(program::running_scripts(&HashSet::from(["s1".to_string()]), &HashSet::from(["dev".to_string()]), cx).is_empty());
        // Its tab closes.
        keep(&HashSet::new(), cx);
        assert!(program::find("s1-t", cx).is_none());
    });
    assert_eq!(started.get(), 1);
}

#[gpui_kit::test]
fn escape_goes_to_the_program_of_a_sign_in_and_done_says_it_succeeded(cx: &mut TestAppContext) {
    let (handle, _root) = window(cx);
    let closed = Rc::new(Cell::new(None));
    let says = closed.clone();
    cx.update_window(handle, |_, window, cx| {
        let command = TerminalCommand { command: script(ONE_KEY), title: "Sign in".into(), hint: "Follow the steps.".into() };
        sign_in(command, move |succeeded, _, _| says.set(Some(succeeded)), window, cx);
    })
    .unwrap();
    let id = Rc::new(std::cell::RefCell::new(String::new()));
    let found = id.clone();
    until(handle, cx, "the command starts", |_, cx| {
        let own = program::own(cx);
        *found.borrow_mut() = own.first().cloned().unwrap_or_default();
        text_of(&found.borrow(), cx).contains("ready")
    });
    // The tabs changed meanwhile, which is nothing to it.
    cx.update(|cx| keep(&HashSet::new(), cx));
    cx.update_window(handle, |_, window, cx| window.press("escape", cx)).unwrap();
    until(handle, cx, "the command ends", |_, cx| program::find(&id.borrow(), cx).is_some_and(|program| program.read(cx).exited.is_some()));
    cx.update(|cx| assert!(text_of(&id.borrow(), cx).contains("key:1b"), "{}", text_of(&id.borrow(), cx)));
    assert_eq!(closed.get(), None);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("restart").is_none());
        assert_eq!(window.find("close").label(), Some("Done"));
        window.click("close", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(closed.get(), Some(true));
    cx.update(|cx| assert!(program::find(&id.borrow(), cx).is_none()));
}

#[gpui_kit::test]
fn output_that_cannot_be_read_back_is_said_and_the_shell_runs_on(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let (handle, root) = window(cx);
    let kept = root.path().join("terminal-tabs");
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::write(kept.join("s1-lost.log"), "before").unwrap();
    std::fs::set_permissions(kept.join("s1-lost.log"), std::fs::Permissions::from_mode(0o000)).unwrap();
    cx.update_window(handle, |_, window, cx| {
        let run = Prepared { cwd: "/".into(), command: script("echo ready; read line"), stop_on_settle: None, started: None };
        prepare("s1-lost".into(), run, cx);
        let start = Start { cwd: Some("/".into()), agent: None, keeps: true };
        let shown = cx.new(|cx| Terminal::of("s1-lost".into(), start, None, None, window, cx));
        shown.update(cx, |terminal, cx| terminal.show(true, window, cx));
        dialog::Dialog::new(move |_, _, _| div().h(px(300.)).child(shown.clone())).open(window, cx);
    })
    .unwrap();
    until(handle, cx, "the warning shows and the program runs", |window, cx| text_of("s1-lost", cx).contains("ready") && ui::kit::toast_stack::shows("toast-1", window, cx));
}
