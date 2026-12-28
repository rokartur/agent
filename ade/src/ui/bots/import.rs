//! Import from Grok Bot, step by step (`bots-import.tsx`): where the export is, which conversations to take, how the
//! reading goes, then what it would change, with the source of every item. Nothing reaches a bot before the last step,
//! and that can be undone.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use ade_core::bots::analysis::{Finding, FindingKind, Origin, Phase, Standing};
use ade_core::bots::import::{Completeness, Conversation, Role as Author};
use ade_core::bots::plan::{Change, Found, Import, Item, Section};
use ade_core::bots::routines::{Routine, Status, When};
use ade_host::bots::{
    Packages, PlanView, RoutineView, View, bots_import_apply, bots_import_history, bots_import_local, bots_import_plan, bots_import_prompt, bots_import_read, bots_import_routine, bots_import_run,
    bots_import_take, bots_import_undo,
};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClipboardItem, Context, Div, Entity, FontWeight, HighlightStyle, Role, SharedString, StyledText, Subscription, WeakEntity, Window, div};

use super::calendar::{tag, zone_options};
use super::faces::inset;
use super::form::checks;
use super::inbox::progress;
use super::model::{day_in, read_in_pass, time_in, zone};
use super::parts::*;
use super::room::said;
use super::state::{Acts, take};
use crate::look::page::{px, text};
use crate::look::{fade, look, mono_family};
use crate::query::{self, Held};
use crate::ui::automations::model::format_when;
use crate::ui::kit::badge::{Badge, Tone};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::checkbox::Checkbox;
use crate::ui::kit::input::Input;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::textarea::{Textarea, TextareaState};
use crate::ui::nav::BotPlace;

/// How many messages of a conversation stand on a page.
const PAGE: usize = 50;

fn complete(of: Completeness) -> (&'static str, Tone) {
    match of {
        Completeness::Complete => ("Complete", Tone::Success),
        Completeness::Unverified => ("Not verified", Tone::Warning),
        Completeness::Incomplete => ("Incomplete", Tone::Danger),
    }
}

fn phase(of: Phase) -> &'static str {
    match of {
        Phase::Reading => "Reading the conversations",
        Phase::Checking => "Checking what the first pass missed",
        Phase::Summing => "Writing the summary",
        Phase::Done => "Read",
    }
}

const KINDS: [FindingKind; 7] = [FindingKind::Rule, FindingKind::Preference, FindingKind::Decision, FindingKind::Open, FindingKind::Commitment, FindingKind::OneOff, FindingKind::Quote];

fn finding(of: FindingKind) -> &'static str {
    match of {
        FindingKind::Rule => "Rule",
        FindingKind::Preference => "Preference",
        FindingKind::Decision => "Decision",
        FindingKind::Open => "Open task",
        FindingKind::Commitment => "Commitment",
        FindingKind::OneOff => "One-off, kept in the history",
        FindingKind::Quote => "Quote, kept in the history",
    }
}

fn standing(of: Standing) -> &'static str {
    match of {
        Standing::Holds => "Holds",
        Standing::Replaced => "Replaced later",
        Standing::Withdrawn => "Taken back",
    }
}

fn section(of: Section) -> &'static str {
    match of {
        Section::Profile => "Profile",
        Section::Rule => "Rules and facts",
        Section::Open => "Open tasks",
        Section::Summary => "Where the work stands",
        Section::Procedure => "Procedures",
        Section::Routine => "Routines",
    }
}

fn changes(of: Change) -> (&'static str, Tone) {
    match of {
        Change::Add => ("New", Tone::Success),
        Change::Update => ("Changed", Tone::Info),
        Change::Same => ("Already there", Tone::Neutral),
        Change::Conflict => ("Conflict", Tone::Warning),
        Change::Remove => ("Taken back in the source", Tone::Danger),
    }
}

fn status(of: Status) -> (&'static str, Tone) {
    match of {
        Status::Restored => ("Restored", Tone::Success),
        Status::NeedsInput => ("Needs you", Tone::Warning),
        Status::Unsupported => ("Not supported", Tone::Danger),
    }
}

/// When a routine runs: as the source says it, and as the form offers it.
const WHENS: [(When, &str, &str); 5] = [
    (When::Cron, "cron", "By cron"),
    (When::Interval, "interval", "Every number of minutes"),
    (When::Once, "once", "Once"),
    (When::Event, "event", "When something happens"),
    (When::Unknown, "unknown", "Not known"),
];

fn when_key(of: When) -> &'static str {
    WHENS.iter().find(|(when, ..)| *when == of).map_or("unknown", |(_, key, _)| key)
}

fn author(of: Author) -> &'static str {
    match of {
        Author::User => "User",
        Author::Bot => "Bot",
        Author::Tool => "Tool",
        Author::Event => "Event",
    }
}

/// The schedule of a routine and where its result goes, in a line.
fn schedule(of: &Routine) -> String {
    let runs = if of.when == When::Unknown { "No schedule in the source".to_string() } else { format!("{}: {}", when_key(of.when), of.schedule) };
    let zone = match of.when {
        When::Cron | When::Once if of.time_zone.is_empty() => ", no time zone in the source".to_string(),
        When::Cron | When::Once => format!(", {}", of.time_zone),
        _ => String::new(),
    };
    let to = if of.recipients.is_empty() { ". No recipient".to_string() } else { format!(". Goes to {}", of.recipients.join(", ")) };
    format!("{runs}{zone}{to}")
}

/// The names in a list with commas.
fn listed(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|one| !one.is_empty()).map(String::from).collect()
}

pub struct ImportPage {
    ctx: Ctx,
    /// Empty for a new one.
    id: String,
    pub(super) start: Option<Entity<Start>>,
    one: Option<Entity<One>>,
}

impl ImportPage {
    pub fn new(id: String, _: &mut Window, cx: &mut Context<ImportPage>) -> ImportPage {
        ImportPage { ctx: Ctx::new(cx), id, start: None, one: None }
    }
}

