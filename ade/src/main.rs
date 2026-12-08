mod agents;
mod event;
mod session;
mod store;
mod ui;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::base::{ResizeHandleRenderer, ResizeHandleState};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, StyledExt as _, Theme, TitleBar, h_flex, h_resizable, resizable_panel, resize_handle_appearance, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::event::{Event, Record};
use crate::session::Session;
use crate::store::{SessionMeta, Store};
use crate::ui::composer::{Composer, SwitchAgent};
use crate::ui::linear::{self, CONTROL, SIDEBAR_WIDTH, TEXT};
use crate::ui::thread::{ThreadEvent, ThreadView};

const BENCH_FRAMES: usize = 500;
// About three screens of thread text, so the frame bench lays out more than empty panes.
const BENCH_ROWS: usize = 200;

actions!(ade, [NewSession, PickAgent, PickModel, PickEffort, PickMode]);

#[derive(Clone, Copy)]
enum Bench {
    Start,
    Frames,
}

struct Ade {
    store: Rc<RefCell<Store>>,
    session: Entity<Session>,
    thread: Entity<ThreadView>,
    composer: Entity<Composer>,
    bench: Option<Bench>,
    title: SharedString,
    /// The title being edited in place, when it is.
    renaming: Option<(Entity<InputState>, Subscription)>,
    show_sidebar: bool,
    show_panel: bool,
    /// The session directory's git branch and the pull request open from it, read once in the background.
    branch: Option<String>,
    pr: Option<(u64, String)>,
    _subscriptions: Vec<Subscription>,
}

impl Ade {
    fn new(store: Rc<RefCell<Store>>, meta: SessionMeta, warm: bool, bench: Option<Bench>, window: &mut Window, cx: &mut Context<Ade>) -> Ade {
        let session = cx.new(|cx| Session::open(store.clone(), meta, cx).unwrap_or_else(|error| panic!("cannot open the session: {error}")));
        if warm {
            session.update(cx, |session, cx| session.warm(cx));
        }
        let thread = cx.new(|cx| ThreadView::new(session.clone(), window, cx));
        let composer = cx.new(|cx| Composer::new(session.clone(), window, cx));
        let switch = cx.subscribe_in(&composer, window, |this, _, SwitchAgent(command), window, cx| {
            let cwd = this.session.read(cx).meta.cwd.clone();
            this.open(Session::new_meta(&cwd, command.clone()), true, window, cx);
        });
        let thread_events = cx.subscribe_in(&thread, window, |this, _, event: &ThreadEvent, window, cx| match event {
            ThreadEvent::Draft(text) => this.composer.update(cx, |composer, cx| composer.set_draft(text.clone(), window, cx)),
            ThreadEvent::OpenSession(id) => {
                let meta = this.store.borrow().sessions().into_iter().find(|meta| meta.id == *id);
                if let Some(meta) = meta {
                    this.open(meta, false, window, cx);
                }
            }
        });
        let input = composer.read(cx).input.clone();
        input.update(cx, |input, cx| input.focus(window, cx));
        let title = session_title(&session.read(cx).meta);
        window.set_window_title(&format!("{title} - ADE"));
        let retitle = cx.observe_in(&session, window, |this, session, window, cx| {
            let title = session_title(&session.read(cx).meta);
            if title != this.title {
                window.set_window_title(&format!("{title} - ADE"));
                this.title = title;
                cx.notify();
            }
        });
        if bench.is_none() {
            read_branch(session.read(cx).meta.cwd.clone(), cx);
        }
        Ade { store, session, thread, composer, bench, title, renaming: None, show_sidebar: true, show_panel: true, branch: None, pr: None, _subscriptions: vec![switch, thread_events, retitle] }
    }

    /// Replaces the window's session with the one in `meta`; `warm` starts its agent at once.
    fn open(&mut self, meta: SessionMeta, warm: bool, window: &mut Window, cx: &mut Context<Ade>) {
        self.session.update(cx, |session, _| session.close());
        let (show_sidebar, show_panel) = (self.show_sidebar, self.show_panel);
        *self = Ade { show_sidebar, show_panel, ..Ade::new(self.store.clone(), meta, warm, None, window, cx) };
        cx.notify();
    }

    fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Ade>) {
        let title = self.session.read(cx).meta.title.clone();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(title));
        input.update(cx, |input, cx| input.focus(window, cx));
        let commit = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, _, cx| {
            if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) || this.renaming.is_none() {
                return;
            }
            let title = input.read(cx).value().trim().to_string();
            if !title.is_empty() {
                this.session.update(cx, |session, cx| session.rename(title, cx));
            }
            this.renaming = None;
            cx.notify();
        });
        self.renaming = Some((input, commit));
        cx.notify();
    }

    fn render_title_bar(&self, cx: &mut Context<Ade>) -> TitleBar {
        let theme = cx.theme();
        let title = match &self.renaming {
            Some((input, _)) => Input::new(input).small().w(px(320.)).into_any_element(),
            None => div()
                .id("title")
                .test_support()
                .min_w_0()
                .truncate()
                .text_size(TEXT)
                .font_medium()
                .cursor_text()
                .tooltip(|window, cx| Tooltip::new("Rename").build(window, cx))
                .child(self.title.clone())
                // The title bar moves the window on a press nothing prevented, so a drag would beat the click.
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(|this, _, window, cx| this.start_rename(window, cx)))
                .into_any_element(),
        };
        let command = &self.session.read(cx).meta.command;
        let agent = command.first().map_or("agent", |program| program.rsplit('/').next().unwrap_or(program));
        let mark = div()
            .flex_none()
            .size(px(18.))
            .rounded(px(5.))
            .bg(theme.primary)
            .text_color(theme.primary_foreground)
            .text_xs()
            .font_semibold()
            .flex()
            .items_center()
            .justify_center()
            .child(agent.chars().next().unwrap_or('a').to_ascii_uppercase().to_string());
        let pr = self.pr.clone().map(|(number, url)| {
            Button::new("pr")
                .xsmall()
                .ghost()
                .h(CONTROL)
                .pl_2()
                .pr(px(10.))
                .rounded(CONTROL / 2.)
                .icon(IconName::Github)
                .label(format!("#{number}"))
                .tooltip("Open the pull request")
                .on_click(move |_, _, cx| cx.open_url(&url))
        });
        TitleBar::new()
            .child(Button::new("toggle-sidebar").ghost().with_size(CONTROL).rounded(CONTROL / 2.).icon(IconName::PanelLeft).tooltip("Sessions").on_click(cx.listener(|this, _, _, cx| {
                this.show_sidebar = !this.show_sidebar;
                cx.notify();
            })))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .justify_center()
                    .gap_2()
                    .child(mark)
                    .child(title)
                    .children(self.branch.clone().map(|branch| div().flex_none().text_xs().text_color(theme.muted_foreground).child(branch)))
                    .children(pr),
            )
            .child(Button::new("toggle-panel").ghost().with_size(CONTROL).rounded(CONTROL / 2.).icon(IconName::PanelRight).tooltip("Right panel").on_click(cx.listener(|this, _, _, cx| {
                this.show_panel = !this.show_panel;
                cx.notify();
            })))
            .child(
                Button::new("new-session")
                    .ghost()
                    .with_size(CONTROL)
                    .rounded(CONTROL / 2.)
                    .icon(IconName::Plus)
                    .tooltip("New session")
                    .on_click(cx.listener(|this, _, window, cx| this.new_session(window, cx))),
            )
            .pr_2()
    }
}

impl Render for Ade {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Ade>) -> impl IntoElement {
        // Scheduled from the first render, so it runs on the tick after the first frame is presented.
        if let Some(bench) = self.bench.take() {
            window.on_next_frame(move |window, cx| run_bench(bench, window, cx));
        }

        let title_bar = self.render_title_bar(cx);
        let theme = cx.theme();
        let sidebar = v_flex()
            .size_full()
            .gap_px()
            .px_3()
            .child(h_flex().h(CONTROL).px_2().text_xs().font_medium().text_color(theme.muted_foreground).child("Sessions"))
            .child(h_flex().h(CONTROL).px_2().rounded(theme.radius).bg(theme.sidebar_accent).text_size(TEXT).font_medium().child(div().min_w_0().truncate().child(self.title.clone())));
        let drop_overlay = div()
            .absolute()
            .inset_0()
            .invisible()
            .group_drag_over::<ExternalPaths>("center", |style| style.visible())
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme.radius_lg)
            .border_2()
            .border_color(theme.ring)
            .bg(theme.background.opacity(0.9))
            .text_sm()
            .child("Drop files to attach them");
        let center = card(theme)
            .relative()
            .group("center")
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| this.composer.update(cx, |composer, cx| composer.attach(paths.paths(), cx))))
            .child(div().flex_1().min_h_0().child(self.thread.clone()))
            .child(self.composer.clone())
            .child(drop_overlay);
        let diff = card(theme).p_3().child(Label::new("Diff").text_size(TEXT).text_color(theme.muted_foreground));
        let panes = format!("panes-{}-{}", self.show_sidebar, self.show_panel);
        v_flex()
            .size_full()
            .bg(theme.sidebar)
            .child(title_bar)
            .on_action(cx.listener(|this, _: &NewSession, window, cx| this.new_session(window, cx)))
            .on_action(cx.listener(|this, _: &PickAgent, window, cx| this.composer.update(cx, |composer, cx| composer.focus_picker("agent", window, cx))))
            .on_action(cx.listener(|this, _: &PickModel, window, cx| this.composer.update(cx, |composer, cx| composer.focus_picker("model", window, cx))))
            .on_action(cx.listener(|this, _: &PickEffort, window, cx| this.composer.update(cx, |composer, cx| composer.focus_picker("thought_level", window, cx))))
            .on_action(cx.listener(|this, _: &PickMode, window, cx| this.composer.update(cx, |composer, cx| composer.focus_picker("mode", window, cx))))
            .child(
                div().flex_1().min_h_0().pb_2().pr_2().when(!self.show_sidebar, |this| this.pl_2()).child(
                    h_resizable(SharedString::from(panes))
                        .with_handle_appearance(divider())
                        .when(self.show_sidebar, |this| this.child(resizable_panel().size(SIDEBAR_WIDTH).child(sidebar)))
                        .child(resizable_panel().child(center))
                        .when(self.show_panel, |this| this.child(resizable_panel().size(px(360.)).child(div().size_full().pl_2().child(diff)))),
                ),
            )
    }
}

