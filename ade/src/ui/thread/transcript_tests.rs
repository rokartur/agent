//! What the thread does in a window: where it stands while words come, what finding shows, and what a click does.
//! `thread-view.test.tsx` asks the same of the web, as far as that can be asked without a browser.

use std::cell::RefCell;

use ade_core::event::Record;
use ade_host::thread::Transcript as Stored;
use gpui_kit::{AnyView, Entity, TestAppContext, VisualTestContext, point, px};
use serde_json::{Value, json};

use super::super::conversation;
use super::super::rows::tests::{call, end, event, start, text, update, user};
use super::*;
use crate::ui::desktop::stage::{Stage, said, says, stage, wait};

struct Thread {
    transcript: Entity<Transcript>,
    acts: Rc<RefCell<Vec<Act>>>,
    next: std::cell::Cell<u64>,
    _stage: Stage,
}

fn records(from: u64, events: &[Value]) -> Vec<Record> {
    events.iter().zip(from..).map(|(value, seq)| Record { seq, at: 1_000 * seq, event: event(value.clone()) }).collect()
}

/// A window that shows a thread of `events` alone.
fn open<'a>(events: &[Value], cx: &'a mut TestAppContext) -> (Thread, &'a mut VisualTestContext) {
    let stored = Stored {
        previous_session: None,
        records: records(0, events),
        seen: None,
        draft: String::new(),
        draft_attachments: Vec::new(),
        draft_fresh: false,
        worktree_setup: Vec::new(),
        setup_status: None,
        served: false,
        working: false,
        enter_sends: true,
        hidden_skills: Vec::new(),
        tool_calls: ToolCalls::default(),
        command: Vec::new(),
    };
    let mut made = None;
    let (stage, cx) = stage(
        cx,
        Vec::new(),
        |_, _| {},
        |window, cx| {
            let conversation = conversation::stored("s", &stored, cx);
            let transcript = cx.new(|cx| Transcript::new(conversation, window, cx));
            made = Some(transcript.clone());
            Some(AnyView::from(transcript))
        },
    );
    let transcript = made.unwrap();
    let acts = Rc::<RefCell<Vec<Act>>>::default();
    let heard = acts.clone();
    cx.update(|_, cx| cx.subscribe(&transcript, move |_, act: &Act, _| heard.borrow_mut().push(act.clone())).detach());
    let thread = Thread { transcript, acts, next: std::cell::Cell::new(events.len() as u64), _stage: stage };
    settled(cx);
    (thread, cx)
}

