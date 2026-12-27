//! A project's settings: its actions, which are added, edited and deleted with a review of what is written, the files
//! they come from, the worktree layout and the scripts that run by themselves (`project-settings*.tsx`).

use std::rc::Rc;

use ade_core::workspace::job::ScriptStatus;
use ade_host::project_settings::model::{DiffKind, FolderKind, Level, Preview, ScriptInput, ScriptView, SetupView, Snapshot, SourceState, Target};
use ade_host::project_settings::{self as api, EVENT};
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, FontWeight, HighlightStyle, SharedString, StyledText, Subscription, Window, div, px};

use super::icon::IconPicker;
use super::inventory::{approvals, approvals_view};
use super::raw::{Area, Text, alert, footer, heading, list, mono, note, paragraph, pre, row, sentence, small, small_button, status, with_path};
use super::script_form::{Edit, Field, Form, ICONS, Problem, approval_note, basic_reason, diff_mark, needs_fresh_review, review_button, sort_effects, source_note};
use super::worktrees::tail;
use crate::host;
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::kit::alert::{Alert, Tone};
use crate::ui::kit::badge::{self, Badge};
use crate::ui::kit::button::Variant;
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::input::Input;
use crate::ui::kit::popover::Popover;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::switch::Switch;
use crate::ui::kit::textarea::Textarea;

fn key(target: &Target) -> String {
    match target {
        Target::Session(id) => format!("project-settings/session:{id}"),
        Target::Project(path) => format!("project-settings/project:{path}"),
    }
}

/// The files of a target; read again when any window saves them.
fn snapshot(target: &Target, cx: &mut App) -> Held<Snapshot> {
    query::refresh_on(EVENT, "project-settings/", cx);
    let of = target.clone();
    query::query(key(target), move |app| api::project_settings_read(app, of.clone()), cx)
}

/// A review the host keeps until it is applied; one that is left is dropped there too, so that nothing can apply it.
struct Review(Preview);

impl Drop for Review {
    fn drop(&mut self) {
        api::project_settings_cancel(std::mem::take(&mut self.0.token));
    }
}

/// An action being written.
struct Draft {
    edit: Edit,
    form: Form,
    initial: Form,
    problem: Option<Problem>,
    /// Asks whether to drop what was typed.
    discarding: bool,
    name: Text,
    command: Area,
    preview: Text,
}

enum Flow {
    List,
    Form(Box<Draft>),
    Review { edit: Edit, name: String, review: Review, draft: Option<Box<Draft>> },
}

/// The list of actions, the form of one and the review of a change.
struct Editor {
    target: Target,
    snapshot: Held<Snapshot>,
    flow: Flow,
    busy: bool,
    message: Option<SharedString>,
    /// Called once an action was added or edited.
    saved: Rc<dyn Fn(&mut Window, &mut App)>,
    _watching: Subscription,
}

impl Editor {
    fn new(target: Target, add: bool, saved: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut Context<Editor>) -> Editor {
        let snapshot = snapshot(&target, cx);
        let watching = query::watch(&snapshot, cx);
        let mut editor = Editor { target, snapshot, flow: Flow::List, busy: false, message: None, saved: Rc::new(saved), _watching: watching };
        if add {
            editor.write(Edit::Add, Form::empty(), window, cx);
        }
        editor
    }

    /// Whether something typed would be lost.
    fn dirty(&self) -> bool {
        matches!(&self.flow, Flow::Form(draft) if draft.form.differs(&draft.initial))
    }

    fn write(&mut self, edit: Edit, form: Form, window: &mut Window, cx: &mut Context<Editor>) {
        self.message = None;
        let field = |event: &InputEvent, value: SharedString, set: fn(&mut ScriptInput, String), editor: &mut Editor, cx: &mut Context<Editor>| match event {
            InputEvent::Change => editor.edit(|form| set(form, value.to_string()), cx),
            InputEvent::PressEnter { .. } => editor.submit(cx),
            _ => {}
        };
        let name = Text::new(form.0.name.clone(), "Test", window, cx, move |editor: &mut Editor, event, value, _, cx| field(event, value, |form, name| form.name = name, editor, cx));
        let preview = Text::new(form.0.preview_url.clone().unwrap_or_default(), "http://localhost:5173", window, cx, move |editor: &mut Editor, event, value, _, cx| {
            field(event, value, |form, url| form.preview_url = Some(url).filter(|url| !url.is_empty()), editor, cx)
        });
        let command = Area::new(form.0.command.clone(), "bun test", 4, window, cx, |editor: &mut Editor, value, _, cx| editor.edit(|form| form.command = value.to_string(), cx));
        name.state.update(cx, |state, cx| state.focus(window, cx));
        self.flow = Flow::Form(Box::new(Draft { edit, initial: form.clone(), form, problem: None, discarding: false, name, command, preview }));
        cx.notify();
    }

