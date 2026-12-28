//! What a review does in a window: opens, scrolls, takes comments and decisions, and follows the keys.

use gpui_kit::base::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, TestAppContext, point, size};

use super::model::occurrences;
use super::*;
use crate::look::{self, Choice};

const PATCH: &str = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,3 +1,4 @@\n one\n-two\n+zwei\n+drei\n three\n@@ -20,2 +21,2 @@\n x\n-y\n+z\ndiff --git a/b.rs b/b.rs\n--- a/b.rs\n+++ b/b.rs\n@@ -1 +1 @@\n-old\n+new\n";

struct Open {
    window: AnyWindowHandle,
    review: Entity<DiffReview>,
    told: Rc<std::cell::RefCell<Vec<Event>>>,
}

impl Open {
    fn update<R>(&self, cx: &mut TestAppContext, act: impl FnOnce(&mut DiffReview, &mut Window, &mut Context<DiffReview>) -> R) -> R {
        let out = cx.update_window(self.window, |_, window, cx| self.review.update(cx, |review, cx| act(review, window, cx))).unwrap();
        self.settle(cx);
        out
    }

    fn press(&self, keys: &str, cx: &mut TestAppContext) {
        cx.update_window(self.window, |_, window, cx| window.press(keys, cx)).unwrap();
        self.settle(cx);
    }

    /// Draws until nothing asks for another frame of its own.
    fn settle(&self, cx: &mut TestAppContext) {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update_window(self.window, |_, window, cx| window.render_frame(cx)).unwrap();
        }
    }

    fn items(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.update(cx, |review, _, _| {
            let name = |item: &Item| match item {
                Item::Strip(file, hunk) => format!("strip {file} {hunk:?}"),
                Item::Header(file) => format!("file {file}"),
                Item::Stale(file) => format!("stale {file}"),
                Item::Note(file) => format!("note {file}"),
                Item::Instead(file) => format!("instead {file}"),
                Item::Gap(file, gap) => format!("gap {file}.{gap}"),
                Item::Hunk(file, hunk) => format!("change {file}.{hunk}"),
                Item::Lines(_, range) => format!("lines {range:?}"),
                Item::Thread(_, row) => format!("thread {row}"),
                Item::Turn(turn) => format!("{} moving", turn.items.len()),
                Item::End => "end".into(),
            };
            review.items.iter().map(name).collect()
        })
    }
}

fn open(options: Options, files: Vec<DiffFile>, width: f32, cx: &mut TestAppContext) -> Open {
    open_with(true, options, files, width, cx)
}

fn open_with(reduced_motion: bool, options: Options, files: Vec<DiffFile>, width: f32, cx: &mut TestAppContext) -> Open {
    cx.update(gpui_kit::init);
    let mut made = None;
    let window = cx.open_window(size(px(width), px(600.)), |window, cx| {
        look::install(Choice { reduced_motion, ..Choice::default() }, window, cx);
        super::super::install(cx);
        let review = cx.new(|cx| {
            let mut review = DiffReview::new(options, cx);
            review.set_files(files, cx);
            review
        });
        made = Some(review.clone());
        Root::new(review, window, cx)
    });
    let review = made.expect("the window made it");
    let told: Rc<std::cell::RefCell<Vec<Event>>> = Rc::default();
    let own = told.clone();
    cx.update(|cx| cx.subscribe(&review, move |_, event: &Event, _| own.borrow_mut().push(event.clone())).detach());
    let open = Open { window: window.into(), review, told };
    open.settle(cx);
    open
}

fn commented(id: &str, line: usize) -> DiffComment {
    let target = Target { path: "a.rs".into(), side: Side::New, start_side: Side::New, lines: Lines { start: line, end: line }, excerpt: "+zwei".into() };
    DiffComment { id: id.into(), target, text: "Why?".into(), created_at: 1, author: Author { name: "You".into(), image: None }, read_only: false }
}

fn read_only() -> Options {
    Options { read_only: true, ..Options::default() }
}