impl Render for ImportPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(view) = self.ctx.view(cx) else { return div().into_any_element() };
        let one = view.imports.iter().find(|one| one.id == self.id);
        let acts = self.ctx.acts.clone();
        let shown: AnyElement = match one {
            Some(one) => self.one.get_or_insert_with(|| cx.new(|cx| One::new(one, &acts, cx))).clone().into_any_element(),
            None => self.start.get_or_insert_with(|| cx.new(|cx| Start::new(String::new(), &acts, window, cx))).clone().into_any_element(),
        };
        let title = one.map_or("Import from Grok Bot".to_string(), |one| format!("Import of {}", one.name));
        let all = one.is_some().then(|| button("all-imports", "All imports", Variant::Secondary).on_click(|_, window, cx| go(BotPlace::Import(String::new()), window, cx)));
        page("bots-import", "Import from Grok Bot")
            .child(page_head(title, "The source is only read. Passwords and tokens are never taken, and are removed from what an export holds.", cx).children(all))
            .children(notices(&self.ctx.acts, cx))
            .child(scroll("bots-import-scroll").child(column().child(shown)))
            .into_any_element()
    }
}

// ---- Where from, and what -------------------------------------------------------------------------------------------

pub(super) struct Start {
    ctx: Ctx,
    /// The import a newer export goes to; empty for a new one.
    into: String,
    path: Entity<InputState>,
    pub(super) found: Option<Rc<Packages>>,
    /// The conversations to take, by package.
    pub(super) chosen: Vec<HashSet<String>>,
    asking: bool,
    local: Held<String>,
    _changes: [Subscription; 2],
}

impl Start {
    fn new(into: String, acts: &Entity<Acts>, window: &mut Window, cx: &mut Context<Start>) -> Start {
        let path = cx.new(|cx| InputState::new(window, cx));
        let local = query::fresh("import-local", bots_import_local, cx);
        let typed = cx.subscribe_in(&path, window, |start, _, event: &InputEvent, _, cx| match event {
            InputEvent::PressEnter { .. } => start.read(cx),
            _ => cx.notify(),
        });
        let _changes = [typed, query::watch(&local, cx)];
        Start { ctx: Ctx::sharing(acts, cx), into, path, found: None, chosen: Vec::new(), asking: false, local, _changes }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let path = self.path.read(cx).value().to_string();
        if path.trim().is_empty() || self.ctx.busy(cx) {
            return;
        }
        self.found = None;
        let this = cx.weak_entity();
        self.ctx.acts.update(cx, |acts, cx| {
            acts.run(
                "read",
                "",
                move |app| bots_import_read(app, path),
                cx,
                move |found: Packages, cx| {
                    let _ = this.update(cx, |start, cx| {
                        start.chosen = found.packages.iter().map(|offer| offer.conversations.iter().map(|one| one.id.clone()).collect()).collect();
                        start.found = Some(Rc::new(found));
                        cx.notify();
                    });
                },
            )
        });
        cx.notify();
    }

    pub(super) fn read_at(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        self.path.update(cx, |field, cx| field.set_value(path, window, cx));
        self.read(cx);
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (this, caller, window) = (cx.weak_entity(), crate::host::caller(window, cx), window.window_handle());
        let from = Some(self.path.read(cx).value().to_string()).filter(|path| !path.is_empty());
        self.ctx.acts.update(cx, |acts, cx| {
            acts.run(
                "run",
                "",
                move |_| ade_host::folder_dialog::project_pick_folder(caller, from),
                cx,
                move |path: Option<String>, cx| {
                    let Some(path) = path else { return };
                    let _ = window.update(cx, |_, window, cx| this.update(cx, |start, cx| start.read_at(path, window, cx)));
                },
            )
        });
    }

    fn so_far(&self, view: &View, window: &mut Window, cx: &mut App) -> AnyElement {
        let mut rows: Vec<AnyElement> = Vec::new();
        for one in &view.imports {
            let place = match &one.applied {
                Some(applied) if !applied.undone => format!("In {}", view.bots.iter().find(|bot| bot.id == one.bot).map_or("a removed bot", |bot| &bot.name)),
                _ if !one.analysis.stopped.is_empty() => "Stopped".into(),
                _ => phase(one.analysis.phase).into(),
            };
            let id = one.id.clone();
            let opens = link(SharedString::from(format!("import-{}", one.id)), one.name.clone(), window, cx).flex_1().on_click(move |_, window, cx| go(BotPlace::Import(id.clone()), window, cx));
            rows.push(line_row(cx).child(opens).child(quiet(place, cx)).child(quiet(format_when(one.updated), cx)).into_any_element());
        }
        div().id("imports").role(Role::Region).aria_label("Imports so far").flex().flex_col().flex_none().child(subhead("Imports so far")).child(stacked().children(rows)).into_any_element()
    }

