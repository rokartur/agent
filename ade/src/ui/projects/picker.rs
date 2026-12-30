//! Where a new session works: this folder, a new worktree or one that exists (`workspace-picker.tsx` and the choice of
//! `worktrees.tsx`).

use std::time::Duration;

use ade_core::workspace::plan::{BranchPreview, ExistingWorktree, Mode, Options, Plan, RefChoice, RefKind, ScriptPlan};
use ade_host::window::SessionInfo;
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, KeyDownEvent, SharedString, Subscription, Window, div, px, relative};

use super::Intent;
use super::raw::{Text, alert, footer, listbox, mono, note, option, paragraph, pre, row, small, small_button, status};
use super::script_form::visible_script;
use super::worktrees::{
    Choice, Remembered, available_modes, cycle_mode, filter_refs, initial_choice, locked_reason, missing, mode_label, relative_time, remember, remembered, reuse_previous, script_to_approve,
    short_hash, sort_refs, tail, to_pick,
};
use crate::clipboard;
use crate::host;
use crate::look::look;
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::context_menu::context_menu;
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::input::Input;
use crate::ui::kit::menu::Item;
use crate::ui::kit::native_check::NativeCheck;
use crate::ui::kit::overlay::Initial;
use crate::ui::kit::popover::Popover;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::nav::{Go, go, shown};
use crate::ui::{data, drafts};

pub fn options(project: &str, cx: &mut App) -> Held<Options> {
    let of = project.to_string();
    query::query(format!("worktree-options/{project}"), move |app| ade_host::worktrees::worktree_options(app, of.clone()), cx).fresh_for(Duration::from_secs(5), cx)
}

/// Asks where the new session works and opens it.
pub fn open(session: String, intent: Intent, window: &mut Window, cx: &mut App) {
    let Some(source) = data::session(&session, cx) else { return };
    query::invalidate(&format!("worktree-options/{}", source.project), cx);
    let project = SharedString::from(source.project.clone());
    let picker = cx.new(|cx| Picker::new(source, intent, window, cx));
    let (view, asked) = (picker.clone(), picker.clone());
    let handle = Dialog::new(move |handle, _, _| div().child(Header::new(handle).title("New session workspace").description(project.clone())).child(body().child(view.clone())))
        .name("New session workspace")
        .w(px(608.))
        .max_w(relative(0.94))
        .on_ask(move |_, _, cx| !asked.read(cx).busy)
        .open(window, cx);
    picker.update(cx, |picker, _| picker.handle = Some(handle));
}

struct Picker {
    source: SessionInfo,
    intent: Intent,
    /// The new session's id, one for the plan and the creation.
    id: String,
    options: Held<Options>,
    choice: Option<Choice>,
    plan: Option<(String, Held<Plan>, Subscription)>,
    preview: Option<(String, Held<BranchPreview>, Subscription)>,
    prefix: Text,
    filter: Text,
    choosing_base: bool,
    busy: bool,
    error: Option<SharedString>,
    /// The session that was made. A creation is never sent twice only because a list failed to refresh after it.
    created: Option<String>,
    handle: Option<Handle>,
    _options: Subscription,
}

impl Picker {
    fn new(source: SessionInfo, intent: Intent, window: &mut Window, cx: &mut Context<Picker>) -> Picker {
        let options = options(&source.project, cx);
        let watching = cx.observe_in(&*options, window, |picker, _, window, cx| {
            picker.begin(window, cx);
            cx.notify();
        });
        let prefix = Text::new("", "", window, cx, |picker, event, value, _, cx| {
            if matches!(event, InputEvent::Change) {
                picker.change(|choice| choice.prefix = value.to_string(), cx);
            }
        });
        let filter = Text::new("", "Filter branches and tags", window, cx, |picker, event, _, window, cx| match event {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => {
                let first = picker.options.data(cx).cloned().and_then(|options| picker.offered(&options, cx).into_iter().next());
                if let Some(first) = first {
                    picker.choose_base(first.name, window, cx);
                }
            }
            _ => {}
        });
        let mut picker = Picker {
            source,
            intent,
            id: ade_host::ipc::new_id(),
            options,
            choice: None,
            plan: None,
            preview: None,
            prefix,
            filter,
            choosing_base: false,
            busy: false,
            error: None,
            created: None,
            handle: None,
            _options: watching,
        };
        picker.begin(window, cx);
        picker
    }

