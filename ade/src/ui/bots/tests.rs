//! What the bots' pages do in a window over a real store of bots.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Mutex;
use std::time::Duration;

use ade_core::bots::JobState;
use ade_core::store::Store;
use ade_host::bots::View;
use ade_host::shell::AppHandle;
use gpui_kit::base::Root;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyElement, App, Context, Entity, Modifiers, SharedString, TestAppContext, VisualTestContext, Window, div, point, size};
use serde_json::{Value, json};

use super::faces::with_card;
use super::state::{BOTS, bots};
use super::{BotsPage, answers, bots_to_ask};
use crate::look::page::px;
use crate::look::{self, Choice};
use crate::ui::kit;
use crate::ui::nav::{self, BotPlace, Go, Page, Shown};

type Drawn = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// What the window shows: a page, or whatever a test draws.
struct Stage {
    page: Option<Entity<BotsPage>>,
    drawn: Option<Drawn>,
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let drawn = self.drawn.clone().map(|drawn| drawn(window, cx));
        div().size_full().children(self.page.clone()).children(drawn)
    }
}

struct Desk {
    _home: tempfile::TempDir,
    app: AppHandle,
    stage: Entity<Stage>,
    went: Rc<RefCell<Vec<Go>>>,
}

fn open(kept: Value, place: Option<BotPlace>, drawn: Option<Drawn>, cx: &mut TestAppContext) -> (Desk, &mut VisualTestContext) {
    let home = tempfile::tempdir().unwrap();
    // Each test has a process of its own under nextest, and the host reads some files below the home.
    unsafe { std::env::set_var("HOME", home.path()) };
    let root = home.path().join(".agents/app");
    std::fs::create_dir_all(root.join("bots")).unwrap();
    std::fs::write(root.join("bots/bots.json"), kept.to_string()).unwrap();
    let store = Store::open(&root).unwrap();
    let app = crate::host::tests::host(cx, |app| {
        app.manage(ade_host::automations::Automations::open(&root, &store.policy));
        app.manage(Mutex::new(store));
        app.manage(ade_host::ipc::Sessions::default());
        app.manage(ade_host::bots::Bots::open(&root));
        app.manage(ade_host::background::Background::default());
        app.manage(ade_host::environments::Environments::default());
        app.manage(ade_host::worktrees::Worktrees::default());
        app.manage(ade_host::devices::Devices::default());
    });
    cx.executor().allow_parking();
    cx.update(kit::install);
    let went = Rc::<RefCell<Vec<Go>>>::default();
    let heard = went.clone();
    let mut made = None;
    let window = cx.open_window(size(px(900.), px(800.)), |window, cx| {
        look::install(Choice { reduced_motion: true, ..Choice::default() }, window, cx);
        let shown = cx.new(|_| Shown::default());
        nav::serve(window, shown, cx, move |go, _, _| heard.borrow_mut().push(go));
        let page = place.map(|place| cx.new(|cx| BotsPage::new(place, window, cx)));
        let stage = cx.new(|_| Stage { page, drawn });
        made = Some(stage.clone());
        Root::new(stage, window, cx)
    });
    let cx = Box::leak(Box::new(VisualTestContext::from_window(window.into(), cx)));
    let desk = Desk { _home: home, app, stage: made.unwrap(), went };
    desk.until(cx, "the bots", |_, cx| cx.update(|_, cx| bots(cx).data(cx).is_some()));
    desk.draw(cx);
    (desk, cx)
}

impl Desk {
    /// The host's calls run on threads of their own, which the test's clock does not know.
    fn until(&self, cx: &mut VisualTestContext, says: &str, what: impl Fn(&Desk, &mut VisualTestContext) -> bool) {
        for _ in 0..1000 {
            cx.run_until_parked();
            if what(self, cx) {
                return;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        panic!("it never came: {says}");
    }

    fn draw(&self, cx: &mut VisualTestContext) {
        cx.update(|window, cx| window.render_frame(cx));
        cx.run_until_parked();
    }

    fn press(&self, id: impl Into<SharedString>, cx: &mut VisualTestContext) {
        let id: SharedString = id.into();
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        });
        cx.run_until_parked();
    }