    fn package(&self, index: usize, found: &Rc<Packages>, view: &View, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let offer = &found.packages[index];
        let chosen = self.chosen.get(index).cloned().unwrap_or_default();
        let target = if self.into.is_empty() { offer.known.clone() } else { self.into.clone() };
        let known = view.imports.iter().find(|one| one.id == target);
        let id = |part: &str| SharedString::from(format!("package-{index}-{part}"));
        let conversations: Vec<Div> = offer
            .conversations
            .iter()
            .map(|one| {
                let of = one.id.clone();
                let change = cx.processor(move |start: &mut Start, on: bool, _, cx| {
                    let Some(chosen) = start.chosen.get_mut(index) else { return };
                    if on {
                        chosen.insert(of.clone());
                    } else {
                        chosen.remove(&of);
                    }
                    cx.notify();
                });
                let title = if one.title.is_empty() { "Untitled".to_string() } else { one.title.clone() };
                let id = id(&one.id);
                div().child(Checkbox::new(id.clone(), chosen.contains(&one.id)).label(title).on_change(change)).child(conversation(&id, one, cx))
            })
            .collect();
        let left_out = (!offer.skipped.is_empty()).then(|| {
            let lines = offer.skipped.clone();
            details(id("skipped"), format!("{} files were left out", lines.len()), 0., window, cx, move |_, cx| div().children(lines.into_iter().map(|line| quiet(line, cx))).into_any_element())
        });
        let command = known.map(|one| one.command.clone()).unwrap_or_default();
        // The order of the source, not the one they were chosen in.
        let taken: Vec<String> = offer.conversations.iter().map(|one| one.id.clone()).filter(|id| chosen.contains(id)).collect();
        let (path, acts) = (found.path.clone(), self.ctx.acts.clone());
        let import = button(id("take"), known.map_or("Import and read".to_string(), |one| format!("Add to the import of {}", one.name)), Variant::Primary)
            .disabled((taken.is_empty() && !offer.conversations.is_empty()) || self.ctx.busy(cx))
            .on_click(move |_, window, cx| {
                let (path, taken, target, command, window) = (path.clone(), taken.clone(), target.clone(), command.clone(), window.window_handle());
                acts.update(cx, |acts, cx| {
                    acts.run(
                        "take",
                        "",
                        move |app| bots_import_take(app, path, index as u32, taken, target, command),
                        cx,
                        move |changed, cx| {
                            take(changed.view, cx);
                            let _ = window.update(cx, |_, window, cx| go(BotPlace::Import(changed.made), window, cx));
                        },
                    )
                });
            });
        let named = |none: &str| if offer.name.is_empty() { none.to_string() } else { offer.name.clone() };
        card(id("card"), named("Export"), cx)
            .role(Role::Region)
            .child(heading(named("An unnamed bot")))
            .when(!offer.role.is_empty(), |card| card.child(SharedString::from(offer.role.clone())))
            .child(quiet(format!("{} memories · {} skills · {} routines · {}", offer.memories, offer.skills, offer.routines, offer.formats.join(", ")), cx))
            .child(checks("package-conversations", "Conversations").children(conversations))
            .children(left_out)
            .child(line().child(import).when(known.is_some(), |line| line.child(quiet("Messages it already has are not taken twice.", cx))))
            .into_any_element()
    }
}

impl Render for Start {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(view) = self.ctx.view(cx) else { return div().into_any_element() };
        let imports = (self.into.is_empty() && !view.imports.is_empty()).then(|| self.so_far(&view, window, cx));
        let asking = self.asking;
        let export = card("export", "Export", cx)
            .role(Role::Region)
            .child(heading("1. Get an export"))
            .child("Ask Grok Bot for its own export and save the ZIP. The copy its app keeps on this computer often holds only the last messages, so an import of it can say “incomplete”.")
            .child(
                line()
                    .child(button("copy-prompt", "Copy the message for Grok Bot", Variant::Secondary).on_click(|_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(bots_import_prompt()))))
                    .child(button("read-prompt", if asking { "Hide it" } else { "Read it" }, Variant::Ghost).on_click(cx.listener(|start, _, _, cx| {
                        start.asking = !start.asking;
                        cx.notify();
                    }))),
            )
            .when(asking, |card| card.child(pre("prompt", &bots_import_prompt(), None, cx)));
        let local = self.local.data(cx).map(|path| path.to_string()).filter(|path| !path.is_empty());
        let local = local.map(|path| {
            let click = cx.listener(move |start, _, window, cx| start.read_at(path.clone(), window, cx));
            button("local-copy", "Use Grok Bot's copy on this computer", Variant::Ghost).on_click(click)
        });
        let choose = card("choose", "2. Choose what to read", cx)
            .role(Role::Form)
            .child(heading("2. Choose what to read"))
            .child(Input::new(&self.path, "A ZIP, a transcript.md, or a folder with exports of several bots").muted(look(cx).text_secondary).labelled())
            .child(
                line()
                    .child(
                        button("look-inside", "Look inside", Variant::Primary)
                            .disabled(self.path.read(cx).value().trim().is_empty())
                            .loading(self.ctx.acts.read(cx).busy == "read")
                            .on_click(cx.listener(|start, _, _, cx| start.read(cx))),
                    )
                    .child(button("choose-folder", "Choose a folder…", Variant::Secondary).on_click(cx.listener(|start, _, window, cx| start.pick(window, cx))))
                    .children(local),
            );
        let found = self.found.clone();
        let nothing = found.as_ref().is_some_and(|found| found.packages.is_empty());
        let mut packages: Vec<AnyElement> = Vec::new();
        if let Some(found) = &found {
            for index in 0..found.packages.len() {
                packages.push(self.package(index, found, &view, window, cx));
            }
        }
        div()
            .flex()
            .flex_col()
            // Under an import its parts stand in a plain block.
            .when(self.into.is_empty(), |start| start.gap(px(12.)))
            .children(imports)
            .child(export)
            .child(choose)
            .when(nothing, |start| start.child(empty("Nothing to import was found there.", cx)))
            .children(packages)
            .into_any_element()
    }
}

/// How much of a conversation there is, and what is missing.
fn conversation(id: &str, found: &Found, cx: &App) -> Div {
    let (label, tone) = complete(found.completeness);
    let mut facts = format!("{} messages", found.messages);
    if let (Some(first), Some(last)) = (found.first.filter(|at| *at > 0), found.last.filter(|at| *at > 0)) {
        facts += &format!(", {} to {}", format_when(first), format_when(last));
    }
    if found.attachments > 0 {
        facts += &format!(", {} attachments", found.attachments);
    }
    div()
        .pl(px(24.))
        .child(quiet(Badge::new(SharedString::from(format!("{id}-complete")), label).small().tone(tone), cx).flex().flex_wrap().items_center().gap_x(px(4.)).child(facts))
        .children(found.gaps.iter().map(|gap| quiet(SharedString::from(gap.clone()), cx)))
}

