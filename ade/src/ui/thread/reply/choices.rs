//! The answer most commands get: a text, and rows that each run a command (`session-reply.tsx`). The keys follow the
//! terminal's panel of the same command.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::input as field;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Entity, FocusHandle, Focusable as _, KeyDownEvent, Render, Role, ScrollHandle, SharedString, Subscription, Window, div, px};

use super::effort::Effort;
use super::models::Models;
use super::nature::{self, Nature, Row};
use super::parts::{Desk, Rows, alert, choice, copy, inner, mono, opens, pane, plain_key, scroll, small, status};
use super::tasks::Tasks;
use super::{Page, Panel, WIDTH};
use crate::look::look;
use crate::ui::keys::{self, composing};
use crate::ui::kit::button::Variant;
use crate::ui::kit::overlay::Reason;
use crate::ui::kit::search_field::SearchField;
use crate::ui::kit::selectable::selectable;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::kit::tooltip::Keys;
use crate::ui::thread::plugins::{Plugins, account_labels};
use crate::ui::thread::prose::{linked, plain};

/// A key that was meant for the message field must not load a project's files.
const SETTLING: Duration = Duration::from_millis(400);
const LINE: f32 = 20.;

pub struct Choices {
    desk: Desk,
    panel: Panel,
    nature: Nature,
    all: Vec<Row>,
    /// The rows that match what is looked for.
    shown: Rc<Vec<Row>>,
    rows: Rows,
    repositories: HashMap<String, String>,
    labels: HashMap<String, String>,
    query: Entity<InputState>,
    plugins: Entity<Plugins>,
    words: (FocusHandle, ScrollHandle),
    controls: FocusHandle,
    /// The files of the last `/changes`, and the terminals of the last `/tasks`: only what the agent listed can be gone to.
    changes: Vec<String>,
    shells: Vec<String>,
    /// The row to come back to once the answer has been replaced.
    selected: usize,
    /// The row of an import the Tab key stops at.
    active: usize,
    warning: SharedString,
    copied: bool,
    opened: Instant,
    waited: bool,
    effort: Option<Entity<Effort>>,
    models: Option<Entity<Models>>,
    tasks: Option<Entity<Tasks>>,
    _heard: [Subscription; 3],
}