    fn edit(&mut self, edit: impl FnOnce(&mut ScriptInput), cx: &mut Context<Editor>) {
        if let Flow::Form(draft) = &mut self.flow {
            edit(&mut draft.form.0);
            draft.problem = None;
            cx.notify();
        }
    }

    fn submit(&mut self, cx: &mut Context<Editor>) {
        let Some(snapshot) = self.snapshot.data(cx).cloned().filter(|_| !self.busy) else { return };
        let Flow::Form(draft) = &mut self.flow else { return };
        let editing = editing(&draft.edit, &snapshot);
        draft.problem = draft.form.problem(&snapshot.scripts, editing, snapshot.max_scripts as usize);
        draft.discarding = false;
        cx.notify();
        if draft.problem.is_none() {
            let (edit, input) = (draft.edit.clone(), draft.form.input());
            self.review(edit, input, &snapshot, cx);
        }
    }

    /// Asks the host what a change would write.
    fn review(&mut self, edit: Edit, input: ScriptInput, snapshot: &Snapshot, cx: &mut Context<Editor>) {
        if self.busy {
            return;
        }
        (self.busy, self.message) = (true, None);
        cx.notify();
        let name = editing(&edit, snapshot).map_or_else(|| input.name.clone(), |script| script.name.clone());
        let (target, revision, change) = (self.target.clone(), snapshot.revision.clone(), edit.change(input));
        let work = host::call(move |app| api::project_settings_preview(app, target, revision, change), cx);
        cx.spawn(async move |this, cx| {
            let preview = work.await;
            let _ = this.update(cx, |editor, cx| {
                editor.busy = false;
                match preview {
                    Ok(preview) => {
                        let draft = match std::mem::replace(&mut editor.flow, Flow::List) {
                            Flow::Form(draft) => Some(draft),
                            _ => None,
                        };
                        editor.flow = Flow::Review { edit, name, review: Review(preview), draft };
                    }
                    Err(error) => editor.failed(error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn failed(&mut self, error: String, cx: &mut Context<Editor>) {
        if needs_fresh_review(&error) {
            // The files moved, or the review is gone: read them again and keep what the user typed.
            self.leave_review();
            self.snapshot.update(cx, |snapshot, cx| snapshot.refetch(cx));
        }
        self.message = Some(error.into());
    }

    fn leave_review(&mut self) {
        self.flow = match std::mem::replace(&mut self.flow, Flow::List) {
            Flow::Review { draft: Some(draft), .. } => Flow::Form(draft),
            Flow::Form(draft) => Flow::Form(draft),
            _ => Flow::List,
        };
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Editor>) {
        let Flow::Review { review, .. } = &self.flow else { return };
        if self.busy {
            return;
        }
        let (target, token, yes) = (self.target.clone(), review.0.token.clone(), review.0.needs_acknowledgement);
        (self.busy, self.message) = (true, None);
        cx.notify();
        let work = host::call(move |app| api::project_settings_apply(app, target, token, yes), cx);
        cx.spawn_in(window, async move |this, cx| {
            let applied = work.await;
            let _ = this.update_in(cx, |editor, window, cx| {
                editor.busy = false;
                cx.notify();
                match applied {
                    Ok(snapshot) => {
                        query::set(&key(&editor.target), snapshot, cx);
                        query::invalidate(data::ACTIONS, cx);
                        query::invalidate("worktree-approvals", cx);
                        let done = std::mem::replace(&mut editor.flow, Flow::List);
                        if let Flow::Review { edit: Edit::Delete(_), name, .. } = &done {
                            editor.message = Some(format!("Deleted {name}.").into());
                        } else {
                            let saved = editor.saved.clone();
                            // The dialog that closes now holds this editor.
                            window.defer(cx, move |window, cx| saved(window, cx));
                        }
                    }
                    Err(error) => editor.failed(error, cx),
                }
            });
        })
        .detach();
    }

    fn list(&self, snapshot: &Snapshot, cx: &mut Context<Editor>) -> Div {
        let (border, secondary, warning) = (look(cx).border, look(cx).text_secondary, look(cx).warning);
        let blocked = snapshot.write_blocked.clone();
        let locked = self.busy || blocked.is_some();
        let full = snapshot.scripts.len() >= snapshot.max_scripts as usize;
        let reason = blocked.or(full.then(|| "A project holds at most 50 actions; delete one first.".into()));
        let rows: Vec<_> = snapshot
            .scripts
            .iter()
            .enumerate()
            .map(|(at, script)| {
                let badge = |id: &'static str, label: SharedString, tone| Badge::new((id, at), label).tone(tone).small();
                let name = div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(8.))
                    .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(script.name.clone()))
                    .child(badge("source", script.source.clone().into(), badge::Tone::Neutral))
                    .children(script.run_on_worktree_create.then(|| badge("on-create", "on worktree creation".into(), badge::Tone::Info)))
                    .children(script.run_on_settle.then(|| badge("on-settle", "on settle".into(), badge::Tone::Info)));
                let (edited, deleted) = (script.clone(), script.id.clone());
                let edit = small_button(("edit", at), "Edit", Variant::Ghost)
                    .name(format!("Edit {}", script.name))
                    .disabled(locked)
                    .on_click(cx.listener(move |editor, _, window, cx| editor.write(Edit::Update(edited.id.clone()), Form::of(&edited), window, cx)));
                let delete = small_button(("delete", at), "Delete", Variant::Ghost).name(format!("Delete {}", script.name)).disabled(locked).on_click(cx.listener(move |editor, _, _, cx| {
                    if let Some(snapshot) = editor.snapshot.data(cx).cloned() {
                        editor.review(Edit::Delete(deleted.clone()), Form::empty().input(), &snapshot, cx);
                    }
                }));
                let waits = script.approval.as_ref().is_some_and(|approval| !approval.approved);
                card(border)
                    .gap(px(4.))
                    .child(div().flex().items_center().justify_between().gap(px(8.)).child(name).child(div().flex().flex_none().gap(px(4.)).child(edit).child(delete)))
                    .child(pre(("script", at), script.name.clone(), script.command.clone(), 80., cx).text_color(secondary))
                    .children(approval_note(script).map(|line| note(line, cx).when(waits, |line| line.text_color(warning))))
            })
            .collect();
        let list = if rows.is_empty() {
            let none = "This project has no actions yet. An action is a command you run from the actions menu, the palette or a shortcut.";
            small(div()).rounded(radius::MD).border_1().border_color(border).p(px(12.)).text_color(secondary).child(none).into_any_element()
        } else {
            list("Actions", div().flex().flex_col().gap(px(8.)), rows).into_any_element()
        };
        let add = small_button("add-action", "Add action", Variant::Secondary)
            .disabled(self.busy || reason.is_some())
            .on_click(cx.listener(|editor, _, window, cx| editor.write(Edit::Add, Form::empty(), window, cx)));
        div().flex().flex_col().gap(px(12.)).child(list).children(reason.map(|reason| status("reason", reason).text_color(warning))).child(div().flex().child(add))
    }

    fn form(&self, draft: &Draft, snapshot: &Snapshot, cx: &mut Context<Editor>) -> Div {
        let script = editing(&draft.edit, snapshot);
        let (form, busy) = (&draft.form.0, self.busy);
        let reason = basic_reason(script);
        let locked = reason.is_some() || busy;
        let error = |field: Field| draft.problem.as_ref().filter(|problem| problem.field == field).map(|problem| problem.message.clone());
        let discard = draft.discarding.then(|| {
            let keep = cx.listener(|editor: &mut Editor, _, _, cx| {
                if let Flow::Form(draft) = &mut editor.flow {
                    draft.discarding = false;
                    cx.notify();
                }
            });
            let drop = cx.listener(|editor: &mut Editor, _, _, cx| {
                (editor.flow, editor.message) = (Flow::List, None);
                cx.notify();
            });
            discard_question(keep, drop)
        });
        let icons = self.icons(&form.icon, locked, cx);
        let this = cx.entity();
        let switch = |id: &'static str, label: &'static str, on: bool, off: bool, set: fn(&mut ScriptInput, bool)| {
            let this = this.clone();
            let switch =
                Switch::new(id, on).label(label).flex_initial().min_w_0().text_center().disabled(off).on_change(move |on, _, cx| this.update(cx, |editor, cx| editor.edit(|form| set(form, on), cx)));
            small(div())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .rounded(radius::MD)
                .border_1()
                .border_color(look(cx).border)
                .px(px(12.))
                .py(px(8.))
                .when(off, |line| line.opacity(0.6))
                .child(div().min_w_0().child(label))
                .child(switch)
        };
        let command = Textarea::new(&draft.command.state, "Command").labelled().error(error(Field::Command)).disabled(busy);
        let command = text(mono(command, cx), 400, 12., 16.);
        let url =
            Input::new(&draft.preview.state, "Preview URL (optional)").labelled().description("Open this URL in the preview when this action runs.").error(error(Field::PreviewUrl)).disabled(locked);
        let cancel = small_button("form-cancel", "Cancel", Variant::Ghost).disabled(busy).on_click(cx.listener(|editor, _, _, cx| {
            let dirty = editor.dirty();
            match &mut editor.flow {
                Flow::Form(draft) if dirty => draft.discarding = true,
                _ => editor.flow = Flow::List,
            }
            cx.notify();
        }));
        let submit = match (busy, &draft.edit) {
            (true, _) => "Checking…",
            (_, Edit::Add) => "Review new action",
            _ => "Review changes",
        };
        let submit = small_button("form-submit", submit, Variant::Primary).disabled(busy).on_click(cx.listener(|editor, _, _, cx| editor.submit(cx)));
        let shortcut = script.map(|script| {
            let id = format!("script.{}.run", script.id);
            note(sentence("Shortcut: bind ", &id, " in the keyboard shortcuts. Renaming the action changes its id.", cx), cx)
        });
        let name = Input::new(&draft.name.state, "Name").labelled().error(error(Field::Name)).disabled(busy);
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .children(discard)
            .child(div().flex().items_end().gap(px(8.)).child(icons).child(div().min_w_0().flex_1().child(name)))
            .child(command)
            .children(shortcut)
            .children(reason.map(|reason| note(reason, cx)))
            .child(url)
            .child(switch("on-create", "Run automatically on worktree creation", form.run_on_worktree_create, locked, |form, on| form.run_on_worktree_create = on))
            .child(switch("wait", "Wait for it to finish before the agent starts", form.wait_for_setup, locked || !form.run_on_worktree_create, |form, on| form.wait_for_setup = on))
            .child(switch("on-settle", "Run in the session's worktree when the session settles", form.run_on_settle, locked, |form, on| form.run_on_settle = on))
            .child(switch("stop", "Stop this action when the session settles", form.stop_on_settle, locked, |form, on| form.stop_on_settle = on))
            .child(switch(
                "open-preview",
                "Open preview automatically when this action runs",
                form.auto_open_preview,
                locked || form.preview_url.as_deref().is_none_or(|url| url.trim().is_empty()),
                |form, on| form.auto_open_preview = on,
            ))
            .children(
                (form.run_on_worktree_create || form.run_on_settle)
                    .then(|| paragraph("Saving does not run this action and does not approve it. A script that runs by itself waits for you to approve its exact text.", cx)),
            )
            .children(error(Field::Form).map(|message| alert("form-problem", message, cx)))
            .child(footer().child(cancel).child(submit))
    }

    fn icons(&self, chosen: &str, disabled: bool, cx: &mut Context<Editor>) -> impl IntoElement + use<> {
        let label = ICONS.iter().find(|(id, _)| *id == chosen).map_or("Play", |(_, label)| label);
        let (this, chosen) = (cx.entity(), chosen.to_string());
        Popover::new("icons").trigger(move |trigger| small_button("icon", label, Variant::Secondary).name(format!("Choose icon, now {label}")).disabled(disabled).track_focus(&trigger.focus)).content(
            move |_, window, cx| {
                let border = look(cx).border;
                let tiles: Vec<_> = ICONS
                    .iter()
                    .map(|(id, label)| {
                        let this = this.clone();
                        text(row(*id, *label, *id == chosen, false, window, cx), 400, 12., 16.)
                            .aria_toggled((*id == chosen).into())
                            .justify_center()
                            .py(px(8.))
                            .border_1()
                            .border_color(border)
                            .child(*label)
                            .on_click(move |_, _, cx| this.update(cx, |editor, cx| editor.edit(|form| form.icon = (*id).into(), cx)))
                    })
                    .collect();
                list("Icons", div().grid().grid_cols(3).gap(px(8.)), tiles)
            },
        )
    }

    /// The text that will be written, what it does, and the button that writes it.
    fn shown_review(&self, edit: &Edit, name: &str, preview: &Preview, cx: &mut Context<Editor>) -> Div {
        let look = look(cx);
        let (secondary, success, danger) = (look.text_secondary, look.success, look.danger);
        let destructive = preview.needs_acknowledgement;
        let first = if destructive {
            format!("Delete “{name}”?")
        } else if preview.unchanged {
            "Nothing differs from the file now.".into()
        } else if preview.creates_file {
            format!("This creates {}.", preview.file)
        } else {
            format!("This changes {}.", preview.file)
        };
        let from = first.len() + 1;
        let first = format!("{first} Nothing is written until you confirm.");
        let muted = from..first.len();
        let first = StyledText::new(first).with_highlights([(muted, HighlightStyle { color: Some(secondary), ..HighlightStyle::default() })]);
        let lines = preview.diff.iter().map(|line| {
            let color = match line.kind {
                DiffKind::Add => success,
                DiffKind::Remove => danger,
                _ => secondary,
            };
            div().flex().gap(px(8.)).text_color(color).child(diff_mark(line.kind).0).child(div().min_w_0().flex_1().child(line.text.clone()))
        });
        let changes = (!preview.diff.is_empty()).then(|| {
            ScrollArea::plain("diff", ScrollbarAxis::Vertical)
                .name(format!("Changes to {}", preview.file))
                .max_h(px(288.))
                .rounded(radius::MD)
                .border_1()
                .border_color(look.border)
                .bg(look.surface)
                .p(px(8.))
                .child(mono(text(div(), 400, 12., 16.), cx).flex().flex_col().children(lines))
        });
        let effects = sort_effects(&preview.effects).into_iter().enumerate().map(|(at, effect)| {
            let (level, tone) = match effect.level {
                Level::Danger => ("Danger", badge::Tone::Danger),
                Level::Warning => ("Warning", badge::Tone::Warning),
                Level::Info => ("Note", badge::Tone::Neutral),
            };
            small(div()).flex().items_start().gap(px(8.)).child(Badge::new(("effect", at), level).tone(tone).small()).child(div().min_w_0().flex_1().child(effect.text))
        });
        let back = small_button("back", if destructive { "Cancel" } else { "Back" }, Variant::Ghost).disabled(self.busy).on_click(cx.listener(|editor, _, _, cx| {
            editor.message = None;
            editor.leave_review();
            cx.notify();
        }));
        let confirm = small_button("confirm", if self.busy { "Saving…" } else { review_button(preview, edit) }, if destructive { Variant::Danger } else { Variant::Primary })
            .disabled(self.busy || preview.unchanged)
            .on_click(cx.listener(|editor, _, window, cx| editor.confirm(window, cx)));
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(small(div()).child(first))
            .child(mono(note(preview.path.clone(), cx), cx))
            .children(changes)
            .children((!preview.effects.is_empty()).then(|| list("What this does", div().flex().flex_col().gap(px(6.)), effects)))
            .child(footer().child(back).child(confirm))
    }
}

fn editing<'a>(edit: &Edit, snapshot: &'a Snapshot) -> Option<&'a ScriptView> {
    let (Edit::Update(id) | Edit::Delete(id)) = edit else { return None };
    snapshot.scripts.iter().find(|script| script.id == *id)
}

fn card(border: gpui_kit::Hsla) -> Div {
    small(div()).flex().flex_col().rounded(radius::MD).border_1().border_color(border).p(px(8.))
}

/// "Discard this draft?" with its two answers.
fn discard_question(keep: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static, discard: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static) -> impl IntoElement {
    let buttons = div()
        .mt(px(8.))
        .flex()
        .gap(px(8.))
        .child(small_button("keep-draft", "Keep editing", Variant::Ghost).on_click(keep))
        .child(small_button("discard-draft", "Discard", Variant::Secondary).on_click(discard));
    Alert::new("discard", Tone::Warning).title("Discard this draft?").description(buttons)
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Editor>) -> impl IntoElement {
        let Some(snapshot) = self.snapshot.data(cx).cloned() else { return div() };
        let shown = match &self.flow {
            Flow::List => self.list(&snapshot, cx),
            Flow::Form(draft) => self.form(draft, &snapshot, cx),
            Flow::Review { edit, name, review, .. } => self.shown_review(edit, name, &review.0, cx),
        };
        let message = self.message.clone().map(|message| Alert::new("editor-message", Tone::Warning).title(message));
        div().flex().flex_col().gap(px(12.)).children(message).child(shown)
    }
}

/// The files could not be read, with a way to try again; or they are being read.
fn unread(held: &Held<Snapshot>, cx: &App) -> AnyElement {
    let Some(error) = held.error(cx).cloned() else {
        return small(div()).text_color(look(cx).text_secondary).child("Reading the project's files…").into_any_element();
    };
    let again = held.clone();
    let retry = small_button("read-again", "Try again", Variant::Secondary).on_click(move |_, _, cx| again.update(cx, |held, cx| held.refetch(cx)));
    div().flex().flex_col().gap(px(8.)).child(alert("unread", error, cx)).child(div().flex().child(retry)).into_any_element()
}

/// The dialog behind "Add action" (`ProjectScriptDialog`).
struct ScriptDialog {
    target: Target,
    snapshot: Held<Snapshot>,
    editor: Option<Entity<Editor>>,
    asking: bool,
    handle: Option<Handle>,
    _watching: Vec<Subscription>,
}

pub fn add_script(session: String, window: &mut Window, cx: &mut App) {
    let target = Target::Session(session);
    query::invalidate(&key(&target), cx);
    let view = cx.new(|cx| {
        let snapshot = snapshot(&target, cx);
        let watching = cx.observe_in(&*snapshot, window, |dialog: &mut ScriptDialog, _, window, cx| dialog.begin(window, cx));
        let mut dialog = ScriptDialog { target, snapshot, editor: None, asking: false, handle: None, _watching: vec![watching] };
        dialog.begin(window, cx);
        dialog
    });
    let (shown, asked) = (view.clone(), view.clone());
    let handle = Dialog::new(move |handle, _, _| {
        let about = "Actions are project-scoped commands you can run from the actions menu, the palette or a shortcut.";
        div().child(Header::new(handle).title("Add action").description(about)).child(body().child(shown.clone()))
    })
    .name("Add action")
    .w(px(608.))
    .on_ask(move |_, _, cx| {
        let dirty = asked.read(cx).editor.as_ref().is_some_and(|editor| editor.read(cx).dirty());
        if dirty {
            asked.update(cx, |dialog, cx| {
                dialog.asking = true;
                cx.notify();
            });
        }
        !dirty
    })
    .open(window, cx);
    view.update(cx, |view, _| view.handle = Some(handle));
}

impl ScriptDialog {
    fn begin(&mut self, window: &mut Window, cx: &mut Context<ScriptDialog>) {
        if self.editor.is_none() && self.snapshot.data(cx).is_some() {
            let (target, this) = (self.target.clone(), cx.weak_entity());
            self.editor = Some(cx.new(|cx| {
                let saved = move |window: &mut Window, cx: &mut App| {
                    let _ = this.update(cx, |dialog, cx| dialog.close(window, cx));
                };
                Editor::new(target, true, saved, window, cx)
            }));
        }
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<ScriptDialog>) {
        if let Some(handle) = self.handle.take() {
            handle.close(window, cx);
        }
    }
}

impl Render for ScriptDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ScriptDialog>) -> impl IntoElement {
        let asking = self.asking.then(|| {
            let keep = cx.listener(|dialog: &mut ScriptDialog, _, _, cx| {
                dialog.asking = false;
                cx.notify();
            });
            discard_question(keep, cx.listener(|dialog: &mut ScriptDialog, _, window, cx| dialog.close(window, cx)))
        });
        let content = match (self.snapshot.data(cx), &self.editor) {
            (Some(snapshot), Some(editor)) => {
                let blocked = snapshot.write_blocked.clone().map(|blocked| alert("blocked", blocked, cx));
                div().flex().flex_col().gap(px(12.)).children(blocked).child(editor.clone()).into_any_element()
            }
            _ => unread(&self.snapshot, cx),
        };
        div().flex().flex_col().gap(px(12.)).children(asking).child(content)
    }
}