/// `.bots-pre`; `side` is the color of an old or a new text.
fn pre(id: impl Into<gpui_kit::ElementId>, words: &str, side: Option<gpui_kit::Hsla>, cx: &App) -> AnyElement {
    let ground = side.map_or(look(cx).surface_muted, |color| fade(color, 0.09));
    text(ScrollArea::plain(id, ScrollbarAxis::Vertical), 400, 12., 17.)
        .flex_none()
        .max_h(px(288.))
        .rounded(px(6.))
        .bg(ground)
        .font_family(mono_family(cx))
        .child(div().px(px(10.)).py(px(8.)).child(SharedString::from(words.to_string())))
        .into_any_element()
}

// ---- One import -----------------------------------------------------------------------------------------------------

/// What an import would change in `bot`, as it was worked out for a state of the bots.
struct Plan {
    key: String,
    bot: String,
    held: Held<PlanView>,
    _watch: Subscription,
}

struct One {
    ctx: Ctx,
    id: String,
    /// The conversation that is read, by its id.
    reading: Option<(String, Entity<History>)>,
    adding: Option<Entity<Start>>,
    /// The kind of findings shown; None for all.
    kind: Option<FindingKind>,
    /// The finding whose source is open.
    source: Option<(String, Entity<History>)>,
    /// The bot it goes to; empty for a new one.
    bot: String,
    enable: bool,
    /// What the user chose in the preview, by item.
    changed: HashMap<String, bool>,
    plan: Option<Plan>,
    /// The last plan and its bot: it shows while the next one for that bot is worked out.
    last: Option<(String, Rc<PlanView>)>,
    /// The items whose source is open.
    sources: HashMap<String, Entity<History>>,
    /// The routines that are filled in, by id.
    forms: HashMap<String, Entity<RoutineForm>>,
}

impl One {
    fn new(one: &Import, acts: &Entity<Acts>, cx: &mut Context<One>) -> One {
        One {
            ctx: Ctx::sharing(acts, cx),
            id: one.id.clone(),
            reading: None,
            adding: None,
            kind: None,
            source: None,
            bot: one.bot.clone(),
            enable: false,
            changed: HashMap::new(),
            plan: None,
            last: None,
            sources: HashMap::new(),
            forms: HashMap::new(),
        }
    }

    fn progress(&self, one: &Import, done: bool, cx: &mut Context<Self>) -> AnyElement {
        let analysis = &one.analysis;
        let (read, all) = read_in_pass(one);
        let (id, on, acts) = (one.id.clone(), !one.running, self.ctx.acts.clone());
        let pause = button("pause", if one.running { "Pause" } else { "Go on" }, Variant::Secondary).disabled(self.ctx.busy(cx)).on_click(move |_, _, cx| {
            let id = id.clone();
            acts.update(cx, |acts, cx| acts.run("run", "", move |app| bots_import_run(app, id, on), cx, take));
        });
        let next = (!analysis.next_step.is_empty()).then(|| {
            const LEAD: &str = "Next step:";
            let bold = HighlightStyle { font_weight: Some(FontWeight(700.)), ..HighlightStyle::default() };
            div().child(StyledText::new(format!("{LEAD} {}", analysis.next_step)).with_highlights([(0..LEAD.len(), bold)]))
        });
        card("progress", "Progress", cx)
            .role(Role::Region)
            .child(line().child(heading(phase(analysis.phase))).child(spacer()).when(!done, |line| line.child(pause)))
            .when(!done, |card| {
                card.child(progress("messages-read".into(), "Messages read", read, all, cx))
                    .child(quiet(format!("{read} of {all} messages in this pass, {} parts read. It goes on after a restart.", analysis.batches), cx))
            })
            .when(!analysis.stopped.is_empty() && !one.running, |card| card.child(alert("stopped", analysis.stopped.clone())))
            .children(summary("summary", &analysis.summary))
            .children(next)
            .into_any_element()
    }

    fn conversations(&mut self, one: &Import, cx: &mut Context<Self>) -> AnyElement {
        let mut rows: Vec<AnyElement> = Vec::new();
        for each in &one.conversations {
            let id = format!("conversation-{}", each.id);
            let history = self.reading.as_ref().filter(|(open, _)| *open == each.id).map(|(_, history)| history.clone());
            let (of, import, open) = (each.id.clone(), one.id.clone(), history.is_some());
            let read = button(SharedString::from(format!("{id}-read")), if open { "Close" } else { "Read" }, Variant::Ghost).on_click(cx.listener(move |one, _, _, cx| {
                one.reading = (!open).then(|| (of.clone(), cx.new(|cx| History::new(&import, &of, "", cx))));
                cx.notify();
            }));
            let title = if each.title.is_empty() { "Untitled".to_string() } else { each.title.clone() };
            rows.push(
                card(SharedString::from(id.clone()), title.clone(), cx)
                    .role(Role::ListItem)
                    .child(line().child(heading(title)).child(spacer()).child(read))
                    .child(conversation(&id, each, cx))
                    .children(history)
                    .into_any_element(),
            );
        }
        let adding = self.adding.is_some();
        let id = one.id.clone();
        let add = button("add-export", if adding { "Close" } else { "Add a newer export" }, Variant::Ghost).on_click(cx.listener(move |one, _, window, cx| {
            let acts = one.ctx.acts.clone();
            one.adding = if adding { None } else { Some(cx.new(|cx| Start::new(id.clone(), &acts, window, cx))) };
            cx.notify();
        }));
        part("conversations", "Conversations").child(subhead("Conversations").child(add)).children(self.adding.clone()).child(stacked().children(rows)).into_any_element()
    }

