mod agents;
mod event;
mod fake;
mod link;
mod session;
mod store;
mod ui;
mod update;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::{ResizeHandleRenderer, ResizeHandleState};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, StyledExt as _, Theme, TitleBar, WindowExt as _, h_flex, h_resizable, resizable_panel, resize_handle_appearance, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::event::{Event, Record};
use crate::session::{Session, Status};
use crate::store::{SessionMeta, Store, ToolCalls};
use crate::ui::composer::{Composer, ComposerEvent};
use crate::ui::linear::{self, CONTROL, SIDEBAR_WIDTH, TEXT};
use crate::ui::sidebar::{Sidebar, SidebarEvent};
use crate::ui::thread::{FindInThread, ThreadEvent, ThreadView};

const BENCH_FRAMES: usize = 500;
// About three screens of thread text, so the frame bench lays out more than empty panes.
const BENCH_ROWS: usize = 200;
/// The M2 bench: this many fake agents, each streaming this many chunks at 200 a second.
const BENCH_STREAMS: usize = 8;
const BENCH_CHUNKS: usize = 2000;
/// How long the idle and hidden CPU checks measure; the budget is per 60 s.
const BENCH_IDLE: Duration = Duration::from_secs(10);
/// The kit fades streamed text in over 10 s after its last chunk, redrawing the thread while it does.
const BENCH_SETTLE: Duration = Duration::from_secs(12);

actions!(ade, [NewSession, PickAgent, PickModel, PickEffort, PickMode, ToggleSidebar, TogglePanel]);

#[derive(Clone, Copy)]
enum Bench {
    Start,
    Frames,
    Streams,
}

struct Ade {
    store: Rc<RefCell<Store>>,
    sidebar: Entity<Sidebar>,
    /// Every session opened in this run; they keep running when another is shown.
    sessions: Vec<Entity<Session>>,
    session: Entity<Session>,
    thread: Entity<ThreadView>,
    composer: Entity<Composer>,
    bench: Option<Bench>,
    title: SharedString,
    /// The shown session's agent program and project directory name, copied so the title bar reads no session: a
    /// view that reads an entity is drawn again whenever it changes, and a streaming session changes every frame.
    agent: SharedString,
    project: SharedString,
    /// The shown thread has no rows yet: the composer sits in the middle of the card, as in T3 Code and Zeron.
    fresh: bool,
    /// The title being edited in place, when it is.
    renaming: Option<(Entity<InputState>, Subscription)>,
    show_sidebar: bool,
    show_panel: bool,
    /// The first-run pane, with the agents found on `PATH`: shown in place of the thread until a folder is picked.
    welcome: Option<Vec<(&'static str, Vec<String>)>>,
    /// A downloaded release: its version and the unpacked app, put in place on a click on the update pill.
    update: Option<(String, PathBuf)>,
    /// The session directory's git branch and the pull request open from it, read once in the background.
    branch: Option<String>,
    pr: Option<(u64, String)>,
    /// The shown session's thread, composer and title.
    _shown: Vec<Subscription>,
    _sidebar: Subscription,
}

impl Ade {
    fn new(store: Rc<RefCell<Store>>, meta: SessionMeta, warm: bool, bench: Option<Bench>, window: &mut Window, cx: &mut Context<Ade>) -> Ade {
        let sidebar = cx.new(|_| Sidebar::new(store.clone(), meta.id.clone()));
        let sidebar_events = cx.subscribe_in(&sidebar, window, Ade::on_sidebar);
        let session = open_session(&store, &sidebar, meta, cx);
        if warm {
            session.update(cx, |session, cx| session.warm(cx));
        }
        let (thread, composer, shown) = views(&session, &store, window, cx);
        let title = ui::sidebar::title(&session.read(cx).meta).into();
        let mut ade = Ade {
            store,
            sidebar,
            sessions: vec![session.clone()],
            session,
            thread,
            composer,
            bench,
            title,
            agent: SharedString::default(),
            project: SharedString::default(),
            fresh: true,
            renaming: None,
            show_sidebar: true,
            show_panel: true,
            welcome: None,
            update: None,
            branch: None,
            pr: None,
            _shown: shown,
            _sidebar: sidebar_events,
        };
        ade.on_shown(window, cx);
        ade
    }

    /// The open session `meta` names, opened and tracked by the sidebar when it is not yet.
    fn session_for(&mut self, meta: SessionMeta, cx: &mut Context<Ade>) -> Entity<Session> {
        if let Some(session) = self.sessions.iter().find(|session| session.read(cx).meta.id == meta.id) {
            return session.clone();
        }
        let session = open_session(&self.store, &self.sidebar, meta, cx);
        self.sessions.push(session.clone());
        session
    }

    /// Shows `session` in the thread and composer; the one shown before keeps running and keeps its draft.
    fn show(&mut self, session: Entity<Session>, window: &mut Window, cx: &mut Context<Ade>) {
        if session == self.session {
            return;
        }
        self.hide_current(cx);
        let (thread, composer, shown) = views(&session, &self.store, window, cx);
        (self.session, self.thread, self.composer, self._shown) = (session, thread, composer, shown);
        self.renaming = None;
        self.on_shown(window, cx);
        cx.notify();
    }

    fn hide_current(&mut self, cx: &mut Context<Ade>) {
        let draft = self.composer.read(cx).input.read(cx).value().to_string();
        self.session.update(cx, |session, cx| {
            if session.meta.draft != draft {
                session.update_meta(|meta| meta.draft = draft, cx);
            }
            session.set_visible(false, cx);
        });
    }