impl Ade {
    fn new_session(&mut self, window: &mut Window, cx: &mut Context<Ade>) {
        let meta = &self.session.read(cx).meta;
        let next = Session::new_meta(&meta.cwd, meta.command.clone());
        self.open(next, true, window, cx);
    }
}

/// Reads the branch of `cwd` and the pull request open from it, off the UI thread, into the header.
fn read_branch(cwd: String, cx: &mut Context<Ade>) {
    let read = cx.background_spawn(async move {
        let run = |program: &str, args: &[&str]| {
            let output = std::process::Command::new(program).args(args).current_dir(&cwd).output().ok().filter(|output| output.status.success())?;
            Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
        };
        let branch = run("git", &["branch", "--show-current"]).filter(|branch| !branch.is_empty());
        let pr = branch.as_ref().and_then(|_| run("gh", &["pr", "view", "--json", "number,url"])).and_then(|json| {
            let pr: serde_json::Value = serde_json::from_str(&json).ok()?;
            Some((pr["number"].as_u64()?, pr["url"].as_str()?.to_string()))
        });
        (branch, pr)
    });
    cx.spawn(async move |this, cx| {
        let (branch, pr) = read.await;
        let _ = this.update(cx, |this, cx| {
            this.branch = branch;
            this.pr = pr;
            cx.notify();
        });
    })
    .detach();
}

fn session_title(meta: &SessionMeta) -> SharedString {
    if meta.title.is_empty() { "New session".into() } else { meta.title.clone().into() }
}

/// Linear's inset panel: the window shows the sidebar color around it.
/// Linear draws no divider at rest; the kit's pill still shows on hover and drag.
/// shortcut: the pill pops in and out without its transition, since the kit only animates while it renders every state.
fn divider() -> ResizeHandleRenderer {
    let kit = resize_handle_appearance();
    Rc::new(move |handle, window, cx| match handle.state() {
        ResizeHandleState::Idle => Some(div().into_any_element()),
        _ => kit(handle, window, cx),
    })
}

fn card(theme: &Theme) -> Div {
    linear::hairline(v_flex().size_full().overflow_hidden().rounded(theme.radius_lg).border_color(theme.border).bg(theme.background).shadow(linear::card_shadow()))
}

fn main() {
    let mut bench = None;
    let mut dir = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--bench-start" => bench = Some(Bench::Start),
            "--bench-frames" => bench = Some(Bench::Frames),
            arg if arg.starts_with('-') => {
                eprintln!("unknown argument {arg}; expected a directory, --bench-start or --bench-frames");
                std::process::exit(2);
            }
            arg => dir = Some(arg.to_string()),
        }
    }
    let cwd = match dir.map(PathBuf::from).unwrap_or_else(|| std::env::current_dir().expect("a current directory")).canonicalize() {
        Ok(cwd) => cwd.to_string_lossy().into_owned(),
        Err(error) => {
            eprintln!("ade: {error}");
            std::process::exit(2);
        }
    };
    // Benches run on a store of their own, so they neither read the user's sessions nor start an agent.
    let root = match bench {
        Some(bench) => bench_store(bench),
        None => PathBuf::from(std::env::var_os("HOME").expect("HOME is set")).join(".agents/app"),
    };
    let store = match Store::open(&root) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("ade: {error}");
            std::process::exit(1);
        }
    };
    let latest = store.sessions().into_iter().find(|session| session.cwd == cwd || bench.is_some());
    let warm = latest.is_none() && bench.is_none();
    let meta = latest.unwrap_or_else(|| Session::new_meta(&cwd, session::default_command()));
    let store = Rc::new(RefCell::new(store));

    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        cx.bind_keys([
            KeyBinding::new("cmd-n", NewSession, None),
            KeyBinding::new("cmd-shift-a", PickAgent, None),
            KeyBinding::new("cmd-shift-m", PickModel, None),
            KeyBinding::new("cmd-shift-e", PickEffort, None),
            KeyBinding::new("cmd-shift-x", PickMode, None),
        ]);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions { title: Some("ADE".into()), ..TitleBar::title_bar_options() }),
            // Linux draws its own frame and buttons through TitleBar; macOS and Windows ignore this.
            window_decorations: Some(WindowDecorations::Client),
            ..TitleBar::window_options()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            ui::theme::install(window, cx);
            let ade = cx.new(|cx| Ade::new(store, meta, warm, bench, window, cx));
            let closing = ade.downgrade();
            cx.on_app_quit(move |cx| {
                let _ = closing.update(cx, |ade, cx| ade.session.update(cx, |session, _| session.close()));
                async {}
            })
            .detach();
            ade
        })
        .detach_and_log_err(cx);
    });
}