impl Choices {
    pub fn new(desk: Desk, panel: Panel, window: &mut Window, cx: &mut Context<Choices>) -> Choices {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Filter choices"));
        let plugins = Plugins::of(&desk.session, cx);
        let heard = [
            cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.active = 0;
                    this.find(cx);
                }
            }),
            cx.observe(&plugins, |this, _, cx| this.find(cx)),
            cx.observe_in(&desk.wait, window, |this, _, window, cx| {
                let pending = this.desk.pending(cx);
                if std::mem::replace(&mut this.waited, pending) && !pending {
                    this.settle(window, cx);
                }
                cx.notify();
            }),
        ];
        let mut this = Choices {
            waited: desk.pending(cx),
            desk,
            copied: panel.copied,
            nature: Nature::default(),
            all: Vec::new(),
            shown: Rc::default(),
            rows: Rows::new(0, cx),
            repositories: HashMap::new(),
            labels: HashMap::new(),
            query,
            plugins,
            words: (cx.focus_handle(), ScrollHandle::new()),
            controls: cx.focus_handle(),
            changes: Vec::new(),
            shells: Vec::new(),
            selected: 0,
            active: 0,
            warning: SharedString::default(),
            opened: Instant::now(),
            effort: None,
            models: None,
            tasks: None,
            _heard: heard,
            panel,
        };
        this.take(window, cx);
        // The one the last toggle was on, else the first.
        let slot = this.panel.command.strip_prefix("/mcp import ").and_then(|rest| rest.split_once(' ')).map(|(_, slot)| format!(" {slot}"));
        this.active = slot.and_then(|slot| this.shown.iter().position(|row| row.command.ends_with(&slot))).unwrap_or(0);
        this
    }

    /// Reads a new answer.
    fn take(&mut self, window: &mut Window, cx: &mut Context<Choices>) {
        let (command, reply) = (self.panel.command.clone(), self.panel.reply.clone());
        self.nature = Nature::of(&command, &reply);
        self.repositories = if self.nature.skills { nature::repositories(&reply) } else { HashMap::new() };
        self.all = nature::rows(&reply, self.nature.skills);
        if self.nature.tasks {
            self.shells = reply.choices.iter().map(|choice| choice.command.clone()).filter(|command| command.starts_with("/tasks show shell ") || command.starts_with("/tasks stop shell ")).collect();
        }
        self.effort = self.nature.effort.map(|(current, on)| {
            let levels = reply.choices.iter().filter_map(|choice| choice.command.strip_prefix("/effort ").map(String::from)).collect();
            cx.new(|cx| Effort::new(self.desk.clone(), levels, current, on, cx))
        });
        let query = command.strip_prefix("/model").unwrap_or_default().trim().to_string();
        self.models = self.nature.models.then(|| self.models.take()).flatten().or_else(|| self.nature.models.then(|| cx.new(|cx| Models::new(self.desk.clone(), query, reply.clone(), window, cx))));
        self.tasks = match self.tasks.take() {
            _ if !self.nature.tasks => None,
            Some(tasks) => {
                tasks.update(cx, |tasks, cx| tasks.renew(reply.clone(), cx));
                Some(tasks)
            }
            None => Some(cx.new(|cx| Tasks::new(self.desk.clone(), reply.clone(), self.panel.scope.clone(), window, cx))),
        };
        self.find(cx);
    }

    fn find(&mut self, cx: &mut Context<Choices>) {
        let query = self.query.read(cx).value().to_lowercase();
        let plugins = self.plugins.read(cx).list(cx);
        let accounts = if plugins.is_empty() { Vec::new() } else { nature::accounts(&self.panel.reply) };
        self.labels = accounts.into_iter().map(|(command, provider, name)| (command, account_labels(plugins, &provider, &name).join(" · "))).collect();
        let found = |row: &&Row| {
            let repository = nature::skill(&row.command).and_then(|name| self.repositories.get(name));
            let words = [&row.label, &row.detail, self.labels.get(&row.command).unwrap_or(&String::new()), repository.unwrap_or(&String::new())].map(String::as_str).join(" ");
            words.to_lowercase().contains(&query)
        };
        let ticked = |row: &&Row| !self.nature.importing || row.command.rsplit(' ').next().is_some_and(|slot| slot.bytes().all(|byte| byte.is_ascii_digit()));
        let shown: Vec<Row> = self.all.iter().filter(ticked).filter(found).cloned().collect();
        let same = shown.iter().map(|row| &row.command).eq(self.shown.iter().map(|row| &row.command));
        self.shown = Rc::new(shown);
        if same {
            self.rows.redraw()
        } else {
            self.rows.reset(self.shown.len(), cx)
        }
        cx.notify();
    }

    /// Puts the focus where the answer is read, or on the row the last answer was left at.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Choices>) {
        if self.desk.pending(cx) {
            return;
        }
        let command = &self.panel.command;
        if let Some(tasks) = &self.tasks {
            tasks.update(cx, |tasks, cx| tasks.settle(window, cx));
        } else if self.nature.shell {
            self.words.1.scroll_to_bottom();
            self.words.0.focus(window, cx);
        } else if self.nature.diff {
            self.selected = self.changes.iter().position(|change| change == command).unwrap_or(0);
            self.words.1.set_offset(Default::default());
            self.words.0.focus(window, cx);
        } else if self.nature.navigable && !self.shown.is_empty() {
            if command == "/changes" {
                self.changes = self.shown.iter().map(|row| row.command.clone()).filter(|command| command.starts_with("/changes ")).collect();
            }
            let last = self.shown.len().saturating_sub(if self.nature.todo { 2 } else { 1 });
            self.rows.go(self.selected.min(last), window, cx);
        }
        // The chosen row went with the list the confirmation replaced.
        if self.nature.confirmed.is_some() {
            self.controls.focus(window, cx);
        }
    }

    fn warn(&mut self, words: &'static str, cx: &mut Context<Choices>) {
        self.warning = words.into();
        cx.notify();
    }

    fn searching(&self, window: &Window, cx: &Context<Choices>) -> bool {
        self.query.focus_handle(cx).is_focused(window)
    }

    /// The keys of the search field over the skills.
    fn search_key(&mut self, key: &str, held: bool, window: &mut Window, cx: &mut Context<Choices>) -> bool {
        if !self.nature.skills || !self.searching(window, cx) || self.desk.pending(cx) || !["down", "enter", "space"].contains(&key) {
            return false;
        }
        if key == "down" {
            self.rows.go(0, window, cx);
            return true;
        }
        let Some(first) = self.shown.first().filter(|_| !held) else { return true };
        let Some(name) = nature::skill(&first.command) else { return true };
        if key == "space" {
            self.desk.run(first.command.clone(), window, cx);
        } else if self.repositories.contains_key(name) {
            self.desk.run(format!("/skills repo {name}"), window, cx);
        }
        true
    }

    /// Whether the key is taken from the control that has the focus.
    fn take_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Choices>) -> bool {
        let (stroke, held) = (&event.keystroke, event.is_held);
        let key = stroke.key.as_str();
        if composing(stroke) {
            return false;
        }
        let only_shift = !stroke.modifiers.control && !stroke.modifiers.alt && !stroke.modifiers.platform;
        if self.panel.command == "/hotkeys" && self.panel.reply.panel.is_none() && only_shift && stroke.key_char.as_deref() == Some("?") {
            if !held {
                self.desk.close(window, cx);
            }
            return true;
        }
        let pending = self.desk.pending(cx);
        if let Some(trust) = self.nature.trust.clone().filter(|_| !pending) {
            return self.trust_key(trust, event, window, cx);
        }
        let row = self.rows.at(window).and_then(|at| Some((at, self.shown.get(at)?.clone())));
        // The terminal's keys for its editor. Only a document's row has one: a folder ends in its own name.
        if self.nature.memory && !pending && stroke.modifiers.control && !stroke.modifiers.alt && !stroke.modifiers.platform && !stroke.modifiers.shift && ["e", "g"].contains(&key) {
            let Some((_, row)) = row else { return false };
            if !held && row.command.starts_with("/memory open ") && row.label.ends_with(".md") {
                self.desk.run(row.command, window, cx);
            }
            return true;
        }
        if pending || !plain_key(event) {
            return false;
        }
        if self.searching(window, cx) {
            return self.search_key(key, held, window, cx);
        }
        if let Some(command) = self.nature.approval.clone().filter(|_| key == "a") {
            if !held {
                self.desk.run(command, window, cx);
            }
            return true;
        }
        if key == "d"
            && let Some(command) = self.nature.confirmed.clone().or_else(|| self.nature.removal.clone())
        {
            if !held {
                self.desk.run(command, window, cx);
            }
            return true;
        }
        if (self.nature.diff || self.nature.shell) && self.words.0.is_focused(window) {
            return self.words_key(key, held, window, cx);
        }
        let Some((at, row)) = row else { return false };
        if self.nature.importing {
            return self.import_key(key, held, at, window, cx);
        }
        if self.nature.worktrees && key == "d" {
            if !held {
                match row.remove.clone() {
                    Some(remove) => self.desk.run(remove, window, cx),
                    None if row.command.starts_with("/worktree select ") => self.warn(nature::kept(&row, self.all.first() == Some(&row)), cx),
                    None => {}
                }
            }
            return true;
        }
        self.nature.navigable && self.row_key(event, at, &row, window, cx)
    }

    /// Any key answers whether the project's files load; only Enter and Y say yes.
    fn trust_key(&mut self, trust: String, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Choices>) -> bool {
        let key = event.keystroke.key.as_str();
        if key == "tab" {
            return false;
        }
        let early = event.is_held || self.opened.elapsed() < SETTLING;
        if ["enter", "space"].contains(&key) && !self.controls.is_focused(window) && !self.words.0.is_focused(window) {
            return early && self.rows.at(window).is_some();
        }
        if early {
            return true;
        }
        let modifiers = event.keystroke.modifiers;
        if !modifiers.alt && !modifiers.control && !modifiers.platform && ["enter", "y"].contains(&key) {
            self.desk.run(trust, window, cx)
        } else {
            self.distrust(window, cx)
        }
        true
    }

    fn distrust(&mut self, window: &mut Window, cx: &mut Context<Choices>) {
        self.desk.close(window, cx);
        toast_stack::show(Toast::warning("Project files stay unloaded for now. /trust loads them."), window, cx);
    }

    /// The keys of a file's changes and of a terminal's output: the arrows scroll by lines and go to the next one.
    fn words_key(&mut self, key: &str, held: bool, window: &mut Window, cx: &mut Context<Choices>) -> bool {
        let lines = match key {
            "up" => -1.,
            "down" => 1.,
            "pageup" => -10.,
            "pagedown" => 10.,
            "left" | "right" => {
                let command = &self.panel.command;
                let list: Vec<&String> = if self.nature.shell { self.shells.iter().filter(|command| command.starts_with("/tasks show ")).collect() } else { self.changes.iter().collect() };
                let at = list.iter().position(|listed| *listed == command);
                let next = at.and_then(|at| if key == "left" { at.checked_sub(1) } else { Some(at + 1) }).and_then(|at| list.get(at));
                if let Some(next) = next.filter(|_| !held) {
                    self.desk.run((*next).clone(), window, cx);
                }
                return true;
            }
            "x" if self.nature.shell => {
                let stop = self.panel.command.replacen("/tasks show ", "/tasks stop ", 1);
                if !held && self.shells.contains(&stop) {
                    self.desk.run(stop, window, cx);
                }
                return true;
            }
            _ => return false,
        };
        scroll(&self.words.1, lines * LINE);
        cx.notify();
        true
    }

    fn import_key(&mut self, key: &str, held: bool, at: usize, window: &mut Window, cx: &mut Context<Choices>) -> bool {
        match key {
            "up" | "down" => {
                self.active = if key == "down" { (at + 1).min(self.shown.len() - 1) } else { at.saturating_sub(1) };
                self.rows.go(self.active, window, cx);
                cx.notify();
            }
            "a" | "enter" => {
                let ends = if key == "a" { " all" } else { " save" };
                if let Some(action) = self.all.iter().find(|row| row.command.ends_with(ends)).filter(|_| !held) {
                    self.desk.run(action.command.clone(), window, cx);
                }
            }
            _ => return false,
        }
        true
    }

    fn row_key(&mut self, event: &KeyDownEvent, at: usize, row: &Row, window: &mut Window, cx: &mut Context<Choices>) -> bool {
        let (key, held) = (event.keystroke.key.as_str(), event.is_held);
        let desk = self.desk.clone();
        let run = move |command: Option<String>, window: &mut Window, cx: &mut Context<Choices>| {
            if let Some(command) = command.filter(|_| !held) {
                desk.run(command, window, cx);
            }
            true
        };
        if let Some(name) = nature::skill(&row.command).filter(|_| self.nature.skills) {
            if key == "space" {
                return run(Some(row.command.clone()), window, cx);
            }
            if key == "enter" {
                if !held && !self.repositories.contains_key(name) {
                    self.warn("This skill has no source repository.", cx);
                    return true;
                }
                return run(Some(format!("/skills repo {name}")), window, cx);
            }
            if let Some(typed) = event.keystroke.key_char.clone().filter(|typed| typed.chars().count() == 1) {
                self.query.update(cx, |query, cx| {
                    let value = format!("{}{typed}", query.value());
                    query.set_value(value, window, cx);
                });
                self.find(cx);
                self.query.focus_handle(cx).focus(window, cx);
                return true;
            }
        }
        if let Some(server) = nature::server(&row.command).filter(|_| self.nature.servers) {
            let actions: &[&str] = match key {
                "r" => &["reconnect"],
                "l" => &["login"],
                "space" => &["enable", "disable", "review"],
                _ => &[],
            };
            if !actions.is_empty() {
                // The first the agent listed, as it lists them.
                let wanted = self.all.iter().find(|row| actions.iter().any(|action| row.command == format!("/mcp {action} {server}"))).map(|row| row.command.clone());
                return run(wanted, window, cx);
            }
        }
        if let Some((action, name)) = nature::plugin(&row.command).filter(|_| self.nature.plugins) {
            let actions: &[&str] = match key {
                "d" => &["remove"],
                "u" => &["update"],
                "space" => &["enable", "disable", "install"],
                // On a row that names what it does, Enter does that; on the plugin's own row it opens its settings.
                "enter" if ["enable", "disable"].contains(&action) => &["settings"],
                "enter" => return false,
                _ => &[],
            };
            if !actions.is_empty() {
                let wanted = self.all.iter().find(|row| actions.iter().any(|action| row.command == format!("/plugins {action} {name}"))).map(|row| row.command.clone());
                return run(wanted, window, cx);
            }
        }
        let count = self.shown.len();
        if self.nature.setting && ["home", "end"].contains(&key) {
            let back = usize::from(self.shown.last().is_some_and(|row| row.command == "/settings"));
            self.rows.go(if key == "home" { 0 } else { count.saturating_sub(1 + back) }, window, cx);
            return true;
        }
        if key == "down" || key == "up" {
            let next = |at: usize| if key == "down" { Some(at + 1).filter(|at| *at < count) } else { at.checked_sub(1) };
            let mut to = next(at);
            while self.nature.todo && to.is_some_and(|to| self.shown[to].command.starts_with("/todos delete ")) {
                to = to.and_then(next);
            }
            if let Some(to) = to {
                self.rows.go(to, window, cx);
            }
            return true;
        }
        if self.nature.todo && ["space", "d"].contains(&key) {
            let id = row.command.strip_prefix("/todos cycle ").or_else(|| row.command.strip_prefix("/todos delete "));
            let wanted = id.map(|id| format!("/todos {} {id}", if key == "space" { "cycle" } else { "delete" })).filter(|command| self.all.iter().any(|row| row.command == *command));
            return run(wanted, window, cx);
        }
        // Enter on the worktree the session is in says that it stays there.
        if self.nature.worktrees && key == "enter" && row.label.starts_with("✓ ") && row.command.starts_with("/worktree select ") {
            if !held {
                self.desk.close(window, cx);
            }
            return true;
        }
        false
    }

    fn draw(&self, at: usize, pending: bool, window: &Window, cx: &mut Context<Choices>) -> AnyElement {
        let (Some(row), Some(focus)) = (self.shown.get(at), self.rows.handle(at)) else { return div().into_any_element() };
        let look = look(cx);
        let aside = |words: String| div().ml(px(8.)).text_color(look.text_secondary).child(words);
        let repository = nature::skill(&row.command).and_then(|name| self.repositories.get(name)).map(|name| aside(format!("Enter · {name}")));
        let label = self.labels.get(&row.command).filter(|label| !label.is_empty()).map(|label| aside(label.clone()));
        let command = row.command.clone();
        let button = choice(("choice", at), row.label.clone(), &focus, pending, window, cx)
            .when(self.nature.importing, |button| button.tab_stop(at == self.active).aria_toggled(row.label.starts_with("[x]").into()))
            .on_click(cx.listener(move |this, _, window, cx| this.desk.run(command.clone(), window, cx)))
            .child(div().min_w_0().child(row.label.clone()))
            .children(repository)
            .children(label)
            .when(!row.detail.is_empty(), |button| button.child(aside(row.detail.clone())));
        let remove = row.remove.clone().filter(|_| self.nature.worktrees).map(|command| {
            let click = cx.listener(move |this: &mut Choices, _, window: &mut Window, cx: &mut Context<Choices>| this.desk.run(command.clone(), window, cx));
            small(("remove", at), Variant::Ghost, "Remove", pending, click).name(format!("Remove {}", row.label)).tooltip("Remove worktree").tip_keys(Keys::Pressed("d".into()))
        });
        div().id(("row", at)).data("index", at).role(Role::ListItem).flex().items_center().child(button).children(remove).into_any_element()
    }

    fn list(&self, id: &'static str, name: &'static str, pending: bool, window: &Window, cx: &mut Context<Choices>) -> impl IntoElement + use<> {
        let look = look(cx);
        let none = if self.nature.importing { "No matching servers." } else { "No matching choices." };
        let (least, empty) = (if self.nature.importing { 0. } else { 40. }, self.shown.is_empty());
        let draw = cx.processor(move |this: &mut Choices, at: usize, window, cx| this.draw(at, pending, window, cx));
        self.rows.draw(id, name, least, window.viewport_size().height * 0.36, inner(WIDTH, window), draw).when(empty, |list| list.child(div().text_color(look.text_secondary).child(none)))
    }
}