#[gpui_kit::test]
fn the_list_has_each_file_its_gaps_changes_and_threads(cx: &mut TestAppContext) {
    let open = open(read_only(), parse_patch(PATCH), 700., cx);
    assert_eq!(open.items(cx), ["file 0", "change 0.0", "lines 0..5", "gap 0.1", "change 0.1", "lines 0..3", "gap 0.2", "file 1", "change 1.0", "lines 0..2", "gap 1.1", "end"]);
    open.update(cx, |review, _, cx| review.set_comments(vec![commented("one", 2)], cx));
    assert_eq!(open.items(cx)[2..6], ["lines 0..3", "thread 2", "lines 3..5", "gap 0.1"]);
    open.update(cx, |review, _, cx| review.set_open(&"a.rs".into(), false, cx));
    assert_eq!(open.items(cx)[..2], ["file 0", "file 1"]);
}

#[gpui_kit::test]
fn a_file_with_both_its_texts_shows_more_lines_step_by_step(cx: &mut TestAppContext) {
    let text = |last: &str| Some((1..=60).map(|line| format!("line {line}\n")).collect::<String>() + last);
    let file = DiffFile { path: "a.rs".into(), before: text("a\n"), after: text("b\n"), ..DiffFile::default() };
    let open = open(read_only(), vec![file], 700., cx);
    assert_eq!(open.items(cx)[..4], ["file 0", "gap 0.0", "change 0.0", "lines 0..5"]);
    for _ in 0..2 {
        open.update(cx, |review, _, cx| review.expand("a.rs".into(), 0, None, Some(STEP), cx));
    }
    assert_eq!(open.items(cx)[..5], ["file 0", "gap 0.0", "lines 0..20", "lines 0..20", "change 0.0"]);
    let first = open.update(cx, |review, _, _| match &review.items[2] {
        Item::Lines(block, _) => block.row(0, Column::Unified).map(|row| (row.text.to_string(), row.old)),
        _ => None,
    });
    assert_eq!(first, Some(("line 18".into(), Some(18))));
}

#[gpui_kit::test]
fn a_comment_is_written_on_the_lines_chosen_with_the_keyboard(cx: &mut TestAppContext) {
    let open = open(read_only(), parse_patch(PATCH), 700., cx);
    open.update(cx, |review, window, cx| review.line_handle(&"a.rs:h0".into(), cx).focus(window, cx));
    // The first changed line is the removed one; the two under it are added.
    open.press("down", cx);
    open.press("shift-down", cx);
    open.press("enter", cx);
    let said = open.update(cx, |review, window, cx| {
        let composer = review.composer.as_ref().expect("Enter opened it");
        composer.text.update(cx, |text, cx| text.set_value("Both?", window, cx));
        composer.target.describe()
    });
    assert_eq!(said, "Lines 2–3");
    open.update(cx, |review, window, cx| review.send(window, cx));
    let comments: Vec<_> = open.told.borrow().iter().filter_map(|event| if let Event::Comments(comments) = event { Some(comments.clone()) } else { None }).collect();
    let [comment] = &comments[0][..] else { panic!("one comment was sent") };
    assert_eq!((comment.text.as_str(), comment.target.excerpt.as_str()), ("Both?", "+zwei\n+drei"));
    assert!(open.items(cx).contains(&"thread 3".to_owned()));
}

#[gpui_kit::test]
fn what_was_not_sent_waits_at_its_lines(cx: &mut TestAppContext) {
    let open = open(read_only(), parse_patch(PATCH), 700., cx);
    let draft = Draft { block: "a.rs:h0".into(), column: Column::Unified, anchor: 1, focus: 3, edits: None };
    open.update(cx, |review, window, cx| {
        review.compose(draft.clone(), window, cx);
        let text = review.composer.as_ref().unwrap().text.clone();
        text.update(cx, |text, cx| text.set_value("later", window, cx));
        review.texts.insert(draft.key(), "later".into());
        review.close_composer(cx);
    });
    // The last of those lines alone brings all of them back.
    open.update(cx, |review, window, cx| review.compose(Draft { anchor: 3, ..draft.clone() }, window, cx));
    let back = open.update(cx, |review, _, cx| (review.composer.as_ref().map(|composer| composer.text.read(cx).value().to_string()), review.draft.clone()));
    assert_eq!(back, (Some("later".into()), Some(draft)));
}

