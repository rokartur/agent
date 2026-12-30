//! What the thread does in a window: where it stands while words come, what finding shows, and what a click does.
//! `thread-view.test.tsx` asks the same of the web, as far as that can be asked without a browser.

use ade_core::event::Record;
use ade_host::thread::Transcript as Stored;
use gpui_kit::{AnyView, Entity, TestAppContext, VisualTestContext, point, px};
use serde_json::Value;

use super::super::conversation;
use super::super::rows::tests::{end, event, start, text, user};
use super::*;
use crate::ui::desktop::stage::{Stage, stage};

struct Thread {
    transcript: Entity<Transcript>,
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
    let thread = Thread { transcript, next: std::cell::Cell::new(events.len() as u64), _stage: stage };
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

    /// How far under the top of the view the row with this prompt starts; None when it is not drawn.
    fn top_of(&self, prompt: &str, cx: &mut VisualTestContext) -> Option<f32> {
        self.transcript.read_with(cx, |this, _| {
            let ix = this.shown.rows.iter().position(|row| row.prompt() == Some(prompt)).expect("no such prompt");
            Some(f32::from(this.list.bounds_for_item(ix)?.top() - this.list.viewport_bounds().top()))
        })
    }
}

/// `count` turns, each a prompt and an answer of a few lines.
fn turns(count: usize) -> Vec<Value> {
    let answer = |at: usize| format!("Answer {at}.\n\nIt has a second paragraph.\n\n- a pear\n- a plum\n- a quince");
    (0..count).flat_map(|at| [user(&format!("Prompt {at}")), start(), text(&answer(at)), end("end_turn")]).collect()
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