    fn on_shown(&mut self, window: &mut Window, cx: &mut Context<Ade>) {
        let id = self.session.update(cx, |session, cx| {
            session.set_visible(true, cx);
            session.meta.id.clone()
        });
        self.sidebar.update(cx, |sidebar, cx| {
            sidebar.current = id;
            cx.notify();
        });
        let input = self.composer.read(cx).input.clone();
        input.update(cx, |input, cx| input.focus(window, cx));
        let meta = &self.session.read(cx).meta;
        self.title = ui::sidebar::title(meta).into();
        self.agent = meta.command.first().map_or("agent", |program| program.rsplit('/').next().unwrap_or(program)).to_string().into();
        self.project = meta.cwd.rsplit('/').find(|part| !part.is_empty()).unwrap_or("/").to_string().into();
        self.fresh = self.thread.read(cx).rows.is_empty();
        window.set_window_title(&format!("{} - ADE", self.title));
        (self.branch, self.pr) = (None, None);
        if self.bench.is_none() {
            read_branch(self.session.read(cx).meta.cwd.clone(), cx);
        }
    }

    fn open_id(&mut self, id: &str, window: &mut Window, cx: &mut Context<Ade>) {
        let Some(meta) = self.store.borrow().session(id) else { return };
        let session = self.session_for(meta, cx);
        self.show(session, window, cx);
    }

    /// A new session in `cwd` running `command`, saved at once so the sidebar lists it.
    fn open_new(&mut self, cwd: &str, command: Vec<String>, window: &mut Window, cx: &mut Context<Ade>) {
        self.welcome = None;
        self.sidebar.update(cx, |sidebar, cx| {
            sidebar.welcome = false;
            cx.notify();
        });
        let meta = Session::new_meta(cwd, command);
        if let Err(error) = self.store.borrow_mut().save_session(meta.clone()) {
            eprintln!("ade: {error}");
        }
        let session = self.session_for(meta, cx);
        session.update(cx, |session, cx| session.warm(cx));
        self.show(session, window, cx);
    }

    fn new_session(&mut self, window: &mut Window, cx: &mut Context<Ade>) {
        let meta = self.session.read(cx).meta.clone();
        self.open_new(&meta.cwd, meta.command, window, cx);
    }

    /// A prompt link: a new session like `mod+n` opens, holding `draft` unsent.
    fn open_link(&mut self, draft: String, window: &mut Window, cx: &mut Context<Ade>) {
        self.new_session(window, cx);
        self.composer.update(cx, |composer, cx| composer.set_draft(draft, window, cx));
        window.activate_window();
    }

    /// Shows the first-run pane with `agents` in place of the thread; the window points nowhere else meanwhile.
    fn show_welcome(&mut self, agents: Vec<(&'static str, Vec<String>)>, cx: &mut Context<Ade>) {
        self.welcome = Some(agents);
        self.sidebar.update(cx, |sidebar, cx| {
            sidebar.welcome = true;
            cx.notify();
        });
    }

    /// The first-run pane's button: a folder picker, then a session there running `command`.
    fn pick_folder(&mut self, command: Vec<String>, window: &mut Window, cx: &mut Context<Ade>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Start here".into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(dir) = paths.first() else { return };
            let _ = this.update_in(cx, |this, window, cx| this.open_new(&dir.to_string_lossy(), command, window, cx));
        })
        .detach();
    }

    /// Checks for a newer release off the UI thread and downloads it; the pill shows once it is unpacked.
    fn fetch_update(&mut self, app: PathBuf, cx: &mut Context<Ade>) {
        let fetch = cx.background_spawn(async move {
            let Some(release) = update::check()? else { return Ok(None) };
            update::download(&release, &app).map(|staged| Some((release.version, staged)))
        });
        cx.spawn(async move |this, cx| match fetch.await {
            Ok(staged) => {
                let _ = this.update(cx, |this, cx| {
                    this.update = staged;
                    cx.notify();
                });
            }
            Err(error) => eprintln!("ade: update: {error}"),
        })
        .detach();
    }

    /// The update pill's click: the downloaded app goes in place of this one when its signature checks out, then the app restarts.
    fn install_update(&mut self, window: &mut Window, cx: &mut Context<Ade>) {
        let (Some((_, staged)), Some(app)) = (self.update.take(), update::bundle()) else { return };
        cx.notify();
        let install = cx.background_spawn(async move {
            let installed = update::install(&staged, &app, update::CURRENT, update::REQUIREMENT);
            let _ = std::fs::remove_dir_all(staged.parent().expect("the update directory"));
            installed
        });
        cx.spawn_in(window, async move |_, cx| match install.await {
            Ok(()) => cx.update(|_, cx| cx.restart()).unwrap_or_default(),
            Err(error) => cx.update(|window, cx| window.push_notification(Notification::error(error), cx)).unwrap_or_default(),
        })
        .detach();
    }

    /// After a send with `mod+enter`: the next session that needs the user, else the next one in the sidebar.
    fn next_session(&mut self, window: &mut Window, cx: &mut Context<Ade>) {
        let order = self.sidebar.read(cx).order();
        let current = self.session.read(cx).meta.id.clone();
        let waiting = order.iter().find(|id| {
            let status = match self.sessions.iter().find(|session| session.read(cx).meta.id == **id) {
                Some(session) => session.read(cx).status(),
                None => self.store.borrow().session(id).map_or(Status::Idle, |meta| Status::of(&meta)),
            };
            **id != current && matches!(status, Status::NeedsYou | Status::Done | Status::Failed)
        });
        let after = order.iter().position(|id| *id == current).map(|at| &order[(at + 1) % order.len()]);
        if let Some(id) = waiting.or(after).cloned() {
            self.open_id(&id, window, cx);
        }
    }

    fn on_sidebar(&mut self, _: &Entity<Sidebar>, event: &SidebarEvent, window: &mut Window, cx: &mut Context<Ade>) {
        match event {
            SidebarEvent::Open(id) => self.open_id(id, window, cx),
            SidebarEvent::New(cwd) => {
                let command = self.session.read(cx).meta.command.clone();
                self.open_new(cwd, command, window, cx);
            }
            SidebarEvent::Delete(id) => self.delete(id, window, cx),
        }
    }