impl Page for Choices {
    fn title(&self) -> SharedString {
        let panel = self.panel.reply.panel.as_ref();
        let named = panel.map(|panel| if panel.title.is_empty() { &panel.plugin } else { &panel.title }).filter(|title| !title.is_empty());
        named.cloned().unwrap_or_else(|| self.panel.command.split_whitespace().next().unwrap_or_default().into()).into()
    }

    fn description(&self) -> Option<SharedString> {
        self.panel.reply.panel.as_ref().map(|panel| panel.hint.clone().into())
    }

    fn first(&self, cx: &gpui_kit::App) -> Option<FocusHandle> {
        if self.nature.trust.is_some() || self.nature.confirmed.is_some() {
            Some(self.controls.clone())
        } else if let Some(models) = &self.models {
            Some(models.read(cx).first(cx))
        } else if let Some(effort) = &self.effort {
            effort.read(cx).first()
        } else if let Some(tasks) = &self.tasks {
            tasks.read(cx).first()
        } else if self.nature.shell || self.nature.diff {
            Some(self.words.0.clone())
        } else if self.nature.importing {
            self.rows.handle(self.active)
        } else if self.nature.navigable {
            Some(self.rows.handle(0).unwrap_or_else(|| self.controls.clone()))
        } else {
            None
        }
    }

