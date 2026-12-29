//! What the message field does in a window over a real store: what it keeps, what waits, and what a menu puts in it.

use std::sync::Mutex;
use std::time::Duration;

use ade_core::store::{SessionMeta, Store};
use gpui_kit::base::Root;
use gpui_kit::{TestAppContext, VisualTestContext, size};

use super::super::attachments::{Sized, Source};
use super::*;
use crate::look::{self, Choice};
use crate::ui::kit;
use crate::ui::onboarding::view_tests::until;

struct Form {
    home: tempfile::TempDir,
    app: ade_host::shell::AppHandle,
    composer: Entity<Composer>,
}

/// The composer of session `s`, whose stored draft is `draft`.
fn open<'a>(draft: &str, cx: &'a mut TestAppContext) -> (Form, &'a mut VisualTestContext) {
    open_with(draft, None, cx)
}

/// With a `file`, its name and bytes, the session is a private one and the file is in its draft.
fn open_with<'a>(draft: &str, file: Option<(&str, &[u8])>, cx: &'a mut TestAppContext) -> (Form, &'a mut VisualTestContext) {
    let home = tempfile::tempdir().unwrap();
    // Each test has a process of its own under nextest, and the host reads some files below the home.
    unsafe { std::env::set_var("HOME", home.path()) };
    let root = home.path().join(".agents/app");
    std::fs::create_dir_all(&root).unwrap();
    let mut store = Store::open(&root).unwrap();
    let folder = home.path().to_string_lossy().into_owned();
    store
        .save_session(SessionMeta { id: "s".into(), title: "S".into(), cwd: folder.clone(), project: folder, updated: 1, draft: draft.into(), private: file.is_some(), ..SessionMeta::default() })
        .unwrap();
    let app = crate::host::tests::host(cx, |app| {
        app.manage(ade_host::sidebar::Missing(Default::default()));
        app.manage(ade_host::linked_hosts::LinkedHosts::open(&root, &store.policy));
        app.manage(ade_host::automations::Automations::open(&root, &store.policy));
        app.manage(Mutex::new(store));
        app.manage(ade_host::updates::init(app, &root, false));
        app.manage(ade_host::providers::Probes::default());
        app.manage(ade_host::ipc::Sessions::default());
        app.manage(ade_host::bots::Bots::open(&root));
        app.manage(ade_host::background::Background::default());
        app.manage(ade_host::environments::Environments::default());
        app.manage(ade_host::worktrees::Worktrees::default());
        app.manage(ade_host::term::Terminals::default());
        app.manage(ade_host::devices::Devices::default());
        app.manage(ade_host::client_access::ClientAccess::open(&root));
        app.manage(ade_host::speech::Speech::default());
        app.manage(ade_host::diagnostics::init(app, &root, false));
    });
    if let Some((name, bytes)) = file {
        let parcel = ade_host::shell::Upload::new(bytes.to_vec()).with("name", name).with("agent-session", "s");
        let path = ade_host::ipc::save_attachment(app.state(), app.state(), app.state(), &parcel).unwrap();
        ade_host::thread::save_draft(app.clone(), "s".into(), draft.into(), Some(vec![path]), None, None, None).unwrap();
    }
    cx.executor().allow_parking();
    cx.update(kit::install);
    cx.update(crate::live::install);
    // The thread makes its field once the conversation is read, which it holds.
    let live = cx.update(|cx| crate::live::session("s", cx));
    until(cx, |cx| live.read(cx).transcript.is_some());
    let mut made = None;
    let window = cx.open_window(size(px(800.), px(600.)), |window, cx| {
        look::install(Choice { reduced_motion: true, ..Choice::default() }, window, cx);
        let composer = cx.new(|cx| Composer::new("s".into(), false, window, cx));
        made = Some(composer.clone());
        Root::new(composer, window, cx)
    });
    let cx = Box::leak(Box::new(VisualTestContext::from_window(window.into(), cx)));
    let form = Form { home, app, composer: made.unwrap() };
    assert_eq!(form.value(cx), draft);
    form.composer.update_in(cx, |composer, window, cx| composer.focus_field(window, cx));
    cx.run_until_parked();
    (form, cx)
}