    fn delete(&mut self, id: &str, window: &mut Window, cx: &mut Context<Ade>) {
        if self.session.read(cx).meta.id == id {
            let next = self.sidebar.read(cx).order().into_iter().find(|other| other != id);
            match next {
                Some(next) => self.open_id(&next, window, cx),
                None => self.new_session(window, cx),
            }
        }
        if let Some(at) = self.sessions.iter().position(|session| session.read(cx).meta.id == id) {
            self.sessions.remove(at).update(cx, |session, cx| {
                session.close(cx);
            });
        }
        if let Err(error) = self.store.borrow_mut().delete_session(id) {
            eprintln!("ade: {error}");
        }
        self.sidebar.update(cx, |sidebar, cx| sidebar.forget(id, cx));
    }

    /// Mechanic 8: sessions a quit cut off mid-turn, reopened in the background and told to go on.
    fn resume(&mut self, cut_off: Vec<SessionMeta>, cx: &mut Context<Ade>) {
        for meta in cut_off {
            let session = self.session_for(meta, cx);
            session.update(cx, |session, cx| session.send("Resume working.".into(), Vec::new(), cx));
        }
    }

    fn set_tool_calls(&mut self, tool_calls: ToolCalls, cx: &mut Context<Ade>) {
        self.change_settings(|settings| settings.tool_calls = tool_calls);
        self.thread.update(cx, |thread, cx| thread.set_tool_calls(tool_calls, cx));
    }

    fn change_settings(&self, change: impl FnOnce(&mut store::Settings)) {
        let mut settings = self.store.borrow().settings.clone();
        change(&mut settings);
        if let Err(error) = self.store.borrow_mut().save_settings(settings) {
            eprintln!("ade: {error}");
        }
    }

    fn toggle_sidebar(&mut self, cx: &mut Context<Ade>) {
        self.show_sidebar = !self.show_sidebar;
        cx.notify();
    }

    fn toggle_panel(&mut self, cx: &mut Context<Ade>) {
        self.show_panel = !self.show_panel;
        cx.notify();
    }

    /// The settings as one menu: how Enter sends, resume on start, and when an idle agent is released.
    fn settings_menu(&self, cx: &mut Context<Ade>) -> impl IntoElement + use<> {
        let ade = cx.entity().downgrade();
        let settings = self.store.borrow().settings.clone();
        Button::new("settings").ghost().with_size(CONTROL).rounded(CONTROL / 2.).icon(IconName::Settings).tooltip("Settings").dropdown_menu(move |menu, _, _| {
            let item = |label: &str, checked: bool, change: Box<dyn Fn(&mut store::Settings)>| {
                let ade = ade.clone();
                PopupMenuItem::new(label.to_string()).checked(checked).on_click(move |_, _, cx| {
                    let _ = ade.update(cx, |ade, cx| {
                        ade.change_settings(&change);
                        let enter_sends = ade.store.borrow().settings.enter_sends;
                        ade.composer.update(cx, |composer, cx| composer.set_enter_sends(enter_sends, cx));
                        cx.notify();
                    });
                })
            };
            let mut menu = menu
                .label("Composer")
                .item(item("Enter sends, shift-enter adds a line", settings.enter_sends, Box::new(|settings| settings.enter_sends = true)))
                .item(item("cmd-enter sends, Enter adds a line", !settings.enter_sends, Box::new(|settings| settings.enter_sends = false)))
                .separator()
                .item(item("Resume interrupted sessions on start", settings.resume_on_start, Box::new(|settings| settings.resume_on_start = !settings.resume_on_start)))
                .separator()
                .label("Release an idle agent after");
            for (label, minutes) in [("5 minutes", 5), ("30 minutes", 30), ("2 hours", 120), ("24 hours", 1440)] {
                menu = menu.item(item(label, settings.hibernate_minutes == minutes, Box::new(move |settings| settings.hibernate_minutes = minutes)));
            }
            menu
        })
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
        let (agent, project) = (self.agent.clone(), self.project.clone());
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
        let first_run = self.welcome.is_some();
        let ade = cx.entity().downgrade();
        let shown = self.store.borrow().settings.tool_calls;
        let tool_calls = Button::new("tool-calls")
            .ghost()
            .with_size(CONTROL)
            .rounded(CONTROL / 2.)
            .icon(if shown == ToolCalls::All { IconName::Eye } else { IconName::EyeOff })
            .tooltip("Tool calls in the thread")
            .dropdown_menu(move |menu, _, _| {
                let mut menu = menu;
                for (label, choice) in [("Show all", ToolCalls::All), ("Hide successful", ToolCalls::Failed), ("Hide all", ToolCalls::None), ("Zen: messages only", ToolCalls::Zen)] {
                    let ade = ade.clone();
                    menu = menu.item(PopupMenuItem::new(label).checked(shown == choice).on_click(move |_, _, cx| {
                        let _ = ade.update(cx, |ade, cx| {
                            ade.set_tool_calls(choice, cx);
                            cx.notify();
                        });
                    }));
                }
                menu
            });
        TitleBar::new()
            .child(
                Button::new("toggle-sidebar")
                    .ghost()
                    .with_size(CONTROL)
                    .rounded(CONTROL / 2.)
                    .icon(IconName::PanelLeft)
                    .tooltip_with_action("Sessions", &ToggleSidebar, None)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx))),
            )
            .child(h_flex().flex_1().min_w_0().justify_center().gap_2().when(!first_run, |this| {
                this.child(mark)
                    .child(div().flex_none().text_sm().text_color(theme.muted_foreground).child(format!("{project} /")))
                    .child(title)
                    .children(self.branch.clone().map(|branch| div().flex_none().text_xs().text_color(theme.muted_foreground).child(branch)))
                    .children(pr)
            }))
            .child(tool_calls)
            .child(self.settings_menu(cx))
            .when(!first_run, |this| {
                this.child(
                    Button::new("toggle-panel")
                        .ghost()
                        .with_size(CONTROL)
                        .rounded(CONTROL / 2.)
                        .icon(IconName::PanelRight)
                        .tooltip_with_action("Right panel", &TogglePanel, None)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_panel(cx))),
                )
                .child(
                    Button::new("new-session")
                        .ghost()
                        .with_size(CONTROL)
                        .rounded(CONTROL / 2.)
                        .icon(IconName::Plus)
                        .tooltip_with_action("New session", &NewSession, None)
                        .on_click(cx.listener(|this, _, window, cx| this.new_session(window, cx))),
                )
            })
            .pr_2()
    }
}