    fn findings(&mut self, one: &Import, cx: &mut Context<Self>) -> AnyElement {
        let findings = &one.analysis.findings;
        let words: HashMap<&str, &str> = findings.iter().map(|finding| (finding.id.as_str(), finding.text.as_str())).collect();
        let cards: Vec<AnyElement> = findings.iter().filter(|finding| self.kind.is_none_or(|kind| finding.kind == kind)).take(200).map(|finding| self.finding(finding, &words, &one.id, cx)).collect();
        let this = cx.weak_entity();
        let kinds = Choice::new("kind", "Kind", self.kind.map_or("", finding))
            .hide_label()
            .options([("".to_string(), format!("Everything ({})", findings.len()))])
            .options(KINDS.map(|kind| (finding(kind), finding(kind))))
            .on_change(move |next, _, cx| {
                let _ = this.update(cx, |one, cx| {
                    one.kind = KINDS.into_iter().find(|kind| finding(*kind) == next);
                    cx.notify();
                });
            });
        part("findings", "What was found").child(subhead("What was found").child(kinds)).child(stacked().children(cards)).into_any_element()
    }

    fn finding(&self, of: &Finding, words: &HashMap<&str, &str>, import: &str, cx: &mut Context<Self>) -> AnyElement {
        let id = |part: &str| SharedString::from(format!("finding-{}-{part}", of.id));
        let badge = |part: &str, label: &'static str| Badge::new(id(part), label).small();
        let origin = match of.origin {
            Origin::User => None,
            Origin::Bot => Some("Proposed by the bot"),
            Origin::Quote => Some("Quoted"),
            Origin::Inferred => Some("Inferred"),
        };
        let history = self.source.as_ref().filter(|(open, _)| *open == of.id).map(|(_, history)| history.clone());
        let open = history.is_some();
        let label = match (open, of.sources.len()) {
            (true, _) => "Close the source".to_string(),
            (_, 1) => "Source: 1 message".into(),
            (_, count) => format!("Source: {count} messages"),
        };
        let (key, import, conversation, from) = (of.id.clone(), import.to_string(), of.conversation.clone(), of.sources.first().cloned().unwrap_or_default());
        let source = button(id("source"), label, Variant::Ghost).on_click(cx.listener(move |one, _, _, cx| {
            one.source = (!open).then(|| (key.clone(), cx.new(|cx| History::new(&import, &conversation, &from, cx))));
            cx.notify();
        }));
        card(id("card"), of.text.clone(), cx)
            .role(Role::ListItem)
            .child(
                line()
                    .child(badge("kind", finding(of.kind)))
                    .child(badge("standing", standing(of.standing)).tone(if of.standing == Standing::Holds { Tone::Success } else { Tone::Neutral }))
                    .children(origin.map(|label| badge("origin", label)))
                    .when(of.priority == "high", |line| line.child(badge("important", "Important").tone(Tone::Warning))),
            )
            .child(SharedString::from(of.text.clone()))
            .when(!of.scope.is_empty(), |card| card.child(quiet(format!("When: {}", of.scope), cx)))
            .when(!of.exceptions.is_empty(), |card| card.child(quiet(format!("Except: {}", of.exceptions), cx)))
            .children(words.get(of.ended_by.as_str()).map(|now| quiet(format!("Now: {now}"), cx)))
            .children(of.conflicts.iter().map(|other| quiet(format!("Contradicts: {}", words.get(other.as_str()).unwrap_or(&"")), cx)))
            .child(source)
            .children(history)
            .into_any_element()
    }

    /// The plan for the chosen bot in the present state of the bots.
    fn plan(&mut self, view: &View, cx: &mut Context<Self>) -> (Option<Rc<PlanView>>, Option<SharedString>) {
        let key = format!("import-plan/{}/{}/{}", self.id, self.bot, view.revision);
        if self.plan.as_ref().is_none_or(|plan| plan.key != key) {
            let (id, bot) = (self.id.clone(), self.bot.clone());
            let held = query::query(key.clone(), move |app| bots_import_plan(app, id.clone(), bot.clone()), cx);
            let _watch = query::watch(&held, cx);
            self.plan = Some(Plan { key, bot: self.bot.clone(), held, _watch });
        }
        let Some(plan) = &self.plan else { return (None, None) };
        if let Some(data) = plan.held.data(cx) {
            self.last = Some((plan.bot.clone(), data.clone()));
        }
        // The choices stay while the plan of the same bot is worked out again. Another bot's plan is not this one's.
        (self.last.as_ref().filter(|(bot, _)| *bot == self.bot).map(|(_, plan)| plan.clone()), plan.held.error(cx).cloned())
    }

    fn choose(&mut self, items: &[String], on: bool, cx: &mut Context<Self>) {
        self.changed.extend(items.iter().map(|id| (id.clone(), on)));
        cx.notify();
    }

