//! `--bench-start`, `--bench-streams` and `--bench-terminal`: what the budgets of ADR 0011 are measured with. A bench runs
//! on a home of its own and prints JSON lines, its marks and then its report, which `web/bench/run.ts` reads.
//! `ADE_BENCH_SLOW_FRAME_MS=<ms>` makes each frame that much slower, to see a budget fail.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ade_host::ipc;
use gpui_kit::prelude::*;
use gpui_kit::{App, AsyncWindowContext, Entity, Window, canvas, div, px};
use serde_json::{Value, json};

use crate::ui::tabs::TabContent as _;
use crate::ui::terminal::{self, Terminal};
use crate::ui::thread::{self, Transcript};
use crate::{host, ui};

#[derive(Clone, Copy, PartialEq)]
pub enum Bench {
    /// The milliseconds to the first frame on screen.
    Start,
    /// 8 fake agents stream at once, then nothing happens.
    Streams,
    /// A terminal that prints 10 MB/s, the time from a key to its painted echo, then 16 full terminals.
    Terminal,
}

pub fn asked(args: &[String]) -> Option<Bench> {
    let is = |name: &str| args.iter().any(|arg| arg == name);
    [("--bench-start", Bench::Start), ("--bench-streams", Bench::Streams), ("--bench-terminal", Bench::Terminal)].into_iter().find(|(name, _)| is(name)).map(|(_, bench)| bench)
}

const SESSIONS: usize = 8;
const COLS: u16 = 120;
const ROWS: u16 = 40;

/// 10 MB/s of colored compiler lines for 5 s; the title says how many bytes it was.
const FLOOD: &str = r#"
import sys, time
line = "\x1b[1;32m   Compiling\x1b[0m crate-%05d v0.1.0 (/work/crates/crate) \x1b[33mwarning\x1b[0m: unused variable\r\n"
chunk = "".join(line % n for n in range(100)).encode()
start = time.time()
sent = 0
while time.time() - start < 5:
    while sent < (time.time() - start) * 10_000_000 and time.time() - start < 5:
        sys.stdout.buffer.write(chunk)
        sent += len(chunk)
    sys.stdout.flush()
    time.sleep(0.005)
sys.stdout.write("\x1b]0;%d\x07" % sent)
sys.stdout.flush()
"#;

const ECHO: &str = r#"
import os, tty
tty.setraw(0)
os.write(1, b"ready")
while True:
    c = os.read(0, 1)
    if not c:
        break
    os.write(1, c)
"#;

/// 6,000 compiler lines.
const LINES: &str = r#"
for n in range(6000):
    if n % 7 == 0:
        print("\x1b[1;33mwarning\x1b[0m: unused variable: `x%d`\r\n  \x1b[1;34m-->\x1b[0m src/module_%d.rs:%d:5\r" % (n, n, n % 300))
    else:
        print("\x1b[1;32m   Compiling\x1b[0m crate-%d v0.1.%d (/work/crates/crate-%d)\r" % (n, n % 50, n))
"#;

pub struct Board {
    threads: Vec<Entity<Transcript>>,
    terminal: Option<Entity<Terminal>>,
    /// When the last frame was drawn.
    drawn: Rc<Cell<Instant>>,
}

impl Render for Board {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Board>) -> impl IntoElement {
        let drawn = self.drawn.clone();
        let pane = |thread: &Entity<Transcript>| div().w(gpui_kit::relative(0.25)).h(gpui_kit::relative(0.5)).min_h_0().p(px(4.)).overflow_hidden().child(thread.clone());
        ui::root(cx)
            .relative()
            .child(div().size_full().flex().flex_wrap().children(self.threads.iter().map(pane)))
            .children(self.terminal.clone().map(|terminal| div().absolute().top_0().left_0().w(px(1000.)).h(px(640.)).child(terminal)))
            // The last to be painted.
            .child(canvas(|_, _, _| (), move |_, _, _, _| drawn.set(Instant::now())).absolute().size(px(0.)))
    }
}

/// The intervals between the frames of the window until it is dropped.
struct Frames {
    times: Rc<RefCell<Vec<Instant>>>,
    runs: Rc<Cell<bool>>,
}

impl Frames {
    fn new(window: &mut Window) -> Frames {
        let frames = Frames { times: Rc::default(), runs: Rc::new(Cell::new(true)) };
        fn tick(times: Rc<RefCell<Vec<Instant>>>, runs: Rc<Cell<bool>>, window: &mut Window) {
            window.on_next_frame(move |window, _| {
                times.borrow_mut().push(Instant::now());
                if runs.get() {
                    tick(times, runs, window);
                }
            });
        }
        tick(frames.times.clone(), frames.runs.clone(), window);
        frames
    }

