use std::cell::RefCell;

use gpui_kit::base::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Focusable as _, KeyUpEvent, Modifiers, SharedString, TestAppContext, VisualTestContext};

use super::*;
use crate::look;
use crate::ui::kit;
use crate::ui::kit::button::Button;
use crate::ui::kit::combobox::Combobox;
use crate::ui::kit::command_palette::{self, CommandPalette, Rows};
use crate::ui::kit::dialog::Dialog;
use crate::ui::kit::hover_card::HoverCard;
use crate::ui::kit::menu::{Item, Menu};
use crate::ui::kit::popover::Popover;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::toast_stack::{self, Stays, Toast};

const WINDOW: Size<Pixels> = Size { width: px(500.), height: px(400.) };

fn place(side: Side, align: Align) -> Place {
    Place { side, align, offset: 6., align_offset: 0., padding: 12., corner: false }
}

fn anchor(x: f32, y: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(80.), px(32.)))
}

#[test]
fn a_panel_stands_on_the_wanted_side_and_turns_only_where_more_of_it_fits() {
    let panel = size(px(200.), px(120.));
    let below = place(Side::Bottom, Align::Start);
    assert_eq!(below.find(anchor(40., 40.), panel, WINDOW), (point(px(40.), px(78.)), Side::Bottom));
    assert_eq!(below.find(anchor(40., 340.), panel, WINDOW), (point(px(40.), px(214.)), Side::Top));
    // It fits on neither side, and less of it is lost below.
    assert_eq!(below.find(anchor(40., 100.), size(px(200.), px(380.)), WINDOW).1, Side::Bottom);
    assert_eq!(below.room(anchor(40., 100.), WINDOW, Side::Bottom).height, px(250.));
    assert_eq!(below.room(anchor(40., 100.), WINDOW, Side::Top).height, px(82.));
    assert_eq!(place(Side::Right, Align::Start).find(anchor(380., 40.), panel, WINDOW), (point(px(174.), px(40.)), Side::Left));
}

#[test]
fn a_panel_moves_along_its_trigger_to_stay_in_the_window() {
    let panel = size(px(200.), px(120.));
    assert_eq!(place(Side::Bottom, Align::Start).find(anchor(400., 40.), panel, WINDOW).0.x, px(288.));
    assert_eq!(place(Side::Bottom, Align::End).find(anchor(20., 40.), panel, WINDOW).0.x, px(12.));
    assert_eq!(place(Side::Bottom, Align::Center).find(anchor(200., 40.), panel, WINDOW).0.x, px(140.));
    // A trigger scrolled out of the window takes its panel with it.
    assert_eq!(place(Side::Bottom, Align::Start).find(anchor(-300., 40.), panel, WINDOW).0.x, px(-220.));
    assert_eq!(Place { align_offset: -5., ..place(Side::Right, Align::Start) }.find(anchor(40., 40.), panel, WINDOW).0, point(px(126.), px(35.)));
}

#[test]
fn a_menu_at_the_pointer_moves_off_the_edges() {
    let at = |x, y| Bounds::new(point(px(x), px(y)), Size::default());
    let corner = Place { padding: 8., corner: true, ..place(Side::Bottom, Align::Start) };
    let panel = size(px(208.), px(110.));
    assert_eq!(corner.find(at(100., 50.), panel, WINDOW).0, point(px(100.), px(50.)));
    assert_eq!(corner.find(at(490., 390.), panel, WINDOW).0, point(px(284.), px(282.)));
    assert_eq!(corner.find(at(0., 0.), panel, WINDOW).0, point(px(8.), px(8.)));
}

type Draw = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

struct Page(Draw);

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Page>) -> impl IntoElement {
        div().size_full().child((self.0)(window, cx)).child(toast_stack::stack(window, cx))
    }
}