    fn preview(&mut self, view: &Rc<View>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (plan, error) = self.plan(view, cx);
        let this = cx.weak_entity();
        let to = Choice::new("goes-to", "Goes to", &self.bot).options(bot_options(view, ("", "A new bot"))).on_change(move |next, _, cx| {
            let _ = this.update(cx, |one, cx| {
                (one.bot, one.changed) = (next, HashMap::new());
                cx.notify();
            });
        });
        let failed = error.is_some();
        let preview = part("preview", "Preview").child(subhead("What changes").child(to)).children(error.map(|error| alert("plan-failed", error)));
        let Some(plan) = plan else {
            return preview.when(!failed, |preview| preview.child(div().id("plan-reading").role(Role::Status).child("Working out what changes…"))).into_any_element();
        };
        let open: Vec<&Item> = plan.items.iter().filter(|item| item.change != Change::Same).collect();
        let chosen = |item: &Item| self.changed.get(&item.id).copied().unwrap_or(item.chosen);
        let taken: Vec<String> = open.iter().filter(|item| chosen(item)).map(|item| item.id.clone()).collect();
        let (count, of) = (taken.len(), open.len());
        let mut sections: Vec<Section> = Vec::new();
        for item in &plan.items {
            if !sections.contains(&item.section) {
                sections.push(item.section);
            }
        }
        let mut cards: Vec<AnyElement> = Vec::new();
        for of in sections {
            cards.push(self.section(of, &plan.items, cx));
        }
        if !plan.routines.is_empty() {
            let mut rows: Vec<AnyElement> = Vec::new();
            for each in &plan.routines {
                rows.push(self.routine(each, window, cx));
            }
            let simulated = card("routines", "Routines and when they would run", cx)
                .role(Role::Region)
                .child(heading("Routines and when they would run"))
                .child(quiet("A simulation: nothing is sent and nothing starts.", cx))
                .child(stacked().children(rows));
            cards.push(simulated.into_any_element());
        }
        let (id, bot, enable, acts) = (self.id.clone(), self.bot.clone(), self.enable, self.ctx.acts.clone());
        let this = cx.weak_entity();
        let import = Button::new("apply").variant(Variant::Primary).label(format!("Import {count} of {of}")).disabled(count == 0 || view.read_only || self.ctx.busy(cx) || failed).on_click(
            move |_, window, cx| {
                let (id, bot, taken, this, window) = (id.clone(), bot.clone(), taken.clone(), this.clone(), window.window_handle());
                acts.update(cx, |acts, cx| {
                    acts.run(
                        "apply",
                        "Imported.",
                        move |app| bots_import_apply(app, id, bot, taken, enable),
                        cx,
                        move |changed, cx| {
                            take(changed.view, cx);
                            let _ = this.update(cx, |one, _| one.changed.clear());
                            let _ = window.update(cx, |_, window, cx| go(BotPlace::Bot(changed.made, Some("memory".into())), window, cx));
                        },
                    )
                });
            },
        );
        let last = card("import-now", "Import", cx)
            .role(Role::Group)
            .child(
                Checkbox::new("enable", enable)
                    .label("Switch its routines on at once")
                    .muted(look(cx).text_secondary)
                    .description("Off by default, so a routine does not run twice while Grok Bot still has it.")
                    .on_change(cx.processor(|one: &mut One, on: bool, _, cx| {
                        one.enable = on;
                        cx.notify();
                    })),
            )
            .child(line().child(import).when(view.read_only, |line| line.child(quiet("Bots are read-only.", cx))));
        preview.when(of == 0, |preview| preview.child(empty("Everything is there already.", cx))).children(cards).child(last).into_any_element()
    }

    fn section(&self, of: Section, items: &[Item], cx: &mut Context<Self>) -> AnyElement {
        let name = section(of);
        let id = |part: &str| SharedString::from(format!("section-{name}-{part}"));
        let list: Vec<&Item> = items.iter().filter(|item| item.section == of).collect();
        let own: Vec<String> = list.iter().filter(|item| item.change != Change::Same).map(|item| item.id.clone()).collect();
        let mut head = line().child(heading(name)).child(spacer());
        if own.len() > 1 {
            for (label, on) in [("Take all", true), ("None", false)] {
                let own = own.clone();
                head = head.child(button(id(label), label, Variant::Ghost).on_click(cx.listener(move |one, _, _, cx| one.choose(&own, on, cx))));
            }
        }
        card(id("card"), name, cx).role(Role::Region).child(head).child(stacked().children(list.into_iter().map(|item| self.diff(item, cx)).collect::<Vec<_>>())).into_any_element()
    }

    /// One thing the import would change: what is there now, and what comes.
    fn diff(&self, item: &Item, cx: &mut Context<Self>) -> AnyElement {
        let id = |part: &str| SharedString::from(format!("item-{}-{part}", item.id));
        let (label, tone) = changes(item.change);
        let same = item.change == Change::Same;
        let title = if same {
            div().flex_1().child(SharedString::from(item.title.clone()))
        } else {
            let of = item.id.clone();
            let on = self.changed.get(&item.id).copied().unwrap_or(item.chosen);
            let change = cx.processor(move |one: &mut One, on: bool, _, cx| one.choose(std::slice::from_ref(&of), on, cx));
            div().flex_1().min_w_0().child(Checkbox::new(id("take"), on).label(item.title.clone()).on_change(change))
        };
        let history = self.sources.get(&item.id).cloned();
        let open = history.is_some();
        let (danger, success) = (look(cx).danger, look(cx).success);
        let source = (!item.source.conversation.is_empty()).then(|| {
            let (key, import, source) = (item.id.clone(), self.id.clone(), item.source.clone());
            button(id("source"), if open { "Close the source" } else { "Source" }, Variant::Ghost).on_click(cx.listener(move |one, _, _, cx| {
                if one.sources.remove(&key).is_none() {
                    let history = cx.new(|cx| History::new(&import, &source.conversation, &source.message, cx));
                    one.sources.insert(key.clone(), history);
                }
                cx.notify();
            }))
        });
        diffed(cx)
            .id(id("row"))
            .role(Role::ListItem)
            .child(div().flex().items_center().gap(px(8.)).child(title).child(Badge::new(id("change"), label).small().tone(tone)))
            .when(!same && !item.old.is_empty(), |diff| diff.child(pre(id("old"), &item.old, Some(danger), cx)))
            .when(!same && !item.new.is_empty(), |diff| diff.child(pre(id("new"), &item.new, Some(success), cx)))
            .when(!item.why.is_empty(), |diff| diff.child(quiet(SharedString::from(item.why.clone()), cx)))
            .children(source)
            .children(history)
            .into_any_element()
    }

    fn routine(&self, of: &RoutineView, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let routine = &of.routine;
        let id = |part: &str| SharedString::from(format!("routine-{}-{part}", routine.id));
        let (label, tone) = status(routine.status);
        let next = (!of.next.is_empty()).then(|| {
            let (zone, tag) = (zone(&routine.time_zone), tag(cx));
            let times: Vec<String> = of.next.iter().map(|at| format!("{} {}", day_in(*at, &zone), time_in(*at, &zone, &tag))).collect();
            quiet(format!("Next: {}", times.join(", ")), cx)
        });
        let form = match self.forms.get(&routine.id) {
            Some(form) => form.clone().into_any_element(),
            None => {
                let kept = routine.clone();
                let label = if routine.status == Status::NeedsInput { "Fill in what is missing" } else { "Edit" };
                button(id("edit"), label, Variant::Ghost)
                    .on_click(cx.listener(move |one, _, window, cx| {
                        let (import, acts, this) = (one.id.clone(), one.ctx.acts.clone(), cx.weak_entity());
                        one.forms.insert(kept.id.clone(), cx.new(|cx| RoutineForm::new(kept.clone(), import, acts, this, window, cx)));
                        cx.notify();
                    }))
                    .into_any_element()
            }
        };
        diffed(cx)
            .id(id("row"))
            .role(Role::ListItem)
            .child(div().flex().items_center().gap(px(8.)).child(div().flex_1().child(SharedString::from(routine.name.clone()))).child(Badge::new(id("status"), label).small().tone(tone)))
            .child(quiet(schedule(routine), cx))
            .children(routine.why.iter().map(|line| quiet(SharedString::from(line.clone()), cx)))
            .children(next)
            .child(form)
            .into_any_element()
    }