    fn stop(self) -> Vec<f64> {
        self.runs.set(false);
        self.times.borrow().windows(2).map(|pair| (pair[1] - pair[0]).as_secs_f64() * 1000.).collect()
    }
}

fn percentile(mut values: Vec<f64>, percent: usize) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get((values.len() * percent / 100).min(values.len().saturating_sub(1))).copied().unwrap_or_default()
}

/// A boundary, where the runner samples CPU time and memory.
fn mark(name: &str) {
    let at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    println!("{}", json!({ "mark": name, "at": at }));
}

/// `--bench-start`: prints the milliseconds to the first frame on screen and quits.
pub fn first_frame(started: Instant, cx: &mut App) {
    cx.spawn(async move |cx| {
        // macOS has the window by now; elsewhere it comes a little later.
        let window = loop {
            if let Some(window) = cx.update(|cx| host::window("main", cx)) {
                break window;
            }
            if started.elapsed() > Duration::from_secs(60) {
                eprintln!("ade: the main window never opened");
                std::process::exit(1);
            }
            cx.background_executor().timer(Duration::from_millis(1)).await;
        };
        let _ = window.update(cx, |_, window, _| {
            // Runs as the second frame begins, so the first was presented.
            window.on_next_frame(move |_, cx| {
                println!("{}", json!({ "first_paint_ms": started.elapsed().as_millis() as u64 }));
                host::end(cx);
            });
        });
    })
    .detach();
}

/// Runs the bench in `window` and ends the app.
pub fn board(bench: Bench, window: &mut Window, cx: &mut Context<Board>) -> Board {
    if let Some(slow) = std::env::var("ADE_BENCH_SLOW_FRAME_MS").ok().and_then(|ms| ms.parse().ok()).filter(|ms| *ms > 0) {
        burn(Duration::from_millis(slow), window);
    }
    cx.spawn_in(window, async move |this, cx| {
        let Some(board) = this.upgrade() else { return };
        let done = if bench == Bench::Streams { streams(&board, cx).await } else { terminals(&board, cx).await };
        println!("{}", json!({ "report": done.unwrap_or_else(|error| json!({ "error": error })) }));
        let _ = cx.update(|_, cx| host::end(cx));
    })
    .detach();
    Board { threads: Vec::new(), terminal: None, drawn: Rc::new(Cell::new(Instant::now())) }
}

fn burn(time: Duration, window: &mut Window) {
    window.on_next_frame(move |window, _| {
        let end = Instant::now() + time;
        while Instant::now() < end {
            std::hint::spin_loop();
        }
        burn(time, window);
    });
}

async fn sleep(ms: u64, cx: &AsyncWindowContext) {
    cx.background_executor().timer(Duration::from_millis(ms)).await;
}

const GONE: &str = "the bench's window closed";

async fn streams(board: &Entity<Board>, cx: &mut AsyncWindowContext) -> Result<Value, String> {
    let agent = vec![std::env::current_exe().map_err(|error| error.to_string())?.to_string_lossy().into_owned(), "--fake-agent".to_string()];
    mark("ready");
    sleep(2_000, cx).await;
    let mut ids = Vec::new();
    for _ in 0..SESSIONS {
        let agent = agent.clone();
        let started = cx.update(|_, cx| host::blocking(move |app| ipc::start_session(app.state(), agent, ".".into()), cx)).map_err(|_| GONE)?;
        ids.push(started.await?);
    }
    let (frames, turns) = cx
        .update(|window, cx| {
            board.update(cx, |board, cx| {
                board.threads = ids
                    .iter()
                    .map(|id| {
                        let conversation = thread::conversation(id, cx);
                        cx.new(|cx| Transcript::new(conversation, window, cx))
                    })
                    .collect();
                cx.notify();
            });
            mark("stream_start");
            let turns: Vec<_> = ids.iter().cloned().map(|id| host::call(move |app| ipc::send_prompt(app, id, "stream".into(), Vec::new()), cx)).collect();
            (Frames::new(window), turns)
        })
        .map_err(|_| GONE)?;
    for turn in turns {
        turn.await?;
    }
    // A turn's answer can overtake its last events.
    sleep(150, cx).await;
    let intervals = frames.stop();
    mark("stream_end");
    sleep(12_000, cx).await;
    mark("idle_start");
    sleep(10_000, cx).await;
    mark("idle_end");
    Ok(json!({ "frames": intervals.len(), "frame_p50_ms": percentile(intervals.clone(), 50), "frame_p95_ms": percentile(intervals, 95) }))
}