    /// Whether the frame drew an element of that id. `try_find` knows only what the kit registers.
    fn shows(&self, id: &str, cx: &mut VisualTestContext) -> bool {
        cx.update(|window, _| window.inspect(true));
        self.draw(cx);
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.inspected().iter().any(|drawn| drawn.id.as_deref() == Some(id))
        })
    }

    fn view(&self, cx: &mut VisualTestContext) -> Rc<View> {
        cx.update(|_, cx| bots(cx).data(cx).cloned()).unwrap()
    }

    /// Types into what has the focus.
    fn types(&self, words: &str, cx: &mut VisualTestContext) {
        cx.update(|window, cx| window.input(words, cx));
        cx.run_until_parked();
    }

    fn key(&self, key: &str, cx: &mut VisualTestContext) {
        cx.update(|window, cx| window.press(key, cx));
        cx.run_until_parked();
    }

    fn went(&self) -> Vec<Go> {
        self.went.borrow().clone()
    }
}

fn bot(id: &str, name: &str) -> Value {
    json!({ "id": id, "name": name, "avatar": 5 })
}

fn place(place: BotPlace) -> Go {
    Go::Page(Page::Bots(place))
}

/// The page of the room, for its private fields.
fn room(desk: &Desk, cx: &mut VisualTestContext) -> Entity<super::room::RoomPage> {
    desk.stage.read_with(cx, |stage, cx| stage.page.as_ref().unwrap().read(cx).other::<super::room::RoomPage>().unwrap())
}

#[gpui_kit::test]
fn a_name_is_picked_with_enter_and_the_next_enter_sends(cx: &mut TestAppContext) {
    let kept = json!({ "bots": [bot("a", "Ana"), bot("b", "Bo")], "rooms": [{ "id": "r", "name": "Talk", "members": ["a", "b"] }] });
    let (desk, cx) = open(kept, Some(BotPlace::Room("r".into())), None, cx);
    let field = room(&desk, cx).read_with(cx, |room, _| room.message.clone());
    field.update_in(cx, |field, window, cx| field.focus(window, cx));
    desk.draw(cx);
    desk.types("hi @", cx);
    assert!(desk.shows("room-mentions", cx));
    desk.key("down", cx);
    desk.key("enter", cx);
    assert_eq!(field.read_with(cx, |field, _| field.value().to_string()), "hi @Bo ");
    assert!(!desk.shows("room-mentions", cx), "a name that is whole is not offered");
    assert!(desk.view(cx).rooms[0].messages.is_empty());

    field.update_in(cx, |field, window, cx| field.set_value("hello", window, cx));
    desk.draw(cx);
    desk.key("enter", cx);
    desk.until(cx, "the message", |desk, cx| desk.view(cx).rooms[0].messages.iter().any(|message| message.text == "hello"));
    desk.until(cx, "an empty field", |_, cx| field.read_with(cx, |field, _| field.value().is_empty()));
}

