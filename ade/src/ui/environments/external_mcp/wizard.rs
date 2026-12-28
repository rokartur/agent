//! The wizard: App, Access, Connect (`UseInAnotherApp`). A code lives in it while it is open, and nowhere else.

use std::rc::Rc;
use std::time::Duration;

use ade_host::client_access::{self as access_side, ClientAccessView, PairingTicket};
use ade_host::external_mcp::{self as host_side, ExternalMcpView, LevelView};
use ade_host::linked_hosts::Access;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, FocusHandle, Role, SharedString, Stateful, Subscription, Task, Window, base, div, px};

use super::model::{APPS, Gate, McpApp, OTHER_STEPS, Reach, clock, gate, handoff_action, reach_problem, reaches, starting_reach, tool_count, tools};
use super::settings::{WIZARD_TITLE, view};
use super::views::{Card, Levels, card, copy_line, copy_row, emphasized, heading, levels, numbered, pending_list, problem_line, stack};
use crate::clipboard;
use crate::host;
use crate::look::{look, mono_family, page_width, radius, text};
use crate::query::Held;
use crate::ui::environments::client_access;
use crate::ui::environments::model::now_ms;
use crate::ui::environments::parts::{about, footer, kept_focus, note, open_link, problem, small, status, wide, words, xs};
use crate::ui::icons::brand;
use crate::ui::kit::alert::{self, Alert};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::{focus_ring, focus_visible};
use crate::ui::nav::{Go, Page, go};

/// What the wizard is set up for: one of the apps with a known way in, or any other.
#[derive(Clone, Copy, PartialEq)]
enum Choice {
    App(&'static McpApp),
    Other,
}

/// A code the wizard made: for which level and which address. Another level or address needs another code.
struct Minted {
    ticket: PairingTicket,
    level: Access,
    origin: String,
    /// Client access listed it once: only then does its absence say that it was used.
    listed: bool,
}

type Leave = Rc<dyn Fn(&mut Window, &mut App)>;
type Review = Rc<dyn Fn(String, &mut Window, &mut App)>;

struct Wizard {
    dialog: Option<Handle>,
    access: Held<ClientAccessView>,
    mcp: Held<ExternalMcpView>,
    manage: Leave,
    review: Review,
    step: usize,
    choice: Option<Choice>,
    picked: Option<Access>,
    origin: Option<String>,
    another_way: bool,
    /// What was copied last: "url", "message", "code", or a command.
    copied: String,
    minted: Option<Minted>,
    /// Client access is being turned on, or a code made.
    busy: bool,
    error: SharedString,
    _follow: Task<()>,
    _ticks: Task<()>,
    _hears: [Subscription; 2],
}

/// The wizard from the command palette: what is connected, and what waits, is in the settings.
pub fn use_in_another_app(window: &mut Window, cx: &mut App) {
    let settings = |window: &mut Window, cx: &mut App| go(Go::Page(Page::Settings(Some("Sharing & access".into()))), window, cx);
    open(Rc::new(settings), Rc::new(move |_, window, cx| settings(window, cx)), window, cx);
}

/// `manage` shows the list of connected clients, `review` opens a sign-in that waits.
pub fn open(manage: Leave, review: Review, window: &mut Window, cx: &mut App) {
    let wizard = cx.new(|cx| Wizard::new(manage, review, cx));
    let inside = wizard.clone();
    let content = move |dialog: &Handle, _: &mut Window, _: &mut App| div().child(Header::new(dialog).title(WIZARD_TITLE)).child(body().child(inside.clone()));
    let dialog = wide(Dialog::new(content), 34., window).name(WIZARD_TITLE).open(window, cx);
    wizard.update(cx, |wizard, _| wizard.dialog = Some(dialog));
}

impl Wizard {
    fn new(manage: Leave, review: Review, cx: &mut Context<Wizard>) -> Wizard {
        let (access, mcp) = (client_access::view(cx), view(cx));
        let hears = [
            cx.observe(&*access, |this: &mut Wizard, access, cx| {
                if let (Some(minted), Some(view)) = (&mut this.minted, access.read(cx).data.clone()) {
                    minted.listed |= view.pairings.iter().any(|pairing| pairing.id == minted.ticket.id);
                }
                this.follow(cx);
                cx.notify();
            }),
            cx.observe(&*mcp, |_, _, cx| cx.notify()),
        ];
        Wizard {
            dialog: None,
            access,
            mcp,
            manage,
            review,
            step: 0,
            choice: None,
            picked: None,
            origin: None,
            another_way: false,
            copied: String::new(),
            minted: None,
            busy: false,
            error: SharedString::default(),
            _follow: Task::ready(()),
            _ticks: Task::ready(()),
            _hears: hears,
        }
    }