#[gpui_kit::test]
fn a_deleted_comment_comes_back_until_its_time_is_over(cx: &mut TestAppContext) {
    let open = open(read_only(), parse_patch(PATCH), 700., cx);
    open.update(cx, |review, _, cx| {
        review.set_comments(vec![commented("one", 2), commented("two", 3)], cx);
        review.delete("one", cx);
    });
    assert!(open.items(cx).contains(&"thread 2".to_owned()));
    open.update(cx, |review, _, cx| review.restore("one", cx));
    let ids = open.update(cx, |review, _, _| review.comments.iter().map(|comment| comment.id.clone()).collect::<Vec<_>>());
    assert_eq!(ids, ["one", "two"]);
    open.update(cx, |review, _, cx| review.delete("one", cx));
    cx.executor().advance_clock(UNDO * 2);
    assert!(!open.items(cx).contains(&"thread 2".to_owned()));
}

#[gpui_kit::test]
fn a_deleted_comment_folds_away_between_others(cx: &mut TestAppContext) {
    let open = open_with(false, read_only(), parse_patch(PATCH), 700., cx);
    open.update(cx, |review, _, cx| {
        review.set_comments(vec![commented("one", 2), commented("two", 2)], cx);
        review.delete("one", cx);
    });
    cx.executor().advance_clock(UNDO);
    let leaves = |cx: &mut TestAppContext| open.update(cx, |review, _, _| review.deleted.iter().map(|deleted| deleted.sway.as_ref().is_some_and(|sway| !sway.opens())).collect::<Vec<_>>());
    assert_eq!(leaves(cx), [true]);
    cx.executor().advance_clock(duration::LAYOUT);
    assert!(leaves(cx).is_empty());
    assert!(open.items(cx).contains(&"thread 2".to_owned()));
}

#[gpui_kit::test]
fn keys_decide_a_change_and_go_on_to_the_next(cx: &mut TestAppContext) {
    let open = open(Options::default(), parse_patch(PATCH), 700., cx);
    open.update(cx, |review, window, cx| review.focus.focus(window, cx));
    open.press("j", cx);
    open.press("y", cx);
    open.press("x", cx);
    let state = open.update(cx, |review, _, _| {
        let hunks: Vec<_> = review.units().map(|(_, unit)| review.decisions.get(&unit).copied()).collect();
        (hunks, review.unit(review.current.as_ref().unwrap()).map(|(at, _)| at), review.is_open(&review.files[0]))
    });
    assert_eq!(state, (vec![Some(Decision::Accepted), Some(Decision::Rejected), None], Some(2), false));
    open.press("u", cx);
    let state = open.update(cx, |review, _, _| (review.decisions.len(), review.is_open(&review.files[0]), review.progress_text(&review.files[0])));
    assert_eq!(state, (1, true, Some("1 of 2 reviewed".into())));
}

#[gpui_kit::test]
fn a_review_for_reading_decides_nothing(cx: &mut TestAppContext) {
    let open = open(read_only(), parse_patch(PATCH), 700., cx);
    open.update(cx, |review, window, cx| review.focus.focus(window, cx));
    for key in ["y", "x", "shift-y", "cmd-shift-enter"] {
        open.press(key, cx);
    }
    assert!(open.update(cx, |review, _, _| review.decisions.is_empty()));
}

#[gpui_kit::test]
fn the_sides_stand_beside_each_other_where_they_fit(cx: &mut TestAppContext) {
    let wide = open(read_only(), parse_patch(PATCH), 1300., cx);
    assert_eq!(wide.update(cx, |review, _, _| review.layout), View::Split);
    assert_eq!(wide.items(cx)[2], "lines 0..4");
    wide.update(cx, |review, _, cx| review.set_view(Some(View::Unified), cx));
    assert_eq!(wide.update(cx, |review, _, _| review.layout), View::Unified);
}

