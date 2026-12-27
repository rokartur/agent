//! `--bench-streams`: one prompt in each of 8 fake agent sessions at once, then a time in which nothing happens. The
//! marks and the report go to stdout, where `web/bench/run.ts` reads them (`streams.tsx`).

use std::cell::RefCell;
use std::fmt::Display;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ade_core::event::Event;
use ade_host::ipc;
use gpui_kit::prelude::*;
use gpui_kit::{AnyView, AsyncWindowContext, Context, Entity, FontWeight, Render, Role, SharedString, Subscription, Task, WeakEntity, Window, div, px};
use serde_json::{Value, json};

use crate::host;
use crate::live;
use crate::look::text;
use crate::ui::thread::conversation::{self, Conversation};
use crate::ui::{root, thread};

const SESSIONS: usize = 8;
const FLAG: &str = "--bench-streams";

pub fn asked() -> bool {
    std::env::args().any(|arg| arg == FLAG)
}

pub struct Streams {
    sessions: Vec<(Entity<Conversation>, AnyView)>,
    status: SharedString,
    messages: usize,
    last: Instant,
    _heard: Subscription,
}

impl Streams {
    pub fn new(window: &mut Window, cx: &mut Context<Streams>) -> Streams {
        let heard = live::on_every(cx, |streams, _, _| (streams.messages, streams.last) = (streams.messages + 1, Instant::now()));
        cx.spawn_in(window, async move |this, cx| {
            // A bench that fails reports why instead of waiting for its timeout.
            let report = run(&this, cx).await.unwrap_or_else(|error| json!({ "error": error }));
            println!("{}", json!({ "report": report }));
            let _ = cx.update(|_, cx| cx.quit());
        })
        .detach();
        Streams { sessions: Vec::new(), status: "streaming".into(), messages: 0, last: Instant::now(), _heard: heard }
    }
}

/// A boundary between the bench's phases, where the runner samples the processes' CPU time and memory.
fn mark(name: &str) {
    let at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    println!("{}", json!({ "mark": name, "at": at }));
}

/// Notes when each frame begins until the list is taken.
fn follow(frames: Rc<RefCell<Option<Vec<Instant>>>>, window: &Window) {
    window.on_next_frame(move |window, _| {
        let runs = frames.borrow_mut().as_mut().map(|frames| frames.push(Instant::now())).is_some();
        if runs {
            follow(frames, window);
        }
    });
}

fn percentile(sorted: &[f64], of: usize) -> f64 {
    sorted.get((sorted.len() * of / 100).min(sorted.len().saturating_sub(1))).copied().unwrap_or_default()
}

fn gone(error: impl Display) -> String {
    error.to_string()
}

fn rest(ms: u64, cx: &AsyncWindowContext) -> Task<()> {
    cx.background_executor().timer(Duration::from_millis(ms))
}

async fn run(this: &WeakEntity<Streams>, cx: &mut AsyncWindowContext) -> Result<Value, String> {
    mark("ready");
    rest(2_000, cx).await;
    let exe = std::env::current_exe().map_err(gone)?;
    let agent = vec![exe.to_string_lossy().into_owned(), "--fake-agent".to_string()];
    let mut ids = Vec::new();
    for _ in 0..SESSIONS {
        let agent = agent.clone();
        ids.push(cx.update(|_, cx| host::blocking(move |app| ipc::start_session(app.state(), agent, ".".into()), cx)).map_err(gone)?.await?);
    }
    let shown = ids.clone();
    this.update_in(cx, |streams, window, cx| {
        streams.sessions = shown
            .iter()
            .map(|id| {
                let conversation = conversation::conversation(id, cx);
                cx.observe(&conversation, |_, _, cx| cx.notify()).detach();
                (conversation.clone(), thread::streaming(conversation, window, cx))
            })
            .collect();
        cx.notify();
    })
    .map_err(gone)?;

    let frames = Rc::new(RefCell::new(Some(Vec::new())));
    let started = Instant::now();
    mark("stream_start");
    let sent = cx.update(|window, cx| {
        follow(frames.clone(), window);
        let send = |id: &String| {
            let id = id.clone();
            host::call(move |app| ipc::send_prompt(app, id, "stream".into(), Vec::new()), cx)
        };
        ids.iter().map(send).collect::<Vec<_>>()
    });
    let mut reasons = Vec::new();
    for turn in sent.map_err(gone)? {
        reasons.push(turn.await?);
    }
    // A turn's answer can overtake its last events, which wait up to a frame to go together.
    while this.read_with(cx, |streams, _| streams.last.elapsed() < Duration::from_millis(100)).map_err(gone)? {
        rest(20, cx).await;
    }
    let ms = started.elapsed().as_millis() as u64;
    let frames = frames.borrow_mut().take().unwrap_or_default();
    mark("stream_end");
    let messages = this
        .update(cx, |streams, cx| {
            streams.status = format!("done in {ms} ms").into();
            cx.notify();
            streams.messages
        })
        .map_err(gone)?;

    rest(12_000, cx).await;
    mark("idle_start");
    rest(10_000, cx).await;
    mark("idle_end");
    for id in ids {
        cx.update(|_, cx| host::call(move |app| async move { ipc::close_session(app.caller("main"), app.state(), app.state(), id, None, None).await }, cx)).map_err(gone)?.await?;
    }
    let mut intervals: Vec<f64> = frames.windows(2).map(|pair| (pair[1] - pair[0]).as_secs_f64() * 1000.).collect();
    intervals.sort_by(f64::total_cmp);
    Ok(json!({
        "stopReasons": reasons,
        "messages": messages,
        "ms": ms,
        "frame_p50_ms": percentile(&intervals, 50),
        "frame_p95_ms": percentile(&intervals, 95),
        "frames": intervals.len(),
    }))
}

impl Render for Streams {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Streams>) -> impl IntoElement {
        let sessions = self.sessions.iter().enumerate().map(|(at, (conversation, transcript))| {
            let chunks = conversation.read(cx).live.read(cx).records().iter().filter(|record| matches!(record.event, Event::AgentText { .. })).count();
            let title = SharedString::from(format!("session {at}: {chunks} chunks"));
            div()
                .id(("session", at))
                .role(Role::Region)
                .aria_label(format!("session {at}"))
                .flex()
                .flex_col()
                .min_h_0()
                .overflow_hidden()
                .child(div().id("chunks").role(Role::Heading).aria_level(2).aria_label(title.clone()).font_weight(FontWeight::MEDIUM).child(title))
                .child(div().flex_1().min_h_0().child(transcript.clone()))
        });
        let status = div().id("status").role(Role::Status).aria_label(self.status.clone()).child(self.status.clone());
        text(root(cx), 400, 12., 16.).flex().flex_col().gap(px(8.)).p(px(8.)).child(status).child(div().grid().grid_cols(4).grid_rows(2).gap(px(8.)).flex_1().min_h_0().children(sessions))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_percentile_is_one_of_the_samples_and_nothing_gives_zero() {
        let samples: Vec<f64> = (1..=20).map(f64::from).collect();
        assert_eq!((percentile(&samples, 50), percentile(&samples, 95), percentile(&samples, 100)), (11., 20., 20.));
        assert_eq!(percentile(&[], 95), 0.);
    }
}