/// A terminal that runs `script`, shown when `shown`.
fn open(board: &Entity<Board>, name: &str, script: &str, shown: bool, cx: &mut AsyncWindowContext) -> Result<Entity<Terminal>, String> {
    let (id, command) = (format!("bench-{name}"), ["python3", "-u", "-c", script].map(String::from).to_vec());
    let opened = cx.update(|window, cx| {
        terminal::prepare_own(id.clone(), command, cx);
        let terminal = cx.new(|cx| Terminal::new(id, None, window, cx));
        if shown {
            terminal.update(cx, |terminal, cx| terminal.show(true, window, cx));
            board.update(cx, |board, cx| {
                board.terminal = Some(terminal.clone());
                cx.notify();
            });
        } else {
            // What is not drawn has no size of its own, and starts with one.
            let program = terminal.read(cx).program().clone();
            program.update(cx, |program, cx| program.resize(COLS, ROWS, (8, 16), cx));
        }
        terminal
    });
    opened.map_err(|_| GONE.into())
}

async fn ended(terminal: &Entity<Terminal>, cx: &AsyncWindowContext) -> Result<(), String> {
    let asked = Instant::now();
    while terminal.read_with(cx, |terminal, cx| terminal.exited(cx)).is_none() {
        if asked.elapsed() > Duration::from_secs(30) {
            return Err("a program of the bench did not end within 30 seconds".into());
        }
        sleep(2, cx).await;
    }
    Ok(())
}

async fn terminals(board: &Entity<Board>, cx: &mut AsyncWindowContext) -> Result<Value, String> {
    sleep(2_000, cx).await;
    let frames = cx.update(|window, _| Frames::new(window)).map_err(|_| GONE)?;
    let started = Instant::now();
    let flood = open(board, "flood", FLOOD, true, cx)?;
    ended(&flood, cx).await?;
    let took = started.elapsed().as_secs_f64();
    let intervals = frames.stop();
    let sent: f64 = flood.read_with(cx, |terminal, cx| terminal.program().read(cx).title.parse()).map_err(|_| "the flood did not say how much it was")?;

    let echo = open(board, "echo", ECHO, true, cx)?;
    let program = echo.read_with(cx, |terminal, _| terminal.program().clone());
    let heard = Rc::new(Cell::new(false));
    let _heard = cx
        .update(|_, cx| {
            cx.observe(&program, {
                let (heard, board) = (heard.clone(), board.clone());
                move |_, cx| {
                    heard.set(true);
                    // The terminal is drawn again by itself, and the board around it is not: it notes the frame.
                    board.update(cx, |_, cx| cx.notify());
                }
            })
        })
        .map_err(|_| GONE)?;
    let drawn = board.read_with(cx, |board, _| board.drawn.clone());
    // The program says "ready" and has the keyboard raw.
    sleep(1_500, cx).await;
    let mut times = Vec::new();
    for at in 0..200u64 {
        heard.set(false);
        let typed = Instant::now();
        cx.update(|_, cx| program.update(cx, |program, cx| program.write(if at % 2 == 0 { "a" } else { "b" }, cx))).map_err(|_| GONE)?;
        while !(heard.get() && drawn.get() > typed) {
            if typed.elapsed() > Duration::from_secs(5) {
                return Err("the terminal did not draw the echo within 5 seconds".into());
            }
            if !heard.get() {
                // A frame before the echo is not it.
                drawn.set(typed);
            }
            cx.background_executor().timer(Duration::from_micros(200)).await;
        }
        times.push((drawn.get() - typed).as_secs_f64() * 1000.);
        sleep(30 + at * 7 % 17, cx).await;
    }

    let mut full = Vec::new();
    for at in 0..16 {
        full.push(open(board, &format!("full-{at}"), LINES, at == 0, cx)?);
    }
    for terminal in &full {
        ended(terminal, cx).await?;
    }
    sleep(3_000, cx).await;
    mark("terminals_full");
    // The runner takes its sample now.
    sleep(1_000, cx).await;
    Ok(json!({ "flood_frame_p95_ms": percentile(intervals, 95), "flood_mb_per_s": sent / 1e6 / took, "echo_p95_ms": percentile(times, 95) }))
}