    /// The first choice, once the repository was read.
    fn begin(&mut self, window: &mut Window, cx: &mut Context<Picker>) {
        let Some(options) = self.options.data(cx).cloned() else { return };
        if self.choice.is_some() {
            return;
        }
        let initial = initial_choice(&options, &remembered(&self.source.project, cx));
        let choice = match self.intent {
            Intent::Previous => reuse_previous(&options, &initial).unwrap_or(initial),
            Intent::Cycle => Choice { mode: cycle_mode(&options, initial.mode).unwrap_or(initial.mode), ..initial },
            Intent::Base if options.modes.contains(&Mode::New) => Choice { mode: Mode::New, ..initial },
            _ => initial,
        };
        self.prefix.state.update(cx, |state, cx| state.set_placeholder(options.branch_prefix.clone(), window, cx));
        self.choice = Some(choice);
        self.replan(cx);
        // The list of branches is painted after the dialog it opens in, so it takes the focus last.
        self.choosing_base = self.intent == Intent::Base;
    }

    fn change(&mut self, edit: impl FnOnce(&mut Choice), cx: &mut Context<Picker>) {
        if let Some(choice) = &mut self.choice {
            edit(choice);
            self.error = None;
            self.replan(cx);
            cx.notify();
        }
    }

    /// The dry run of the choice; nothing is written to the disk.
    fn replan(&mut self, cx: &mut Context<Picker>) {
        let (Some(choice), Some(options)) = (&self.choice, self.options.data(cx).cloned()) else { return };
        let (project, id) = (self.source.project.clone(), self.id.clone());
        let pick = to_pick(choice);
        let prefix = choice.prefix.trim().to_string();
        if choice.mode == Mode::Local || missing(&options, choice).is_some() {
            self.plan = None;
        } else {
            let key = format!("worktree-plan/{project}/{id}/{}", serde_json::to_string(&pick).unwrap_or_default());
            if self.plan.as_ref().is_none_or(|(of, ..)| *of != key) {
                query::invalidate(&key, cx);
                let of = project.clone();
                let held = query::query(key.clone(), move |app| ade_host::worktrees::worktree_plan(app, of.clone(), pick.clone(), id.clone()), cx);
                let watching = query::watch(&held, cx);
                self.plan = Some((key, held, watching));
            }
        }
        if self.choice.as_ref().is_some_and(|choice| choice.mode == Mode::New) && !prefix.is_empty() {
            let key = format!("worktree-branch/{project}/{prefix}");
            if self.preview.as_ref().is_none_or(|(of, ..)| *of != key) {
                let held = query::query(key.clone(), move |_| ade_host::worktrees::worktree_branch_preview(project.clone(), prefix.clone(), "session".into()), cx);
                let watching = query::watch(&held, cx);
                self.preview = Some((key, held, watching));
            }
        } else {
            self.preview = None;
        }
    }

    fn offered(&self, options: &Options, cx: &App) -> Vec<Offered> {
        offered_refs(&options.refs, &self.filter.value(cx), &options.start_from)
    }

    fn choose_base(&mut self, name: String, window: &mut Window, cx: &mut Context<Picker>) {
        self.choosing_base = false;
        self.filter.set("", window, cx);
        self.change(|choice| choice.start_from = name, cx);
    }

    /// Whether the session cannot be made now.
    fn blocked(&self, options: &Options, cx: &App) -> bool {
        let Some(choice) = &self.choice else { return true };
        let planned = || self.plan.as_ref().is_some_and(|(_, held, _)| !held.read(cx).loading && held.error(cx).is_none() && held.data(cx).is_some_and(|plan| plan.problems.is_empty()));
        self.busy || missing(options, choice).is_some() || (choice.mode != Mode::Local && !planned())
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Picker>) {
        let Some(options) = self.options.data(cx).cloned() else { return };
        if self.blocked(&options, cx) {
            return;
        }
        let plan = self.plan.as_ref().and_then(|(_, held, _)| held.data(cx).cloned());
        match script_to_approve(plan.as_deref()) {
            None => self.create(None, window, cx),
            Some(script) => {
                let picker = cx.weak_entity();
                approve(script, window, cx, move |consent, window, cx| {
                    let _ = picker.update(cx, |picker, cx| picker.create(consent, window, cx));
                });
            }
        }
    }