    fn started(&mut self, window: &mut Window, cx: &mut Context<Choices>) {
        self.settle(window, cx);
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Choices>) -> bool {
        self.take_key(event, window, cx)
    }

    fn renew(&mut self, panel: Panel, window: &mut Window, cx: &mut Context<Choices>) {
        self.panel = panel;
        self.take(window, cx);
        self.settle(window, cx);
    }

    fn ask(&mut self, reason: Reason, window: &mut Window, cx: &mut Context<Choices>) -> bool {
        if reason != Reason::Escape {
            return true;
        }
        let pending = self.desk.pending(cx);
        if self.nature.trust.is_some() && !pending {
            if self.opened.elapsed() >= SETTLING {
                self.distrust(window, cx);
            }
            return false;
        }
        let back = if self.nature.setting && self.panel.command.starts_with("/config show ") {
            "/settings"
        } else if self.nature.shell {
            "/tasks"
        } else if self.nature.diff {
            "/changes"
        } else {
            return true;
        };
        if !pending {
            self.desk.run(back, window, cx);
        }
        false
    }
}

impl Render for Choices {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Choices>) -> impl IntoElement {
        if self.nature.navigable
            && let Some(at) = self.rows.at(window)
            && self.selected != at
        {
            (self.selected, self.warning) = (at, SharedString::default());
        }
        let (pending, reply) = (self.desk.pending(cx), self.panel.reply.clone());
        let nature = &self.nature;
        let special = nature.models || nature.tasks || nature.effort.is_some();
        let copied = self.panel.copied && self.copied;
        let says = copied.then(|| if self.panel.command == "/copy" { "Copied last agent message to clipboard.".to_string() } else { format!("Copied {}", reply.copy.as_deref().unwrap_or_default()) });
        let shows = !reply.text.is_empty() && !copied && !nature.tasks && !(nature.models && reply.choices.is_empty());
        let words = shows.then(|| {
            let words = if nature.diff || nature.shell { plain(reply.text.clone()) } else { linked("links", reply.text.clone(), &opens(&self.desk.session)) };
            pane("reply", false, &self.words.0, &self.words.1, window, cx, mono(cx).child(selectable("reply-text", words))).min_h(px(32.))
        });
        let search = (!special && (nature.skills || self.all.len() > 8)).then(|| SearchField::new(&self.query, "Filter choices"));
        let import = nature.importing.then(|| {
            let actions: Vec<_> = self
                .all
                .iter()
                .enumerate()
                .filter(|(_, row)| !row.command.rsplit(' ').next().is_some_and(|slot| slot.bytes().all(|byte| byte.is_ascii_digit())))
                .map(|(at, row)| {
                    let command = row.command.clone();
                    small(("action", at), Variant::Primary, row.label.clone(), pending, cx.listener(move |this, _, window, cx| this.desk.run(command.clone(), window, cx)))
                })
                .collect();
            div().flex().flex_col().gap(px(12.)).child(self.list("servers", "MCP servers", pending, window, cx)).child(div().flex().flex_wrap().gap(px(8.)).children(actions))
        });
        let list = (!special && !nature.importing && !self.all.is_empty()).then(|| self.list("choices", "Choices", pending, window, cx));
        let text = reply.copy.clone().unwrap_or_else(|| reply.text.clone());
        let copies = small(
            "copy",
            Variant::Secondary,
            if self.copied { "Copied" } else { "Copy" },
            pending,
            cx.listener(move |this, _, _, cx| {
                copy(text.clone(), cx);
                this.copied = true;
                cx.notify();
            }),
        );
        let done = small("done", Variant::Primary, "Done", false, cx.listener(|this, _, window, cx| this.desk.close(window, cx)));
        div()
            .id("reply-controls")
            .track_focus(&self.controls)
            .when(nature.confirmed.is_some(), |controls| controls.role(Role::Group).aria_label("Confirm worktree removal"))
            .flex()
            .flex_col()
            .gap(px(12.))
            .max_h(window.viewport_size().height * 0.72)
            .capture_action(cx.listener(|this, _: &field::MoveDown, window, cx| {
                if this.search_key("down", keys::held(cx), window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &field::Enter, window, cx| {
                if this.search_key("enter", keys::held(cx), window, cx) {
                    cx.stop_propagation();
                }
            }))
            .children(says.map(|says| status("copied", says)))
            .children(self.tasks.clone())
            .children(words)
            .children(self.effort.clone())
            .children(self.models.clone())
            .children(search)
            .children(import)
            .children(list)
            .when(!self.warning.is_empty(), |controls| controls.child(status("warning", self.warning.clone())))
            .when(pending, |controls| controls.child(status("waiting", "Waiting for Agent…")))
            .children(alert(self.desk.error(cx), cx))
            .child(div().flex().justify_end().gap(px(8.)).child(copies).child(done))
    }
}
