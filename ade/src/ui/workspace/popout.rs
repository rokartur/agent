//! A tab in a window of its own (`pop-out.tsx`). The window has a view of its own: a terminal's program and a page live
//! outside of it, a draft is saved before it moves. Closing the window gives the tab back.

use ade_core::layout::Tab;
use gpui_kit::prelude::*;
use gpui_kit::{AnyWindowHandle, Context, Entity, SharedString, StyleRefinement, WeakEntity, Window, WindowOptions, div, px, size};

use super::controls::drags_window;
use super::{Away, Issue, Workspace, new_terminal};
use crate::i18n::tr;
use crate::look::{look, page_width, radius, text};
use crate::ui::dock::layout::{self as panes, Region, tab_key};
use crate::ui::dock::view::title;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::overlay;
use crate::ui::nav::{self, Go, Shown};
use crate::ui::tabs::{self, Ask, TabView};
use crate::ui::{data, desktop, drafts, files, keys, thread};
use crate::{host, query};

impl Workspace {
    /// The window a conversation has of its own.
    pub fn window_of(&self, session: &str) -> Option<AnyWindowHandle> {
        self.away.iter().find(|away| away.owner.as_deref() == Some(session))?.window
    }

    /// The conversation goes to a window of its own, or comes back from it.
    pub fn toggle_window(&mut self, session: String, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer = false;
        if let Some(own) = self.window_of(&session) {
            let _ = own.update(cx, |root, window, cx| {
                if let Some(view) = pop_out(&root, cx) {
                    view.update(cx, |view, cx| view.give_back(window, cx));
                }
            });
            return;
        }
        if !Self::thread_windows(cx) {
            return;
        }
        let chat = self.chat_id().as_ref() == Some(&session) && !self.away.iter().any(|away| away.tab == Tab::Chat);
        self.detach(if chat { Tab::Chat } else { panes::lane(&session) }, window, cx);
    }