    fn create(&mut self, consent: Option<String>, window: &mut Window, cx: &mut Context<Picker>) {
        let Some(choice) = self.choice.clone().filter(|_| !self.busy) else { return };
        (self.busy, self.error) = (true, None);
        cx.notify();
        let making = (self.created.is_none()).then(|| {
            let (source, id, pick) = (self.source.id.clone(), self.id.clone(), to_pick(&choice));
            (drafts::flush(cx), host::call(move |app| ade_host::ipc::workspace_session(app, source, id, pick, consent), cx))
        });
        cx.spawn_in(window, async move |this, cx| {
            let made = match making {
                None => Ok(None),
                // The new session copies the draft from the disk, so the draft is saved before.
                Some((flushed, made)) => match flushed.await {
                    Ok(()) => made.await.map(Some),
                    Err(error) => Err(error),
                },
            };
            let _ = this.update_in(cx, |picker, window, cx| picker.made(made, choice, window, cx));
        })
        .detach();
    }

    fn made(&mut self, made: Result<Option<String>, String>, choice: Choice, window: &mut Window, cx: &mut Context<Picker>) {
        self.busy = false;
        cx.notify();
        match made {
            Ok(id) => self.created = id.or(self.created.take()),
            Err(error) => {
                self.error = Some(error.into());
                if let Some((_, held, _)) = &self.plan {
                    held.update(cx, |plan, cx| plan.refetch(cx));
                }
                return;
            }
        }
        for key in [data::SESSIONS, data::SIDEBAR, "worktree-options", "worktree-inventory", "worktree-jobs"] {
            query::invalidate(key, cx);
        }
        let Some(id) = self.created.clone() else { return };
        remember(&self.source.project, Remembered { base: Some(choice.start_from), repositories: Some(choice.repositories) }, cx);
        // A picker opened from a lane shows the new session in that lane.
        let in_chat = shown(window, cx).read(cx).session.as_ref() == Some(&self.source.id);
        let to = if in_chat { Go::Session(id) } else { Go::Lane { session: id, replace: Some(self.source.id.clone()) } };
        go(to, window, cx);
        if let Some(handle) = &self.handle {
            handle.close(window, cx);
        }
    }

    /// The mode, the base and what each mode asks for (`WorktreeToolbar`).
    fn toolbar(&self, options: &Options, choice: &Choice, inert: bool, window: &mut Window, cx: &mut Context<Picker>) -> Div {
        let locked = locked_reason(options, false, true);
        let off = inert || locked.is_some();
        let modes = available_modes(options).into_iter().enumerate().map(|(at, mode)| {
            let chosen = mode == choice.mode;
            let button = small_button("pick", mode_label(mode), if chosen { Variant::Secondary } else { Variant::Ghost })
                .disabled(off)
                .when_some(locked.clone(), |button, locked| button.tooltip(locked))
                .on_click(cx.listener(move |picker, _, _, cx| picker.change(|choice| choice.mode = mode, cx)));
            // The kit's button has no state for a reader, so the box around it says which mode is chosen.
            div().id(("mode", at)).role(gpui_kit::Role::RadioButton).aria_label(mode_label(mode)).aria_toggled(chosen.into()).child(button).test_support()
        });
        let modes = div().id("modes").role(gpui_kit::Role::RadioGroup).aria_label("Where the session works").flex().items_center().gap(px(4.)).children(modes);
        let base = (choice.mode == Mode::New && locked.is_none()).then(|| self.base(options, choice, inert, cx));
        let mut toolbar = div().flex().flex_col().gap(px(8.)).child(div().flex().flex_wrap().items_center().gap(px(8.)).child(modes).children(base));
        if let Some(locked) = locked {
            return toolbar.child(note(locked, cx));
        }
        match choice.mode {
            Mode::New => {
                toolbar = toolbar.children(self.repositories(options, choice, inert, cx));
                let preview = self.preview.as_ref().and_then(|(_, held, _)| held.data(cx)).and_then(|preview| describe_preview(preview, cx));
                let field = div().w(px(160.)).child(Input::new(&self.prefix.state, "Branch prefix").labelled().disabled(inert));
                toolbar.child(div().flex().flex_col().gap(px(4.)).child(field).children(preview))
            }
            Mode::Existing => toolbar.child(self.existing(&options.existing, &choice.existing_path, inert, window, cx)),
            Mode::Local => toolbar,
        }
    }