impl Render for Ade {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Ade>) -> impl IntoElement {
        // Scheduled from the first render, so it runs on the tick after the first frame is presented.
        if let Some(bench) = self.bench.take() {
            let ade = cx.entity();
            window.on_next_frame(move |window, cx| run_bench(bench, ade, window, cx));
        }

        let title_bar = self.render_title_bar(cx);
        let welcome = self.welcome.as_ref().map(|agents| welcome(agents, cx));
        let theme = cx.theme();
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
        let body = if let Some(welcome) = welcome {
            welcome
        } else if self.fresh {
            let heading = div().text_xl().font_semibold().child(format!("New session in {}", self.project));
            v_flex().size_full().justify_center().gap_4().child(h_flex().justify_center().child(heading)).child(self.composer.clone())
        } else {
            v_flex().size_full().child(div().flex_1().min_h_0().child(self.thread.clone())).child(self.composer.clone())
        };
        let center = card(theme, body)
            .group("center")
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| this.composer.update(cx, |composer, cx| composer.attach(paths.paths(), cx))))
            .child(drop_overlay);
        let diff = card(theme, div().p_3().child(Label::new("Diff").text_size(TEXT).text_color(theme.muted_foreground))).id("diff").test_support();
        // The first-run pane has no session to diff.
        let show_panel = self.show_panel && self.welcome.is_none();
        let panes = format!("panes-{}-{}", self.show_sidebar, show_panel);
        let update_pill = self.update.as_ref().map(|(version, _)| {
            div().p_2().child(
                Button::new("update")
                    .small()
                    .w_full()
                    .primary()
                    .icon(IconName::ArrowUp)
                    .label(format!("Update to {version}"))
                    .tooltip(format!("Restart Agent to install {version}"))
                    .on_click(cx.listener(|this, _, window, cx| this.install_update(window, cx))),
            )
        });
        v_flex()
            .size_full()
            .bg(theme.sidebar)
            .child(title_bar)
            .on_action(cx.listener(|this, _: &NewSession, window, cx| this.new_session(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| this.toggle_sidebar(cx)))
            .on_action(cx.listener(|this, _: &TogglePanel, _, cx| this.toggle_panel(cx)))
            .on_action(cx.listener(|this, _: &FindInThread, window, cx| this.thread.update(cx, |thread, cx| thread.open_find(window, cx))))
            .on_action(cx.listener(|this, _: &PickAgent, window, cx| this.composer.update(cx, |composer, cx| composer.focus_picker("agent", window, cx))))
            .on_action(cx.listener(|this, _: &PickModel, window, cx| this.composer.update(cx, |composer, cx| composer.focus_picker("model", window, cx))))
            .on_action(cx.listener(|this, _: &PickEffort, window, cx| this.composer.update(cx, |composer, cx| composer.focus_picker("thought_level", window, cx))))
            .on_action(cx.listener(|this, _: &PickMode, window, cx| this.composer.update(cx, |composer, cx| composer.focus_picker("mode", window, cx))))
            .child(
                div().flex_1().min_h_0().pb_2().px_1().child(
                    // Each pane holds half of the 8 px gap, so a handle sits in the middle of it, clear of both cards.
                    h_resizable(SharedString::from(panes))
                        .with_handle_appearance(divider())
                        .when(self.show_sidebar, |this| this.child(resizable_panel().size(SIDEBAR_WIDTH).child(v_flex().size_full().child(self.sidebar.clone()).children(update_pill))))
                        .child(resizable_panel().child(center))
                        .when(show_panel, |this| this.child(resizable_panel().size(px(360.)).child(div().size_full().pl_2().child(diff)))),
                ),
            )
    }
}

fn open_session(store: &Rc<RefCell<Store>>, sidebar: &Entity<Sidebar>, meta: SessionMeta, cx: &mut Context<Ade>) -> Entity<Session> {
    let session = cx.new(|cx| Session::open(store.clone(), meta, cx).unwrap_or_else(|error| panic!("cannot open the session: {error}")));
    sidebar.update(cx, |sidebar, cx| sidebar.track(&session, cx));
    session
}

/// The thread and composer of `session`, and what the window listens to on them.
fn views(session: &Entity<Session>, store: &Rc<RefCell<Store>>, window: &mut Window, cx: &mut Context<Ade>) -> (Entity<ThreadView>, Entity<Composer>, Vec<Subscription>) {
    let tool_calls = store.borrow().settings.tool_calls;
    let thread = cx.new(|cx| ThreadView::new(session.clone(), tool_calls, window, cx));
    let composer = cx.new(|cx| Composer::new(session.clone(), window, cx));
    let scroller = thread.read(cx).scroller.clone();
    composer.update(cx, |composer, cx| composer.follow(&scroller, cx));
    let composer_events = cx.subscribe_in(&composer, window, |this, _, event: &ComposerEvent, window, cx| match event {
        ComposerEvent::SwitchAgent(command) => {
            let cwd = this.session.read(cx).meta.cwd.clone();
            this.open_new(&cwd, command.clone(), window, cx);
        }
        ComposerEvent::SentNext => this.next_session(window, cx),
        ComposerEvent::SentNew => this.new_session(window, cx),
    });
    let thread_events = cx.subscribe_in(&thread, window, |this, _, event: &ThreadEvent, window, cx| match event {
        ThreadEvent::Draft(text) => this.composer.update(cx, |composer, cx| composer.set_draft(text.clone(), window, cx)),
        ThreadEvent::OpenSession(id) => this.open_id(id, window, cx),
        ThreadEvent::Started => {
            this.fresh = false;
            cx.notify();
        }
    });
    let retitle = cx.observe_in(session, window, |this, session, window, cx| {
        let title: SharedString = ui::sidebar::title(&session.read(cx).meta).into();
        if title != this.title {
            window.set_window_title(&format!("{title} - ADE"));
            this.title = title;
            cx.notify();
        }
    });
    (thread, composer, vec![composer_events, thread_events, retitle])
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
        (cwd, branch, pr)
    });
    cx.spawn(async move |this, cx| {
        let (cwd, branch, pr) = read.await;
        let _ = this.update(cx, |this, cx| {
            // Another session may be shown by now.
            if this.session.read(cx).meta.cwd == cwd {
                (this.branch, this.pr) = (branch, pr);
                cx.notify();
            }
        });
    })
    .detach();
}