impl Form {
    /// The host's calls run on threads of their own, which the test's clock does not know.
    fn until(&self, cx: &mut VisualTestContext, says: &str, what: impl Fn(&Form, &mut VisualTestContext) -> bool) {
        for _ in 0..1000 {
            cx.executor().advance_clock(Duration::from_millis(50));
            cx.run_until_parked();
            if what(self, cx) {
                return;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        panic!("it never came: {says}; the field holds {:?}", self.value(cx));
    }

    fn value(&self, cx: &mut VisualTestContext) -> String {
        self.composer.read_with(cx, |composer, cx| composer.field.read(cx).value(cx).to_string())
    }

    fn stored_draft(&self) -> String {
        self.app.state::<Mutex<Store>>().lock().unwrap().session("s").unwrap().draft
    }

    #[cfg(unix)]
    fn announced(&self, cx: &mut VisualTestContext) -> String {
        self.composer.read_with(cx, |composer, _| composer.said.to_string())
    }
}

#[gpui_kit::test]
fn a_draft_is_read_from_the_store_and_kept_there(cx: &mut TestAppContext) {
    let (form, cx) = open("Sort the", cx);
    cx.simulate_input(" pears");
    assert_eq!(form.value(cx), "Sort the pears");
    form.until(cx, "the stored draft", |form, _| form.stored_draft() == "Sort the pears");
}

#[cfg(unix)]
#[gpui_kit::test]
fn a_message_waits_for_its_files(cx: &mut TestAppContext) {
    let (form, cx) = open("read the archive", cx);
    // A pipe gives its bytes when the test writes them: until then the upload is on its way.
    let pipe = form.home.path().join("archive.bin");
    assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    let sized = Sized { name: "archive.bin".into(), size: 3, kind: String::new() };
    form.composer.update(cx, |composer, cx| composer.files.update(cx, |files, cx| files.add(vec![(sized, Source::Disk(pipe.clone()))], cx)));
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(form.value(cx), "read the archive");
    assert_eq!(form.announced(cx), "Waiting for files to finish uploading");
    std::fs::write(&pipe, [1, 2, 255]).unwrap();
    form.until(cx, "the upload", |form, cx| form.composer.read_with(cx, |composer, cx| composer.files.read(cx).blocked(cx).is_none()));
    let path = form.composer.read_with(cx, |composer, cx| composer.files.read(cx).paths().remove(0));
    assert_eq!(std::fs::read(path).unwrap(), [1, 2, 255]);
}

#[gpui_kit::test]
fn a_private_drafts_picture_comes_back_from_the_hosts_memory(cx: &mut TestAppContext) {
    let mut picture = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(3, 2).write_to(&mut picture, image::ImageFormat::Png).unwrap();
    let picture = picture.into_inner();
    let (form, cx) = open_with("Look", Some(("pears.png", picture.as_slice())), cx);
    let file = |form: &Form, cx: &mut VisualTestContext| form.composer.read_with(cx, |composer, cx| composer.files.read(cx).list[0].clone());
    form.until(cx, "the picture", |form, cx| matches!(&file(form, cx).source, Source::Bytes(bytes) if **bytes == *picture));
    let file = file(&form, cx);
    assert_eq!((file.sized.name.as_str(), file.sized.size), ("pears.png", picture.len() as u64));
    assert!(file.path().unwrap().starts_with("memory://"));
    assert!(cx.update(|_, cx| super::super::file_card::picture(&file.sized, &file.source, cx)).is_some());
}

struct Measured {
    picture: gpui_kit::ImageSource,
    width: Option<i32>,
}

impl Render for Measured {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.width = super::super::file_card::natural_width(&self.picture, window, cx);
        div()
    }
}

#[gpui_kit::test]
fn an_avif_beside_the_message_shows_its_picture(cx: &mut TestAppContext) {
    let avif = include_bytes!("../../../tests/fixtures/fields.avif");
    let (_form, cx) = open("Look", cx);
    let sized = Sized { name: "fields.avif".into(), size: avif.len() as u64, kind: "image/avif".into() };
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fields.avif");
    for source in [Source::Bytes(avif[..].into()), Source::Disk(file.into()), Source::Draft(file.into())] {
        let picture = cx.update(|_, cx| super::super::file_card::picture(&sized, &source, cx)).unwrap();
        // A picture is asked for while a view is drawn, and that view is drawn again once the picture is there.
        let measured = cx.update(|window, cx| window.replace_root(cx, |_, _| Measured { picture, width: None }));
        cx.run_until_parked();
        assert_eq!(measured.read_with(cx, |measured, _| measured.width), Some(64));
    }
}

#[gpui_kit::test]
fn the_thread_shown_again_has_what_was_typed_last(cx: &mut TestAppContext) {
    let (form, cx) = open("Sort", cx);
    cx.simulate_input(" the pears");
    let again = cx.update(|window, cx| cx.new(|cx| Composer::new("s".into(), false, window, cx)));
    assert_eq!(again.read_with(cx, |composer, cx| composer.field.read(cx).value(cx).to_string()), "Sort the pears");
    drop(form);
}

#[gpui_kit::test]
fn a_key_pasted_among_words_leaves_the_words(cx: &mut TestAppContext) {
    let (form, cx) = open("", cx);
    // Built at run time, so no scanner takes the source for a leaked key.
    let key = format!("sk-{}", "aB3dE6GH9jK2mN5pQ8sT".repeat(2));
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(format!("Use this\n{key}")));
    cx.dispatch_action(gpui_kit::component::input::Paste);
    assert_eq!(form.value(cx), "Use this");
    assert!(cx.update(|window, cx| dialog::any_open(window, cx)));
}

