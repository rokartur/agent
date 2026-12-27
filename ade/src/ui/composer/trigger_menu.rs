//! The menu a trigger opens over the composer (`composer-menu.tsx`), after T3 Code's `ComposerCommandMenu.tsx` at
//! 3f4e5a2: `/` commands, `$` skills, `:` a skill's text, `@` files, sessions and more, `#` pull requests. One drawer for
//! all of them, as wide as the composer, with every row reachable. Copyright (c) 2026 T3 Tools Inc. MIT license in
//! ade/web/public/licenses/t3-code-MIT.txt.

use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ade_core::event::{Command, ConfigOption};
use ade_host::branches::Relations;
use ade_host::environments::EnvironmentsView;
use ade_host::forge::{ForgeKind, ForgeScope};
use ade_host::ipc::SessionAction;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Context, Entity, EventEmitter, Focusable as _, Keystroke, MouseButton, Pixels, Role, ScrollStrategy, SharedString, Subscription, Task, UniformListScrollHandle, Window, div, px,
    relative, uniform_list,
};

use super::field::Field;
use super::layout::NARROW_VIEW;
use super::markdown::Edit;
use super::menu_items::{
    At, Item, ItemKind, MentionSources, Named, PullRequests, argument_menu, command_menu, empty_menu_text, mention_menu, mention_paths, menu_label, menu_loading, pull_request_menu, skill_menu,
    strip_frontmatter,
};
use super::models;
use super::triggers::{Trigger, TriggerKind, detect_trigger, insert_skill_command, replace_trigger};
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{look, page_width, radius, text};
use crate::query::{self, Held};
use crate::ui::bots::bots_to_ask;
use crate::ui::data;
use crate::ui::icons::icon;
use crate::ui::kit::overlay::{Align, Initial, Side};
use crate::ui::kit::popover::Popover;

/// The room around the rows of the list.
const PADDING: f32 = 8.;
/// How long a list that was read is offered before it is read again.
const FRESH: Duration = Duration::from_secs(60);
/// The files a mention lists.
const FILES: usize = 100;

/// What the composer knows of its session.
#[derive(Clone, Default, PartialEq)]
pub struct Offer {
    /// The session runs on another computer.
    pub remote: bool,
    /// The host may list the paths of the session's own workspace.
    pub served: bool,
    pub commands: Vec<Command>,
    pub config: Vec<ConfigOption>,
    /// The command line of the session's agent.
    pub agent: Vec<String>,
    /// Whether the `/` menu lists the skills too.
    pub show_skills: bool,
    pub hidden_skills: Vec<String>,
    /// A session that leaves no trace asks no bots.
    pub traceless: bool,
    /// Another menu has the field, as `/workspace add` has for its folders, or it takes no text now.
    pub suspended: bool,
}

pub enum MenuEvent {
    /// A pull request was picked: its text is attached to the message.
    PullRequest(u64),
    Report(SharedString),
}

/// An answer the menu waits for, asked again once it is a minute old.
struct Kept<T: 'static> {
    held: Held<T>,
    at: Instant,
    _changed: Subscription,
}

/// The pull requests of the session's repository, read together; None when it has none to list.
struct Pulls {
    rows: Vec<(u64, String)>,
    linked: Vec<(u64, String)>,
}

/// What the drawer shows.
#[derive(Clone, Default, PartialEq)]
struct Shown {
    label: &'static str,
    items: Rc<Vec<Item>>,
    /// In place of rows: still reading, could not read, or nothing matches; and whether it is an error.
    note: Option<(SharedString, bool)>,
}