    fn base(&self, options: &Options, choice: &Choice, inert: bool, cx: &mut Context<Picker>) -> impl IntoElement + use<> {
        let shown = SharedString::from(if choice.start_from.is_empty() { options.start_from.clone() } else { choice.start_from.clone() });
        let (font, label) = (look(cx).mono.clone(), if shown.is_empty() { "base branch".into() } else { shown.clone() });
        let name = format!("Base branch: {shown}");
        let (picker, filter, query, offered, chosen) = (cx.entity(), self.filter.state.clone(), self.filter.value(cx), self.offered(options, cx), shown.clone());
        let changed = cx.processor(|picker: &mut Picker, open, _, cx| {
            picker.choosing_base = open;
            cx.notify();
        });
        let popover = Popover::new("base")
            .open(self.choosing_base && !inert)
            .on_change(changed)
            .initial_focus(Initial::This(gpui_kit::Focusable::focus_handle(filter.read(cx), cx)))
            .trigger(move |trigger| Button::new("base-branch").size_of(Size::Sm).variant(Variant::Ghost).name(name).disabled(inert).track_focus(&trigger.focus).child(div().font(font).child(label)))
            .content(move |_, window, cx| {
                let rows: Vec<AnyElement> = offered
                    .into_iter()
                    .enumerate()
                    .map(|(at, reference)| {
                        let (picker, name) = (picker.clone(), reference.name.clone());
                        option(row(("ref", at), reference.name.clone(), *chosen == *reference.name, false, window, cx), *chosen == *reference.name)
                            .items_center()
                            .justify_between()
                            .gap(px(12.))
                            .child(mono(div().min_w_0().truncate(), cx).child(reference.name))
                            .child(note(reference.kind, cx).flex_none())
                            .on_click(move |_, window, cx| picker.update(cx, |picker, cx| picker.choose_base(name.clone(), window, cx)))
                            .into_any_element()
                    })
                    .collect();
                let list = if rows.is_empty() {
                    small(div()).p(px(8.)).text_color(look(cx).text_secondary).child(format!("No branch or tag matches “{query}”.")).into_any_element()
                } else {
                    listbox("refs", "Base ref", rows).into_any_element()
                };
                div().flex().flex_col().w(px(320.)).gap(px(8.)).child(Input::new(&filter, "Filter branches and tags")).child(list)
            });
        branch_menu(shown, popover)
    }

    /// One worktree is made for each repository that is ticked.
    fn repositories(&self, options: &Options, choice: &Choice, inert: bool, cx: &mut Context<Picker>) -> Option<Div> {
        if options.repositories.len() < 2 {
            return None;
        }
        let rows: Vec<_> = options
            .repositories
            .iter()
            .enumerate()
            .map(|(at, repository)| {
                let path = repository.path.clone();
                let label = small(div())
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(repository.name.clone())
                    .child(mono(note(repository.branch.clone(), cx), cx))
                    .children(repository.unborn.then(|| note("no commit yet", cx)));
                let change = cx.processor(move |picker: &mut Picker, on: bool, _, cx| {
                    let path = path.clone();
                    picker.change(
                        |choice| {
                            choice.repositories.retain(|chosen| *chosen != path);
                            if on {
                                choice.repositories.push(path);
                            }
                        },
                        cx,
                    )
                });
                NativeCheck::new(("repository", at), repository.name.clone(), choice.repositories.contains(&repository.path), change).disabled(inert || repository.unborn).label(label)
            })
            .collect();
        let legend = small(div()).text_color(look(cx).text_secondary).child("Repositories");
        Some(div().flex().flex_col().gap(px(4.)).child(legend).children(rows))
    }