    /// Opens a window with `tab`, which leaves the panes; the page of a browser stays where it is.
    pub fn detach(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(before), key) = (self.panes.clone(), tab_key(&tab)) else { return };
        let owner = self.place(&tab).cloned();
        let conversation = matches!(tab, Tab::Chat | Tab::Lane { .. });
        if conversation && (owner.is_none() || !Self::thread_windows(cx)) || self.away.iter().any(|away| tab_key(&away.tab) == key) {
            return;
        }
        if let Some(owner) = owner.as_ref().filter(|owner| conversation && self.window_of(&owner.id).is_some()) {
            return self.toggle_window(owner.id.clone(), window, cx);
        }
        let after = if matches!(tab, Tab::Browser { .. }) { before.clone() } else { before.remove(&key) };
        let label = ade_host::window::next_pop_out();
        let owner_id = owner.as_ref().map(|owner| owner.id.clone());
        self.away.push(Away {
            tab: tab.clone(),
            origin: panes::Origin { before, after: after.clone() },
            thread: self.chat_id(),
            owner: owner_id.clone().filter(|_| conversation),
            label: label.clone(),
            window: None,
            terminal: None,
        });
        self.issue = None;
        self.change(after, cx);
        let saved = drafts::flush(cx);
        let main = cx.weak_entity();
        let main_window = window.window_handle();
        cx.spawn_in(window, async move |this, cx| {
            let opened = async {
                saved.await?;
                let of = (tab.clone(), owner_id);
                let opening = cx.update(|_, cx| {
                    let bounds = gpui_kit::Bounds::centered(None, size(px(720.), px(560.)), cx);
                    let options = WindowOptions { window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)), ..crate::window_options(cx) };
                    let choice = look(cx).choice.clone();
                    gpui_kit::open_window(options, cx, move |window, cx| {
                        crate::look::install(choice, window, cx);
                        host::opened(&label, window, cx);
                        cx.new(|cx| PopOut::new(of.0, of.1, main, main_window, window, cx))
                    })
                });
                opening.map_err(|error| error.to_string())?.await.map_err(|error| error.to_string())
            };
            let opened = opened.await;
            let _ = this.update(cx, |workspace, cx| {
                let Some(at) = workspace.away.iter().position(|away| tab_key(&away.tab) == tab_key(&tab)) else { return };
                match opened {
                    Ok(window) => workspace.away[at].window = Some(window.0),
                    Err(error) => {
                        let away = workspace.away.remove(at);
                        workspace.edit(|panes| panes.restore(tab.clone(), Some(&away.origin)), cx);
                        workspace.issue = Some(Issue::Pop(tab, format!("Could not open a separate window. {error}").into()));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The window of `tab` closed: the tab is back where it was, with the terminal its window had opened.
    fn returned(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let Some(at) = self.away.iter().position(|away| away.tab == tab) else { return };
        let away = self.away.remove(at);
        if self.return_to_panel(away.thread.as_ref(), &away.tab, &away.origin, cx) {
            if let Some(terminal) = away.terminal {
                self.edit(|panes| panes.add_terminal(&terminal, Region::Bottom), cx);
            }
            return;
        }
        // Another thread may have come to the chat while this one was away; its lane or chat shows it again.
        self.edit(
            |panes| {
                let panes = panes.restore(away.tab, Some(&away.origin));
                match away.terminal {
                    Some(terminal) => panes.add_terminal(&terminal, Region::Bottom),
                    None => panes,
                }
            },
            cx,
        );
        cx.notify();
    }

    /// The window of a conversation shows a terminal: its program ends when neither window has it any more.
    fn host_terminal(&mut self, tab: &Tab, terminal: String) {
        if let Some(away) = self.away.iter_mut().find(|away| away.tab == *tab) {
            away.terminal = Some(terminal);
        }
    }
}

/// The view of a window opened by `detach`.
fn pop_out(root: &gpui_kit::AnyView, cx: &gpui_kit::App) -> Option<Entity<PopOut>> {
    if let Ok(view) = root.clone().downcast::<PopOut>() {
        return Some(view);
    }
    root.clone().downcast::<gpui_kit::component::Root>().ok()?.read(cx).view().clone().downcast().ok()
}

pub struct PopOut {
    tab: Tab,
    session: Option<String>,
    main: WeakEntity<Workspace>,
    main_window: AnyWindowHandle,
    list: query::Held<Vec<ade_host::window::SessionInfo>>,
    view: Option<TabView>,
    panel: Option<(Tab, TabView)>,
    terminal: Option<(String, TabView)>,
    show_terminal: bool,
    details: Option<Entity<thread::Details>>,
    problem: SharedString,
    returning: bool,
}

impl PopOut {
    fn new(tab: Tab, session: Option<String>, main: WeakEntity<Workspace>, main_window: AnyWindowHandle, window: &mut Window, cx: &mut Context<PopOut>) -> PopOut {
        let shown = cx.new(|_| Shown { session: session.clone(), ..Shown::default() });
        let this = cx.weak_entity();
        nav::serve(window, shown, cx, move |to, window, cx| {
            let _ = this.update(cx, |pop, cx| pop.go(to, window, cx));
        });
        let list = data::sessions(cx);
        query::watch(&list, cx).detach();
        desktop::hears_paste(window, cx).detach();
        // The other commands are the main window's; a tab that is no conversation has none.
        let own = |id: &str| {
            matches!(id, "ade::PopOutTab" | "ade::ThreadDetails" | "ade::TogglePanel" | "terminal::ToggleTerminal" | "ade::ReviewChanges" | "ade::PickModel") || id.starts_with("modelPicker.")
        };
        let conversation = matches!(tab, Tab::Chat | Tab::Lane { .. });
        let others: Vec<_> = keys::commands(cx).iter().map(|spec| spec.id.clone()).filter(|id| !conversation || !own(id)).collect();
        keys::skip(window, others, cx);
        // Nobody else is told of a window that is gone.
        cx.on_release(|pop, cx| {
            let (tab, main, saved) = (pop.tab.clone(), pop.main.clone(), drafts::flush(cx));
            // The view that takes the tab over reads the draft again: it has to be the last one.
            cx.spawn(async move |cx| {
                let _ = saved.await;
                let _ = main.update(cx, |workspace, cx| workspace.returned(tab, cx));
            })
            .detach();
        })
        .detach();
        let view = (!matches!(tab, Tab::Browser { .. })).then(|| tabs::open(&tab, session.as_deref(), window, cx)).flatten();
        if let Some(view) = &view {
            view.show(true, window, cx);
            view.focus(cx).focus(window, cx);
        }
        PopOut { tab, session, main, main_window, list, view, panel: None, terminal: None, show_terminal: false, details: None, problem: SharedString::default(), returning: false }
    }

    fn conversation(&self) -> bool {
        matches!(self.tab, Tab::Chat | Tab::Lane { .. })
    }

    /// The tab goes back and the main window comes to the front with it.
    pub fn give_back(&mut self, window: &mut Window, cx: &mut Context<PopOut>) {
        if std::mem::replace(&mut self.returning, true) {
            return;
        }
        self.problem = SharedString::default();
        let (saved, main, main_window, key) = (drafts::flush(cx), self.main.clone(), self.main_window, tab_key(&self.tab));
        cx.spawn_in(window, async move |this, cx| {
            if let Err(error) = saved.await {
                let _ = this.update(cx, |pop, cx| {
                    pop.returning = false;
                    pop.problem = format!("Could not return this tab to the main window. {error}").into();
                    cx.notify();
                });
                return;
            }
            let _ = cx.update(|window, cx| {
                window.remove_window();
                cx.defer(move |cx| {
                    let _ = main_window.update(cx, |_, window, cx| {
                        window.activate_window();
                        let _ = main.update(cx, |workspace, cx| workspace.focus_tab(&key, cx));
                    });
                });
            });
        })
        .detach();
    }

    fn show_panel(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<PopOut>) {
        if self.panel.as_ref().is_some_and(|(shown, _)| *shown == tab) {
            return;
        }
        self.panel = tabs::open(&tab, self.session.as_deref(), window, cx).map(|view| {
            view.show(true, window, cx);
            (tab, view)
        });
        cx.notify();
    }

    fn toggle_panel(&mut self, window: &mut Window, cx: &mut Context<PopOut>) {
        if self.panel.take().is_none() {
            self.show_panel(Tab::Diff, window, cx);
        }
        cx.notify();
    }

    fn toggle_details(&mut self, window: &mut Window, cx: &mut Context<PopOut>) {
        let session = self.session.clone();
        self.details = if self.details.is_some() { None } else { session.map(|session| cx.new(|cx| thread::Details::new(session, window, cx))) };
        cx.notify();
    }

    fn toggle_terminal(&mut self, window: &mut Window, cx: &mut Context<PopOut>) {
        self.show_terminal = !self.show_terminal;
        if self.terminal.is_none() {
            let id = new_terminal(self.session.as_deref());
            let (tab, own) = (self.tab.clone(), id.clone());
            let _ = self.main.update(cx, |workspace, _| workspace.host_terminal(&tab, own));
            self.terminal = tabs::open(&panes::terminal(&id), self.session.as_deref(), window, cx).map(|view| (id, view));
        }
        let front = if self.show_terminal { self.terminal.as_ref().map(|(_, view)| view) } else { self.view.as_ref() };
        if let Some((_, view)) = &self.terminal {
            view.show(self.show_terminal, window, cx);
        }
        if let Some(view) = front {
            view.focus(cx).focus(window, cx);
        }
        cx.notify();
    }

    /// The window has a few places of its own; for the others the main window comes to the front.
    fn go(&mut self, to: Go, window: &mut Window, cx: &mut Context<PopOut>) {
        if files::dialog::gives_way(&to) {
            files::dialog::close(window, cx);
        }
        match to {
            Go::ThreadWindow(_) => self.give_back(window, cx),
            Go::Details if self.conversation() => self.toggle_details(window, cx),
            Go::Problem(text) => {
                self.problem = text;
                cx.notify();
            }
            Go::Diff { request, .. } if self.conversation() => {
                self.show_panel(Tab::Diff, window, cx);
                if let Some((_, view)) = &self.panel {
                    view.ask(Ask::Diff(request), window, cx);
                }
            }
            Go::Tab(tab @ (Tab::Diff | Tab::Files | Tab::Overview)) if self.conversation() => {
                self.details = None;
                self.show_panel(tab, window, cx);
            }
            Go::Insert { session, insert } if self.session.as_ref() == Some(&session) => {
                if let Some(view) = &self.view {
                    view.ask(Ask::Insert(insert), window, cx);
                }
            }
            Go::CloseTab(_) | Go::RemoveTab(_) => window.remove_window(),
            Go::Command(command) => match command.as_ref() {
                "ade::PopOutTab" => self.give_back(window, cx),
                "ade::ThreadDetails" if self.conversation() => self.toggle_details(window, cx),
                "ade::TogglePanel" if self.conversation() => self.toggle_panel(window, cx),
                "terminal::ToggleTerminal" if self.conversation() => self.toggle_terminal(window, cx),
                "ade::ReviewChanges" if self.conversation() => self.show_panel(Tab::Diff, window, cx),
                _ => {
                    if let Some(view) = &self.view {
                        view.ask(Ask::Command(command), window, cx);
                    }
                }
            },
            Go::FileShown { .. } | Go::AgentTabs { .. } => {}
            other => {
                let main = self.main.clone();
                let _ = self.main_window.update(cx, |_, window, cx| {
                    window.activate_window();
                    let _ = main.update(cx, |workspace, cx| workspace.go(other, window, cx));
                });
            }
        }
    }

    fn header(&self, name: SharedString, buttons: bool, cx: &mut Context<PopOut>) -> impl IntoElement + use<> {
        let border = look(cx).border_subtle;
        let bar = drags_window(div().id("pop-out-bar")).flex().flex_none().items_center().h(px(40.)).gap(px(8.)).border_b_1().border_color(border).pr(px(12.)).pl(px(if cfg!(target_os = "macos") {
            90.
        } else {
            12.
        }));
        let tool = |id: &'static str, label: &str, glyph: &str, pressed: bool, cx: &gpui_kit::App| {
            let pressed_back = look(cx).foreground.opacity(0.09);
            Button::new(id).size_of(Size::Sm).variant(Variant::Ghost).name(tr(label, cx)).pressed(pressed).when(pressed, |button| button.bg(pressed_back)).child(icon(glyph, 16.))
        };
        text(bar, 400, 14., 20.)
            .child(div().flex_1().min_w_0().truncate().child(name))
            .when(buttons, |bar| {
                bar.child(tool("terminal", "Toggle terminal", "square-terminal", self.show_terminal, cx).on_click(cx.listener(|pop, _, window, cx| pop.toggle_terminal(window, cx))))
                    .child(tool("details", "Toggle thread details panel", "square-menu", self.details.is_some(), cx).on_click(cx.listener(|pop, _, window, cx| pop.toggle_details(window, cx))))
                    .child(tool("panel", "Toggle right panel", "panel-right", self.panel.is_some(), cx).on_click(cx.listener(|pop, _, window, cx| pop.toggle_panel(window, cx))))
            })
            .child(Button::new("return").size_of(Size::Sm).variant(Variant::Ghost).child(tr("Return to main window", cx)).on_click(cx.listener(|pop, _, window, cx| pop.give_back(window, cx))))
    }

    fn body(&self, narrow: bool, cx: &mut Context<PopOut>) -> gpui_kit::AnyElement {
        let fill = || StyleRefinement::default().size_full();
        let border = look(cx).border;
        let message = |said: SharedString| text(div().id("message").role(gpui_kit::Role::Status).p(px(16.)), 400, 14., 20.).child(said).into_any_element();
        if matches!(self.tab, Tab::Browser { .. }) {
            let back = Button::new("view-browser")
                .size_of(Size::Sm)
                .variant(Variant::Secondary)
                .child(tr("Return to main window to view browser", cx))
                .on_click(cx.listener(|pop, _, window, cx| pop.give_back(window, cx)));
            let page = div().size_full().flex().flex_col().items_center().justify_center().gap(px(12.)).p(px(16.));
            return text(page, 400, 14., 20.).child(tr("This browser tab is in the main window", cx)).child(back).into_any_element();
        }
        let known = self.session.as_ref().is_none_or(|id| data::sessions_hold(&self.list, id, cx));
        if !known && !matches!(self.tab, Tab::Terminal { .. }) {
            return message(tr(if self.list.data(cx).is_none() { "Opening session…" } else { "This session is unavailable. Close this window and reopen the session from the sidebar." }, cx));
        }
        let Some(view) = &self.view else { return message(tr("Select a session", cx)) };
        let main = div().flex().flex_col().flex_1().min_w_0().child(div().data("tab-content", "chat").flex_1().min_h_0().child(view.view().cached(fill()))).children(
            self.terminal.as_ref().filter(|_| self.show_terminal).map(|(id, terminal)| {
                div().data("tab-content", format!("terminal:{id}")).flex_none().h(gpui_kit::relative(0.4)).border_t_1().border_color(border).child(terminal.view().cached(fill()))
            }),
        );
        let panel = self.panel.as_ref().map(|(shown, view)| {
            let back = look(cx).background;
            let pressed = look(cx).foreground.opacity(0.09);
            let choices = [Tab::Diff, Tab::Files, Tab::Overview].map(|tab| {
                let of = tab.clone();
                Button::new(SharedString::from(format!("choice-{}", tab_key(&tab))))
                    .size_of(Size::Sm)
                    .variant(Variant::Ghost)
                    .rounded(radius::CONTROL)
                    .pressed(*shown == tab)
                    .when(*shown == tab, |button| button.bg(pressed))
                    .child(title(&tab, cx))
                    .on_click(cx.listener(move |pop, _, window, cx| pop.show_panel(of.clone(), window, cx)))
            });
            div()
                .id("panel")
                .role(gpui_kit::Role::Complementary)
                .aria_label(tr("Workspace panel", cx))
                .flex()
                .flex_col()
                .min_h_0()
                .h_full()
                .border_l_1()
                .border_color(border)
                .bg(back)
                .map(|panel| if narrow { panel.absolute().inset_0().occlude() } else { panel.w(gpui_kit::relative(0.5)) })
                .child(div().flex().gap(px(4.)).border_b_1().border_color(border).p(px(4.)).children(choices))
                .child(div().flex_1().min_h_0().child(view.view().cached(fill())))
        });
        div().relative().flex().size_full().child(main).children(panel).children(self.details.clone()).into_any_element()
    }
}

impl Render for PopOut {
    fn render(&mut self, window: &mut Window, cx: &mut Context<PopOut>) -> impl IntoElement {
        let (shown, under) = (nav::shown(window, cx), overlay::under_pages(window, cx));
        if shown.read(cx).under != under {
            shown.update(cx, |shown, _| shown.under = under);
            cx.defer(move |cx| shown.update(cx, |_, cx| cx.notify()));
        }
        let session = self.session.as_ref().and_then(|id| data::session(id, cx));
        let name = match &session {
            Some(session) if self.conversation() && !session.title.is_empty() => session.title.clone().into(),
            _ => title(&self.tab, cx),
        };
        let raised = look(cx).surface_raised;
        let danger = look(cx).danger;
        let problem = (!self.problem.is_empty()).then(|| text(div().id("problem").role(gpui_kit::Role::Alert).px(px(12.)).py(px(8.)).text_color(danger), 400, 14., 20.).child(self.problem.clone()));
        let narrow = page_width(window, cx) < 640.;
        let toasts = crate::ui::kit::toast_stack::stack(window, cx);
        let flight = desktop::hotkey::flight(window, cx);
        desktop::listens(crate::ui::root(cx).id("pop-out").data("pop-out", serde_json::to_string(&self.tab).unwrap_or_default()).data("session", self.session.clone().unwrap_or_default()), window, cx)
            .relative()
            .flex()
            .flex_col()
            .child(self.header(name, session.is_some() && self.conversation(), cx))
            .children(problem)
            .child(div().flex_1().min_h_0().bg(raised).child(self.body(narrow, cx)))
            .child(toasts)
            .children(flight)
    }
}