pub struct TriggerMenu {
    session: String,
    field: Entity<Field>,
    offer: Offer,
    /// The composer's form, which the drawer stands on.
    pub anchor: Bounds<Pixels>,
    trigger: Option<Trigger>,
    /// The values of a command: its trigger is the whole text.
    values: bool,
    /// The place of the trigger whose menu was closed: it stays away until the caret leaves that word.
    dismissed: Option<usize>,
    picked: usize,
    open: bool,
    shown: Shown,
    scroll: UniformListScrollHandle,
    files: Option<Kept<Vec<String>>>,
    relations: Option<Kept<Relations>>,
    machines: Option<Kept<EnvironmentsView>>,
    pulls: Option<Kept<Option<Pulls>>>,
    /// The paths the host found for a query, and the query on its way.
    paths: Option<(String, Vec<String>)>,
    asking: Option<(String, Task<()>)>,
    expanding: Option<Task<()>>,
    _heard: Vec<Subscription>,
}

impl EventEmitter<MenuEvent> for TriggerMenu {}

fn icon_of(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Command => "square-terminal",
        ItemKind::Skill | ItemKind::Expand => "book-open",
        ItemKind::File => "file",
        ItemKind::Thread => "inbox",
        ItemKind::Project => "folder",
        ItemKind::Model | ItemKind::Bot => "bot",
        ItemKind::Environment => "hard-drive",
        ItemKind::PullRequest => "git-pull-request",
    }
}

/// The row `step` away from `from` that can be picked, around the ends; `from` itself when none can.
fn next_enabled(items: &[Item], from: usize, down: bool) -> usize {
    let count = items.len();
    (1..=count).map(|moved| if down { from + moved } else { from + count - moved } % count).find(|at| !items[*at].disabled).unwrap_or(from)
}

fn keep<T: 'static>(held: Held<T>, menu: &mut Context<TriggerMenu>) -> Kept<T> {
    let changed = menu.observe(&*held, |menu, _, cx| menu.refresh(cx));
    Kept { held, at: Instant::now(), _changed: changed }
}

/// Reads `slot` when nobody has, and again when what it has is old.
fn read<T: Send + 'static>(slot: &mut Option<Kept<T>>, ask: impl FnOnce(&mut App) -> Held<T>, cx: &mut Context<TriggerMenu>) {
    match slot {
        None => *slot = Some(keep(ask(cx), cx)),
        Some(kept) if kept.at.elapsed() > FRESH => {
            kept.at = Instant::now();
            kept.held.update(cx, |query, cx| query.refetch(cx));
        }
        Some(_) => {}
    }
}

fn data<'a, T>(slot: &Option<Kept<T>>, cx: &'a App) -> Option<&'a Rc<T>> {
    slot.as_ref()?.held.data(cx)
}

fn failure<T>(slot: &Option<Kept<T>>, cx: &App) -> Option<SharedString> {
    slot.as_ref()?.held.error(cx).cloned()
}