/// A project's actions, files, worktree layout and approvals, in its dialog and on its settings page.
pub struct ProjectSettings {
    icon: Entity<IconPicker>,
    snapshot: Held<Snapshot>,
    editor: Entity<Editor>,
    /// By the project the files belong to, once it is known.
    approvals: Option<(String, Held<Vec<ScriptStatus>>)>,
    _watching: Vec<Subscription>,
}

impl ProjectSettings {
    /// A session can have a working directory before it is added to the projects; its own settings are read then.
    pub fn new(project: String, session: Option<String>, window: &mut Window, cx: &mut Context<ProjectSettings>) -> ProjectSettings {
        let label = tail(&project).to_string();
        let icon = cx.new(|cx| IconPicker::new(project.clone(), label, window, cx));
        let target = session.map_or(Target::Project(project), Target::Session);
        query::invalidate(&key(&target), cx);
        let snapshot = snapshot(&target, cx);
        let watching = vec![
            cx.observe(&*snapshot, |settings: &mut ProjectSettings, _, cx| {
                settings.read_approvals(cx);
                cx.notify();
            }),
            cx.observe_window_activation(window, |settings, window, cx| {
                if window.is_window_active() {
                    settings.snapshot.update(cx, |snapshot, cx| snapshot.refetch(cx));
                }
            }),
        ];
        let editor = cx.new(|cx| Editor::new(target, false, |_, _| {}, window, cx));
        let mut settings = ProjectSettings { icon, snapshot, editor, approvals: None, _watching: watching };
        settings.read_approvals(cx);
        settings
    }

