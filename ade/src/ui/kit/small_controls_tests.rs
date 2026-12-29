//! What the small controls do in a window: clicks, keys, the focus and what a screen reader is told.

use std::time::Duration;

use gpui_kit::base::{Root, ScrollbarAxis, TestSupportExt as _};
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyElement, AnyWindowHandle, App, Context, ElementId, Entity, ScrollDelta, SharedString, TestAppContext, Window, div, point, px, size};

use super::button::Button;
use super::checkbox::Checkbox;
use super::dropdown_menu::dropdown_menu;
use super::menu;
use super::radio_cards::{Card, RadioCards};
use super::scroll_area::ScrollArea;
use super::segmented_control::SegmentedControl;
use super::switch::Switch;
use super::tabs::Tabs;
use super::textarea::{Textarea, TextareaState};
use super::tooltip::{Keys, Tooltip, tip};
use crate::look::{self, Choice, look};

/// A view of one control, with the value it has.
struct Stage {
    value: usize,
    draw: fn(usize, Entity<Stage>, &App) -> AnyElement,
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        (self.draw)(self.value, cx.entity(), cx)
    }
}

fn set(stage: Entity<Stage>) -> impl Fn(usize, &mut Window, &mut App) {
    move |value, _, cx| {
        stage.update(cx, |stage, cx| {
            stage.value = value;
            cx.notify();
        })
    }
}

fn open(cx: &mut TestAppContext, draw: fn(usize, Entity<Stage>, &App) -> AnyElement) -> (AnyWindowHandle, Entity<Stage>) {
    cx.update(gpui_kit::init);
    cx.update(crate::ui::kit::scroll_area::install);
    let mut stage = None;
    let window = cx.open_window(size(px(400.), px(400.)), |window, cx| {
        look::install(Choice { reduced_motion: true, ..Choice::default() }, window, cx);
        let view = cx.new(|_| Stage { value: 0, draw });
        stage = Some(view.clone());
        Root::new(view, window, cx)
    });
    (window.into(), stage.expect("the window drew its view"))
}

/// The option at `index` of the control named `id`.
fn option(id: &'static str, index: usize) -> ElementId {
    (ElementId::from(id), index.to_string()).into()
}

/// Presses each key, and says after each the value and which of `count` options has the focus.
fn press(window: AnyWindowHandle, stage: &Entity<Stage>, id: &'static str, count: usize, keys: &[&str], cx: &mut TestAppContext) -> Vec<(usize, Option<usize>)> {
    keys.iter()
        .map(|key| {
            cx.update_window(window, |_, window, cx| {
                window.press(key, cx);
                (stage.read(cx).value, (0..count).find(|index| window.find(option(id, *index)).focused() == Some(true)))
            })
            .unwrap()
        })
        .collect()
}