impl TriggerMenu {
    pub fn new(session: &str, field: &Entity<Field>, cx: &mut Context<TriggerMenu>) -> TriggerMenu {
        let (sessions, projects) = ((*data::sessions(cx)).clone(), (*data::projects(cx)).clone());
        let mut heard = vec![cx.observe(field, |this, _, cx| this.refresh(cx))];
        // Listed for every composer of the window anyway, so they are kept here from the start.
        heard.push(cx.observe(&sessions, |this, _, cx| this.refresh(cx)));
        heard.push(cx.observe(&projects, |this, _, cx| this.refresh(cx)));
        TriggerMenu {
            session: session.into(),
            field: field.clone(),
            offer: Offer::default(),
            anchor: Bounds::default(),
            trigger: None,
            values: false,
            dismissed: None,
            picked: 0,
            open: false,
            shown: Shown::default(),
            scroll: UniformListScrollHandle::new(),
            files: None,
            relations: None,
            machines: None,
            pulls: None,
            paths: None,
            asking: None,
            expanding: None,
            _heard: heard,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn offer(&mut self, offer: Offer, cx: &mut Context<Self>) {
        if self.offer != offer {
            self.offer = offer;
            self.refresh(cx);
        }
    }

    /// The trigger at the caret, and the values of a command typed at the start.
    fn find(&self, value: &str, caret: usize) -> (Option<Trigger>, bool) {
        if self.offer.suspended {
            return (None, false);
        }
        let found = detect_trigger(value, caret).filter(|found| found.kind != TriggerKind::Expand || !self.offer.remote);
        if found.is_none() && caret == value.len() && value.starts_with('/') && !self.arguments(value).is_empty() {
            return (Some(Trigger { kind: TriggerKind::Command, query: value[1..].into(), range: 0..value.len(), at_start: true }), true);
        }
        (found, false)
    }

    fn arguments(&self, value: &str) -> Vec<Item> {
        // Only a session server's commands take them.
        let efforts = self.offer.config.iter().find(|option| self.offer.served && option.id == "effort");
        let efforts: Vec<String> = efforts.into_iter().flat_map(|option| option.choices.iter().map(|choice| choice.value.clone())).collect();
        argument_menu(value, &self.offer.commands, &efforts)
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let (value, selection) = self.field.read(cx).text(cx);
        let caret = selection.start;
        let (trigger, values) = self.find(&value, caret);
        if trigger.as_ref().map(|trigger| trigger.range.start) != self.trigger.as_ref().map(|trigger| trigger.range.start) {
            self.dismissed = self.dismissed.filter(|at| trigger.as_ref().is_some_and(|trigger| trigger.range.start == *at));
        }
        let same = |a: &Option<Trigger>, b: &Option<Trigger>| match (a, b) {
            (Some(a), Some(b)) => (a.kind, a.range.start, &a.query) == (b.kind, b.range.start, &b.query),
            (None, None) => true,
            _ => false,
        };
        if !same(&trigger, &self.trigger) {
            self.picked = 0;
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        (self.trigger, self.values) = (trigger, values);
        let Some(trigger) = self.trigger.clone().filter(|trigger| self.dismissed != Some(trigger.range.start)) else {
            if self.open {
                self.open = false;
                cx.notify();
            }
            return;
        };
        self.ask(&trigger, cx);
        let shown = self.list(&trigger, &value, cx);
        let open = !shown.items.is_empty() || shown.note.is_some();
        if open != self.open || (open && shown != self.shown) {
            self.open = open;
            if open {
                self.shown = shown;
            }
            cx.notify();
        }
    }

    /// Reads what the menu of this trigger lists.
    fn ask(&mut self, trigger: &Trigger, cx: &mut Context<Self>) {
        let session = self.session.clone();
        match trigger.kind {
            TriggerKind::Mention => {
                let id = session.clone();
                read(
                    &mut self.files,
                    |cx| {
                        query::query(
                            format!("composer/{session}/files"),
                            move |app| {
                                let id = id.clone();
                                async move { ade_host::thread::session_files(app.state(), id).await }
                            },
                            cx,
                        )
                        .fresh_for(Duration::from_secs(60), cx)
                    },
                    cx,
                );
                let id = session.clone();
                read(&mut self.relations, |cx| query::blocking(format!("composer/{session}/relations"), move |app| ade_host::branches::branch_relations(app.state(), app.state(), id.clone()), cx), cx);
                read(
                    &mut self.machines,
                    |cx| query::blocking("composer/machines", |app| ade_host::environments::environments_view(app.state(), app.state()), cx).fresh_for(Duration::from_secs(30), cx),
                    cx,
                );
                self.ask_host(trigger, cx);
            }
            // The forge client falls back to GitHub without a remote: a local-only repository and the scratch folder of a
            // remote session must not be asked about there.
            TriggerKind::PullRequest if !self.offer.remote => {
                read(&mut self.pulls, |cx| query::query(format!("composer/{session}/pull-requests"), move |app| pulls(app, session.clone()), cx).fresh_for(Duration::from_secs(60), cx), cx)
            }
            _ => {}
        }
    }

    /// The host knows which other folders belong to a served session. An older one, an untrusted project and another
    /// agent leave the list of files as it is.
    fn ask_host(&mut self, trigger: &Trigger, cx: &mut Context<Self>) {
        let query = &trigger.query;
        if !self.offer.served || query.is_empty() {
            self.asking = None;
            return;
        }
        if self.paths.as_ref().is_some_and(|(asked, _)| asked == query) || self.asking.as_ref().is_some_and(|(asked, _)| asked == query) {
            return;
        }
        let (asked, session) = (query.clone(), self.session.clone());
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(120)).await;
            let typed = format!("@{asked}");
            let Ok(reply) = this.update(cx, |_, cx| host::call(move |app| ade_host::ipc::session_action(app, session, SessionAction::WorkspacePaths, typed), cx)) else { return };
            let rows = reply.await.map(|reply| reply.choices).unwrap_or_default();
            let paths = rows.into_iter().filter(|row| row.command.strip_prefix('@') == Some(&row.label) && !row.label.contains(['\r', '\n', '\0'])).map(|row| row.label).collect();
            let _ = this.update(cx, |this, cx| {
                this.paths = Some((asked, paths));
                this.asking = None;
                this.refresh(cx);
            });
        });
        self.asking = Some((query.clone(), task));
    }