    fn read_approvals(&mut self, cx: &mut Context<ProjectSettings>) {
        let Some(project) = self.snapshot.data(cx).map(|snapshot| snapshot.project.clone()) else { return };
        if self.approvals.as_ref().is_none_or(|(of, _)| *of != project) {
            let held = approvals(&project, cx);
            self._watching.push(query::watch(&held, cx));
            self.approvals = Some((project, held));
        }
    }
}

fn section(title: &'static str) -> Div {
    div().flex().flex_col().gap(px(8.)).child(heading(2, title, small(div()).font_weight(FontWeight::MEDIUM)))
}

impl Render for ProjectSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ProjectSettings>) -> impl IntoElement {
        let Some(snapshot) = self.snapshot.data(cx).cloned() else { return div().child(unread(&self.snapshot, cx)) };
        let actions = section("Actions").children(snapshot.write_blocked.clone().map(|blocked| alert("blocked", blocked, cx))).child(self.editor.clone());
        let mut own = section("Scripts that run by themselves")
            .child(small(div()).text_color(look(cx).text_secondary).child("Approving covers exactly the text shown. Change one byte and you are asked again."));
        if let Some((project, held)) = &self.approvals {
            own = own.children(held.error(cx).cloned().map(|error| alert("approvals-failed", error, cx))).children(held.data(cx).map(|scripts| approvals_view(project, scripts, cx)));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(24.))
            .child(self.icon.clone())
            .child(actions)
            .child(section("Sources").child(sources(&snapshot, cx)))
            .child(section("Worktree layout").child(layout(&snapshot, cx)))
            .child(own)
    }
}