/// A few frames: what a layout found is drawn in the next one.
fn settled(cx: &mut VisualTestContext) {
    for _ in 0..4 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

impl Thread {
    fn come(&self, events: &[Value], cx: &mut VisualTestContext) {
        let from = self.next.get();
        self.next.set(from + events.len() as u64);
        let live = self.transcript.read_with(cx, |this, cx| this.conversation.read(cx).live.clone());
        live.update(cx, |live, cx| live.grow(records(from, events), cx));
        settled(cx);
    }

    /// How far the end of the last row is under the bottom of the view.
    fn below(&self, cx: &mut VisualTestContext) -> f32 {
        self.transcript.read_with(cx, |this, _| {
            let last = this.list.bounds_for_item(this.shown.rows.len()).map_or(px(9999.), |end| end.top());
            f32::from(last + list_end() - this.list.viewport_bounds().bottom())
        })
    }

    /// How far under the top of the view the row with this prompt starts; None when it is not drawn.
    fn top_of(&self, prompt: &str, cx: &mut VisualTestContext) -> Option<f32> {
        self.transcript.read_with(cx, |this, _| {
            let ix = this.shown.rows.iter().position(|row| row.prompt() == Some(prompt)).expect("no such prompt");
            Some(f32::from(this.list.bounds_for_item(ix)?.top() - this.list.viewport_bounds().top()))
        })
    }

    fn first(&self, cx: &mut VisualTestContext) -> (usize, f32) {
        self.transcript.read_with(cx, |this, _| (this.list.logical_scroll_top().item_ix, f32::from(this.list.logical_scroll_top().offset_in_item)))
    }
}

/// `count` turns, each a prompt and an answer of a few lines.
fn turns(count: usize) -> Vec<Value> {
    let answer = |at: usize| format!("Answer {at}.\n\nIt has a second paragraph.\n\n- a pear\n- a plum\n- a quince");
    (0..count).flat_map(|at| [user(&format!("Prompt {at}")), start(), text(&answer(at)), end("end_turn")]).collect()
}

#[gpui_kit::test]
fn a_long_thread_opens_at_its_end_and_follows_the_words_that_come(cx: &mut TestAppContext) {
    let mut events = turns(40);
    events.extend([user("The last"), start(), text("So far")]);
    let (thread, cx) = open(&events, cx);
    assert!(thread.below(cx).abs() < 1., "it stands {} px from its end", thread.below(cx));
    for at in 0..12 {
        thread.come(&[text(&format!("\n\nParagraph {at} of a long answer."))], cx);
    }
    assert!(thread.below(cx).abs() < 1., "it stands {} px from its end", thread.below(cx));
    assert!(says("Paragraph 11", cx));
}

#[gpui_kit::test]
fn a_view_that_was_scrolled_up_stays_where_it_is(cx: &mut TestAppContext) {
    let mut events = turns(40);
    events.extend([user("The last"), start(), text("So far")]);
    let (thread, cx) = open(&events, cx);
    thread.transcript.update(cx, |this, cx| this.scroll_page(false, cx));
    settled(cx);
    let before = thread.first(cx);
    thread.come(&[text("\n\nMore."), text("\n\nAnd more.")], cx);
    assert_eq!(thread.first(cx), before);
    assert!(says("Scroll to bottom", cx));
    thread.transcript.update(cx, |this, cx| this.go_to_end(cx));
    settled(cx);
    assert!(thread.below(cx).abs() < 1.);
    assert!(!says("Scroll to bottom", cx));
}

#[gpui_kit::test]
fn a_sent_prompt_stands_at_the_top_until_its_turn_works(cx: &mut TestAppContext) {
    let (thread, cx) = open(&turns(20), cx);
    thread.come(&[user("What now?"), start()], cx);
    let top = thread.top_of("What now?", cx).expect("the prompt is not drawn");
    assert!((top - f32::from(list_start())).abs() < 1., "the prompt stands at {top}");
    thread.come(&[text("Let me look.")], cx);
    let still = thread.top_of("What now?", cx).expect("the prompt is not drawn");
    assert!((still - top).abs() < 1., "the prompt moved to {still}");
    // The first tool gives the view back to the end.
    thread.come(&[call("ls", json!({"status": "in_progress"}))], cx);
    assert!(thread.below(cx).abs() < 1., "it stands {} px from its end", thread.below(cx));
}

/// The list tells of a wheel while it is borrowed: whoever asks it anything in that moment takes the app down.
#[gpui_kit::test]
fn a_wheel_takes_the_view_from_a_held_prompt(cx: &mut TestAppContext) {
    let (thread, cx) = open(&turns(20), cx);
    thread.come(&[user("What now?"), start()], cx);
    let top = thread.top_of("What now?", cx).expect("the prompt is not drawn");
    let middle = thread.transcript.read_with(cx, |this, _| this.list.viewport_bounds().center());
    cx.simulate_event(ScrollEvent { position: middle, delta: ScrollDelta::Pixels(point(px(0.), px(120.))), ..ScrollEvent::default() });
    settled(cx);
    let moved = thread.top_of("What now?", cx).expect("the prompt is not drawn");
    assert!((moved - top - 120.).abs() < 1., "the prompt went from {top} to {moved}");
    thread.come(&[text("Let me look.")], cx);
    let still = thread.top_of("What now?", cx).expect("the prompt is not drawn");
    assert!((still - moved).abs() < 1., "the prompt moved to {still}");
}

/// The list has no height of rows it never drew: alone it would stop at the first one it has.
#[gpui_kit::test]
fn one_long_turn_of_the_wheel_reaches_the_first_row_and_the_last(cx: &mut TestAppContext) {
    let (thread, cx) = open(&turns(80), cx);
    let middle = thread.transcript.read_with(cx, |this, _| this.list.viewport_bounds().center());
    let turn = |by: f32, cx: &mut VisualTestContext| {
        cx.simulate_event(ScrollEvent { position: middle, delta: ScrollDelta::Pixels(point(px(0.), px(by))), ..ScrollEvent::default() });
        for _ in 0..120 {
            settled(cx);
        }
    };
    turn(40_000., cx);
    assert_eq!(thread.first(cx), (0, 0.));
    turn(-40_000., cx);
    assert!(thread.below(cx).abs() < 1., "it stands {} px from its end", thread.below(cx));
}

#[gpui_kit::test]
fn finding_steps_through_the_matches_and_shows_them(cx: &mut TestAppContext) {
    let (thread, cx) = open(&turns(30), cx);
    thread.transcript.update_in(cx, |this, window, cx| this.find(window, cx));
    cx.run_until_parked();
    cx.simulate_input("answer 1.");
    settled(cx);
    assert!(says("1 of 1", cx), "{:?}", said(cx));
    let (top, _) = thread.first(cx);
    assert!(top < 12, "the view starts at row {top}");
    cx.simulate_keystrokes("escape");
    settled(cx);
    assert!(!says("1 of 1", cx));
    let focused = thread.transcript.update_in(cx, |this, window, _| this.focus.is_focused(window));
    assert!(focused, "the thread has no focus after finding");
}

#[gpui_kit::test]
fn finding_goes_around_at_both_ends(cx: &mut TestAppContext) {
    let (thread, cx) = open(&turns(3), cx);
    thread.transcript.update_in(cx, |this, window, cx| this.find(window, cx));
    cx.simulate_input("quince");
    settled(cx);
    assert!(says("1 of 3", cx), "{:?}", said(cx));
    cx.simulate_keystrokes("shift-enter");
    settled(cx);
    assert!(says("3 of 3", cx));
    cx.simulate_keystrokes("enter");
    settled(cx);
    assert!(says("1 of 3", cx));
}

#[gpui_kit::test]
fn a_row_that_opens_keeps_its_place(cx: &mut TestAppContext) {
    let mut events = turns(10);
    events.extend([user("List it"), start()]);
    events.extend([call("ls", json!({"title": "List files"})), update("ls", json!({"status": "completed", "output": "one\ntwo\nthree"}))]);
    let (thread, cx) = open(&events, cx);
    let row = thread.transcript.read_with(cx, |this, _| this.shown.rows.iter().position(|row| matches!(row.body, Body::Tools { .. })).expect("no row of tools"));
    let place = |cx: &mut VisualTestContext| thread.transcript.read_with(cx, |this, _| this.list.bounds_for_item(row).unwrap());
    let before = place(cx);
    let id = thread.transcript.read_with(cx, |this, _| this.shown.rows[row].id);
    thread.transcript.update(cx, |this, cx| this.toggle(id, None, cx));
    settled(cx);
    let after = place(cx);
    assert!((after.top() - before.top()).abs() < px(1.), "it moved from {:?} to {:?}", before.top(), after.top());
    assert!(after.size.height > before.size.height);
}

#[gpui_kit::test]
fn text_selected_in_an_answer_can_be_cited(cx: &mut TestAppContext) {
    let (thread, cx) = open(&[user("Which fruit?"), start(), text("A pear, and nothing but a pear."), end("end_turn")], cx);
    thread.transcript.update(cx, |this, cx| {
        this.can = Can { cite: true, ..Can::default() };
        cx.notify();
    });
    settled(cx);
    let row = thread.transcript.read_with(cx, |this, _| {
        let ix = this.shown.rows.iter().position(|row| row.is_text()).unwrap();
        this.list.bounds_for_item(ix).unwrap()
    });
    let center = row.center().x;
    // A drag along the first line, from before its first letter and in one leap past its last; the column is as wide as the lane and stands in the middle.
    let left = center - (LANE.min(row.size.width) / 2.) + px(2.);
    let y = row.top() + px(12.);
    cx.simulate_mouse_down(point(left, y), MouseButton::Left, Default::default());
    // The button comes up beside the thread, as a quick drag to the end of a line does.
    let beside = point(row.right() + px(20.), y);
    cx.simulate_mouse_move(beside, MouseButton::Left, Default::default());
    cx.simulate_mouse_up(beside, MouseButton::Left, Default::default());
    settled(cx);
    assert!(says("Selection actions", cx), "{:?}", said(cx));
    assert!(thread.transcript.update(cx, |this, cx| this.cite_selection(cx)));
    cx.run_until_parked();
    let acts = thread.acts.take();
    let [Act::Cite(citation, at)] = acts.as_slice() else { panic!("{acts:?}") };
    assert!(at.top() <= y && y <= at.bottom(), "the panel stands beside the line, at {at:?}");
    assert!(citation.text.contains("nothing but a pear"), "{:?}", citation.text);
}

#[gpui_kit::test]
fn the_clock_of_a_turn_goes_only_while_it_runs_in_view(cx: &mut TestAppContext) {
    let (thread, cx) = open(&[user("Go"), start(), text("Going")], cx);
    let ticks = |cx: &mut VisualTestContext| thread.transcript.read_with(cx, |this, _| this.tick.is_some());
    assert!(!ticks(cx), "a stored thread runs nothing");
    thread.come(&[user("Again"), start(), text("Still")], cx);
    assert!(ticks(cx));
    thread.transcript.update(cx, |this, cx| this.show(false, cx));
    assert!(!ticks(cx));
    thread.transcript.update(cx, |this, cx| this.show(true, cx));
    wait(cx, 2_000);
    thread.come(&[end("end_turn")], cx);
    assert!(!ticks(cx));
}