    fn sources(&self, query: &str, cx: &mut Context<Self>) -> MentionSources {
        let host = self.paths.as_ref().filter(|(asked, paths)| asked == query && !paths.is_empty()).map(|(_, paths)| paths.clone());
        let files = host.unwrap_or_else(|| data(&self.files, cx).map(|files| mention_paths(files, query)).unwrap_or_default());
        let side_chats = data(&self.relations, cx).map(|relations| {
            let offered = relations.side_chats.iter().filter(|side| side.prompted && !side.archived);
            offered
                .map(|side| Named { id: side.id.clone(), label: if side.title.is_empty() { tr("Side chat", cx).to_string() } else { side.title.clone() }, more: format!("ade://session/{} ", side.id) })
                .collect()
        });
        let machines = data(&self.machines, cx).map(|view| {
            let local = if view.local.name.is_empty() { tr("This computer", cx).to_string() } else { view.local.name.clone() };
            let hosts = view.hosts.iter().map(|host| {
                (Named { id: host.id.replace('@', "%40"), label: host.label.clone(), more: String::new() }, host.online || matches!(host.listener, ade_host::environments::Listener::Up { .. }))
            });
            std::iter::once((Named { id: "local".into(), label: local, more: String::new() }, true)).chain(hosts).collect()
        });
        let side_chats: Vec<Named> = side_chats.unwrap_or_default();
        let environments = machines.unwrap_or_default();
        let sessions = data::sessions(cx).data(cx).cloned();
        // A side chat is its source's, as in the sidebar: its source offers it under "Side chats".
        let sessions = sessions.iter().flat_map(|list| list.iter()).filter(|session| session.side_parent.is_none() && session.private != Some(true));
        let sessions = sessions.map(|session| Named { id: session.id.clone(), label: session.title.clone(), more: session.project.clone() }).collect();
        let projects = data::projects(cx).data(cx).cloned();
        let projects = projects.iter().flat_map(|list| list.iter()).map(|project| Named { id: project.path.clone(), label: project.name.clone(), more: String::new() }).collect();
        let bots = bots_to_ask(&self.session, self.offer.traceless, cx).bots;
        let bots = bots.into_iter().map(|bot| Named { id: bot.id, label: bot.name, more: bot.role }).collect();
        MentionSources { files, side_chats, sessions, projects, models: models::mentions(&self.offer.config, &self.offer.agent), environments, bots }
    }