#[gpui_kit::test]
fn a_bots_card_gives_way_to_what_takes_the_focus(cx: &mut TestAppContext) {
    let (own, other) = cx.update(|cx| (cx.focus_handle(), cx.focus_handle()));
    let on = Rc::new(Cell::new(false));
    let (held, page, resting) = (own.clone(), other.clone(), on.clone());
    let drawn: Drawn = Rc::new(move |window, cx| {
        let Some(view) = bots(cx).data(cx).cloned() else { return div().into_any_element() };
        let row = div().id("row").track_focus(&held).size(px(40.));
        let page = div().id("page").track_focus(&page).size(px(40.));
        div().child(with_card("card", "a", &view, resting.get(), &[&held], row, window, cx)).child(page).into_any_element()
    });
    let (desk, cx) = open(json!({ "bots": [bot("a", "Ana")] }), None, Some(drawn), cx);
    assert!(!desk.shows("bots-peek", cx));
    on.set(true);
    assert!(desk.shows("bots-peek", cx), "the keyboard is on the bot");
    cx.update(|window, cx| own.focus(window, cx));
    assert!(desk.shows("bots-peek", cx), "its own control has the focus");
    cx.update(|window, cx| other.focus(window, cx));
    desk.until(cx, "no card", |desk, cx| {
        cx.executor().advance_clock(Duration::from_millis(50));
        !desk.shows("bots-peek", cx)
    });

    // The pointer stays on the bot it clicked while another page opens.
    on.set(false);
    desk.draw(cx);
    let at = point(px(20.), px(20.));
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_click(at, Modifiers::default());
    assert!(desk.shows("bots-peek", cx), "a click does not wait");
    cx.update(|window, cx| other.focus(window, cx));
    desk.draw(cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    assert!(!desk.shows("bots-peek", cx), "it does not come back over the page");
}

#[gpui_kit::test]
fn a_new_conversation_opens_once_it_has_a_name_and_a_member(cx: &mut TestAppContext) {
    let (desk, cx) = open(json!({ "bots": [bot("a", "Ana")] }), Some(BotPlace::Room(String::new())), None, cx);
    let name = room(&desk, cx).read_with(cx, |room, _| room.edit.as_ref().unwrap().name.clone());
    name.update_in(cx, |field, window, cx| field.focus(window, cx));
    desk.types("Talk", cx);
    desk.key("enter", cx);
    assert!(desk.view(cx).rooms.is_empty(), "it has no member yet");
    desk.press("member-a", cx);
    desk.press("save", cx);
    desk.until(cx, "the conversation", |desk, cx| desk.view(cx).rooms.len() == 1);
    let id = desk.view(cx).rooms[0].id.clone();
    desk.until(cx, "its page", |desk, _| desk.went() == [place(BotPlace::Room(id.clone()))]);
}

#[gpui_kit::test]
fn a_bot_is_made_from_its_form(cx: &mut TestAppContext) {
    let (desk, cx) = open(json!({}), Some(BotPlace::Edit(None, None)), None, cx);
    let form = desk.stage.read_with(cx, |stage, cx| stage.page.as_ref().unwrap().read(cx).other::<super::form::BotForm>().unwrap());
    let name = form.read_with(cx, |form, _| form.name.clone());
    name.update_in(cx, |field, window, cx| field.focus(window, cx));
    desk.key("enter", cx);
    assert!(desk.view(cx).bots.is_empty(), "a bot has a name");
    desk.types("Ana", cx);
    desk.key("enter", cx);
    desk.until(cx, "the bot", |desk, cx| desk.view(cx).bots.iter().any(|bot| bot.name == "Ana" && bot.avatar > 0));
    let id = desk.view(cx).bots[0].id.clone();
    desk.until(cx, "its page", |desk, _| desk.went() == [place(BotPlace::Bot(id.clone(), None))]);
}

#[gpui_kit::test]
fn escape_leaves_the_pages_but_not_from_a_field(cx: &mut TestAppContext) {
    let kept = json!({ "bots": [bot("a", "Ana")], "rooms": [{ "id": "r", "name": "Talk", "members": ["a"] }] });
    let (desk, cx) = open(kept, Some(BotPlace::Room("r".into())), None, cx);
    let field = room(&desk, cx).read_with(cx, |room, _| room.message.clone());
    field.update_in(cx, |field, window, cx| field.focus(window, cx));
    desk.draw(cx);
    desk.key("escape", cx);
    assert!(desk.went().is_empty());
    let page = desk.stage.read_with(cx, |stage, _| stage.page.clone().unwrap());
    cx.update(|window, cx| gpui_kit::Focusable::focus_handle(&page, cx).focus(window, cx));
    desk.draw(cx);
    desk.key("escape", cx);
    assert_eq!(desk.went(), [Go::Panes]);
}

#[gpui_kit::test]
fn an_export_is_looked_into_and_nothing_is_taken_until_the_user_says_so(cx: &mut TestAppContext) {
    let (desk, cx) = open(json!({}), Some(BotPlace::Import(String::new())), None, cx);
    let export = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/grok-bot/export");
    let start = desk.stage.read_with(cx, |stage, cx| stage.page.as_ref().unwrap().read(cx).other::<super::import::ImportPage>().unwrap().read(cx).start.clone().unwrap());
    start.update_in(cx, |start, window, cx| start.read_at(export.to_string_lossy().into_owned(), window, cx));
    desk.until(cx, "what is in it", |_, cx| start.read_with(cx, |start, _| start.found.is_some()));
    assert!(desk.shows("package-0-card", cx) && desk.shows("package-0-take", cx));
    let chosen = |cx: &mut VisualTestContext| start.read_with(cx, |start, _| start.chosen[0].iter().cloned().collect::<Vec<_>>());
    let all = chosen(cx);
    assert_eq!(all.len(), 1, "all of it is chosen at first");
    desk.press(format!("package-0-{}", all[0]), cx);
    assert!(chosen(cx).is_empty());
    assert!(desk.view(cx).imports.is_empty());
}

#[gpui_kit::test]
fn an_answer_stays_over_the_composer_until_it_is_put_away(cx: &mut TestAppContext) {
    let job = |id: &str, state: &str, unread: bool| json!({ "id": id, "bot": "a", "title": "Look", "about": "s", "state": state, "report": "It is fine.", "unread": unread });
    let kept = json!({ "bots": [bot("a", "Ana")], "jobs": [job("done", "done", true), job("seen", "done", false)] });
    let used = Rc::<RefCell<Vec<String>>>::default();
    let into = used.clone();
    let drawn: Drawn = Rc::new(move |window, cx| {
        let into = into.clone();
        div().children(answers("s", Some(Rc::new(move |said, _, _| into.borrow_mut().push(said))), window, cx)).into_any_element()
    });
    let (desk, cx) = open(kept, None, Some(drawn), cx);
    assert!(desk.shows("answer-done-card", cx) && !desk.shows("answer-seen-card", cx));
    desk.press("answer-done-use", cx);
    assert_eq!(*used.borrow(), ["Ana says:\n\nIt is fine."]);
    desk.until(cx, "it was read", |desk, cx| desk.view(cx).jobs.iter().all(|job| !job.unread));
    assert!(!desk.shows("bot-answers", cx));
}

#[gpui_kit::test]
async fn a_bots_own_session_names_no_other_bot(cx: &mut TestAppContext) {
    let (desk, cx) = open(json!({ "bots": [bot("a", "Ana"), { "id": "b", "name": "Bo", "state": "paused" }] }), None, None, cx);
    let names = |session: &str, off: bool, cx: &mut VisualTestContext| cx.update(|_, cx| bots_to_ask(session, off, cx).bots.into_iter().map(|bot| bot.name).collect::<Vec<_>>());
    assert_eq!(names("s", false, cx), ["Ana"], "a paused bot takes no work");
    assert!(names("s", true, cx).is_empty());
    let asking = cx.update(|_, cx| bots_to_ask("s", false, cx));
    assert!(cx.update(|_, cx| asking.ask("hello", Vec::new(), cx)).is_none(), "it is for the session");
    let refused = cx.update(|_, cx| asking.ask("@Ana ", Vec::new(), cx)).unwrap();
    let said = refused.await;
    assert_eq!(said, Err("Write what Ana should do.".into()));
    assert!(desk.view(cx).jobs.is_empty());
    let mut view = (*desk.view(cx)).clone();
    view.sessions = vec![ade_host::bots::BotSession {
        id: "s".into(),
        bot: "a".into(),
        title: String::new(),
        said: String::new(),
        project: String::new(),
        updated: 0,
        unread: false,
        running: false,
        asks: false,
        failed: false,
        archived: false,
    }];
    cx.update(|_, cx| crate::query::set(BOTS, view, cx));
    assert!(names("s", false, cx).is_empty());
}

#[gpui_kit::test]
fn a_page_says_what_is_gone(cx: &mut TestAppContext) {
    let (desk, cx) = open(json!({}), Some(BotPlace::Room("gone".into())), None, cx);
    assert!(desk.shows("bots-empty", cx));
    let page = desk.stage.read_with(cx, |stage, _| stage.page.clone().unwrap());
    for place in [BotPlace::Bot("gone".into(), None), BotPlace::Inbox, BotPlace::Work, BotPlace::Calendar] {
        page.update_in(cx, |page, window, cx| page.reveal(place.clone(), window, cx));
        assert!(desk.shows("bots-empty", cx), "{place:?}");
    }
    let _ = (&desk.app, JobState::Done);
}

#[gpui_kit::test]
fn a_place_is_called_by_its_name_and_a_new_conversation_can_be_left_alone(cx: &mut TestAppContext) {
    let kept = json!({ "bots": [bot("a", "Ana")], "rooms": [{ "id": "r", "name": "Talk", "members": ["a"] }] });
    let (desk, cx) = open(kept, Some(BotPlace::Room(String::new())), None, cx);
    let names = [BotPlace::Bot("a".into(), None), BotPlace::Edit(Some("a".into()), None), BotPlace::Room("r".into()), BotPlace::Room(String::new())];
    let names = cx.update(|_, cx| {
        crate::prefs::change(cx, |prefs| prefs.show_bots = true);
        names.map(|place| super::place_name(&place, cx).to_string())
    });
    assert_eq!(names, ["Ana", "Edit Ana", "Talk", "New group conversation"]);
    desk.press("cancel", cx);
    assert_eq!(desk.went(), [Go::Panes]);
}