fn show(cx: &mut TestAppContext, page: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> &mut VisualTestContext {
    cx.update(|cx| {
        gpui_kit::init(cx);
        kit::install(cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        look::install(look::Choice::default(), window, cx);
        let page = cx.new(|_| Page(Box::new(page)));
        Root::new(page, window, cx)
    });
    cx.run_until_parked();
    cx
}

/// What happened, in order.
type Log = Rc<RefCell<Vec<String>>>;

fn says(log: &Log, what: &'static str) -> impl Fn(&mut Window, &mut App) + 'static {
    let log = log.clone();
    move |_, _| log.borrow_mut().push(what.into())
}

fn taken(log: &Log) -> Vec<String> {
    std::mem::take(&mut *log.borrow_mut())
}

fn kinds(cx: &mut VisualTestContext) -> Vec<Kind> {
    cx.update(|window, cx| open(window, cx).iter().map(|layer| layer.kind).filter(|kind| *kind != Kind::Toasts).collect())
}

fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

fn click(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_click(at(x, y), Modifiers::default());
}

/// Enter, let go too: a button is clicked only then.
fn enter(cx: &mut VisualTestContext) {
    let keystroke = Keystroke::parse("enter").expect("it is a key");
    cx.simulate_event(KeyDownEvent { keystroke: keystroke.clone(), is_held: false, prefer_character_input: false });
    cx.simulate_event(KeyUpEvent { keystroke });
}

fn wait(cx: &mut VisualTestContext, millis: u64) {
    cx.executor().advance_clock(Duration::from_millis(millis));
    cx.run_until_parked();
}

/// A button at the top left, which has the focus, and `under` beneath the popups.
fn with_menu<'a>(cx: &'a mut TestAppContext, log: &Log) -> &'a mut VisualTestContext {
    let log = log.clone();
    let cx = show(cx, move |_, _| {
        let (content, under) = (log.clone(), log.clone());
        let menu = Menu::new("menu").trigger(|trigger| Button::new("open").track_focus(&trigger.focus).label("Open")).content(move |items, _, _| {
            let inner = content.clone();
            items
                .item(Item::new("Rename").on_select(says(&content, "rename")))
                .item(Item::new("Duplicate").disabled(true).on_select(says(&content, "duplicate")))
                .submenu(Item::new("Sort by"), move |items, _, _| items.item(Item::new("Name").on_select(says(&inner, "name"))).item(Item::new("Date").on_select(says(&inner, "date"))))
                .item(Item::new("Delete").on_select(says(&content, "delete")))
        });
        div()
            .child(div().absolute().top_0().left_0().child(menu))
            .child(div().id("under").absolute().top(px(400.)).left(px(400.)).size(px(100.)).on_click(move |_, _, _| under.borrow_mut().push("under".into())))
            .into_any_element()
    });
    cx.simulate_keystrokes("tab");
    cx
}

#[gpui_kit::test]
fn a_menu_is_walked_with_the_keys(cx: &mut TestAppContext) {
    let log = Log::default();
    let cx = with_menu(cx, &log);
    let trigger = cx.update(|window, cx| window.focused(cx));
    assert!(trigger.is_some());
    cx.simulate_keystrokes("down");
    assert_eq!(kinds(cx), [Kind::Menu]);
    cx.simulate_keystrokes("enter");
    assert_eq!(taken(&log), ["rename"]);
    assert_eq!(kinds(cx), []);
    assert_eq!(cx.update(|window, cx| window.focused(cx)), trigger);

    // Into the submenu and back out, then by its first letter.
    cx.simulate_keystrokes("down s right down enter");
    assert_eq!(taken(&log), ["date"]);
    cx.simulate_keystrokes("down s right left");
    assert_eq!(kinds(cx), [Kind::Menu]);
    cx.simulate_keystrokes("end enter");
    assert_eq!(taken(&log), ["delete"]);
    cx.simulate_keystrokes("up enter");
    assert_eq!(taken(&log), ["delete"]);
    cx.simulate_keystrokes("down escape");
    assert_eq!(kinds(cx), []);
    assert_eq!(cx.update(|window, cx| window.focused(cx)), trigger);
}

#[gpui_kit::test]
fn a_submenu_opens_when_one_move_comes_to_its_row_from_the_one_above(cx: &mut TestAppContext) {
    let log = Log::default();
    let cx = with_menu(cx, &log);
    let panels = |cx: &mut VisualTestContext| cx.update(|window, cx| open(window, cx).iter().map(|layer| layer.bounds.borrow().len()).collect::<Vec<_>>());
    cx.simulate_keystrokes("down");
    let top = cx.update(|window, cx| open(window, cx)[0].bounds.borrow()[0].top());
    // Rename, Duplicate and Sort by, each 32 px high under 5 px of the panel.
    let row = |row: f32| point(px(40.), top + px(5. + 32. * row + 16.));
    cx.simulate_mouse_move(row(0.), None, Modifiers::default());
    cx.simulate_mouse_move(row(1.), None, Modifiers::default());
    cx.simulate_mouse_move(row(2.), None, Modifiers::default());
    assert_eq!(panels(cx), [1]);
    wait(cx, 100);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_eq!(panels(cx), [2]);
}

#[gpui_kit::test]
fn a_menu_closed_in_its_first_frame_leaves_the_focus_where_it_is(cx: &mut TestAppContext) {
    let cx = show(cx, |_, _| Button::new("one").label("One").into_any_element());
    cx.simulate_keystrokes("tab");
    let first = cx.update(|window, cx| window.focused(cx));
    assert!(first.is_some());
    cx.update(|window, cx| {
        kit::context_menu::open(at(20., 20.), |items, _, _| items.item(Item::new("Rename")), window, cx);
        window.render_frame(cx);
        kit::context_menu::close(window, cx);
    });
    cx.run_until_parked();
    assert_eq!(cx.update(|window, cx| window.focused(cx)), first);

    cx.update(|window, cx| kit::context_menu::open(at(20., 20.), |items, _, _| items.item(Item::new("Rename")), window, cx));
    cx.run_until_parked();
    assert_ne!(cx.update(|window, cx| window.focused(cx)), first);
}

#[gpui_kit::test]
fn a_key_moves_a_context_menu_away_from_the_row_under_the_pointer(cx: &mut TestAppContext) {
    let log = Log::default();
    let said = log.clone();
    let cx = show(cx, |_, _| div().into_any_element());
    cx.update(|window, cx| {
        let content =
            move |items: kit::menu::Items, _: &mut Window, _: &mut App| items.item(Item::new("Rename").on_select(says(&said, "rename"))).item(Item::new("Delete").on_select(says(&said, "delete")));
        kit::context_menu::open(point(px(20.), px(20.)), content, window, cx);
    });
    cx.run_until_parked();
    cx.simulate_mouse_move(point(px(80.), px(40.)), None, Modifiers::default());
    cx.simulate_keystrokes("end");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    assert_eq!(taken(&log), ["delete"]);
}

#[gpui_kit::test]
fn an_entry_that_comes_late_leaves_the_chosen_row_chosen(cx: &mut TestAppContext) {
    let (log, late) = (Log::default(), Rc::new(Cell::new(false)));
    let (said, come) = (log.clone(), late.clone());
    let cx = show(cx, move |_, _| {
        let (said, come) = (said.clone(), come.clone());
        let menu = Menu::new("menu").trigger(|trigger| Button::new("open").track_focus(&trigger.focus).label("Open")).content(move |items, _, _| {
            let inner = said.clone();
            let items = if come.get() { items.item(Item::new("New").on_select(says(&said, "new"))) } else { items };
            items
                .item(Item::new("Rename").on_select(says(&said, "rename")))
                .submenu(Item::new("Sort by"), move |items, _, _| items.item(Item::new("Name").on_select(says(&inner, "name"))).item(Item::new("Date").on_select(says(&inner, "date"))))
                .item(Item::new("Delete").on_select(says(&said, "delete")))
        });
        div().child(menu).into_any_element()
    });
    let comes = |cx: &mut VisualTestContext, now: bool| {
        late.set(now);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    };
    cx.simulate_keystrokes("tab down down");
    comes(cx, true);
    cx.simulate_keystrokes("right down enter");
    assert_eq!(taken(&log), ["date"]);

    // Its submenu stays open too.
    comes(cx, false);
    cx.simulate_keystrokes("down down right");
    comes(cx, true);
    cx.simulate_keystrokes("enter");
    assert_eq!(taken(&log), ["name"]);
}

#[gpui_kit::test]
fn a_menu_that_a_command_opens_starts_on_the_row_that_is_on(cx: &mut TestAppContext) {
    let (log, open) = (Log::default(), Rc::new(Cell::new(false)));
    let (said, opened) = (log.clone(), open.clone());
    let cx = show(cx, move |_, _| {
        let (said, closed) = (said.clone(), opened.clone());
        let menu = Menu::new("menu").open(opened.get()).starts_chosen(true).on_change(move |open, _, _| closed.set(open)).content(move |items, _, _| {
            let level = |name: &'static str, chosen: bool| Item::new(name).chosen(chosen).on_select(says(&said, name));
            items.item(level("low", false)).item(level("medium", true)).item(level("high", false))
        });
        div().child(menu).into_any_element()
    });
    let mut choose = |keys: &str| {
        open.set(true);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.simulate_keystrokes(keys);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        taken(&log)
    };
    assert_eq!(choose("enter"), ["medium"]);
    assert_eq!(choose("down enter"), ["high"]);
    assert_eq!(choose("up enter"), ["low"]);
}

#[gpui_kit::test]
fn a_press_beside_a_menu_only_closes_it(cx: &mut TestAppContext) {
    let log = Log::default();
    let cx = with_menu(cx, &log);
    cx.simulate_keystrokes("down");
    click(cx, 450., 450.);
    assert_eq!(kinds(cx), []);
    assert!(taken(&log).is_empty());
    click(cx, 450., 450.);
    assert_eq!(taken(&log), ["under"]);
}

#[gpui_kit::test]
fn a_press_beside_a_popover_closes_it_and_counts(cx: &mut TestAppContext) {
    let log = Log::default();
    let under = log.clone();
    let cx = show(cx, move |_, _| {
        let under = under.clone();
        let popover = Popover::new("popover").trigger(|trigger| Button::new("open").track_focus(&trigger.focus).label("Open")).content(|_, _, _| Button::new("inside").label("Inside"));
        div()
            .child(div().absolute().top_0().left_0().child(popover))
            .child(div().id("under").absolute().top(px(400.)).left(px(400.)).size(px(100.)).on_click(move |_, _, _| under.borrow_mut().push("under".into())))
            .into_any_element()
    });
    click(cx, 10., 10.);
    assert_eq!(kinds(cx), [Kind::Popover]);
    // In it, and on its trigger, which closes it itself.
    click(cx, 30., 60.);
    assert_eq!(kinds(cx), [Kind::Popover]);
    click(cx, 10., 10.);
    assert_eq!(kinds(cx), []);
    click(cx, 10., 10.);
    click(cx, 450., 450.);
    assert_eq!(kinds(cx), []);
    assert_eq!(taken(&log), ["under"]);
}

#[gpui_kit::test]
fn escape_closes_the_topmost_and_the_focus_goes_back(cx: &mut TestAppContext) {
    let cx = show(cx, |_, _| {
        let open = |window: &mut Window, cx: &mut App| {
            Dialog::new(|_, _, _| {
                let popover = Popover::new("popover").trigger(|trigger| Button::new("more").track_focus(&trigger.focus).label("More")).content(|_, _, _| Button::new("inside").label("Inside"));
                div().p(px(20.)).child(popover).child(Button::new("alert").label("Alert").on_click(|_, window, cx| {
                    Dialog::new(|_, _, _| Button::new("yes").label("Yes")).alert().open(window, cx);
                }))
            })
            .open(window, cx);
        };
        div().child(Button::new("dialog").label("Dialog").on_click(move |_, window, cx| open(window, cx))).into_any_element()
    });
    cx.simulate_keystrokes("tab");
    let first = cx.update(|window, cx| window.focused(cx));
    enter(cx);
    assert_eq!(kinds(cx), [Kind::Dialog]);
    let more = cx.update(|window, cx| window.focused(cx));
    assert_ne!(more, first);
    enter(cx);
    assert_eq!(kinds(cx), [Kind::Dialog, Kind::Popover]);
    cx.simulate_keystrokes("escape");
    assert_eq!(kinds(cx), [Kind::Dialog]);
    assert_eq!(cx.update(|window, cx| window.focused(cx)), more);

    // An alert over it waits for an answer, and Escape is one.
    cx.simulate_keystrokes("tab");
    enter(cx);
    assert_eq!(kinds(cx), [Kind::Dialog, Kind::Dialog]);
    click(cx, 2., 2.);
    assert_eq!(kinds(cx), [Kind::Dialog, Kind::Dialog]);
    cx.simulate_keystrokes("escape");
    assert_eq!(kinds(cx), [Kind::Dialog]);
    wait(cx, 1000);
    click(cx, 2., 2.);
    assert_eq!(kinds(cx), []);
    assert_eq!(cx.update(|window, cx| window.focused(cx)), first);
}

fn kept(cx: &mut TestAppContext, value: &'static str) -> Rc<RefCell<SharedString>> {
    cx.update(|_| Rc::new(RefCell::new(value.into())))
}

fn sets(value: &Rc<RefCell<SharedString>>) -> impl Fn(&SharedString, &mut Window, &mut App) + 'static {
    let value = value.clone();
    move |chosen, window, _| {
        *value.borrow_mut() = chosen.clone();
        window.refresh();
    }
}