    fn undo(&self, one: &Import, view: &View, cx: &mut Context<Self>) -> Option<AnyElement> {
        let applied = one.applied.as_ref()?;
        let bot = view.bots.iter().find(|bot| bot.id == one.bot);
        let said = if applied.undone {
            "This import was undone. The history stays here.".to_string()
        } else {
            format!("In {} since {}.", bot.map_or("a removed bot", |bot| &bot.name), format_when(applied.at))
        };
        let (id, acts) = (one.id.clone(), self.ctx.acts.clone());
        let opens = bot.map(|bot| {
            let id = bot.id.clone();
            button("open-bot", format!("Open {}", bot.name), Variant::Secondary).on_click(move |_, window, cx| go(BotPlace::Bot(id.clone(), Some("memory".into())), window, cx))
        });
        let foot = line().children(opens).child(button("undo-import", "Undo the import", Variant::Ghost).disabled(self.ctx.busy(cx)).on_click(move |_, _, cx| {
            let id = id.clone();
            acts.update(cx, |acts, cx| {
                acts.run("run", "Undone. Its routines are gone; the history, your sessions and your own edits stay.", move |app| bots_import_undo(app, id), cx, take);
            });
        }));
        Some(card("undo", "Undo", cx).role(Role::Region).child(said).when(!applied.undone, |card| card.child(foot)).into_any_element())
    }
}

impl Render for One {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(view) = self.ctx.view(cx) else { return div().into_any_element() };
        let Some(one) = view.imports.iter().find(|one| one.id == self.id) else { return div().into_any_element() };
        let done = one.analysis.phase == Phase::Done || one.conversations.is_empty();
        let progress = self.progress(one, done, cx);
        let conversations = self.conversations(one, cx);
        let findings = (!one.analysis.findings.is_empty()).then(|| self.findings(one, cx));
        let preview = done.then(|| self.preview(&view, window, cx));
        div().flex().flex_col().gap(px(12.)).child(progress).child(conversations).children(findings).children(preview).children(self.undo(one, &view, cx)).into_any_element()
    }
}

/// A part of the page under its heading; its cards follow each other without a gap of their own, as in the web.
fn part(id: &'static str, name: &'static str) -> gpui_kit::Stateful<Div> {
    div().id(id).role(Role::Region).aria_label(name).flex().flex_col().flex_none()
}

fn alert(id: &'static str, words: impl Into<SharedString>) -> impl IntoElement {
    div().id(id).role(Role::Alert).child(words.into())
}

/// `.bots-diff`.
fn diffed(cx: &App) -> Div {
    div().flex().flex_col().gap(px(6.)).pt(px(8.)).border_t_1().border_color(look(cx).border_subtle)
}

// ---- The messages of a conversation ---------------------------------------------------------------------------------

/// The messages of an imported conversation, a page of them at a time.
struct History {
    read: Held<Conversation>,
    /// The message that is the source of something; empty for none.
    from: String,
    /// None until the conversation is there: then the page with its source.
    first: Option<usize>,
    _read: Subscription,
}

/// Where the page that shows `from` begins.
fn first_of(messages: &[ade_core::bots::import::Message], from: &str) -> usize {
    messages.iter().position(|message| !from.is_empty() && message.id == from).unwrap_or(0).saturating_sub(3)
}

impl History {
    fn new(import: &str, conversation: &str, from: &str, cx: &mut Context<History>) -> History {
        let key = format!("import-history/{import}/{conversation}");
        let (import, conversation) = (import.to_string(), conversation.to_string());
        let read = query::query(key, move |app| bots_import_history(app, import.clone(), conversation.clone()), cx);
        let _read = query::watch(&read, cx);
        History { read, from: from.into(), first: None, _read }
    }

    fn turn(&mut self, to: usize, cx: &mut Context<Self>) {
        self.first = Some(to);
        cx.notify();
    }
}

impl Render for History {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(error) = self.read.error(cx).cloned() {
            return alert("history-failed", error).into_any_element();
        }
        let Some(conversation) = self.read.data(cx).cloned() else {
            return div().id("history-reading").role(Role::Status).child("Reading the conversation…").into_any_element();
        };
        let messages = &conversation.messages;
        let (first, all) = (*self.first.get_or_insert_with(|| first_of(messages, &self.from)), messages.len());
        let accent = look(cx).accent;
        let rows: Vec<_> = messages
            .iter()
            .enumerate()
            .skip(first)
            .take(PAGE)
            .map(|(at, message)| {
                let source = !self.from.is_empty() && message.id == self.from;
                let named = if message.author.is_empty() { author(message.role).to_string() } else { message.author.clone() };
                let head = text(div(), 500, 14., 20.)
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(named)
                    .when(!message.tool.is_empty(), |head| head.child(quiet(SharedString::from(message.tool.clone()), cx)))
                    .children(message.at.map(|at| quiet(format_when(at), cx)));
                said(message.role == Author::User, ("message", at), cx)
                    .when(source, |row| row.shadow(inset(accent, 1.)))
                    .child(head)
                    .children(written(("message-text", at), &message.text))
                    .children(message.attachments.iter().map(|file| quiet(format!("{}{}", file.name, if file.path.is_empty() { ", not in the export" } else { "" }), cx)))
            })
            .collect();
        let turns = (all > PAGE).then(|| {
            line()
                .items_end()
                .gap(px(8.))
                .child(button("earlier", "Earlier", Variant::Ghost).disabled(first == 0).on_click(cx.listener(move |history, _, _, cx| history.turn(first.saturating_sub(PAGE), cx))))
                .child(quiet(format!("{} to {} of {all}", first + 1, all.min(first + PAGE)), cx))
                .child(button("later", "Later", Variant::Ghost).disabled(first + PAGE >= all).on_click(cx.listener(move |history, _, _, cx| history.turn(first + PAGE, cx))))
        });
        div().flex().flex_col().gap(px(8.)).child(div().id("history").role(Role::List).aria_label("Messages").flex().flex_col().gap(px(10.)).children(rows)).children(turns).into_any_element()
    }
}