#[gpui_kit::test]
fn a_file_of_a_hundred_thousand_lines_lays_out_what_is_in_view(cx: &mut TestAppContext) {
    let patch = format!("@@ -0,0 +1,100000 @@\n{}", "+let line = 1;\n".repeat(100_000));
    let file = DiffFile { path: "big.rs".into(), patch: Some(patch), ..DiffFile::default() };
    let open = open(Options { large: usize::MAX, ..read_only() }, vec![file], 700., cx);
    let frame = |cx: &mut TestAppContext| {
        let start = std::time::Instant::now();
        open.update(cx, |review, _, cx| {
            review.list.scroll_by(px(5000.));
            cx.notify();
        });
        start.elapsed()
    };
    frame(cx);
    // Three frames each; the first alone reads all lines.
    let slowest = (0..5).map(|_| frame(cx)).max().unwrap();
    assert!(slowest < Duration::from_millis(500), "{slowest:?}");
    assert!(open.update(cx, |review, _, _| review.list.logical_scroll_top().offset_in_item) > px(20_000.));
}

#[gpui_kit::test]
fn a_found_line_is_brought_into_view(cx: &mut TestAppContext) {
    let rows: String = (1..=300).map(|line| format!("+line {line}\n")).collect();
    let file = DiffFile { path: "long.rs".into(), patch: Some(format!("@@ -0,0 +1,300 @@\n{rows}")), ..DiffFile::default() };
    let open = open(read_only(), vec![file], 700., cx);
    let found = open.update(cx, |review, _, cx| {
        let found = find(&review.files, "LINE 250");
        review.set_marks(Marks { needle: "line 250".into(), current: found.first().cloned(), ..Marks::default() }, cx);
        found.len()
    });
    assert_eq!(found, 1);
    let top = open.update(cx, |review, _, _| {
        let lines = review.items.iter().position(|item| matches!(item, Item::Lines(..))).unwrap();
        let view = review.list.viewport_bounds();
        review.list.bounds_for_item(lines).unwrap().top() + px(4.) + draw::LINE * 249. - view.top() - view.size.height / 2.
    });
    assert!(top.abs() <= draw::LINE, "{top:?} from the middle");
}

#[gpui_kit::test]
fn a_find_far_along_its_line_is_brought_into_view(cx: &mut TestAppContext) {
    let patch = format!("@@ -0,0 +1,2 @@\n+select 3\n+{}Select 3\n", " ".repeat(250));
    let file = DiffFile { path: "a.sql".into(), patch: Some(patch), ..DiffFile::default() };
    let open = open(read_only(), vec![file], 700., cx);
    let mut go = |to: usize| {
        open.update(cx, |review, _, cx| {
            let found = find(&review.files, "select 3");
            review.set_marks(Marks { needle: "select 3".into(), current: found.get(to).cloned(), ..Marks::default() }, cx);
        });
        open.update(cx, |review, _, _| {
            assert_eq!(review.sideways, None);
            -review.scrolls[&("a.sql:h0".into(), 0)].offset().x / review.digits.get()
        })
    };
    assert_eq!(go(0), 0.);
    let far = go(1);
    assert!((170.0..=250.1).contains(&far), "{far} letters along");
    assert_eq!(go(0), 0.);
}