    fn list(&self, trigger: &Trigger, value: &str, cx: &mut Context<Self>) -> Shown {
        let (kind, query) = (trigger.kind, trigger.query.as_str());
        let offer = &self.offer;
        let pulls = data(&self.pulls, cx).cloned();
        let items = match kind {
            TriggerKind::Command if self.values => self.arguments(value),
            TriggerKind::Command => {
                let line = value[..trigger.range.start].rfind('\n').map_or(0, |at| at + 1);
                let at = if trigger.at_start {
                    At::PromptStart
                } else if value[line..trigger.range.start].trim().is_empty() {
                    At::LineStart
                } else {
                    At::Prose
                };
                command_menu(&offer.commands, query, at, offer.show_skills, &offer.hidden_skills)
            }
            TriggerKind::Skill | TriggerKind::Expand => skill_menu(&offer.commands, query, &offer.hidden_skills, kind == TriggerKind::Expand),
            TriggerKind::Mention => mention_menu(&self.sources(query, cx), query, &self.session, FILES),
            TriggerKind::PullRequest => match pulls.as_deref() {
                Some(Some(pulls)) => pull_request_menu(&pulls.rows, &pulls.linked, query),
                _ => Vec::new(),
            },
        };
        let words = |kind| menu_loading(kind).map(|words| (tr(words, cx), false));
        let empty = |state| Some((tr_with(empty_menu_text(kind, query, state), &[("query", &query)], cx), false));
        let note = if self.expanding.is_some() {
            words(TriggerKind::Expand)
        } else if !items.is_empty() {
            None
        } else {
            match kind {
                TriggerKind::Mention => match (data(&self.files, cx), failure(&self.files, cx)) {
                    (_, Some(error)) => Some((error, true)),
                    (None, None) => words(kind),
                    _ => empty(PullRequests::Ready),
                },
                TriggerKind::PullRequest if offer.remote => empty(PullRequests::Unavailable),
                TriggerKind::PullRequest => match (pulls.as_deref(), failure(&self.pulls, cx)) {
                    (_, Some(error)) => empty(if missing_host(&error) { PullRequests::Unavailable } else { PullRequests::Failed }).map(|(words, _)| (words, true)),
                    (None, None) => words(kind),
                    (Some(None), _) => empty(PullRequests::Unavailable),
                    _ => empty(PullRequests::Ready),
                },
                _ => empty(PullRequests::Ready),
            }
        };
        Shown { label: menu_label(kind), items: Rc::new(items), note }
    }

    pub(super) fn active(&self) -> Option<usize> {
        let items = &self.shown.items;
        items.get(self.picked).filter(|item| !item.disabled).map(|_| self.picked).or_else(|| items.iter().position(|item| !item.disabled))
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.dismissed = self.trigger.as_ref().map(|trigger| trigger.range.start);
        self.open = false;
        cx.notify();
    }

    /// The field asks it before it takes a key itself. A menu that only says something has Escape alone: Enter is left to
    /// the composer, and a private command typed during a turn still runs at once.
    pub fn key(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.open || stroke.modifiers.modified() {
            return false;
        }
        let Some(trigger) = &self.trigger else { return false };
        let key = stroke.key.as_str();
        if key == "escape" {
            self.dismiss(cx);
            return true;
        }
        let (items, Some(active)) = (self.shown.items.clone(), self.active()) else { return false };
        match key {
            "down" | "up" => {
                self.picked = next_enabled(&items, active, key == "down");
                self.scroll.scroll_to_item(self.picked, ScrollStrategy::Nearest);
                cx.notify();
            }
            "enter" | "tab" => {
                // Enter sends a fully typed command as always; a bare space before its values still asks for the panel of
                // the command. Tab always inserts.
                let value = self.field.read(cx).value(cx);
                if key == "enter" && trigger.kind == TriggerKind::Command && trigger.at_start && (value == items[active].label || (self.values && value.ends_with(' '))) {
                    return false;
                }
                self.choose(active, window, cx);
            }
            _ => return false,
        }
        true
    }