/// The files the actions come from.
fn sources(snapshot: &Snapshot, cx: &App) -> Div {
    let look = look(cx);
    let before = if snapshot.kind == FolderKind::Scratch { "This session has no project; its actions live in its own folder: " } else { "The actions come from the main checkout: " };
    let rows = snapshot.sources.iter().enumerate().map(|(at, source)| {
        let fine = matches!(source.state, SourceState::Ok | SourceState::Absent);
        let (label, tone) = match source.state {
            SourceState::Ok => ("read", badge::Tone::Success),
            SourceState::Absent => ("absent", badge::Tone::Neutral),
            SourceState::Broken => ("broken", badge::Tone::Danger),
            _ => ("not read", badge::Tone::Danger),
        };
        let line = div().flex().items_center().justify_between().gap(px(8.)).child(mono(div(), cx).child(source.file.clone())).child(Badge::new(("source-state", at), label).tone(tone).small());
        card(look.border).gap(px(2.)).child(line).child(note(source_note(source), cx).when(!fine, |line| line.text_color(look.danger)))
    });
    let warnings = (!snapshot.warnings.is_empty()).then(|| list("Warnings", small(div()).flex().flex_col().gap(px(4.)).text_color(look.warning), snapshot.warnings.clone()));
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(small(div()).text_color(look.text_secondary).child(with_path(before, &snapshot.folder, "", cx)))
        .child(list("Files", div().flex().flex_col().gap(px(8.)), rows))
        .children(warnings)
}