/// A fresh store; the frame bench's holds one session of `BENCH_ROWS` messages.
fn bench_store(bench: Bench) -> PathBuf {
    let root = std::env::temp_dir().join(format!("ade-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    if matches!(bench, Bench::Frames) {
        let mut store = Store::open(&root).expect("a temporary store");
        let meta = Session::new_meta("/", session::default_command());
        let (mut log, _) = store.open_session(&meta.id).expect("a temporary session");
        let records: Vec<Record> = (0..BENCH_ROWS)
            .map(|i| {
                let event = if i % 2 == 0 {
                    Event::User { text: format!("Compile crate {i}"), attachments: Vec::new() }
                } else {
                    Event::AgentText { text: format!("{i}: Compiling crate {i} of {BENCH_ROWS} (release)") }
                };
                Record { seq: i as u64, at: 0, event }
            })
            .collect();
        log.append(&records).expect("the bench records are written");
        store.save_session(meta).expect("the bench session is indexed");
    }
    root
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

#[cfg(not(target_os = "macos"))]
fn ms_since_process_start() -> f64 {
    unimplemented!("--bench-start reads the process start time through proc_pidinfo, macOS only")
}

#[cfg(target_os = "macos")]
fn ms_since_process_start() -> f64 {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = size_of::<libc::proc_bsdinfo>() as i32;
    let written = unsafe { libc::proc_pidinfo(std::process::id() as i32, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    assert_eq!(written, size, "proc_pidinfo failed");
    let started = UNIX_EPOCH + Duration::new(info.pbi_start_tvsec, info.pbi_start_tvusec as u32 * 1000);
    SystemTime::now().duration_since(started).expect("process started in the future").as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AppContext as _, ExternalPaths, FileDropEvent, PlatformInput, TestAppContext, point, px, size};

    use super::Ade;
    use crate::session::Session;
    use crate::store::Store;

    #[gpui_kit::test]
    fn clicking_the_title_renames_the_session_and_the_toggles_hide_the_side_panes(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-header-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let meta = Session::new_meta("/", vec!["/nonexistent/agent".into()]);
        let mut ade = None;
        let window = cx.open_window(size(px(1200.), px(700.)), |window, cx| {
            let view = cx.new(|cx| Ade::new(store.clone(), meta, false, None, window, cx));
            ade = Some(view.clone());
            gpui_kit::base::Root::new(view, window, cx)
        });
        let ade = ade.unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click("title", cx);
            window.render_frame(cx);
            assert!(ade.read(cx).renaming.is_some());
        })
        .unwrap();
        cx.simulate_input(window.into(), "Renamed");
        cx.update_window(window.into(), |_, window, cx| {
            window.press("enter", cx);
        })
        .unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(ade.read(cx).renaming.is_none());
            assert_eq!(ade.read(cx).session.read(cx).meta.title, "Renamed");
            window.click("toggle-sidebar", cx);
            window.click("toggle-panel", cx);
            window.render_frame(cx);
            assert!(!ade.read(cx).show_sidebar && !ade.read(cx).show_panel);
            let position = point(px(600.), px(300.));
            let paths = ExternalPaths(vec![std::env::temp_dir().join("dropped.txt")].into());
            window.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Entered { position, paths }), cx);
            window.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Submit { position }), cx);
            window.render_frame(cx);
            assert!(window.try_find(("remove-attachment", 0usize)).is_some());
        })
        .unwrap();
        assert_eq!(store.borrow().sessions()[0].title, "Renamed");
    }
}