    /// The worktrees that exist; one that another session uses shows, and cannot be picked.
    fn existing(&self, worktrees: &[ExistingWorktree], selected: &str, inert: bool, window: &mut Window, cx: &mut Context<Picker>) -> AnyElement {
        if worktrees.is_empty() {
            return small(div()).p(px(8.)).text_color(look(cx).text_secondary).child("There is no worktree yet. Pick “New worktree” to make one.").into_any_element();
        }
        let now = ade_core::store::now_ms();
        let rows: Vec<_> = worktrees
            .iter()
            .enumerate()
            .map(|(at, worktree)| {
                let name = if worktree.branch.is_empty() { tail(&worktree.path).to_string() } else { worktree.branch.clone() };
                let path = worktree.path.clone();
                let line = div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(mono(div().min_w_0().truncate(), cx).child(name.clone()))
                    .child(note(relative_time(worktree.modified, now), cx).flex_none());
                let chosen = worktree.path == selected;
                let line = option(row(("worktree", at), name, chosen, inert || worktree.in_use || worktree.prunable, window, cx), chosen)
                    .flex_col()
                    .gap(px(2.))
                    .child(line)
                    .child(note(describe_existing(worktree), cx))
                    .on_click(cx.listener(move |picker, _, _, cx| picker.change(|choice| choice.existing_path = path.clone(), cx)));
                crate::ui::kit::tooltip::tip(line, worktree.path.clone().into())
            })
            .collect();
        listbox("worktrees", "Existing worktrees", rows).into_any_element()
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Picker>) -> impl IntoElement {
        let (Some(options), Some(choice)) = (self.options.data(cx).cloned(), self.choice.clone()) else {
            let Some(error) = self.options.error(cx).cloned() else { return div().child(status("reading", "Reading the repository…")) };
            let again = self.options.clone();
            let retry = small_button("retry", "Retry", Variant::Secondary).on_click(move |_, _, cx| again.update(cx, |options, cx| options.refetch(cx)));
            return div().child(alert("failed", error, cx)).child(div().flex().child(retry));
        };
        let inert = self.busy || self.created.is_some();
        let danger = look(cx).danger;
        let mut inner = div().flex().flex_col().gap(px(12.)).child(self.toolbar(&options, &choice, inert, window, cx));
        if self.intent == Intent::Previous && !options.existing.iter().any(|worktree| !worktree.prunable) {
            inner = inner.child(status("no-previous", "There is no previous worktree for this project."));
        }
        if let Some(why) = missing(&options, &choice) {
            inner = inner.child(div().text_color(look(cx).text_secondary).child(why));
        }
        if let Some((_, held, _)) = &self.plan {
            if held.read(cx).loading {
                inner = inner.child(status("checking", "Checking the checkout…"));
            } else if let Some(error) = held.error(cx).cloned() {
                let again = held.clone();
                let retry = row("plan-retry", "Retry", false, false, window, cx)
                    .w_auto()
                    .px_0()
                    .py_0()
                    .text_color(danger)
                    .child("Retry")
                    .on_click(move |_, _, cx| again.update(cx, |plan, cx| plan.refetch(cx)));
                inner = inner.child(div().flex().flex_wrap().items_center().gap(px(4.)).child(alert("plan-failed", error, cx)).child(retry));
            }
            inner = inner.children(held.data(cx).map(|plan| plan_summary(plan, cx)));
        }
        inner = inner.child(paragraph("Your original conversation keeps its draft. The new session starts with a copy of the draft and attachments.", cx));

        let cancel = small_button("cancel", "Cancel", Variant::Ghost).disabled(self.busy).on_click(cx.listener(|picker, _, window, cx| {
            if let Some(handle) = picker.handle.clone() {
                handle.close(window, cx);
            }
        }));
        let submit = if self.created.is_some() {
            small_button("open", "Retry opening", Variant::Primary).disabled(self.busy).on_click(cx.listener(|picker, _, window, cx| picker.create(None, window, cx)))
        } else {
            small_button("create", "Create session", Variant::Primary).disabled(self.blocked(&options, cx)).on_click(cx.listener(|picker, _, window, cx| picker.submit(window, cx)))
        };
        small(div())
            .flex()
            .flex_col()
            .max_h(window.viewport_size().height * 0.7)
            .gap(px(12.))
            .capture_key_down(cx.listener(|picker, event: &KeyDownEvent, _, cx| {
                let keys = &event.keystroke;
                if keys.key.eq_ignore_ascii_case("x") && keys.modifiers.secondary(cx) && keys.modifiers.shift && !picker.busy && picker.created.is_none() {
                    let next = picker.options.data(cx).zip(picker.choice.as_ref()).and_then(|(options, choice)| cycle_mode(options, choice.mode));
                    if let Some(mode) = next {
                        picker.change(|choice| choice.mode = mode, cx);
                    }
                    cx.stop_propagation();
                }
            }))
            .child(ScrollArea::plain("choice", ScrollbarAxis::Vertical).child(inner))
            .children(self.busy.then(|| status("opening", "Opening the session…")))
            .children(self.error.clone().map(|error| alert("error", format!("{error} Your original conversation and draft are still available."), cx)))
            .child(footer().child(cancel).child(submit))
    }
}