fn fruit() -> [Choice; 4] {
    [Choice::new("a", "Apple"), Choice::new("b", "Banana").disabled(true), Choice::new("c", "Cherry").keywords(["red"]), Choice::new("d", "Date")]
}

#[gpui_kit::test]
fn a_select_is_changed_with_the_keys(cx: &mut TestAppContext) {
    let value = kept(cx, "a");
    let shown = value.clone();
    let cx = show(cx, move |_, _| Select::new("fruit", "Fruit", shown.borrow().clone()).options(fruit()).on_change(sets(&shown)).into_any_element());
    cx.simulate_keystrokes("tab");
    // A letter changes it without the list.
    cx.simulate_keystrokes("c");
    assert_eq!((kinds(cx), value.borrow().as_ref()), (vec![], "c"));
    cx.simulate_keystrokes("down");
    assert_eq!(kinds(cx), [Kind::Menu]);
    cx.simulate_keystrokes("up escape");
    assert_eq!((kinds(cx), value.borrow().as_ref()), (vec![], "c"));
    // Past the one that is off.
    cx.simulate_keystrokes("down up enter");
    assert_eq!(value.borrow().as_ref(), "a");
    cx.simulate_keystrokes("down end enter");
    assert_eq!(value.borrow().as_ref(), "d");
}