/// The first-run pane: one button per agent found on `PATH`, each asking for the folder to start in.
fn welcome(agents: &[(&'static str, Vec<String>)], cx: &mut Context<Ade>) -> Div {
    let hint = welcome_hint(!agents.is_empty(), ui::composer::on_path("claude"));
    let heading = v_flex()
        .items_center()
        .gap_1()
        .child(div().id("welcome-title").test_support().text_xl().font_semibold().child("Welcome to Agent"))
        .child(div().id("welcome-hint").test_support().max_w_96().text_center().text_sm().text_color(cx.theme().muted_foreground).child(hint));
    let mut actions = v_flex().w_64().gap_2();
    for (at, (name, command)) in agents.iter().enumerate() {
        let command = command.clone();
        actions =
            actions.child(Button::new(("welcome-agent", at)).label(format!("Start {name}\u{2026}")).on_click(cx.listener(move |this, _, window, cx| this.pick_folder(command.clone(), window, cx))));
    }
    v_flex().size_full().justify_center().items_center().gap_6().child(heading).when(!agents.is_empty(), |this| this.child(actions))
}

/// What the first-run pane asks for. `claude` on `PATH` without the bridge is no agent yet, so the bridge is what to install.
fn welcome_hint(agents_found: bool, claude: bool) -> &'static str {
    if agents_found {
        "Pick an agent, then the project folder it works in."
    } else if claude {
        "Claude Code needs its ACP bridge. Run npm i -g @agentclientprotocol/claude-agent-acp, then open Agent again."
    } else {
        "No agent CLI found on PATH. Install agent, Codex, Gemini CLI, OpenCode or Claude Code, then open Agent again."
    }
}

/// Linear's inset panel: the window shows the sidebar color around it. GPUI clips children to a rectangle, not to a
/// rounded one, so the rounded edge is painted over them, last: a band of the window color outside the radius, then the border.
fn card(theme: &Theme, content: impl IntoElement) -> Div {
    // The band reaches the box's corner while it is wider than radius * (sqrt 2 - 1), 5 px at the 12 px radius.
    let band = px(8.);
    let mask = div().absolute().top(-band).left(-band).right(-band).bottom(-band).rounded(theme.radius_lg + band).border_8().border_color(theme.sidebar);
    let frame = linear::hairline(div().absolute().inset_0().rounded(theme.radius_lg).border_color(theme.border));
    v_flex().relative().size_full().overflow_hidden().rounded(theme.radius_lg).bg(theme.background).shadow(linear::card_shadow()).child(content).child(mask).child(frame)
}

/// Linear draws no divider at rest; the kit's pill still shows on hover and drag.
/// shortcut: the pill pops in and out without its transition, since the kit only animates while it renders every state.
fn divider() -> ResizeHandleRenderer {
    let kit = resize_handle_appearance();
    Rc::new(move |handle, window, cx| match handle.state() {
        ResizeHandleState::Idle => Some(div().into_any_element()),
        _ => kit(handle, window, cx),
    })
}

fn main() {
    let mut bench = None;
    let mut dir = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--bench-start" => bench = Some(Bench::Start),
            "--bench-frames" => bench = Some(Bench::Frames),
            "--bench-streams" => bench = Some(Bench::Streams),
            "--fake-agent" => return fake::run(),
            // Older macOS passes a process serial number to an app Finder starts.
            arg if arg.starts_with("-psn_") => {}
            arg if arg.starts_with('-') => {
                eprintln!("unknown argument {arg}; expected a directory, --bench-start, --bench-frames or --bench-streams");
                std::process::exit(2);
            }
            arg => dir = Some(arg.to_string()),
        }
    }
    let home = PathBuf::from(std::env::var_os("HOME").expect("HOME is set"));
    let mut cwd = match dir.clone().map(PathBuf::from).unwrap_or_else(|| std::env::current_dir().expect("a current directory")).canonicalize() {
        Ok(cwd) => cwd.to_string_lossy().into_owned(),
        Err(error) => {
            eprintln!("ade: {error}");
            std::process::exit(2);
        }
    };
    // Finder, the Dock and `open` start an app in / with launchd's PATH, which lacks where agent CLIs install.
    let from_finder = dir.is_none() && cwd == "/" && bench.is_none();
    if from_finder {
        cwd = home.to_string_lossy().into_owned();
        if let Some(path) = login_path(&std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into())) {
            // Safe: no other thread reads the environment; the shell's has sent its output and only exits.
            unsafe { std::env::set_var("PATH", path) };
        }
    }
    // Benches run on a store of their own, so they neither read the user's sessions nor start an agent.
    let root = match bench {
        Some(bench) => bench_store(bench),
        None => home.join(".agents/app"),
    };
    let mut store = match Store::open(&root) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("ade: {error}");
            std::process::exit(1);
        }
    };
    let mut cut_off = Vec::new();
    for mut meta in store.sessions().into_iter().filter(|meta| meta.working) {
        if store.settings.resume_on_start {
            cut_off.push(meta);
        } else {
            meta.working = false;
            if let Err(error) = store.save_session(meta) {
                eprintln!("ade: {error}");
            }
        }
    }
    let first_run = from_finder && store.sessions().is_empty();
    let latest = store.sessions().into_iter().find(|session| ((session.cwd == cwd || from_finder) && !session.archived) || bench.is_some());
    let warm = latest.is_none() && bench.is_none() && !first_run;
    let meta = latest.unwrap_or_else(|| Session::new_meta(&cwd, session::default_command()));
    let store = Rc::new(RefCell::new(store));

    let (links, link_drafts) = async_channel::unbounded();
    let app = gpui_kit::application().with_assets(ui::icons::Icons);
    // Registered before run: a link that launches the app arrives before its window exists and waits in the channel.
    app.on_open_urls(move |urls| {
        for draft in urls.iter().filter_map(|url| link::draft(url)) {
            let _ = links.try_send(draft);
        }
    });
    app.run(move |cx| {
        gpui_kit::init(cx);
        cx.bind_keys([
            KeyBinding::new("cmd-n", NewSession, None),
            KeyBinding::new("cmd-b", ToggleSidebar, None),
            KeyBinding::new("cmd-alt-b", TogglePanel, None),
            KeyBinding::new("cmd-f", FindInThread, None),
            KeyBinding::new("cmd-shift-a", PickAgent, None),
            KeyBinding::new("cmd-shift-m", PickModel, None),
            KeyBinding::new("cmd-shift-e", PickEffort, None),
            KeyBinding::new("cmd-shift-x", PickMode, None),
        ]);
        ui::composer::bind_keys(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions { title: Some("Agent".into()), ..TitleBar::title_bar_options() }),
            // Linux draws its own frame and buttons through TitleBar; macOS and Windows ignore this.
            window_decorations: Some(WindowDecorations::Client),
            ..TitleBar::window_options()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            ui::theme::install(window, cx);
            let ade = cx.new(|cx| Ade::new(store, meta, warm, bench, window, cx));
            ade.update(cx, |ade, cx| {
                ade.resume(cut_off, cx);
                if first_run {
                    let agents = ui::composer::agents_on_path().into_iter().map(|(name, _, command)| (name, command.iter().map(|arg| arg.to_string()).collect())).collect();
                    ade.show_welcome(agents, cx);
                }
                if let Some(app) = update::bundle().filter(|_| bench.is_none()) {
                    ade.fetch_update(app, cx);
                }
            });
            let linked = ade.downgrade();
            window
                .spawn(cx, async move |cx| {
                    while let Ok(draft) = link_drafts.recv().await {
                        let _ = linked.update_in(cx, |ade, window, cx| ade.open_link(draft, window, cx));
                    }
                })
                .detach();
            let closing = ade.downgrade();
            cx.on_app_quit(move |cx| {
                let closing = closing.update(cx, |ade, cx| {
                    ade.hide_current(cx);
                    ade.sessions.iter().filter_map(|session| session.update(cx, |session, cx| session.close(cx))).collect::<Vec<_>>()
                });
                // An agent that ignores session/close and the closed stdin would outlive the app; each wait ends by CLOSE_GRACE.
                for agent in closing.into_iter().flatten() {
                    let _ = agent.join();
                }
                async {}
            })
            .detach();
            ade
        })
        .detach_and_log_err(cx);
    });
}