#[gpui_kit::test]
fn a_switch_of_the_layout_keeps_the_line_in_the_middle(cx: &mut TestAppContext) {
    let rows: String = (0..220).map(|line| if line % 20 < 7 { format!("-before {line}\n+after {line}\n") } else { format!(" before {line}\n") }).collect();
    let file = DiffFile { path: "a.txt".into(), patch: Some(format!("@@ -1,220 +1,220 @@\n{rows}")), ..DiffFile::default() };
    let open = open(read_only(), vec![file], 1000., cx);
    open.update(cx, |review, _, cx| review.set_view(Some(View::Unified), cx));
    open.update(cx, |review, _, cx| {
        let found = find(&review.files, "after 122");
        review.set_marks(Marks { needle: "after 122".into(), current: found.first().cloned(), ..Marks::default() }, cx);
    });
    for view in [View::Split, View::Unified] {
        open.update(cx, |review, _, cx| review.set_view(Some(view), cx));
        let away = open.update(cx, |review, _, _| {
            assert_eq!(review.layout, view);
            let at = review.items.iter().position(|item| matches!(item, Item::Lines(..))).unwrap();
            let Item::Lines(block, range) = &review.items[at] else { unreachable!() };
            let row = block.find(Side::New, 123).unwrap().1;
            review.list.bounds_for_item(at).unwrap().top() + review.down_lines(block, range, row) - review.list.viewport_bounds().center().y
        });
        assert!(away.abs() <= draw::LINE * 2., "{away:?} from the middle in {view:?}");
    }
}

#[test]
fn a_find_passes_over_the_tabs_of_a_line() {
    let line = "\tselect  é,\t2; ";
    assert_eq!(occurrences(line, "é,2").iter().map(|range| &line[range.clone()]).collect::<Vec<_>>(), ["é,\t2"]);
    assert_eq!(occurrences("Ab ab", "aB"), [0..2, 3..5]);
}

#[gpui_kit::test]
fn what_folds_is_one_entry_until_it_is_folded(cx: &mut TestAppContext) {
    let open = open_with(false, Options::default(), parse_patch(PATCH), 700., cx);
    let second = Duration::from_secs(1);
    // The files come in, each by itself.
    assert_eq!(open.items(cx), ["7 moving", "4 moving", "end"]);
    cx.executor().advance_clock(second);
    open.settle(cx);
    let whole = open.items(cx);
    assert_eq!(whole.len(), 12);
    open.update(cx, |review, _, cx| review.set_open(&"a.rs".into(), false, cx));
    assert_eq!(open.items(cx)[..3], ["file 0", "6 moving", "file 1"]);
    // It turns back on its way.
    open.update(cx, |review, _, cx| review.set_open(&"a.rs".into(), true, cx));
    assert_eq!(open.items(cx)[..3], ["file 0", "6 moving", "file 1"]);
    cx.executor().advance_clock(second);
    open.settle(cx);
    assert_eq!(open.items(cx), whole);
    open.update(cx, |review, _, cx| review.decide_hunk(&review.files[0].hunks[0].id.clone(), Some(Decision::Accepted), cx));
    assert_eq!(open.items(cx)[..4], ["file 0", "change 0.0", "1 moving", "gap 0.1"]);
    cx.executor().advance_clock(second);
    open.settle(cx);
    assert_eq!(open.items(cx)[..3], ["file 0", "change 0.0", "gap 0.1"]);
}