#[gpui_kit::test]
fn a_combobox_finds_by_label_and_keyword(cx: &mut TestAppContext) {
    let value = kept(cx, "");
    let shown = value.clone();
    let cx = show(cx, move |_, _| Combobox::new("fruit", "Fruit", shown.borrow().clone()).options(fruit()).on_change(sets(&shown)).auto_focus().into_any_element());
    assert_eq!(kinds(cx), [Kind::Popover]);
    cx.simulate_input("RED");
    cx.simulate_keystrokes("down enter");
    assert_eq!((kinds(cx), value.borrow().as_ref()), (vec![], "c"));
    // The list is whole again, and its ends meet around the row that is off.
    cx.simulate_keystrokes("down up enter");
    assert_eq!(value.borrow().as_ref(), "d");
    cx.simulate_keystrokes("down down down down down enter");
    assert_eq!(value.borrow().as_ref(), "a");
    cx.simulate_keystrokes("down escape");
    assert_eq!((kinds(cx), value.borrow().as_ref()), (vec![], "a"));
}

#[gpui_kit::test]
fn a_hover_card_waits_for_a_resting_pointer(cx: &mut TestAppContext) {
    let cx = show(cx, |_, _| {
        let card = |id: &'static str| HoverCard::new(id, div().size(px(40.))).delay(500).content(|_, _| div().h(px(50.)));
        div().flex().gap(px(300.)).child(card("one")).child(card("two")).into_any_element()
    });
    cx.simulate_mouse_move(at(10., 10.), None, Modifiers::default());
    wait(cx, 400);
    cx.simulate_mouse_move(at(30., 10.), None, Modifiers::default());
    wait(cx, 400);
    assert_eq!(kinds(cx), []);
    wait(cx, 150);
    assert_eq!(kinds(cx), [Kind::Card]);
    // Into the card, over the gap.
    cx.simulate_mouse_move(at(30., 44.), None, Modifiers::default());
    wait(cx, 200);
    cx.simulate_mouse_move(at(30., 70.), None, Modifiers::default());
    wait(cx, 1000);
    assert_eq!(kinds(cx), [Kind::Card]);
    // The next one opens almost at once and takes its place.
    cx.simulate_mouse_move(at(360., 10.), None, Modifiers::default());
    wait(cx, 150);
    assert_eq!(kinds(cx), [Kind::Card]);
    cx.simulate_keystrokes("escape");
    assert_eq!(kinds(cx), []);
    // Escape keeps it closed while the pointer stays.
    cx.simulate_mouse_move(at(345., 30.), None, Modifiers::default());
    wait(cx, 1000);
    assert_eq!(kinds(cx), []);
    cx.simulate_mouse_move(at(500., 300.), None, Modifiers::default());
    wait(cx, 1000);
    cx.simulate_mouse_move(at(360., 10.), None, Modifiers::default());
    wait(cx, 600);
    assert_eq!(kinds(cx), [Kind::Card]);
    cx.simulate_mouse_move(at(500., 300.), None, Modifiers::default());
    wait(cx, 350);
    assert_eq!(kinds(cx), []);
    // So does the focus coming to something.
    cx.simulate_mouse_move(at(10., 10.), None, Modifiers::default());
    wait(cx, 600);
    assert_eq!(kinds(cx), [Kind::Card]);
    let other = cx.update(|_, cx| cx.focus_handle());
    cx.update(|window, cx| other.focus(window, cx));
    cx.run_until_parked();
    assert_eq!(kinds(cx), []);
}