#[gpui_kit::test]
fn a_new_line_does_not_send(cx: &mut TestAppContext) {
    let (form, cx) = open("First", cx);
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("second");
    assert_eq!(form.value(cx), "First\nsecond");
}

#[gpui_kit::test]
fn an_at_sign_offers_the_files_of_the_folder(cx: &mut TestAppContext) {
    let (form, cx) = open("", cx);
    std::fs::write(form.home.path().join("orchard.txt"), "pears").unwrap();
    cx.simulate_input("Read @orch");
    // The menu opens at once and says that it reads the folder until it has the files.
    form.until(cx, "the file", |form, cx| form.composer.read_with(cx, |composer, cx| composer.menu.read(cx).active().is_some()));
    cx.simulate_keystrokes("tab");
    form.until(cx, "the mention", |form, cx| form.value(cx).starts_with("Read @orchard.txt"));
}

/// Cites `text` of row 1 as the bar over a selection does.
fn cite(form: &Form, text: &str, cx: &mut VisualTestContext) {
    let citation = crate::ui::thread::shown::Citation { session: "s".into(), row: 1, turns: 1, text: text.into(), markdown: citations::quote_markdown(text) };
    let at = Bounds { origin: gpui_kit::point(px(400.), px(300.)), size: size(px(0.), px(20.)) };
    form.composer.update_in(cx, |composer, window, cx| composer.wish(crate::ui::thread::ground::Wish::Cite(citation, at), window, cx));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_citations_comment_is_written_beside_it(cx: &mut TestAppContext) {
    let (form, cx) = open("", cx);
    let open = |cx: &mut VisualTestContext| form.composer.read_with(cx, |composer, _| composer.comment.is_some());
    cite(&form, "It misses twice.", cx);
    assert!(open(cx));
    assert_eq!(form.value(cx), "> It misses twice.\n\n");
    cx.simulate_input("Why twice?");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("And when?");
    assert_eq!(form.value(cx), "> It misses twice.\n\n", "nothing is kept before it is saved");
    cx.simulate_keystrokes("enter");
    assert!(!open(cx));
    assert_eq!(form.value(cx), "> It misses twice.\n\nWhy twice?\nAnd when?");

    // Cited again, the panel holds the comment; the keyboard is in the message once it closed.
    cite(&form, "It misses twice.", cx);
    cx.simulate_input(" Tell me.");
    cx.simulate_keystrokes("enter");
    cx.simulate_input(" Now.");
    assert_eq!(form.value(cx), "> It misses twice.\n\nWhy twice?\nAnd when? Tell me. Now.");
}

#[gpui_kit::test]
fn a_changed_comment_is_given_up_only_when_asked(cx: &mut TestAppContext) {
    let (form, cx) = open("", cx);
    let asks = |cx: &mut VisualTestContext| form.composer.read_with(cx, |composer, _| composer.comment.as_ref().map(|comment| comment.asks()));
    cite(&form, "It misses twice.", cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(asks(cx), None, "nothing was written, so nothing is asked");
    assert_eq!(form.value(cx), "> It misses twice.\n\n", "the citation stays");

    cite(&form, "It misses twice.", cx);
    cx.simulate_input("Why");
    cx.simulate_keystrokes("escape");
    assert_eq!(asks(cx), Some(true));
    cx.simulate_keystrokes("escape");
    assert_eq!(asks(cx), Some(false));
    cx.simulate_input(" twice?");
    // A press beside the panel keeps it.
    cx.simulate_click(gpui_kit::point(px(790.), px(590.)), Default::default());
    assert_eq!(asks(cx), None);
    assert_eq!(form.value(cx), "> It misses twice.\n\nWhy twice?");
}
