//! A linked computer's sessions, read through the link (`linked-hosts-session.tsx`, `linked-hosts-watch.tsx`): the list
//! of them, and one read only, as it goes. Nothing here sends anything to a session: what an agent sends goes through
//! its tools, in its own mode. What the other computer sent is drawn as text.

use std::rc::Rc;

use ade_host::linked_hosts::{self as host_side, Access, LinkView, LinkedHostsView};
use ade_host::thread::open_link;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, Role, ScrollHandle, SharedString, Subscription, Window, base, div, px};
use serde::Deserialize;

use super::call::{LinkedCall, link_named};
use super::data;
use super::model::{Kind, Line, Lines, RemoteSession, read_updates};
use crate::host;
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::diagnostics::pressure;
use crate::ui::environments::parts::{kept_focus, note, problem, rows, short_note, sm, small, status, truncated, wide, xs};
use crate::ui::kit::badge::{Badge, Tone};
use crate::ui::kit::button::Variant;
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::{focus_ring, focus_visible};

/// The link the sessions are read through.
#[derive(Clone)]
struct Through {
    id: String,
    label: SharedString,
    access: Access,
}

impl From<&LinkView> for Through {
    fn from(link: &LinkView) -> Through {
        Through { id: link.id.clone(), label: link.label.clone().into(), access: link.access }
    }
}

/// The sessions of a linked computer, in a dialog.
pub fn show_sessions(link: &LinkView, window: &mut Window, cx: &mut App) {
    let through = Through::from(link);
    let title: SharedString = format!("Sessions on {}", link.label).into();
    let view = cx.new(|cx| Sessions::new(through, cx));
    let about = "Read only, as that computer sends them. Agents here work there through their own tools, within the link's access.";
    let named = title.clone();
    let content = move |dialog: &Handle, _: &mut Window, _: &mut App| div().child(Header::new(dialog).title(title.clone()).description(about)).child(body().child(view.clone()));
    wide(Dialog::new(content), 40., window).name(named).open(window, cx);
}

struct Sessions {
    through: Through,
    list: Held<Vec<RemoteSession>>,
    open: Option<Entity<Pane>>,
    /// Kept while the list shows.
    _reads: Option<Rc<()>>,
    _hears: Subscription,
}

impl Sessions {
    fn new(through: Through, cx: &mut Context<Sessions>) -> Sessions {
        let list = data::sessions(&through.id, cx);
        let hears = query::watch(&list, cx);
        Sessions { _reads: Some(pressure::watch(&through.id, cx)), through, list, open: None, _hears: hears }
    }

    fn read(&mut self, session: &RemoteSession, window: &mut Window, cx: &mut Context<Sessions>) {
        let (through, id, title) = (self.through.clone(), session.id.clone(), session.name().to_string());
        (self.open, self._reads) = (Some(cx.new(|cx| Pane::new(through, id, title.into(), window, cx))), None);
        cx.notify();
    }
}

impl Render for Sessions {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Sessions>) -> impl IntoElement {
        let label = self.through.label.clone();
        if let Some(pane) = &self.open {
            let back = small("back", Variant::Ghost, format!("← All sessions on {label}")).on_click(cx.listener(|this, _, _, cx| {
                (this.open, this._reads) = (None, Some(pressure::watch(&this.through.id, cx)));
                cx.notify();
            }));
            return div().flex().flex_col().gap(px(8.)).child(div().flex().child(back)).child(pane.clone()).into_any_element();
        }
        let secondary = look(cx).text_secondary;
        let line = |words: String| sm().text_color(secondary).child(words);
        let Some(list) = self.list.data(cx).cloned() else {
            return match self.list.error(cx) {
                Some(error) => line(error.to_string()).id("unread").role(Role::Alert).into_any_element(),
                None => status("reading", line(format!("Reading from {label}…"))).into_any_element(),
            };
        };
        if list.is_empty() {
            return line(format!("No sessions on {label} yet.")).into_any_element();
        }
        let muted = look(cx).surface_muted;
        let listed = list.iter().enumerate().map(|(index, session)| {
            let focus = kept_focus(("session-focus", index), window, cx);
            let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., 1., cx));
            let picked = session.clone();
            let title = div()
                .flex()
                .w_full()
                .items_center()
                .gap(px(8.))
                .child(text(truncated(session.name().to_string()), 500, 14., 20.).flex_1())
                .when(session.started, |row| row.child(Badge::new("started", "Started from here").tone(Tone::Info).small()));
            let open = base::Button::new("open")
                .accessibility_label(session.name().to_string())
                .track_focus(&focus)
                .on_click(cx.listener(move |this, _, window, cx| this.read(&picked, window, cx)))
                .relative()
                .flex()
                .flex_col()
                .w_full()
                .items_start()
                .gap(px(2.))
                .px(px(12.))
                .py(px(8.))
                .hover(move |style| style.bg(muted))
                .child(title)
                .when(!session.folder.is_empty(), |row| row.child(short_note(session.folder.clone(), cx).w_full()))
                .children(ring);
            div().id(("session", index)).flex_none().child(open)
        });
        let listed = listed.collect();
        rows("sessions", format!("Sessions on {label}"), listed, cx).max_h(px(384.)).overflow_y_scroll().into_any_element()
    }
}