#[gpui_kit::test]
fn a_palette_runs_the_highlighted_row_or_the_best_match(cx: &mut TestAppContext) {
    let log = Log::default();
    let palette: Rc<RefCell<Option<Entity<CommandPalette>>>> = Rc::default();
    let shown = palette.clone();
    let cx = show(cx, move |_, _| div().children(shown.borrow().clone()).into_any_element());
    cx.update(|window, cx| {
        let made = cx.new(|cx| {
            let mut palette = CommandPalette::new(Rows::Actions, "Run", window, cx).nested();
            let item = command_palette::Item::new;
            palette.set_items(vec![item("new", "New session"), item("fork", "Fork").reason(Some("No session.")), item("theme", "Theme").keywords(["look"])], cx);
            palette
        });
        let log = log.clone();
        cx.subscribe(&made, move |_, event: &command_palette::Event, _| log.borrow_mut().push(format!("{event:?}"))).detach();
        made.focus_handle(cx).focus(window, cx);
        *palette.borrow_mut() = Some(made);
        window.refresh();
    });
    cx.run_until_parked();
    // The first row is highlighted from the start.
    cx.simulate_keystrokes("enter");
    assert_eq!(taken(&log), ["Choose(\"new\")"]);
    cx.simulate_keystrokes("end enter");
    assert_eq!(taken(&log), ["Choose(\"theme\")"]);
    cx.simulate_keystrokes("end up enter");
    assert!(taken(&log).is_empty(), "a row with a reason does not run");
    cx.simulate_input("look");
    taken(&log);
    cx.simulate_keystrokes("enter");
    // The choice comes first: the item may be one that only the query finds.
    assert_eq!(taken(&log), ["Choose(\"theme\")", "Query(\"\")"]);
    cx.simulate_input("x");
    cx.simulate_keystrokes("escape");
    assert_eq!(taken(&log), ["Query(\"x\")", "Query(\"\")"]);
    cx.simulate_keystrokes("backspace escape");
    assert_eq!(taken(&log), ["Back", "Close"]);
}