/// A ref as the list shows it.
struct Offered {
    name: String,
    kind: &'static str,
}

/// The refs that match, with the project's default base when Git does not list it, and a commit that is typed.
fn offered_refs(refs: &[RefChoice], query: &str, base: &str) -> Vec<Offered> {
    let typed = query.trim();
    let mut offered: Vec<Offered> = filter_refs(sort_refs(refs), query)
        .into_iter()
        .map(|reference| {
            let kind = match reference.kind {
                _ if reference.current => "current",
                RefKind::Local => "local",
                RefKind::Remote => "remote",
                RefKind::Tag => "tag",
            };
            Offered { name: reference.name, kind }
        })
        .collect();
    if !base.is_empty() && !refs.iter().any(|reference| reference.name == base) && typed.to_lowercase().split_whitespace().all(|word| base.to_lowercase().contains(word)) {
        offered.insert(0, Offered { name: base.into(), kind: "configured" });
    }
    let commit = (4..=40).contains(&typed.len()) && typed.chars().all(|letter| letter.is_ascii_hexdigit());
    if commit && !offered.iter().any(|reference| reference.name == typed) {
        offered.insert(0, Offered { name: typed.into(), kind: "commit" });
    }
    offered
}

fn describe_existing(worktree: &ExistingWorktree) -> String {
    let state = match worktree.dirty {
        _ if worktree.in_use => "In use by another session".into(),
        _ if worktree.prunable => "Folder is gone".into(),
        0 => "Clean".into(),
        1 => "1 uncommitted change".into(),
        count => format!("{count} uncommitted changes"),
    };
    if worktree.made_by_agent || worktree.in_use { state } else { state + " · not made by Agent" }
}

/// The name the first message would get, so that a bad prefix shows before anything is made.
fn describe_preview(preview: &BranchPreview, cx: &App) -> Option<AnyElement> {
    let suggestion = preview.suggestion.as_deref();
    if let Some(error) = &preview.error {
        let hint = suggestion.map(|suggestion| format!(" Try {suggestion}.")).unwrap_or_default();
        return Some(crate::look::text(alert("prefix-error", format!("{error}{hint}"), cx), 400, 12., 16.).into_any_element());
    }
    if preview.taken {
        let used = suggestion.map(|suggestion| format!("; {suggestion} is used instead")).unwrap_or_default();
        return Some(note(format!("{} exists already{used}.", preview.name), cx).into_any_element());
    }
    (!preview.name.is_empty()).then(|| mono(note(preview.name.clone(), cx), cx).into_any_element())
}

