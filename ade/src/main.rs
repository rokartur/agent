use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme as _, h_resizable, resizable_panel};
use gpui_kit::*;

const BENCH_FRAMES: usize = 500;
// About three screens of thread text, so the frame bench lays out more than empty panes.
const BENCH_ROWS: usize = 200;

#[derive(Clone, Copy)]
enum Bench {
    Start,
    Frames,
}

struct Layout {
    bench: Option<Bench>,
    rows: usize,
}

impl Render for Layout {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Scheduled from the first render, so it runs on the tick after the first frame is presented.
        if let Some(bench) = self.bench.take() {
            window.on_next_frame(move |window, cx| run_bench(bench, window, cx));
        }

        let theme = cx.theme();
        let thread = pane("Thread", theme.background, theme.muted_foreground).children((0..self.rows).map(|i| Label::new(format!("{i}: Compiling crate {i} of {BENCH_ROWS} (release)"))));
        h_resizable("panes")
            .child(resizable_panel().size(px(240.)).child(pane("Sessions", theme.sidebar, theme.muted_foreground)))
            .child(resizable_panel().child(thread))
            .child(resizable_panel().size(px(360.)).child(pane("Diff", theme.background, theme.muted_foreground)))
    }
}

fn pane(title: &'static str, background: Hsla, title_color: Hsla) -> Div {
    div().size_full().p_3().bg(background).child(Label::new(title).text_color(title_color))
}

fn main() {
    let bench = match std::env::args().nth(1).as_deref() {
        None => None,
        Some("--bench-start") => Some(Bench::Start),
        Some("--bench-frames") => Some(Bench::Frames),
        Some(arg) => {
            eprintln!("unknown argument {arg}; expected --bench-start or --bench-frames");
            std::process::exit(2);
        }
    };
    let rows = if matches!(bench, Some(Bench::Frames)) { BENCH_ROWS } else { 0 };

    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let options = WindowOptions { titlebar: Some(TitlebarOptions { title: Some("ADE".into()), ..Default::default() }), ..Default::default() };
        gpui_kit::open_window(options, cx, move |_, cx| cx.new(|_| Layout { bench, rows })).detach_and_log_err(cx);
    });
}

fn run_bench(bench: Bench, window: &mut Window, cx: &mut App) {
    match bench {
        Bench::Start => println!("{:.1}", ms_since_process_start()),
        Bench::Frames => {
            let mut frames = Vec::with_capacity(BENCH_FRAMES);
            for _ in 0..BENCH_FRAMES {
                // refresh() bypasses view retention, so every frame renders, lays out and paints in full.
                window.refresh();
                let started = Instant::now();
                window.draw(cx).clear(cx);
                frames.push(started.elapsed());
            }
            frames.sort();
            let ms = |p: usize| frames[(frames.len() - 1) * p / 100].as_secs_f64() * 1000.0;
            println!("p50 {:.3} ms, p95 {:.3} ms, max {:.3} ms", ms(50), ms(95), ms(100));
        }
    }
    cx.quit();
}

fn ms_since_process_start() -> f64 {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = size_of::<libc::proc_bsdinfo>() as i32;
    let written = unsafe { libc::proc_pidinfo(std::process::id() as i32, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    assert_eq!(written, size, "proc_pidinfo failed");
    let started = UNIX_EPOCH + Duration::new(info.pbi_start_tvsec, info.pbi_start_tvusec as u32 * 1000);
    SystemTime::now().duration_since(started).expect("process started in the future").as_secs_f64() * 1000.0
}