#[gpui_kit::test]
fn a_toast_goes_when_its_time_is_over(cx: &mut TestAppContext) {
    let cx = show(cx, |_, _| div().into_any_element());
    let there = |id: &'static str, cx: &mut VisualTestContext| cx.update(|window, cx| toast_stack::shows(id, window, cx));
    cx.update(|window, cx| {
        toast_stack::show(Toast::loading("Cloning").id("clone"), window, cx);
        toast_stack::show(Toast::info("Saved").id("saved").stays(Stays::For(Duration::from_secs(2))), window, cx);
    });
    cx.run_until_parked();
    wait(cx, 1900);
    assert!(there("saved", cx));
    wait(cx, 200);
    assert!(!there("saved", cx));
    wait(cx, 60_000);
    assert!(there("clone", cx), "what is under way stays");
    // The same toast tells how it ended, and then has a time.
    cx.update(|window, cx| toast_stack::show(Toast::success("Cloned").id("clone"), window, cx));
    cx.run_until_parked();
    wait(cx, 4100);
    assert!(!there("clone", cx));
    for index in 0..7 {
        cx.update(|window, cx| toast_stack::show(Toast::info("One of many").id(format!("many-{index}")), window, cx));
    }
    assert!(!there("many-1", cx) && there("many-2", cx));
}