/// A script Agent runs on its own around a worktree, and whether it may.
fn setup(id: &'static str, label: &'static str, setup: Option<&SetupView>, cx: &App) -> Div {
    let look = look(cx);
    let Some(setup) = setup else { return small(div()).text_color(look.text_secondary).child(format!("{label}: none.")) };
    let badge = Badge::new((id, 0usize), if setup.approved { "approved" } else { "not approved" }).tone(if setup.approved { badge::Tone::Success } else { badge::Tone::Warning }).small();
    let name = div().flex().items_center().gap(px(4.)).child(label).child(note(format!("from {}", setup.file), cx));
    card(look.border).gap(px(4.)).child(div().flex().items_center().justify_between().gap(px(8.)).child(name).child(badge)).child(pre(id, label, setup.script.clone(), 96., cx))
}

fn layout(snapshot: &Snapshot, cx: &App) -> Div {
    let secondary = look(cx).text_secondary;
    let list = |items: &[String], none: &str| if items.is_empty() { none.to_string() } else { items.join(", ") };
    let facts = snapshot.worktree.as_ref().map(|worktree| {
        let rows = [
            ("Branch prefix", worktree.branch_prefix.clone()),
            ("Start from", worktree.start_from.clone().unwrap_or_else(|| "the current branch".into())),
            ("Shared paths", list(&worktree.shared, "none")),
            ("Sparse checkout", list(&worktree.sparse, "everything")),
            ("Submodules", worktree.submodules.clone()),
        ];
        // The first column is as wide as its longest name: a column of names beside a column of values keeps the rows
        // level, since none of them wraps.
        let (names, values): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
        let names = div().flex_none().flex().flex_col().gap(px(4.)).text_color(secondary).children(names);
        let values = mono(div(), cx).min_w_0().flex_1().flex().flex_col().gap(px(4.)).children(values.into_iter().map(|value| div().truncate().child(value)));
        small(div()).flex().gap(px(16.)).child(names).child(values)
    });
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .children(snapshot.layout_error.clone().map(|error| alert("layout-error", error, cx)))
        .child(setup("setup", "Setup script", snapshot.setup.as_ref(), cx))
        .child(setup("cleanup", "Cleanup script", snapshot.cleanup.as_ref(), cx))
        .children(facts)
}

/// The settings of a project in a dialog.
pub fn open(project: String, session: Option<String>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| ProjectSettings::new(project.clone(), session, window, cx));
    let project = SharedString::from(project);
    Dialog::new(move |handle, _, _| div().child(Header::new(handle).title("Project settings").description(project.clone())).child(body().child(view.clone())))
        .name("Project settings")
        .w(px(704.))
        .open(window, cx);
}