    fn choose(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(trigger), Some(item)) = (self.trigger.clone(), self.shown.items.get(at).filter(|item| !item.disabled).cloned()) else { return };
        let value = self.field.read(cx).value(cx);
        let Some(token) = value.get(trigger.range.clone()).map(str::to_string) else { return };
        if item.kind == ItemKind::Expand {
            if self.expanding.is_none() {
                self.expand(item.value, trigger, token, window, cx);
            }
            return;
        }
        let skill = item.kind == ItemKind::Skill && trigger.kind == TriggerKind::Command && !trigger.at_start;
        if !write(&self.field, &trigger.range, &token, &item.insert, skill, window, cx) {
            return;
        }
        if let (ItemKind::PullRequest, Ok(number)) = (item.kind, item.value.parse()) {
            cx.emit(MenuEvent::PullRequest(number));
        }
    }

    /// Writes the skill's instructions in place of its name.
    fn expand(&mut self, name: String, trigger: Trigger, token: String, window: &mut Window, cx: &mut Context<Self>) {
        let read = {
            let (session, name) = (self.session.clone(), name.clone());
            host::call(move |app| async move { ade_host::tool_settings::composer_skill(app.state(), session, name).await }, cx)
        };
        self.expanding = Some(cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.expanding = None;
                let body = read.map(|raw| strip_frontmatter(&raw));
                let problem = match body {
                    Err(error) => Some(error.into()),
                    Ok(body) if body.is_empty() => Some(tr_with("The skill {name} has no instructions to insert.", &[("name", &name)], cx)),
                    // The draft may have changed while it was read: the pick then has nothing left to replace.
                    Ok(body) if !write(&this.field, &trigger.range, &token, &body, false, window, cx) => {
                        Some(tr_with("The draft changed while {name} was read. Nothing was inserted.", &[("name", &name)], cx))
                    }
                    Ok(_) => None,
                };
                if let Some(problem) = problem {
                    cx.emit(MenuEvent::Report(problem));
                }
                this.refresh(cx);
            });
        }));
        self.refresh(cx);
    }

    fn row(this: &Entity<Self>, item: &Item, at: usize, active: bool, height: f32, cx: &App) -> impl IntoElement + use<> {
        let look = look(cx);
        let (over, picked) = (this.clone(), this.clone());
        let disabled = item.disabled;
        text(div(), 400, 12., 16.)
            .id(at)
            .when_some(item.group, |row, group| row.data("group", group))
            .role(Role::ListBoxOption)
            .aria_selected(active)
            .aria_label(SharedString::from(
                item.name.clone().unwrap_or_else(|| [&item.label, &item.description, &item.hint].into_iter().filter(|part| !part.is_empty()).cloned().collect::<Vec<_>>().join(" ")),
            ))
            .flex()
            .w_full()
            .h(px(height))
            .items_center()
            .gap(px(8.))
            .rounded(radius::LG)
            .px(px(8.))
            .cursor_pointer()
            .when(active, |row| row.bg(look.surface_muted))
            .when(disabled, |row| row.opacity(0.55))
            .on_mouse_move(move |_, _, cx| {
                over.update(cx, |this, cx| {
                    if !disabled && this.active() != Some(at) {
                        this.picked = at;
                        cx.notify();
                    }
                });
            })
            .on_click(move |_, window, cx| picked.update(cx, |this, cx| this.choose(at, window, cx)))
            .child(div().flex_none().text_color(look.text_secondary).child(icon(icon_of(item.kind), 16.)))
            .child(div().flex_none().min_w_0().max_w(relative(0.45)).font_weight(gpui_kit::FontWeight::MEDIUM).truncate().child(SharedString::from(item.label.clone())))
            .child(div().flex_1().min_w_0().truncate().text_color(look.text_secondary).child(SharedString::from(item.description.clone())))
            .children((!item.hint.is_empty()).then(|| div().min_w_0().pl(px(8.)).truncate().text_color(look.text_muted).child(SharedString::from(item.hint.clone()))))
    }
}

/// Replaces the token of a trigger; false when it is no longer there.
fn write(field: &Entity<Field>, range: &Range<usize>, token: &str, replacement: &str, skill: bool, window: &mut Window, cx: &mut App) -> bool {
    let value = field.read(cx).value(cx);
    if value.get(range.clone()) != Some(token) {
        return false;
    }
    let (written, caret) = if skill { insert_skill_command(&value, range, replacement) } else { replace_trigger(&value, range, replacement) };
    field.update(cx, |field, cx| field.apply(Edit::at(written, caret), window, cx));
    true
}