/// The PATH an interactive login `shell` sets up, where installers put agent CLIs; `None` when it fails or takes over 5 s.
fn login_path(shell: &str) -> Option<String> {
    let mut command = std::process::Command::new(shell);
    command.args(["-l", "-i", "-c", "printf '\nADE_PATH=%s' \"$PATH\""]).stdin(std::process::Stdio::null());
    let (sent, received) = std::sync::mpsc::channel();
    std::thread::spawn(move || sent.send(command.output()));
    let output = received.recv_timeout(Duration::from_secs(5)).ok()?.ok()?;
    // An interactive shell's startup files may print first; the path is what follows the last marker.
    let path = String::from_utf8_lossy(&output.stdout).rsplit_once("\nADE_PATH=")?.1.to_string();
    (!path.is_empty()).then_some(path)
}

/// A fresh store; the frame bench's holds one session of `BENCH_ROWS` messages, the stream bench's `BENCH_STREAMS`
/// empty sessions whose agent is this binary's fake one.
fn bench_store(bench: Bench) -> PathBuf {
    let root = std::env::temp_dir().join(format!("ade-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mut store = Store::open(&root).expect("a temporary store");
    match bench {
        Bench::Start => {}
        Bench::Frames => {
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
        Bench::Streams => {
            let exe = std::env::current_exe().expect("the running binary").to_string_lossy().into_owned();
            let command: Vec<String> = ["env".into(), format!("ADE_FAKE_CHUNKS={BENCH_CHUNKS}"), exe, "--fake-agent".into()].into();
            for i in 0..BENCH_STREAMS {
                let meta = SessionMeta { id: format!("stream{i}"), title: format!("Stream {i}"), updated: i as u64, ..Session::new_meta("/", command.clone()) };
                store.save_session(meta).expect("the bench session is indexed");
            }
        }
    }
    root
}

fn run_bench(bench: Bench, ade: Entity<Ade>, window: &mut Window, cx: &mut App) {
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
            println!("p50 {:.3} ms, p95 {:.3} ms, max {:.3} ms", percentile(&mut frames, 50), percentile(&mut frames, 95), percentile(&mut frames, 100));
        }
        Bench::Streams => {
            let sessions = ade.update(cx, |ade, cx| {
                let metas = ade.store.borrow().sessions();
                metas.into_iter().map(|meta| ade.session_for(meta, cx)).collect::<Vec<_>>()
            });
            for session in &sessions {
                session.update(cx, |session, cx| session.send("go".into(), Vec::new(), cx));
            }
            return measure_streams(sessions, Vec::new(), usage().0, window, cx);
        }
    }
    cx.quit();
}

/// One frame of the stream bench: drawn as retention leaves it, so only what the streams notified renders.
fn measure_streams(sessions: Vec<Entity<Session>>, mut frames: Vec<Duration>, cpu_at_start: f64, window: &mut Window, cx: &mut App) {
    let done = sessions.iter().all(|session| {
        let session = session.read(cx);
        !session.working() && session.records.iter().any(|record| matches!(record.event, Event::TurnEnd { .. }))
    });
    if !done {
        let started = Instant::now();
        window.draw(cx).clear(cx);
        frames.push(started.elapsed());
        return window.on_next_frame(move |window, cx| measure_streams(sessions, frames, cpu_at_start, window, cx));
    }
    let events: usize = sessions.iter().map(|session| session.read(cx).records.len()).sum();
    println!(
        "{} frames over {events} events, {:.2} s CPU: p50 {:.3} ms, p95 {:.3} ms, max {:.3} ms; peak RSS {:.1} MB",
        frames.len(),
        usage().0 - cpu_at_start,
        percentile(&mut frames, 50),
        percentile(&mut frames, 95),
        percentile(&mut frames, 100),
        usage().1 as f64 / 1e6
    );
    cx.spawn(async move |cx| {
        let idle = cpu_over(BENCH_IDLE, cx).await;
        println!("idle: {idle:.3} s CPU per 60 s");
        cx.update(|cx| {
            for session in &sessions {
                session.update(cx, |session, cx| session.send("hold".into(), Vec::new(), cx));
            }
            cx.hide();
        });
        let hidden = cpu_over(BENCH_IDLE, cx).await;
        println!("hidden, {} sessions working: {:.3} s CPU per 60 s", sessions.len(), hidden);
        cx.update(|cx| cx.quit());
    })
    .detach();
}

/// The process's CPU time over `span` after `BENCH_SETTLE`, scaled to 60 s.
async fn cpu_over(span: Duration, cx: &mut AsyncApp) -> f64 {
    cx.background_executor().timer(BENCH_SETTLE).await;
    let before = usage().0;
    cx.background_executor().timer(span).await;
    (usage().0 - before) * 60. / span.as_secs_f64()
}

/// The process's CPU seconds so far and its peak resident bytes.
fn usage() -> (f64, u64) {
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    assert_eq!(unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) }, 0, "getrusage failed");
    let seconds = |time: libc::timeval| time.tv_sec as f64 + time.tv_usec as f64 / 1e6;
    // macOS reports ru_maxrss in bytes, Linux in kilobytes.
    let rss = if cfg!(target_os = "macos") { usage.ru_maxrss as u64 } else { usage.ru_maxrss as u64 * 1024 };
    (seconds(usage.ru_utime) + seconds(usage.ru_stime), rss)
}