/// An event of a followed session, as `linked_hosts_follow` sends it.
#[derive(Deserialize)]
struct Heard {
    follow: String,
    event: String,
    data: String,
}

enum Connecting {
    Idle,
    Busy,
    Opened,
    Failed(SharedString),
}

/// One session of a linked computer, read only: its prompts, answers, tool calls and turn ends as they come.
struct Pane {
    through: Through,
    session: String,
    title: SharedString,
    read: Held<(Lines, bool)>,
    /// What came since it was read.
    lines: Lines,
    working: Option<bool>,
    /// Why nothing more comes, empty while it does.
    closed: String,
    /// The follow the host answered with, empty until then.
    follow: String,
    connecting: Connecting,
    scroll: ScrollHandle,
    /// Kept while its session is followed.
    reads: Option<Rc<()>>,
    _hears: [Subscription; 3],
}

impl Pane {
    fn new(through: Through, session: String, title: SharedString, window: &mut Window, cx: &mut Context<Pane>) -> Pane {
        let read = data::records(&through.id, &session, cx);
        let hears = [
            query::watch(&read, cx),
            host::on(host_side::SESSION, cx, |this: &mut Pane, event: Heard, cx| {
                if !this.follow.is_empty() && event.follow == this.follow {
                    this.heard(&event.event, event.data, cx);
                }
            }),
            cx.on_release(|this, cx| unfollow(std::mem::take(&mut this.follow), cx)),
        ];
        let (id, followed) = (through.id.clone(), session.clone());
        let follow = host::call(move |app| async move { host_side::linked_hosts_follow(app.clone(), app.state(), id, vec![followed]).await }, cx);
        cx.spawn_in(window, async move |this, cx| {
            let follow = follow.await;
            let kept = this.update(cx, |this, cx| match &follow {
                Ok(follow) => this.follow = follow.clone(),
                Err(error) => this.heard("closed", error.clone(), cx),
            });
            // The view closed before the host answered: nobody else ends what it started.
            if let (Err(_), Ok(follow)) = (kept, follow) {
                let _ = cx.update(|_, cx| unfollow(follow, cx));
            }
        })
        .detach();
        let reads = Some(pressure::watch(&through.id, cx));
        Pane {
            through,
            session,
            title,
            read,
            lines: Lines::new(),
            working: None,
            closed: String::new(),
            follow: String::new(),
            connecting: Connecting::Idle,
            scroll: ScrollHandle::new(),
            reads,
            _hears: hears,
        }
    }

    fn heard(&mut self, event: &str, data: String, cx: &mut Context<Pane>) {
        match event {
            "updates" => {
                let (lines, working) = read_updates(&data, &self.session);
                self.lines.extend(lines);
                self.working = working.or(self.working);
            }
            "closed" | "bye" => {
                self.closed = if data.is_empty() { format!("{} stopped sending this session.", self.through.label) } else { data };
                self.reads = None;
            }
            "hello" => {
                self.closed.clear();
                self.reads = Some(pressure::watch(&self.through.id, cx));
            }
            _ => return,
        }
        cx.notify();
    }

    fn again(&mut self, cx: &mut Context<Pane>) {
        self.lines.clear();
        (self.working, self.closed, self.reads) = (None, String::new(), Some(pressure::watch(&self.through.id, cx)));
        self.read.update(cx, |read, cx| read.refetch(cx));
        cx.notify();
    }