    fn follow(&mut self, cx: &mut Context<Wizard>) {
        self._follow = self.access.data(cx).map_or(Task::ready(()), |view| client_access::follow(view, cx));
    }

    fn app(&self) -> Option<&'static McpApp> {
        match self.choice {
            Some(Choice::App(app)) => Some(app),
            _ => None,
        }
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        if let Some(dialog) = &self.dialog {
            dialog.close(window, cx);
        }
    }

    fn copy(&mut self, what: String, words: String, cx: &mut Context<Wizard>) {
        let done = clipboard::copy(words, cx);
        self.copied = if done { what } else { String::new() };
        self.error = if done { "" } else { "Could not copy. Select the text and copy it yourself." }.into();
        cx.notify();
    }

    fn turn_on(&mut self, cx: &mut Context<Wizard>) {
        self.busy = true;
        cx.notify();
        let turned = host::call(|app| async move { access_side::client_access_enable(app.clone(), app.state(), true).await }, cx);
        cx.spawn(async move |this, cx| {
            let turned = turned.await;
            let _ = this.update(cx, |this, cx| {
                (this.busy, this.error) = (false, SharedString::default());
                match turned {
                    Ok(view) => client_access::show(view, cx),
                    Err(error) => {
                        this.error = error.into();
                        client_access::reread(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Makes a code. It is the only one that works: an earlier one, for another level or address, is cancelled.
    fn mint(&mut self, level: Access, reach: Reach, cx: &mut Context<Wizard>) {
        self.busy = true;
        cx.notify();
        let earlier = self.minted.as_ref().map(|minted| minted.ticket.id.clone());
        let label = self.app().map_or("MCP app", |app| app.name).to_string();
        let address = (!reach.local).then(|| reach.origin.clone());
        let made = host::call(
            move |app| async move {
                if let Some(id) = earlier {
                    let _ = access_side::client_access_cancel_pairing(app.clone(), app.state(), id).await;
                }
                host_side::external_mcp_pair(app, label, level, address).await
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| {
                (this.busy, this.error) = (false, SharedString::default());
                match made {
                    Ok(ticket) => {
                        this.minted = Some(Minted { ticket, level, origin: reach.origin, listed: false });
                        this.copied.clear();
                        this.count(cx);
                    }
                    Err(error) => this.error = error.into(),
                }
                client_access::reread(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Draws again every second: a code's time left counts down.
    fn count(&mut self, cx: &mut Context<Wizard>) {
        self._ticks = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
    }

    fn steps(&self, window: &mut Window, cx: &mut Context<Wizard>) -> impl IntoElement + use<> {
        let look = look(cx).tokens.clone();
        let steps = ["App", "Access", "Connect"].into_iter().enumerate().map(|(at, label)| {
            let (current, off) = (at == self.step, at > self.step);
            let focus = kept_focus(("step-focus", at), window, cx);
            let ring = (!off && focus_visible(&focus, window)).then(|| focus_ring(radius::MD, 0., 1., cx));
            let muted = look.surface_muted;
            let name = format!("{}. {label}", at + 1);
            let step = text(div(), if current { 500 } else { 400 }, 14., 20.)
                .id(("step", at))
                .role(Role::Button)
                .aria_label(name.clone())
                .relative()
                .rounded(radius::MD)
                .px(px(8.))
                .py(px(4.))
                .text_color(if current { look.foreground } else { look.text_secondary })
                .child(name)
                .children(ring);
            let step = if off {
                step.opacity(0.5)
            } else {
                step.track_focus(&focus.clone().tab_stop(true)).cursor_pointer().hover(move |style| style.bg(muted)).on_click(cx.listener(move |this, _, _, cx| {
                    this.step = at;
                    cx.notify();
                }))
            };
            let before = (at > 0).then(|| text(div(), 400, 14., 20.).text_color(look.text_secondary).child("›"));
            div().flex().items_center().gap(px(4.)).children(before).child(step)
        });
        let steps: Vec<_> = steps.collect();
        div().id("steps").role(Role::List).aria_label("Steps").flex().items_center().gap(px(4.)).children(steps)
    }

    /// A card of the first step, pressed while it is the choice.
    fn pressed(&self, id: SharedString, name: &'static str, choice: Choice, window: &mut Window, cx: &mut Context<Wizard>) -> Stateful<Div> {
        let focus: FocusHandle = kept_focus(id.clone(), window, cx);
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::LG, 1., 1., cx));
        let chosen = self.choice == Some(choice);
        let look = look(cx).tokens.clone();
        let muted = look.surface_muted;
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(name)
            .aria_toggled(chosen.into())
            .track_focus(&focus.clone().tab_stop(true))
            .relative()
            .rounded(radius::LG)
            .border_1()
            .border_color(if chosen { look.accent } else { look.border })
            .when(chosen, |card| card.bg(muted))
            .hover(move |style| style.bg(muted))
            .cursor_pointer()
            .children(ring)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.choice = Some(choice);
                cx.notify();
            }))
    }

    fn which(&self, window: &mut Window, cx: &mut Context<Wizard>) -> Div {
        let columns = if page_width(window, cx) >= 640. { 4 } else { 3 };
        let muted = look(cx).surface_muted;
        let cards = APPS.iter().map(|app| {
            let mark = match app.brand {
                Some(mark) => brand(mark, 32.).into_any_element(),
                None => text(div(), 500, 14., 20.).flex().size(px(32.)).items_center().justify_center().rounded(radius::MD).bg(muted).child(app.name[..1].to_string()).into_any_element(),
            };
            self.pressed(app.id.into(), app.name, Choice::App(app), window, cx)
                .flex()
                .flex_col()
                .min_w_0()
                .items_center()
                .gap(px(8.))
                .px(px(4.))
                .py(px(12.))
                .child(mark)
                .child(text(div(), 500, 12., 16.).max_w_full().truncate().child(app.name))
        });
        let cards: Vec<_> = cards.collect();
        let other = text(self.pressed("other".into(), "Something else…", Choice::Other, window, cx), 500, 14., 20.).w_full().px(px(12.)).py(px(10.)).child("Something else…");
        stack(12.).child(heading("Which app?")).child(div().grid().grid_cols(columns).gap(px(8.)).children(cards)).child(other)
    }

    fn may(&self, mcp: &ExternalMcpView, level: Option<&LevelView>, window: &mut Window, cx: &mut Context<Wizard>) -> Div {
        let title: SharedString = match self.app() {
            Some(app) => format!("What can {} do?", app.name).into(),
            None => "What can the app do?".into(),
        };
        let this = cx.weak_entity();
        let offered: Vec<_> = mcp.levels.iter().map(|level| level.level).collect();
        let options = Levels {
            name: title.clone(),
            levels: mcp.levels.iter().map(|level| (level.title.clone(), level.description.clone(), Some(tools(tool_count(mcp, level))))).collect(),
            chosen: level.and_then(|level| offered.iter().position(|offered| *offered == level.level)),
            off: false,
        };
        let pick = move |at: usize, _: &mut Window, cx: &mut App| {
            let level = offered[at];
            let _ = this.update(cx, |this, cx| {
                this.picked = Some(level);
                cx.notify();
            });
        };
        let fixed = "A thread the app starts keeps the level's permission mode as its limit, and the app acts only on threads within it. No level lets an app approve an action. The level is fixed when the app signs in: to change it, revoke the app and connect it again.";
        stack(12.).child(heading(title)).child(levels(options, pick, window, cx)).child(note(fixed, cx))
    }

    fn row(&self, id: &'static str, label: &'static str, value: &str, cx: &mut Context<Wizard>) -> Div {
        let words = value.to_string();
        copy_row(id, label, value, self.copied == id, cx.listener(move |this, _, _, cx| this.copy(id.into(), words.clone(), cx)), cx)
    }

    /// The one-time code that approves a sign-in at `level`. It is made on the click, and never copied by itself.
    fn code(&self, level: &LevelView, reach: &Reach, access: &ClientAccessView, cx: &mut Context<Wizard>) -> Div {
        // A code for another level or address is not the one to type: it is not shown, and the next one replaces it.
        let minted = self.minted.as_ref().filter(|minted| minted.level == level.level && minted.origin == reach.origin);
        let now = now_ms();
        let expired = minted.is_some_and(|minted| now >= minted.ticket.expires);
        let used = minted.is_some_and(|minted| minted.listed && !access.pairings.iter().any(|pairing| pairing.id == minted.ticket.id));
        let live = minted.filter(|_| !expired && !used);
        let (which, at) = (level.level, reach.clone());
        let get = small(
            "get-code",
            Variant::Secondary,
            if self.busy {
                "Getting code…"
            } else if minted.is_none() {
                "Get code"
            } else {
                "New code"
            },
        )
        .disabled(self.busy)
        .on_click(cx.listener(move |this, _, _, cx| this.mint(which, at.clone(), cx)));
        let title = text(div(), 400, 14., 20.).child(emphasized("Code to approve ", &level.title, "", cx));
        let top = div().flex().flex_wrap().items_center().justify_between().gap(px(8.)).child(title).when(live.is_none(), |top| top.child(get));
        let part = stack(6.).child(top);
        match live {
            Some(minted) => {
                let left = format!("Expires {} · one use · type it on the sign-in page the app opens", clock(minted.ticket.expires, now));
                part.child(self.row("code", "Code", &minted.ticket.code, cx)).child(status("left", note(left, cx)))
            }
            None if minted.is_some() => {
                let over = if expired { "The code expired." } else { "This code no longer works: an app signed in with it, or it was cancelled." };
                part.child(status("over", note(over, cx)))
            }
            None => part,
        }
        .when(!self.error.is_empty(), |part| part.child(problem_line(self.error.clone(), cx)))
    }

    /// Hands the app the address: copies what it needs, then opens its page.
    fn hand_off(&mut self, app: &McpApp, url: &str, window: &mut Window, cx: &mut Context<Wizard>) {
        let Some(action) = handoff_action(app, url) else { return };
        self.copied.clear();
        if let Some(words) = action.copy {
            let what = if app.message(url).is_some() { "message" } else { "url" };
            self.copy(what.into(), words, cx);
            // The app opens only once the copy landed, so it never gets an older clipboard.
            if self.copied.is_empty() {
                self.error = "Could not copy. Use Set up another way.".into();
                return;
            }
        }
        self.error = SharedString::default();
        open_link(action.link, "Could not open the link.", window, cx);
        cx.notify();
    }

    fn connect(&self, access: &ClientAccessView, level: &LevelView, window: &mut Window, cx: &mut Context<Wizard>) -> Div {
        let app = self.app();
        let list = reaches(access);
        let reach = list.iter().find(|reach| reach.usable && Some(&reach.origin) == self.origin.as_ref()).or_else(|| starting_reach(&list, app));
        let wrong = reach_problem(app, reach);
        let can = reach.filter(|_| wrong.is_empty());
        let by_hand = self.another_way || app.is_none();
        let of = list.len();
        let places = (of > 1).then(|| {
            let places = list.iter().enumerate().map(|(at, option)| {
                let (this, origin) = (cx.weak_entity(), option.origin.clone());
                let chosen = Some(&option.origin) == reach.map(|reach| &reach.origin);
                let place = Card { at, of, chosen, off: !option.usable, name: option.label.clone().into(), pad: 6. };
                let choose = move |_: &mut Window, cx: &mut App| {
                    let _ = this.update(cx, |this, cx| {
                        this.origin = Some(origin.clone());
                        cx.notify();
                    });
                };
                card(place, choose, window, cx).when(!option.usable, |card| card.opacity(0.6)).child(text(div(), 400, 14., 20.).child(option.label.clone())).child(note(option.note, cx))
            });
            let places: Vec<_> = places.collect();
            let name = "Reach this computer via";
            stack(0.).child(heading(name)).child(base::RadioGroup::new("reaches").aria_label(name).flex().flex_col().gap(px(4.)).children(places))
        });
        let warned = (!wrong.is_empty()).then(|| {
            let title: SharedString = app.map_or("No address to give the app".into(), |app| format!("{} cannot reach this address", app.name).into());
            Alert::new("unreachable", alert::Tone::Warning).title(title).description(wrong.clone())
        });
        let quick = app.zip(can).filter(|_| !by_hand).map(|(app, reach)| {
            let under = (!app.note.is_empty()).then(|| note(app.note, cx));
            let part = stack(8.);
            match handoff_action(app, &reach.url) {
                Some(action) => {
                    let url = reach.url.clone();
                    let open = Button::new("hand-off").label(action.label).w_full().on_click(cx.listener(move |this, _, window, cx| this.hand_off(app, &url, window, cx)));
                    part.child(open).children(under)
                }
                None => {
                    let commands = app.commands(&reach.url).into_iter().enumerate().map(|(at, command)| {
                        let copied = self.copied == command;
                        let copy = {
                            let command = command.clone();
                            cx.listener(move |this, _, _, cx| this.copy(command.clone(), command.clone(), cx))
                        };
                        let line = xs().flex_1().min_w_0().font_family(mono_family(cx)).child(words(("command", at), command.clone(), cx));
                        let button = small("copy", Variant::Ghost, if copied { "Copied" } else { "Copy" }).name(format!("Copy {command}")).on_click(copy);
                        copy_line(cx).id(("run", at)).role(Role::ListItem).child(line).child(button)
                    });
                    let commands: Vec<_> = commands.collect();
                    let list = stack(4.).id("commands").role(Role::List).aria_label(format!("Commands for {}", app.name)).children(commands);
                    part.child(list).child(note(format!("Run these where {} runs. Agent runs none of them.", app.name), cx)).children(under)
                }
            }
        });
        let message = app.zip(reach).filter(|_| by_hand).and_then(|(app, reach)| app.message(&reach.url));
        let help = app.filter(|app| by_hand && !app.docs.is_empty()).map(|app| {
            let docs = app.docs;
            div().flex().child(small("help", Variant::Ghost, format!("{} help", app.name)).on_click(move |_, window, cx| open_link(docs.into(), "Could not open the link.", window, cx)))
        });
        let days = access.idle_days;
        let how = format!(
            "The app opens a sign-in page of this computer. Type the code there, or approve the sign-in in Agent, where it shows as waiting. Access through {} expires {days} {} after sign-in. You can revoke it sooner.",
            level.title,
            if days == 1 { "day" } else { "days" }
        );
        let another = app.map(|app| {
            let label = match (self.another_way, app.cloud()) {
                (false, _) => "Set up another way",
                (true, true) => "Back to one click",
                (true, false) => "Back to commands",
            };
            div().flex().child(small("another-way", Variant::Ghost, label).on_click(cx.listener(|this, _, _, cx| {
                this.another_way = !this.another_way;
                cx.notify();
            })))
        });
        let url = reach.map(|reach| self.row("url", "URL", &reach.url, cx));
        let message = message.map(|message| self.row("message", "Message", &message, cx));
        let code = can.map(|reach| self.code(level, reach, access, cx));
        stack(16.)
            .children(places)
            .children(warned)
            .children(quick)
            .children(url)
            .children(message)
            .when(by_hand, |part| part.child(numbered(app.map_or(OTHER_STEPS, |app| app.steps))))
            .when(app.is_none(), |part| part.child(note("Apps that require their own client ID cannot connect.", cx)))
            .children(help)
            .children(code)
            .child(note(how, cx))
            .children(another)
    }

    /// Why the wizard cannot run, and what to do about it.
    fn closed(&self, off: bool, title: &'static str, lines: Vec<String>, cx: &mut Context<Wizard>) -> Div {
        let on = off.then(|| {
            let label = if self.busy { "Turning on…" } else { "Turn on client access" };
            div().flex().child(Button::new("turn-on").label(label).disabled(self.busy).on_click(cx.listener(|this, _, _, cx| this.turn_on(cx))))
        });
        stack(12.)
            .child(text(div(), 500, 16., 24.).child(title))
            .children(lines.into_iter().filter(|line| !line.is_empty()).map(|line| about(line, cx)).collect::<Vec<_>>())
            .children(on)
            .when(!self.error.is_empty(), |part| part.child(problem("problem", self.error.clone(), cx)))
    }
}

impl Render for Wizard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Wizard>) -> impl IntoElement {
        let (Some(access), Some(mcp)) = (self.access.data(cx).cloned(), self.mcp.data(cx).cloned()) else {
            return div().child(super::settings::waiting(&self.access, &self.mcp, cx));
        };
        if let Gate::Closed { off, title, lines } = gate(&access, &mcp) {
            return self.closed(off, title, lines, cx);
        }
        let level = mcp.levels.iter().find(|level| Some(level.level) == self.picked).or(mcp.levels.first());
        let steps = self.steps(window, cx);
        let shown = match (self.step, level) {
            (0, _) => Some(self.which(window, cx)),
            (1, _) => Some(self.may(&mcp, level, window, cx)),
            (_, Some(level)) => Some(self.connect(&access, level, window, cx)),
            (_, None) => None,
        };
        let last = self.step == 2;
        let waiting = (last && !mcp.pending.is_empty()).then(|| {
            let this = cx.weak_entity();
            let review = move |request: &str, window: &mut Window, cx: &mut App| {
                let Ok(review) = this.update(cx, |this, cx| {
                    this.close(window, cx);
                    this.review.clone()
                }) else {
                    return;
                };
                review(request.into(), window, cx);
            };
            stack(8.).child(heading("Waiting for your approval")).child(pending_list(&mcp.pending, mcp.now, review, cx))
        });
        let manage = Button::new("manage").variant(Variant::Ghost).label("Manage access").on_click(cx.listener(|this, _, window, cx| {
            this.close(window, cx);
            (this.manage.clone())(window, cx);
        }));
        let back = Button::new("back").variant(Variant::Secondary).label("Back").on_click(cx.listener(|this, _, _, cx| {
            this.step = 0;
            cx.notify();
        }));
        let ready = if self.step == 0 { self.choice.is_some() } else { level.is_some() };
        let next = Button::new("next").label("Next").disabled(!ready).on_click(cx.listener(|this, _, _, cx| {
            this.another_way = this.choice == Some(Choice::Other);
            this.step += 1;
            cx.notify();
        }));
        let done = Button::new("done").label("Done").on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let buttons = footer().child(div().flex().flex_1().when(last, |part| part.child(manage))).when(self.step == 1, |row| row.child(back)).child(if last { done } else { next });
        stack(16.).child(steps).children(shown).children(waiting).child(buttons)
    }
}