#[gpui_kit::test]
fn the_way_to_a_file_takes_a_while_and_ends_there(cx: &mut TestAppContext) {
    let long = |name: &str| DiffFile { path: name.to_owned(), patch: Some(format!("@@ -0,0 +1,100 @@\n{}", "+line\n".repeat(100))), ..DiffFile::default() };
    let open = open_with(false, read_only(), vec![long("a.rs"), long("b.rs"), long("c.rs")], 700., cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    open.settle(cx);
    let top = |cx: &mut TestAppContext| open.update(cx, |review, _, _| -review.list.scroll_px_offset_for_scrollbar().y);
    open.update(cx, |review, _, cx| review.select_file(&"b.rs".into(), cx));
    assert!(top(cx) < px(100.), "{:?}", top(cx));
    cx.executor().advance_clock(Duration::from_millis(120));
    open.settle(cx);
    let middle = top(cx);
    assert!(middle > px(100.) && middle < px(2400.), "{middle:?}");
    cx.executor().advance_clock(Duration::from_secs(1));
    open.settle(cx);
    // Each file is a header, a change's header and a hundred lines between 4 px, with a gap's bar under it.
    let item = open.update(cx, |review, _, _| review.list.logical_scroll_top().item_ix);
    assert_eq!(open.items(cx)[item], "file 1");
}

#[gpui_kit::test]
fn the_long_list_is_cut_into_parts_of_eighty_lines(cx: &mut TestAppContext) {
    let rows: String = (1..=200).map(|line| format!("+line {line}\n")).collect();
    let file = DiffFile { path: "long.rs".into(), patch: Some(format!("@@ -0,0 +1,200 @@\n{rows}")), ..DiffFile::default() };
    let open = open(Options { bare: true, ..read_only() }, vec![file], 700., cx);
    assert_eq!(open.items(cx), ["change 0.0", "lines 0..80", "lines 80..160", "lines 160..200", "end"]);
    // The bar knows the whole height before the end was drawn.
    let end = open.update(cx, |review, _, _| review.list.max_offset_for_scrollbar().y + review.list.viewport_bounds().size.height);
    assert_eq!(end, px(36. + 200. * 24. + 3. * 8. + 64.));
}

#[gpui_kit::test]
fn a_find_at_the_start_stands_in_the_middle(cx: &mut TestAppContext) {
    let rows: String = (1..=200).map(|line| format!("+line {line}\n")).collect();
    let file = DiffFile { path: "long.rs".into(), patch: Some(format!("@@ -0,0 +1,200 @@\n{rows}")), ..DiffFile::default() };
    cx.update(gpui_kit::init);
    let mut made = None;
    let window = cx.open_window(size(px(700.), px(600.)), |window, cx| {
        look::install(Choice { reduced_motion: true, ..Choice::default() }, window, cx);
        let review = cx.new(|cx| {
            let mut review = DiffReview::new(Options { bare: true, ..read_only() }, cx);
            review.set_files(vec![file], cx);
            let current = find(review.files(), "line 79").into_iter().next();
            review.set_marks(Marks { needle: "line 79".into(), current, ..Marks::default() }, cx);
            review
        });
        made = Some(review.clone());
        Root::new(review, window, cx)
    });
    let open = Open { window: window.into(), review: made.unwrap(), told: Rc::default() };
    open.settle(cx);
    let (line, view) = open.update(cx, |review, _, _| {
        let lines = review.items.iter().position(|item| matches!(item, Item::Lines(_, range) if range.start == 0)).unwrap();
        (review.list.bounds_for_item(lines).unwrap().top() + px(4.) + draw::LINE * 78.5, review.list.viewport_bounds())
    });
    assert!((line - view.center().y).abs() < px(1.), "{line:?} in {view:?}");
}

#[gpui_kit::test]
fn a_line_taken_by_three_presses_is_copied_with_its_blanks(cx: &mut TestAppContext) {
    let line = "\tselect  é,\t2; \t ";
    let file = DiffFile { path: "query.sql".into(), patch: Some(format!("@@ -0,0 +1,2 @@\n+{line}\n+next\n")), ..DiffFile::default() };
    let open = open(read_only(), vec![file], 700., cx);
    let at = open.update(cx, |review, _, _| {
        let lines = review.items.iter().position(|item| matches!(item, Item::Lines(..) | Item::Hunk(..))).unwrap();
        let bounds = review.list.bounds_for_item(lines).unwrap();
        point(bounds.left() + px(200.), bounds.top() + px(4.) + draw::LINE / 2.)
    });
    let (button, modifiers) = (MouseButton::Left, Default::default());
    for input in [
        PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers }),
        PlatformInput::MouseDown(MouseDownEvent { button, position: at, modifiers, click_count: 3, first_mouse: false }),
        PlatformInput::MouseUp(MouseUpEvent { button, position: at, modifiers, click_count: 3 }),
    ] {
        cx.update_window(open.window, |_, window, cx| window.dispatch_event(input, cx)).unwrap();
        open.settle(cx);
    }
    open.press("secondary-c", cx);
    let copied = cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some(line));
}