// ---- A routine that is filled in ------------------------------------------------------------------------------------

struct RoutineForm {
    routine: Routine,
    import: String,
    acts: Entity<Acts>,
    page: WeakEntity<One>,
    schedule: Entity<InputState>,
    steps: Entity<TextareaState>,
    recipients: Entity<InputState>,
    _changes: [Subscription; 3],
}

impl RoutineForm {
    fn new(routine: Routine, import: String, acts: Entity<Acts>, page: WeakEntity<One>, window: &mut Window, cx: &mut Context<RoutineForm>) -> RoutineForm {
        let schedule = field(routine.schedule.clone(), window, cx);
        let recipients = field(routine.recipients.join(", "), window, cx);
        let steps = area(routine.steps.clone(), 4, window, cx);
        let entered = |form: &mut RoutineForm, _: &Entity<InputState>, event: &InputEvent, _: &mut Window, cx: &mut Context<RoutineForm>| {
            if let InputEvent::PressEnter { .. } = event {
                form.save(cx);
            }
        };
        let _changes = [cx.subscribe_in(&schedule, window, entered), cx.subscribe_in(&recipients, window, entered), cx.observe(&acts, |_, _, cx| cx.notify())];
        RoutineForm { routine, import, acts, page, schedule, steps, recipients, _changes }
    }

    fn close(&self, cx: &mut App) {
        let _ = self.page.update(cx, |page, cx| {
            page.forms.remove(&self.routine.id);
            cx.notify();
        });
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.acts.read(cx).is_busy() {
            return;
        }
        let routine = Routine {
            schedule: self.schedule.read(cx).value().to_string(),
            steps: self.steps.read(cx).value().to_string(),
            recipients: listed(&self.recipients.read(cx).value()),
            ..self.routine.clone()
        };
        let (import, this) = (self.import.clone(), cx.entity());
        self.acts.update(cx, |acts, cx| {
            acts.run(
                "run",
                "Saved.",
                move |app| bots_import_routine(app, import, routine),
                cx,
                move |view, cx| {
                    take(view, cx);
                    this.update(cx, |form, cx| form.close(cx));
                },
            )
        });
    }
}

impl Render for RoutineForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let runs = Choice::new("runs", "Runs", when_key(self.routine.when)).options(WHENS.map(|(_, key, label)| (key, label))).on_change(move |next, _, cx| {
            let _ = this.update(cx, |form, cx| {
                form.routine.when = WHENS.into_iter().find(|(_, key, _)| *key == next).map_or(When::Unknown, |(when, ..)| when);
                cx.notify();
            });
        });
        let this = cx.weak_entity();
        let zones = Choice::new("time-zone", "Time zone", &self.routine.time_zone).options(zone_options(("", "Not known".into()))).on_change(move |next, _, cx| {
            let _ = this.update(cx, |form, cx| {
                form.routine.time_zone = next;
                cx.notify();
            });
        });
        div()
            .id("routine-form")
            .role(Role::Form)
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(runs)
            .child(Input::new(&self.schedule, "Schedule").muted(look(cx).text_secondary).labelled())
            .child(zones)
            .child(Textarea::new(&self.steps, "Steps").muted(look(cx).text_secondary).labelled())
            .child(Input::new(&self.recipients, "Recipients").muted(look(cx).text_secondary).labelled())
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(button("save-routine", "Save", Variant::Primary).disabled(self.acts.read(cx).is_busy()).on_click(cx.listener(|form, _, _, cx| form.save(cx))))
                    .child(button("cancel-routine", "Cancel", Variant::Ghost).on_click(cx.listener(|form, _, _, cx| form.close(cx)))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_core::bots::import::Message;

    #[test]
    fn a_routine_says_its_schedule_its_zone_and_whom_it_goes_to() {
        let cron = Routine { when: When::Cron, schedule: "0 8 * * *".into(), time_zone: "Europe/Warsaw".into(), recipients: vec!["me".into(), "Ana".into()], ..Routine::default() };
        assert_eq!(schedule(&cron), "cron: 0 8 * * *, Europe/Warsaw. Goes to me, Ana");
        assert_eq!(schedule(&Routine { time_zone: String::new(), recipients: Vec::new(), ..cron }), "cron: 0 8 * * *, no time zone in the source. No recipient");
        assert_eq!(schedule(&Routine { when: When::Interval, schedule: "30".into(), ..Routine::default() }), "interval: 30. No recipient");
        assert_eq!(schedule(&Routine::default()), "No schedule in the source. No recipient");
    }

    #[test]
    fn a_source_is_shown_with_the_three_messages_before_it() {
        let messages: Vec<Message> = (0..80).map(|at| Message { id: at.to_string(), ..Message::default() }).collect();
        assert_eq!(first_of(&messages, "60"), 57);
        assert_eq!(first_of(&messages, "1"), 0);
        assert_eq!(first_of(&messages, ""), 0);
        assert_eq!(first_of(&messages, "gone"), 0);
    }

    #[test]
    fn recipients_are_apart_at_commas() {
        assert_eq!(listed(" me, ,Ana "), ["me", "Ana"]);
        assert!(listed(" ").is_empty());
    }
}