fn percentile(frames: &mut [Duration], p: usize) -> f64 {
    frames.sort();
    frames[(frames.len() - 1) * p / 100].as_secs_f64() * 1000.0
}

#[cfg(not(target_os = "macos"))]
fn ms_since_process_start() -> f64 {
    unimplemented!("--bench-start reads the process start time through proc_pidinfo, macOS only")
}

#[cfg(target_os = "macos")]
fn ms_since_process_start() -> f64 {
    use std::time::{SystemTime, UNIX_EPOCH};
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
    use crate::store::{Section, Store};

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

    #[gpui_kit::test]
    fn sessions_switch_from_the_sidebar_keep_their_drafts_and_a_turn_ended_elsewhere_is_unread(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-sidebar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let first = crate::store::SessionMeta { title: "First".into(), ..Session::new_meta("/", vec!["/nonexistent/agent".into()]) };
        let second = crate::store::SessionMeta { id: "second".into(), title: "Second".into(), ..first.clone() };
        store.borrow_mut().save_session(first.clone()).unwrap();
        store.borrow_mut().save_session(second.clone()).unwrap();
        let mut ade = None;
        let window = cx.open_window(size(px(1200.), px(700.)), |window, cx| {
            let view = cx.new(|cx| Ade::new(store.clone(), first.clone(), false, None, window, cx));
            ade = Some(view.clone());
            gpui_kit::base::Root::new(view, window, cx)
        });
        let ade = ade.unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            let input = ade.read(cx).composer.read(cx).input.clone();
            input.update(cx, |input, cx| input.set_value("half a thought", window, cx));
            window.render_frame(cx);
            window.click("session-second", cx);
        })
        .unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(ade.read(cx).session.read(cx).meta.id, "second");
            let first = ade.read(cx).sessions[0].clone();
            assert_eq!(first.read(cx).meta.draft, "half a thought");
            first.update(cx, |session, cx| session.push(vec![crate::event::Event::TurnStart, crate::event::Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None }], cx));
            assert!(first.read(cx).meta.unread);
            window.click(gpui_kit::SharedString::from(format!("session-{}", first.read(cx).meta.id)), cx);
        })
        .unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            let first = ade.read(cx).sessions[0].clone();
            assert!(!first.read(cx).meta.unread);
            assert_eq!(ade.read(cx).composer.read(cx).input.read(cx).value().as_ref(), "half a thought");
        })
        .unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            ade.update(cx, |ade, cx| ade.sidebar.update(cx, |sidebar, cx| sidebar.file("second", Section::Pinned, false, "Pinned", window, cx)));
        })
        .unwrap();
        assert_eq!(store.borrow().session("second").unwrap().section, Section::Pinned);
    }

    #[gpui_kit::test]
    fn the_composer_of_an_empty_session_sits_in_the_middle_until_the_first_prompt(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-fresh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let meta = Session::new_meta("/", vec!["/nonexistent/agent".into()]);
        let mut ade = None;
        let window = cx.open_window(size(px(1200.), px(700.)), |window, cx| {
            let view = cx.new(|cx| Ade::new(store.clone(), meta.clone(), false, None, window, cx));
            ade = Some(view.clone());
            gpui_kit::base::Root::new(view, window, cx)
        });
        let ade = ade.unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(ade.read(cx).fresh);
            let session = ade.read(cx).session.clone();
            session.update(cx, |session, cx| session.push(vec![crate::event::Event::User { text: "hi".into(), attachments: Vec::new() }], cx));
        })
        .unwrap();
        cx.update_window(window.into(), |_, _, cx| assert!(!ade.read(cx).fresh)).unwrap();
    }

    fn open_ade(name: &str, cx: &mut TestAppContext) -> (Rc<RefCell<Store>>, gpui_kit::Entity<Ade>, gpui_kit::AnyWindowHandle) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let meta = Session::new_meta("/", vec!["/nonexistent/agent".into()]);
        let mut ade = None;
        let window = cx.open_window(size(px(1200.), px(700.)), |window, cx| {
            let view = cx.new(|cx| Ade::new(store.clone(), meta, false, None, window, cx));
            ade = Some(view.clone());
            gpui_kit::base::Root::new(view, window, cx)
        });
        (store, ade.unwrap(), window.into())
    }

    #[gpui_kit::test]
    fn a_prompt_link_opens_a_new_session_holding_the_draft_and_sends_nothing(cx: &mut TestAppContext) {
        let (_, ade, window) = open_ade("link", cx);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let first = ade.read(cx).session.read(cx).meta.id.clone();
            let draft = crate::link::draft("agent://new?prompt=hi").unwrap();
            ade.update(cx, |ade, cx| ade.open_link(draft, window, cx));
            window.render_frame(cx);
            let ade = ade.read(cx);
            assert_eq!(ade.sessions.len(), 2);
            assert_ne!(ade.session.read(cx).meta.id, first);
            assert_eq!(ade.composer.read(cx).input.read(cx).value().as_ref(), "hi");
            let session = ade.session.read(cx);
            assert!(!session.working());
            assert!(!session.records.iter().any(|record| matches!(record.event, crate::event::Event::User { .. })));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn the_first_run_pane_starts_a_session_in_the_picked_folder(cx: &mut TestAppContext) {
        let (store, ade, window) = open_ade("welcome", cx);
        let picked = std::env::temp_dir().canonicalize().unwrap();
        cx.update_window(window, |_, window, cx| {
            ade.update(cx, |ade, _| ade.welcome = Some(vec![("agent", vec!["/nonexistent/agent".into()])]));
            window.render_frame(cx);
            window.click(("welcome-agent", 0usize), cx);
        })
        .unwrap();
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(|_| Some(vec![picked.clone()]));
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(ade.read(cx).welcome.is_none());
            let meta = ade.read(cx).session.read(cx).meta.clone();
            assert_eq!((meta.cwd.as_str(), meta.command.as_slice()), (picked.to_str().unwrap(), ["/nonexistent/agent".to_string()].as_slice()));
            assert!(store.borrow().session(&meta.id).is_some());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn a_downloaded_release_shows_the_update_pill(cx: &mut TestAppContext) {
        let (_, ade, window) = open_ade("pill", cx);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("update").is_none());
            ade.update(cx, |ade, _| ade.update = Some(("0.1.122".into(), std::env::temp_dir().join("Agent.app"))));
            window.render_frame(cx);
            assert_eq!(window.find("update").label(), Some("Update to 0.1.122"));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn the_first_run_pane_is_the_one_way_to_start(cx: &mut TestAppContext) {
        let (_, ade, window) = open_ade("first-run", cx);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("start-hint").is_some() && window.try_find("diff").is_some());
            let agents = vec![("agent", vec!["/nonexistent/agent".into()]), ("Gemini CLI", vec!["/nonexistent/gemini".into()])];
            ade.update(cx, |ade, cx| ade.show_welcome(agents, cx));
            window.render_frame(cx);
            for gone in ["start-hint", "diff", "title", "new-session", "toggle-panel"] {
                assert!(window.try_find(gone).is_none(), "{gone} shows on the first-run pane");
            }
            let (first, second) = (window.find(("welcome-agent", 0usize)), window.find(("welcome-agent", 1usize)));
            assert_eq!((first.label(), second.label()), (Some("Start agent\u{2026}"), Some("Start Gemini CLI\u{2026}")));
            assert_eq!((first.bounds().left(), first.bounds().size.width), (second.bounds().left(), second.bounds().size.width));
            let (title, hint) = (window.find("welcome-title").bounds(), window.find("welcome-hint").bounds());
            assert!(hint.top() - title.bottom() < first.bounds().top() - hint.bottom(), "the title must sit closer to its text than the text to the buttons");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn an_error_banner_row_shares_the_composers_column(cx: &mut TestAppContext) {
        let (_, ade, window) = open_ade("banner", cx);
        cx.update(|cx| {
            let session = ade.read(cx).session.clone();
            session.update(cx, |session, cx| session.push(vec![crate::event::Event::Error { text: "The agent exited.".into() }], cx));
        });
        cx.run_until_parked();
        // With the side panes the card is narrower than the column; without them, wider.
        for panes in [true, false] {
            cx.update_window(window, |_, window, cx| {
                ade.update(cx, |ade, _| (ade.show_sidebar, ade.show_panel) = (panes, panes));
                window.render_frame(cx);
                let (row, composer) = (window.find(("row", 0usize)).bounds(), window.find("composer").bounds());
                assert_eq!((row.left(), row.right()), (composer.left(), composer.right()), "side panes shown: {panes}");
            })
            .unwrap();
        }
    }

    #[test]
    fn claude_without_its_bridge_asks_for_the_bridge() {
        let hint = super::welcome_hint(false, true);
        assert!(hint.contains("npm i -g @agentclientprotocol/claude-agent-acp"), "{hint}");
        assert!(!super::welcome_hint(false, false).contains("claude-agent-acp"));
    }

    #[test]
    fn the_login_shell_path_is_what_follows_the_marker() {
        let path = super::login_path("/bin/sh").unwrap();
        assert!(path.split(':').any(|dir| dir == "/usr/bin"), "{path}");
    }
}