fn missing_host(error: &str) -> bool {
    let error = error.to_lowercase();
    ["not available", "no remote", "not a git", "no host"].iter().any(|words| error.contains(words))
}

async fn pulls(app: ade_host::shell::AppHandle, session: String) -> Result<Option<Pulls>, String> {
    let scope = || ForgeScope::Session(session.clone());
    let repo = ade_host::forge::forge_repo(app.state(), scope()).await?;
    if !repo.blocked.is_empty() || repo.remote.is_none() {
        return Ok(None);
    }
    let query = ade_host::forge::ForgeQuery { state: "all".into(), ..Default::default() };
    let rows = ade_host::forge::forge_query(app.state(), scope(), ForgeKind::PullRequests, query).await?;
    let linked = ade_host::forge::forge_links(app.state(), session.clone()).await.unwrap_or_default();
    Ok(Some(Pulls { rows: rows.into_iter().map(|row| (row.number, row.title)).collect(), linked: linked.into_iter().filter(|link| link.kind == "pr").map(|link| (link.number, link.title)).collect() }))
}

impl Render for TriggerMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.field.focus_handle(cx).is_focused(window);
        let height = if page_width(window, cx) < NARROW_VIEW { 32. } else { 28. };
        let count = self.shown.items.len();
        let room = f32::from(self.anchor.top()) - 10.;
        let list = (count as f32 * height + 2. * PADDING).min(288.).min(room.max(0.));
        let width = self.anchor.size.width - px(44.);
        let (this, shown, active, scroll) = (cx.entity(), self.shown.clone(), self.active(), self.scroll.clone());
        let label = tr(shown.label, cx);
        let content = move |_: &Entity<_>, _: &mut Window, cx: &mut App| {
            let secondary = look(cx).text_secondary;
            let note = shown.note.map(|(words, error)| {
                text(div(), 400, 12., 16.).id("note").role(if error { Role::Alert } else { Role::Status }).px(px(20.)).pt(px(14.)).pb(px(28.)).text_color(secondary).child(words)
            });
            let items = shown.items;
            let rows = (count > 0).then(|| {
                let list = uniform_list("rows", count, move |range, _, cx| range.map(|at| TriggerMenu::row(&this, &items[at], at, active == Some(at), height, cx)).collect::<Vec<_>>())
                    .track_scroll(&scroll)
                    .p(px(PADDING))
                    .h(px(list));
                div().id("list").role(Role::ListBox).aria_label(label.clone()).child(list)
            });
            // The field keeps the focus.
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .children(note)
                .children(rows)
        };
        let popover = Popover::new("trigger-menu")
            .name(tr_with("{label} suggestions", &[("label", &tr(self.shown.label, cx))], cx))
            .anchor(self.anchor)
            .open(self.open && focused)
            .content(content)
            .side(Side::Top)
            .align(Align::Center)
            .offset(0.)
            .flows()
            .initial_focus(Initial::None)
            .w(width)
            .min_w(px(0.))
            .max_w(width)
            .p(px(0.));
        super::drawer(popover, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_pass_over_rows_that_are_off() {
        let commands: Vec<Command> = ["a", "b", "c"].iter().map(|name| serde_json::from_value(serde_json::json!({ "name": name, "description": "", "hint": "" })).unwrap()).collect();
        let mut items = command_menu(&commands, "", At::PromptStart, true, &[]);
        items[1].disabled = true;
        assert_eq!((next_enabled(&items, 0, true), next_enabled(&items, 0, false), next_enabled(&items, 2, true)), (2, 2, 0));
        items.iter_mut().for_each(|item| item.disabled = true);
        assert_eq!(next_enabled(&items, 1, true), 1);
    }

    #[test]
    fn a_folder_without_a_host_is_no_failure() {
        assert!(missing_host("This is not a Git repository"));
        assert!(!missing_host("The network is down"));
    }
}