    fn connect(&mut self, cx: &mut Context<Pane>) {
        self.connecting = Connecting::Busy;
        cx.notify();
        let id = self.through.id.clone();
        let opened = host::call(
            move |app| async move {
                let connection = host_side::linked_hosts_connect(app.state(), id).await?;
                let link = connection["link"].as_str().ok_or("That computer gave no link to open.")?;
                open_link(app.state(), String::new(), link.to_string()).await
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let opened = opened.await;
            let _ = this.update(cx, |this, cx| {
                this.connecting = match opened {
                    Ok(()) => Connecting::Opened,
                    Err(error) => Connecting::Failed(error.into()),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn transcript(&self, cx: &App) -> Vec<AnyElement> {
        let secondary = look(cx).text_secondary;
        let line = |words: SharedString| sm().text_color(secondary).child(words);
        if let Some(error) = self.read.error(cx) {
            return vec![problem("unread", error.clone(), cx).into_any_element()];
        }
        let Some(read) = self.read.data(cx) else { return vec![status("reading", line(format!("Reading from {}…", self.through.label).into())).into_any_element()] };
        let mut lines = read.0.clone();
        lines.extend(self.lines.iter().map(|(seq, line)| (*seq, line.clone())));
        if lines.is_empty() {
            return vec![line("Nothing in this session yet.".into()).into_any_element()];
        }
        lines.values().map(|line| transcript_line(line, cx).into_any_element()).collect()
    }
}

fn unfollow(follow: String, cx: &App) {
    if !follow.is_empty() {
        host::call(move |app| async move { host_side::linked_hosts_unfollow(app.state(), follow).await }, cx).detach();
    }
}

/// One line of a linked session: who, and what, as text.
fn transcript_line(line: &Line, cx: &App) -> Div {
    let look = look(cx);
    if line.kind == Kind::Turn {
        let why = if line.text.is_empty() || line.text == "end_turn" { String::new() } else { format!(" ({})", line.text) };
        return note(format!("Turn ended{why}"), cx).flex_none().border_t_1().border_color(look.border).pt(px(4.));
    }
    let (who, color) = match line.kind {
        Kind::User => ("Prompt", look.foreground),
        Kind::Agent => ("Agent", look.foreground),
        Kind::Tool => ("Tool", look.foreground),
        Kind::Title => ("Title", look.foreground),
        Kind::Error => ("Error", look.danger),
        Kind::Waits | Kind::Turn => ("Waiting", look.warning),
    };
    div().flex_none().flex().flex_col().gap(px(2.)).child(text(div(), 500, 12., 16.).text_color(look.text_secondary).child(who)).child(sm().text_color(color).child(line.text.clone()))
}

impl Render for Pane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Pane>) -> impl IntoElement {
        let look = look(cx).tokens.clone();
        let label = self.through.label.clone();
        let full = self.through.access == Access::Full;
        let working = self.working.unwrap_or_else(|| self.read.data(cx).is_some_and(|read| read.1));
        let busy = matches!(self.connecting, Connecting::Busy);
        let transcript = div()
            .id("transcript")
            .role(Role::Log)
            .aria_label(format!("Session on {label}"))
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .gap(px(8.))
            .max_h(px(384.))
            .min_h(px(96.))
            .overflow_y_scroll()
            .rounded(px(8.))
            .border_1()
            .border_color(look.border)
            .p(px(12.))
            .children(self.transcript(cx));
        let closed = (!self.closed.is_empty()).then(|| {
            let words = div().flex_1().min_w_0().child(format!("Not following now: {}", self.closed));
            let line = xs().text_color(look.text_secondary).flex().flex_wrap().items_center().gap(px(8.)).child(words);
            status("closed", line.child(small("again", Variant::Ghost, "Read again").on_click(cx.listener(|this, _, _, cx| this.again(cx)))))
        });
        let connect = small("connect", Variant::Secondary, if busy { "Connecting…" } else { "Connect to interact" })
            .disabled(!full || busy)
            .tooltip(if full { "Pairs this computer's browser with that computer, to use its sessions there." } else { "Only a link with full access connects in one step." })
            .on_click(cx.listener(|this, _, _, cx| this.connect(cx)));
        let place = format!("On {label}{}", if working { " · Working" } else { "" });
        let foot = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .rounded(px(8.))
            .border_1()
            .border_color(look.border)
            .bg(look.surface_muted)
            .px(px(12.))
            .py(px(8.))
            .child(text(div(), 500, 14., 20.).child("Read-only"))
            .child(status("place", short_note(place, cx).flex_1().min_w_0()))
            .child(connect);
        let how = (!full).then(|| {
            note(format!("To work in this session yourself, pair this device with {label}: make a pairing link in its Client access settings. Only a link with full access connects in one step."), cx)
        });
        let went = match &self.connecting {
            Connecting::Opened => Some(status("opened", note(format!("Opened a one-time pairing link for {label} in your browser. It works once, for five minutes."), cx)).into_any_element()),
            Connecting::Failed(reason) => Some(xs().id("failed").role(Role::Alert).text_color(look.danger).child(reason.clone()).into_any_element()),
            _ => None,
        };
        div()
            .id("linked-session")
            .role(Role::Region)
            .aria_label(format!("{} on {label}", self.title))
            .flex()
            .flex_col()
            .min_h_0()
            .gap(px(8.))
            .child(text(truncated(self.title.clone()), 500, 14., 20.))
            .child(transcript)
            .children(closed)
            .child(foot)
            .children(how)
            .children(went)
    }
}

/// The session an agent started on a linked computer, opened from the card under its call. It reads the list of
/// computers and that computer's sessions then, and never on a timer.
pub fn watch(started: LinkedCall, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| Watch::new(started, window, cx));
    let named = view.read(cx).title(cx);
    let content = move |dialog: &Handle, _: &mut Window, cx: &mut App| {
        let about = "Read only, as that computer sends it. The agent here works in it through its own tools, within the link's access.";
        div().child(Header::new(dialog).title(view.read(cx).title(cx)).description(about)).child(body().child(view.clone()))
    };
    wide(Dialog::new(content), 40., window).name(named).open(window, cx);
}

struct Watch {
    started: LinkedCall,
    hosts: Held<LinkedHostsView>,
    /// The computer's list, for the session's title.
    sessions: Option<Held<Vec<RemoteSession>>>,
    pane: Option<Entity<Pane>>,
    _hears: Vec<Subscription>,
}

impl Watch {
    fn new(started: LinkedCall, window: &mut Window, cx: &mut Context<Watch>) -> Watch {
        let hosts = data::view(cx);
        let hears = vec![cx.observe_in(&*hosts, window, |this: &mut Watch, _, window, cx| this.begin(window, cx))];
        let mut watch = Watch { started, hosts, sessions: None, pane: None, _hears: hears };
        watch.begin(window, cx);
        watch
    }

    fn link(&self, cx: &App) -> Option<Through> {
        link_named(&self.hosts.data(cx)?.links, &self.started.environment).map(Through::from)
    }

    fn title(&self, cx: &App) -> SharedString {
        let named = self.link(cx).map_or_else(|| self.started.environment.clone().into(), |link| link.label);
        format!("Session on {named}").into()
    }

    /// Reads the session once the link is known, and stops once it is not usable any more.
    fn begin(&mut self, window: &mut Window, cx: &mut Context<Watch>) {
        cx.notify();
        let on = self.hosts.data(cx).is_some_and(|view| view.enabled);
        let Some(link) = self.link(cx).filter(|_| on) else {
            (self.sessions, self.pane) = (None, None);
            return;
        };
        if self.pane.is_some() {
            return;
        }
        let list = data::sessions(&link.id, cx);
        self._hears.push(cx.observe(&*list, |this: &mut Watch, _, cx| this.named(cx)));
        self.sessions = Some(list);
        let session = self.started.session.clone();
        self.pane = Some(cx.new(|cx| Pane::new(link, session, "Session".into(), window, cx)));
        self.named(cx);
    }

    fn named(&mut self, cx: &mut Context<Watch>) {
        let list = self.sessions.as_ref().and_then(|list| list.data(cx).cloned());
        let title = list.and_then(|list| list.iter().find(|session| session.id == self.started.session).map(|session| session.name().to_string()));
        if let (Some(title), Some(pane)) = (title, &self.pane) {
            pane.update(cx, |pane, cx| {
                pane.title = title.into();
                cx.notify();
            });
        }
    }
}

impl Render for Watch {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Watch>) -> impl IntoElement {
        let line = sm().text_color(look(cx).text_secondary);
        let Some(view) = self.hosts.data(cx) else {
            return match self.hosts.error(cx) {
                Some(error) => line.child(error.clone()).id("unread").role(Role::Alert).into_any_element(),
                None => status("reading", line.child("Reading linked environments…")).into_any_element(),
            };
        };
        match &self.pane {
            Some(pane) => pane.clone().into_any_element(),
            None if !view.enabled => line.child("Linked environments are off here. Turn them on in Settings → Environments → Linked environments to watch this session.").into_any_element(),
            None => line.child(format!("{} is no longer linked here.", self.started.environment)).into_any_element(),
        }
    }
}