/// What a creation would do: where, from what, which files, which script.
fn plan_summary(plan: &Plan, cx: &App) -> impl IntoElement + use<> {
    let look = look(cx);
    let secondary = look.text_secondary;
    let mut rows: Vec<(&'static str, AnyElement)> =
        vec![("Branch", mono(div(), cx).child(plan.branch.clone()).into_any_element()), ("Folder", mono(div(), cx).child(plan.path.clone()).into_any_element())];
    let commit: String = plan.base_commit.chars().take(8).collect();
    rows.push(("From", mono(div().flex().flex_wrap().gap(px(8.)), cx).child(plan.start_from.clone()).child(div().text_color(secondary).child(commit)).into_any_element()));
    if plan.copies_total > 0 {
        let listed = if plan.copies.len() < plan.copies_total as usize { format!(" (first {} listed)", plan.copies.len()) } else { String::new() };
        rows.push(("Copies", format!("{} ignored file{}{listed}", plan.copies_total, if plan.copies_total == 1 { "" } else { "s" }).into_any_element()));
    }
    if !plan.shared.is_empty() {
        let shared: Vec<String> = plan.shared.iter().map(|item| format!("{}{}", item.name, if item.present { "" } else { " (missing)" })).collect();
        rows.push(("Shared", mono(div(), cx).child(shared.join(", ")).into_any_element()));
    }
    if plan.submodules != "none" {
        rows.push(("Submodules", if plan.submodules == "recursive" { "checked out recursively" } else { "checked out" }.into_any_element()));
    }
    if let Some(setup) = &plan.setup {
        rows.push(("Setup", if setup.approved { "runs a script you approved" } else { "runs a script that needs your approval" }.into_any_element()));
    }
    if !plan.problems.is_empty() {
        rows.push(("Problems", alert("problems", plan.problems.join(" "), cx).into_any_element()));
    }
    if !plan.warnings.is_empty() {
        rows.push(("Notes", div().text_color(secondary).child(plan.warnings.join(" ")).into_any_element()));
    }
    let danger = look.danger;
    // A grid whose first column is as wide as its widest name: the names stand in one column, but rows can wrap, so
    // each row holds an invisible copy of the widest one.
    let widest = rows.iter().map(|(name, _)| *name).max_by_key(|name| name.len()).unwrap_or_default();
    let rows = rows.into_iter().map(move |(name, value)| {
        let color = if name == "Problems" { danger } else { secondary };
        let name = div().relative().flex_none().child(div().invisible().child(widest)).child(div().absolute().inset_0().text_color(color).child(name));
        div().flex().gap(px(12.)).child(name).child(div().data("tag", "dd").flex_1().min_w_0().child(value))
    });
    small(div()).id("plan").role(gpui_kit::Role::Group).aria_label("What will be created").flex().flex_col().gap(px(4.)).children(rows)
}

/// A branch's name with the menu that copies it.
pub fn branch_menu(branch: SharedString, child: impl IntoElement) -> AnyElement {
    if branch.is_empty() {
        return child.into_any_element();
    }
    let target = div().flex().min_w_0().child(child);
    context_menu(target, move |items, _, _| {
        let branch = branch.clone();
        items.item(Item::new("Copy branch name").on_select(move |window, cx| {
            if !clipboard::copy(branch.to_string(), cx) {
                toast_stack::show(Toast::error("Could not copy the branch name. Check clipboard access and try again."), window, cx);
            }
        }))
    })
    .into_any_element()
}

/// Asks before a repository's setup script runs; `answer` gets the approved text, or None to go on without the script.
pub fn approve(script: ScriptPlan, window: &mut Window, cx: &mut App, answer: impl Fn(Option<String>, &mut Window, &mut App) + 'static) {
    let answer = std::rc::Rc::new(answer);
    Dialog::new(move |handle, _, cx| {
        let from = div()
            .flex()
            .flex_wrap()
            .child("From ")
            .child(mono(div(), cx).child(script.file.clone()))
            .child(" · fingerprint ")
            .child(mono(div(), cx).child(short_hash(&script.hash).to_string()));
        let shown = pre("script", "Script to run", visible_script(&script.script), 288., cx).rounded(px(4.)).border_1().border_color(look(cx).border).bg(look(cx).surface).p(px(8.));
        let choose = |consent: Option<String>| {
            let (handle, answer) = (handle.clone(), answer.clone());
            move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                handle.close(window, cx);
                answer(consent.clone(), window, cx);
            }
        };
        let cancel = handle.clone();
        let buttons = footer()
            .child(small_button("cancel", "Cancel", Variant::Ghost).on_click(move |_, window, cx| cancel.close(window, cx)))
            .child(small_button("skip", "Create without running it", Variant::Secondary).on_click(choose(None)))
            .child(small_button("approve", "Approve and run", Variant::Primary).on_click(choose(Some(script.script.clone()))));
        let about = "This repository wants to run a script when the worktree is created. It runs on your machine with your permissions, so read it first. Approving covers exactly this text: if the file changes, you are asked again.";
        let content = div().flex().flex_col().gap(px(12.)).child(small(div()).child(about)).child(note(from, cx)).child(shown).child(buttons);
        div().child(Header::new(handle).title("Run the setup script?").description("Approve the script before it runs.")).child(body().when(handle.is_open(cx), |body| body.child(content)))
    })
    .name("Run the setup script?")
    .fades()
    .w(px(576.))
    .open(window, cx);
}