#[gpui_kit::test]
fn a_switch_turns_by_a_click_and_by_space(cx: &mut TestAppContext) {
    let (window, stage) = open(cx, |value, stage, _| {
        let set = set(stage);
        div()
            .child(Switch::new("on", value == 1).label("Sounds").on_change(move |on, window, cx| set(on.into(), window, cx)))
            .child(Switch::new("off", false).name("Never").disabled(true).on_change(|_, _, _| panic!("it is disabled")))
            .into_any_element()
    });
    cx.update_window(window, |_, window, cx| {
        window.click("on", cx);
        assert_eq!(stage.read(cx).value, 1);
        window.render_frame(cx);
        assert_eq!(window.find("on").checked(), Some(true));
        assert_eq!(window.find("on").label(), Some("Sounds"));
        window.press("space", cx);
        assert_eq!(stage.read(cx).value, 0);
        assert_eq!(window.find("off").disabled(), Some(true));
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_checkbox_turns_by_a_click_and_by_space(cx: &mut TestAppContext) {
    let (window, stage) = open(cx, |value, stage, _| {
        let set = set(stage);
        div().child(Checkbox::new("box", value == 1).label("Cookies").on_change(move |on, window, cx| set(on.into(), window, cx))).into_any_element()
    });
    cx.update_window(window, |_, window, cx| {
        window.click("box", cx);
        assert_eq!(stage.read(cx).value, 1);
        window.press("space", cx);
        assert_eq!(stage.read(cx).value, 0);
        assert_eq!(window.find("box").checked(), Some(false));
    })
    .unwrap();
}

#[gpui_kit::test]
fn arrows_choose_a_segment_and_take_the_focus_along(cx: &mut TestAppContext) {
    let (window, stage) = open(cx, |value, stage, _| div().child(SegmentedControl::new("theme", "Theme", ["System", "Light", "Dark"], value).on_choose(set(stage))).into_any_element());
    let went = press(window, &stage, "theme", 3, &["tab", "right", "down", "right", "left", "home", "end", "a"], cx);
    let expected = [0, 1, 2, 0, 2, 0, 2, 2].map(|at| (at, Some(at)));
    assert_eq!(went, expected);
    cx.update_window(window, |_, window, cx| {
        window.click(option("theme", 1), cx);
        assert_eq!(stage.read(cx).value, 1);
        assert_eq!(window.find(option("theme", 1)).label(), Some("Light"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn tabs_pass_the_disabled_one_and_show_the_chosen(cx: &mut TestAppContext) {
    let (window, stage) = open(cx, |value, stage, _| {
        Tabs::new("tabs", "Kind", value).tab("All", false).tab("Agents", true).tab("Commands", false).content(div().id(("shows", value)).child("content")).on_choose(set(stage)).into_any_element()
    });
    let went = press(window, &stage, "tabs", 3, &["tab", "right", "right", "left", "home", "end", "down"], cx);
    let expected = [0, 2, 0, 2, 0, 2, 2].map(|at| (at, Some(at)));
    assert_eq!(went, expected);
    cx.update_window(window, |_, window, _| {
        assert_eq!(window.find(option("tabs", 2)).selected(), Some(true));
        assert_eq!(window.find(option("tabs", 1)).disabled(), Some(true));
    })
    .unwrap();
}

#[gpui_kit::test]
fn cards_choose_by_arrows_and_say_why_one_is_off(cx: &mut TestAppContext) {
    let (window, stage) = open(cx, |value, stage, _| {
        let cards = vec![Card::new("Personal"), Card::new("Guest").description("Empty").disabled(Some("In use".into())), Card::new("Work")];
        RadioCards::new("into", "Into", cards, Some(value)).on_choose(set(stage)).into_any_element()
    });
    let went = press(window, &stage, "into", 3, &["tab", "down", "right", "up", "home", "end"], cx);
    let expected = [0, 2, 0, 2, 0, 2].map(|at| (at, Some(at)));
    assert_eq!(went, expected);
    cx.update_window(window, |_, window, cx| {
        window.click(option("into", 1), cx);
        assert_eq!(stage.read(cx).value, 2, "a disabled card is not chosen");
        assert_eq!(window.find(option("into", 1)).description(), Some("In use"));
        window.click(option("into", 0), cx);
        assert_eq!(stage.read(cx).value, 0);
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_tooltip_waits_and_the_next_one_does_not(cx: &mut TestAppContext) {
    let (window, _) = open(cx, |_, _, _| {
        let on = |id: &'static str, text: &'static str| tip(div().id(id).size(px(40.)), SharedString::from(text)).test_support();
        div().flex().gap(px(60.)).p(px(100.)).child(on("a", "First")).child(on("b", "Second")).into_any_element()
    });
    let seen = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.find_all("tooltip popup").iter().filter_map(|popup| popup.label().map(str::to_owned)).collect::<Vec<_>>()
        })
        .unwrap()
    };
    let hover = |id: &'static str, cx: &mut TestAppContext| cx.update_window(window, |_, window, cx| window.hover(id, cx)).unwrap();
    hover("a", cx);
    assert_eq!(seen(cx), Vec::<String>::new());
    cx.executor().advance_clock(Duration::from_millis(350));
    assert_eq!(seen(cx), ["First"]);
    hover("b", cx);
    // The first one fades beside the second.
    assert_eq!(seen(cx), ["First", "Second"]);
    cx.executor().advance_clock(Duration::from_millis(100));
    assert_eq!(seen(cx), ["Second"]);
}

#[gpui_kit::test]
fn a_tooltip_shows_the_keys_that_do_the_same(cx: &mut TestAppContext) {
    let (window, _) = open(cx, |_, _, _| {
        let on = |id: &'static str, keys: Keys| Tooltip::text("Does it").keys(keys).on(div().id(id).size(px(40.))).test_support();
        let without = Keys::Command("ade::NoSuchCommand".into());
        div().flex().gap(px(60.)).p(px(100.)).child(on("a", Keys::Pressed("shift+escape".into()))).child(on("b", without)).into_any_element()
    });
    let mut caps = |id: &'static str| {
        cx.update_window(window, |_, window, cx| window.hover(id, cx)).unwrap();
        cx.executor().advance_clock(Duration::from_millis(600));
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.inspect(true);
            window.render_frame(cx);
            assert_eq!(window.find_all("tooltip popup").iter().filter_map(|popup| popup.label()).collect::<Vec<_>>(), ["Does it"]);
            window.inspected().iter().any(|drawn| drawn.id.as_deref() == Some("Shift Escape"))
        })
        .unwrap()
    };
    assert!(caps("a"));
    assert!(!caps("b"), "a command without a key has no caps");
}

#[gpui_kit::test]
fn a_tooltip_stays_away_when_a_menu_gives_the_focus_back(cx: &mut TestAppContext) {
    let (window, _) = open(cx, |_, _, _| {
        let menu = dropdown_menu("menu")
            .trigger(|trigger| Button::new("options").label("Options").tooltip("View options").track_focus(&trigger.focus))
            .content(|items, _, _| items.item(menu::Item::new("Wrap lines")));
        div().flex().gap(px(60.)).p(px(100.)).child(menu).child(Button::new("next").label("Next").tooltip("Next change")).into_any_element()
    });
    // An open menu hears its keys through this.
    cx.update(super::install);
    let mut after = |key: &str| {
        cx.update_window(window, |_, window, cx| if key == "click" { window.click("options", cx) } else { window.press(key, cx) }).unwrap();
        let mut seen = (Vec::new(), None);
        for _ in 0..3 {
            cx.executor().advance_clock(Duration::from_millis(300));
            cx.run_until_parked();
            seen = cx
                .update_window(window, |_, window, cx| {
                    window.render_frame(cx);
                    let tips = window.find_all("tooltip popup").iter().filter_map(|popup| popup.label().map(str::to_owned)).collect::<Vec<_>>();
                    (tips, ["options", "next"].into_iter().find(|id| window.find(*id).focused() == Some(true)))
                })
                .unwrap();
        }
        seen
    };
    let tip = |tip: &str| vec![tip.to_owned()];
    assert_eq!(after("tab"), (tip("View options"), Some("options")));
    assert_eq!(after("enter"), (vec![], None));
    assert_eq!(after("escape"), (vec![], Some("options")));
    assert_eq!(after("tab"), (tip("Next change"), Some("next")));
    assert_eq!(after("shift-tab"), (tip("View options"), Some("options")));
    // Nor with a pointer that rests on the control: it never left it.
    assert_eq!(after("click"), (vec![], None));
    assert_eq!(after("escape"), (vec![], Some("options")));
}

#[gpui_kit::test]
fn an_area_scrolls_by_the_wheel_and_by_keys(cx: &mut TestAppContext) {
    let (window, _) =
        open(cx, |_, _, cx| ScrollArea::new("area", ScrollbarAxis::Vertical, look(cx).background).name("Rows").h(px(300.)).child(div().id("rows").test_support().h(px(500.))).into_any_element());
    let top = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            f32::from(window.find("rows").bounds().origin.y)
        })
        .unwrap()
    };
    assert_eq!(top(cx), 0.);
    cx.update_window(window, |_, window, cx| window.scroll("rows", ScrollDelta::Pixels(point(px(0.), px(-30.))), cx)).unwrap();
    assert_eq!(top(cx), -30.);
    for (key, to) in [("tab", -30.), ("down", -70.), ("end", -200.), ("home", 0.)] {
        cx.update_window(window, |_, window, cx| window.press(key, cx)).unwrap();
        assert_eq!(top(cx), to, "after {key}");
    }
}

#[gpui_kit::test]
fn an_area_scrolls_by_the_keys_of_what_is_in_it(cx: &mut TestAppContext) {
    let (window, _) = open(cx, |_, _, _| {
        let inner = ScrollArea::plain("inner", ScrollbarAxis::Vertical).h(px(100.)).child(Button::new("in").label("In")).child(div().id("inner rows").test_support().h(px(160.)));
        let written = div().id("own").key_context("Input").focusable().tab_stop(true).h(px(20.));
        let area = ScrollArea::plain("area", ScrollbarAxis::Vertical).h(px(300.)).child(written).child(inner).child(div().id("rows").test_support().h(px(500.)));
        let taken = |event: &gpui_kit::KeyDownEvent, _: &mut Window, cx: &mut App| {
            if event.keystroke.key == "pagedown" {
                cx.stop_propagation();
            }
        };
        div().on_key_down(taken).child(area).into_any_element()
    });
    let mut press = |key: &str| {
        cx.update_window(window, |_, window, cx| {
            window.press(key, cx);
            window.render_frame(cx);
            let (outer, inner) = (f32::from(window.find("rows").bounds().origin.y), f32::from(window.find("inner rows").bounds().origin.y));
            (outer - 120., inner - outer)
        })
        .unwrap()
    };
    let start = press("tab");
    assert_eq!(press("down"), start, "a field keeps its keys");
    let in_button = press("tab");
    assert_eq!(in_button, start);
    assert_eq!(press("space"), start, "a button is pressed with it");
    let inside = press("end");
    assert!(inside.0 == start.0 && inside.1 < start.1, "the nearest area scrolls first");
    assert_eq!(press("pagedown"), inside, "what stands around the area may take a key too");
    assert_eq!(press("down"), (start.0 - 40., inside.1), "at its end the next one does");
}

/// A text area of ten rows in a window.
struct Written(Entity<TextareaState>, bool);

impl Render for Written {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let field = Textarea::new(&self.0, "Script");
        div().child(div().id("around").test_support().w(px(300.)).child(if self.1 { field.fixed() } else { field }))
    }
}

#[gpui_kit::test]
fn the_corner_of_a_text_area_drags_it_down_to_its_least_height(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    for fixed in [false, true] {
        let window = cx.open_window(size(px(400.), px(600.)), |window, cx| {
            look::install(Choice { reduced_motion: true, ..Choice::default() }, window, cx);
            let state = cx.new(|cx| TextareaState::new(window, cx).rows(10));
            let view = cx.new(|_| Written(state, fixed));
            Root::new(view, window, cx)
        });
        let mut drag = |by: f32| {
            cx.update_window(window.into(), |_, window, cx| {
                window.render_frame(cx);
                let corner = window.find("around").bounds().bottom_right() - point(px(5.), px(5.));
                window.drag(corner, corner + point(px(0.), px(by)), cx);
                window.render_frame(cx);
                f32::from(window.find("around").bounds().size.height)
            })
            .unwrap()
        };
        let tall = drag(0.);
        assert!(tall > 200.);
        assert_eq!([drag(60.), drag(-100.), drag(-300.)], if fixed { [tall; 3] } else { [tall + 60., tall - 40., 80.] });
    }
}

/// A spring in a window: where it goes and where it is.
struct Sprung(f32, f32);

impl Render for Sprung {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.1 = super::motion::spring("x", self.0, super::motion::MORPH, window, cx);
        div()
    }
}

#[gpui_kit::test]
fn a_spring_whose_change_was_taken_back_moves_the_next_time(cx: &mut TestAppContext) {
    let window = cx.open_window(size(px(100.), px(100.)), |_, _| Sprung(0., 0.));
    let mut after = |rest: u64, to: f32| {
        cx.executor().advance_clock(Duration::from_millis(rest));
        cx.update_window(window.into(), |view, window, cx| {
            let view = view.downcast::<Sprung>().unwrap();
            view.update(cx, |view, cx| {
                view.0 = to;
                cx.notify();
            });
            window.render_frame(cx);
            view.read(cx).1
        })
        .unwrap()
    };
    assert_eq!([after(0, 10.), after(0, 0.)], [0., 0.]);
    assert_eq!(after(1000, 10.), 0.);
    let moved = after(16, 10.);
    assert!(moved > 0. && moved < 5., "{moved}");
}
