//! The form of a scheduled task (`TaskDialog` and `TaskFields` of `automations-tasks.tsx`).

use std::collections::HashMap;

use ade_host::automations as host_automations;
use ade_host::automations::model::{Definition, Encoding, FilterOp, MAX_FILTERS, SendMode, ThreadMode};
use gpui_kit::base;
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, Role, SharedString, Subscription, Window, div, relative};

use super::model::{FILTER_OPS, Field, FilterForm, Problem, TaskForm, TriggerKind, Unit, WEEK, placeholders, send_mode_label, thread_mode_label};
use super::parts::{act, definitions, now};
use super::tasks::{OpenSession, ScheduledTasks, field_label};
use crate::look::page::{px, text};
use crate::look::{look, page_width, radius};
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::date_field::{DateEvent, DateField, DateState, Kind};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::input::Input;
use crate::ui::kit::overlay::Initial;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::switch::Switch;
use crate::ui::kit::textarea::Textarea;
use crate::ui::kit::{focus_ring, focus_visible};
use crate::ui::projects::raw::{Area, Text, alert, footer, note, paragraph, small_button};

/// Under this width the fields that stand side by side stand under each other.
const NARROW: f32 = 576.;
const KINDS: [TriggerKind; 5] = [TriggerKind::FixedTime, TriggerKind::Interval, TriggerKind::Cron, TriggerKind::Once, TriggerKind::Webhook];

pub fn open(form: TaskForm, session: Option<OpenSession>, has_workflows: bool, page: Entity<ScheduledTasks>, window: &mut Window, cx: &mut App) {
    let title: SharedString = if form.id.is_some() { format!("Edit {}", form.title).into() } else { "New task".into() };
    let is_new = form.id.is_none();
    let editor = cx.new(|cx| Editor::new(form, session, has_workflows, page, window, cx));
    let first = is_new.then(|| gpui_kit::Focusable::focus_handle(editor.read(cx).texts[&Part::Title].state.read(cx), cx));
    let (content, asked, name) = (editor.clone(), editor.clone(), title.clone());
    let mut dialog = Dialog::new(move |handle, _, _| {
        let header = Header::new(handle).title(title.clone()).description("The session it runs in uses your settings and permission mode, as one you start yourself.");
        div().child(header).child(body().child(content.clone()))
    })
    .name(name)
    .w(px(640.))
    .max_w(relative(0.96))
    .on_ask(move |_, _, cx| !asked.read(cx).saving);
    if let Some(first) = first {
        dialog = dialog.initial_focus(Initial::This(first));
    }
    let handle = dialog.open(window, cx);
    editor.update(cx, |editor, _| editor.handle = Some(handle));
}

/// The one-line texts of the form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Part {
    Title,
    Every,
    Cron,
    Project,
    Concurrency,
    SignatureHeader,
    SignaturePrefix,
    Secret,
    ReplayKey,
    CoalesceKey,
    CoalesceWindow,
}

const PARTS: [(Part, &str); 11] = [
    (Part::Title, ""),
    (Part::Every, ""),
    (Part::Cron, ""),
    (Part::Project, "None: a session without a project"),
    (Part::Concurrency, "No limit"),
    (Part::SignatureHeader, ""),
    (Part::SignaturePrefix, "None"),
    (Part::Secret, ""),
    (Part::ReplayKey, "{{headers.x-github-delivery}}"),
    (Part::CoalesceKey, "{{body.pull_request.number}}"),
    (Part::CoalesceWindow, ""),
];

fn written(form: &mut TaskForm, part: Part) -> &mut String {
    match part {
        Part::Title => &mut form.title,
        Part::Every => &mut form.every,
        Part::Cron => &mut form.cron,
        Part::Project => &mut form.project,
        Part::Concurrency => &mut form.concurrency,
        Part::SignatureHeader => &mut form.signature_header,
        Part::SignaturePrefix => &mut form.signature_prefix,
        Part::Secret => &mut form.secret,
        Part::ReplayKey => &mut form.replay_key,
        Part::CoalesceKey => &mut form.coalesce_key,
        Part::CoalesceWindow => &mut form.coalesce_window,
    }
}

struct Editor {
    form: TaskForm,
    session: Option<OpenSession>,
    definitions: Option<(Held<Vec<Definition>>, Subscription)>,
    page: Entity<ScheduledTasks>,
    texts: HashMap<Part, Text>,
    time: Entity<DateState>,
    run_at: Entity<DateState>,
    prompt: Area,
    /// The path and the value of each filter, by its id.
    filters: HashMap<u64, (Text, Text)>,
    problem: Option<Problem>,
    saving: bool,
    handle: Option<Handle>,
}

impl Editor {
    fn new(mut form: TaskForm, session: Option<OpenSession>, has_workflows: bool, page: Entity<ScheduledTasks>, window: &mut Window, cx: &mut Context<Editor>) -> Editor {
        let texts = PARTS.map(|(part, placeholder)| {
            let placeholder = if part == Part::Secret && form.has_secret { "Saved. Type a new one to replace it" } else { placeholder };
            let text = Text::new(written(&mut form, part).clone(), placeholder, window, cx, move |editor: &mut Editor, event, value, window, cx| match event {
                InputEvent::Change => {
                    *written(&mut editor.form, part) = value.to_string();
                    cx.notify();
                }
                // Enter in a field sends its form.
                InputEvent::PressEnter { .. } => editor.save(window, cx),
                _ => {}
            });
            if part == Part::Secret {
                text.state.update(cx, |state, cx| state.set_masked(true, window, cx));
            }
            (part, text)
        });
        let mut date = |kind, value: &str, set: fn(&mut TaskForm) -> &mut String| {
            let date = cx.new(|cx| DateState::new(kind, value, cx));
            cx.subscribe_in(&date, window, move |editor, date, event, window, cx| match event {
                DateEvent::Change => {
                    *set(&mut editor.form) = date.read(cx).value();
                    cx.notify();
                }
                DateEvent::Enter => editor.save(window, cx),
            })
            .detach();
            date
        };
        let (time, run_at) = (date(Kind::Time, &form.time, |form| &mut form.time), date(Kind::DateTime, &form.run_at, |form| &mut form.run_at));
        let prompt = Area::new(form.prompt.clone(), "", 5, window, cx, |editor: &mut Editor, value, _, cx| {
            editor.form.prompt = value.to_string();
            cx.notify();
        });
        let definitions = has_workflows.then(|| {
            let held = definitions(cx);
            let watching = query::watch(&held, cx);
            (held, watching)
        });
        let known = form.filters.clone();
        let mut editor = Editor { form, session, definitions, page, texts: texts.into_iter().collect(), time, run_at, prompt, filters: HashMap::new(), problem: None, saving: false, handle: None };
        for filter in &known {
            editor.write_filter(filter, window, cx);
        }
        editor
    }

    /// Makes the two fields of a filter.
    fn write_filter(&mut self, filter: &FilterForm, window: &mut Window, cx: &mut Context<Editor>) {
        let id = filter.id;
        let mut text = |value: &str, placeholder: &'static str, set: fn(&mut FilterForm) -> &mut String| {
            Text::new(value.to_string(), placeholder, window, cx, move |editor: &mut Editor, event, value, window, cx| match event {
                InputEvent::Change => {
                    if let Some(filter) = editor.form.filters.iter_mut().find(|filter| filter.id == id) {
                        *set(filter) = value.to_string();
                    }
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => editor.save(window, cx),
                _ => {}
            })
        };
        let fields = (text(&filter.path, "headers.x-github-event", |filter| &mut filter.path), text(&filter.value, "push", |filter| &mut filter.value));
        self.filters.insert(id, fields);
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Editor>) {
        if let Some(handle) = self.handle.clone() {
            window.defer(cx, move |window, cx| handle.close(window, cx));
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Editor>) {
        if self.saving {
            return;
        }
        self.problem = self.form.problem(now());
        cx.notify();
        if self.problem.is_some() {
            return;
        }
        self.saving = true;
        let draft = self.form.draft();
        let page = self.page.clone();
        let saving = act(&page, "Saving the task", move |app| host_automations::automation_task_save(app, draft), cx);
        cx.spawn_in(window, async move |this, cx| {
            let saved = saving.await;
            let _ = this.update_in(cx, |editor, window, cx| {
                editor.saving = false;
                cx.notify();
                if saved.is_ok() {
                    editor.close(window, cx);
                }
            });
        })
        .detach();
    }

    fn error(&self, field: Field) -> Option<SharedString> {
        self.problem.as_ref().filter(|problem| problem.field == field).map(|problem| problem.message.clone().into())
    }

    fn input(&self, part: Part, label: &'static str, field: Option<Field>) -> Input {
        Input::new(&self.texts[&part].state, label).labelled().error(field.and_then(|field| self.error(field)))
    }

    /// A choice of the form; `set` hears the place of the chosen one.
    fn choice(&self, id: &'static str, label: &'static str, options: Vec<(SharedString, SharedString)>, at: usize, set: impl Fn(&mut TaskForm, usize) + 'static, cx: &mut Context<Editor>) -> Select {
        let values: Vec<SharedString> = options.iter().map(|(value, _)| value.clone()).collect();
        let change = cx.processor(move |editor: &mut Editor, value: SharedString, _, cx| {
            if let Some(at) = values.iter().position(|known| *known == value) {
                set(&mut editor.form, at);
                cx.notify();
            }
        });
        let value = options.get(at).map(|(value, _)| value.clone()).unwrap_or_default();
        Select::new(id, label, value).labelled().options(options.into_iter().map(|(value, label)| Choice::new(value, label))).on_change(move |value, window, cx| change(value.clone(), window, cx))
    }

    /// `choice` between values that are told apart by their labels.
    fn pick<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        label: &'static str,
        all: &[(T, &'static str)],
        now: T,
        set: impl Fn(&mut TaskForm, T) + 'static,
        cx: &mut Context<Editor>,
    ) -> Select {
        let values: Vec<T> = all.iter().map(|(value, _)| *value).collect();
        let at = values.iter().position(|value| *value == now).unwrap_or_default();
        let options = all.iter().map(|(_, label)| (SharedString::from(*label), SharedString::from(*label))).collect();
        self.choice(id, label, options, at, move |form, at| set(form, values[at]), cx)
    }

    fn days(&self, window: &mut Window, cx: &mut Context<Editor>) -> Div {
        let look = look(cx);
        let (border, foreground, secondary, muted) = (look.border, look.foreground, look.text_secondary, look.surface_muted);
        let buttons: Vec<_> = WEEK
            .iter()
            .map(|(day, label)| {
                let (day, on) = (*day, self.form.weekdays.contains(day));
                let id = ("day", usize::from(day));
                let focus = window.use_keyed_state(id, cx, |_, cx| cx.focus_handle()).read(cx).clone();
                let ring = focus_visible(&focus, window).then(|| focus_ring(radius::LG, 1., 1., cx));
                text(base::Button::new(id), 400, 12., 16.)
                    .track_focus(&focus)
                    .accessibility_label(*label)
                    .selected(on)
                    .relative()
                    .flex()
                    .justify_center()
                    .min_w(px(44.))
                    .px(px(8.))
                    .py(px(4.))
                    .border_1()
                    .border_color(if on { foreground } else { border })
                    .rounded(radius::LG)
                    .text_color(if on { foreground } else { secondary })
                    .when(on, |button| button.bg(muted))
                    .hover(move |style| style.bg(muted))
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        let days = &mut editor.form.weekdays;
                        match days.iter().position(|known| *known == day) {
                            Some(at) => drop(days.remove(at)),
                            None => days.push(day),
                        }
                        cx.notify();
                    }))
                    .child(*label)
                    .children(ring)
            })
            .collect();
        let says = if self.form.weekdays.is_empty() { "No day picked: every day." } else { "Only on the days picked." };
        // The browser leaves no gap under the legend of a fieldset.
        let days = div().flex().flex_col().gap(px(6.)).child(div().flex().flex_wrap().gap(px(6.)).children(buttons)).child(note(says, cx));
        div().flex().flex_col().child(field_label("Days")).child(days)
    }

    /// Which session a run uses.
    fn thread(&self, cx: &mut Context<Editor>) -> Option<Div> {
        if self.form.thread_mode == ThreadMode::NewThread {
            return None;
        }
        let open = self.session.as_ref();
        let uses_open = open.is_some_and(|open| self.form.thread.as_ref() == Some(&open.id));
        let danger = self.error(Field::Thread);
        let says: SharedString = match (&danger, open.filter(|_| uses_open), &self.form.thread) {
            (Some(error), ..) => error.clone(),
            (_, Some(open), _) => format!("Uses the open session, {}.", open.title).into(),
            (_, None, Some(_)) => "Uses the session it was made for.".into(),
            _ => SharedString::default(),
        };
        let take = open.filter(|_| !uses_open).map(|open| {
            let id = open.id.clone();
            let take = small_button("use-open", "Use the open session", Variant::Secondary).on_click(cx.listener(move |editor, _, _, cx| {
                editor.form.thread = Some(id.clone());
                cx.notify();
            }));
            div().flex().child(take)
        });
        let while_working = if self.form.thread_mode == ThreadMode::Continue {
            let modes = [SendMode::Queue, SendMode::Auto].map(|mode| (mode, send_mode_label(mode)));
            self.pick("send-mode", "While the session is working", &modes, self.form.send_mode, |form, mode| form.send_mode = mode, cx).into_any_element()
        } else {
            note("While the session is working, the run waits for its turn to end.", cx).into_any_element()
        };
        let line = note(says, cx).id("thread").when(danger.is_some(), |line| line.role(Role::Alert));
        Some(div().flex().flex_col().gap(px(8.)).child(line).children(take).child(while_working))
    }

    fn webhook(&self, narrow: bool, cx: &mut Context<Editor>) -> impl IntoElement + use<> {
        let form = &self.form;
        let page = cx.entity();
        let signed = Switch::new("signed", form.signed).label("Check a signature").on_change(move |on, _, cx| {
            page.update(cx, |editor, cx| {
                editor.form.signed = on;
                cx.notify();
            });
        });
        let signature = form.signed.then(|| {
            let encoding = self.pick("encoding", "Encoding", &[(Encoding::Hex, "Hex"), (Encoding::Base64, "Base64")], form.signature_encoding, |form, encoding| form.signature_encoding = encoding, cx);
            let header = self.input(Part::SignatureHeader, "Signature header", Some(Field::SignatureHeader));
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(pair(narrow, header, encoding))
                .child(self.input(Part::SignaturePrefix, "Prefix before the signature", None).description("HMAC-SHA256 of the body. GitHub sends sha256= before it."))
                .child(self.input(Part::Secret, "Signing secret", Some(Field::Secret)).description("Kept in a file only you can read under Agent's data folder. It is never shown again."))
        });
        let join = self.input(Part::CoalesceKey, "Join requests with the same", Some(Field::CoalesceKey)).description("Requests with one key become one run, from the last of them.");
        let quiet = self.input(Part::CoalesceWindow, "Quiet seconds before it runs", Some(Field::CoalesceWindow)).disabled(form.coalesce_key.trim().is_empty());
        let add = small_button("add-filter", "Add filter", Variant::Ghost).disabled(form.filters.len() >= MAX_FILTERS).on_click(cx.listener(|editor, _, window, cx| {
            let filter = FilterForm::new("", FilterOp::Equals, "");
            editor.write_filter(&filter, window, cx);
            editor.form.filters.push(filter);
            cx.notify();
        }));
        let filters: Vec<AnyElement> = form.filters.iter().enumerate().map(|(at, filter)| self.filter(at, filter, narrow, cx)).collect();
        let none = form.filters.is_empty().then(|| note("No filter: every request that arrives runs it.", cx));
        let wrong = self.error(Field::Filters).map(|error| text(alert("filters-wrong", error, cx), 400, 12., 16.));
        let (border, ground) = (look(cx).border, look(cx).surface_raised);
        let content = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(paragraph("The task gets an address when it is saved. Whoever can send to it can start the task, so check a signature when the sender offers one.", cx))
            .child(signed)
            .children(signature)
            .child(self.input(Part::ReplayKey, "Ignore a repeated request with the same", Some(Field::ReplayKey)).description("A request whose key was seen in the last 7 days starts nothing."))
            .child(pair(narrow, join, quiet))
            .child(div().flex().items_center().justify_between().gap(px(8.)).child(field_label("Run only when")).child(add))
            .children(none)
            .children(filters)
            .children(wrong);
        // A legend stands in the middle of the frame's upper line.
        div()
            .id("webhook")
            .role(Role::Group)
            .aria_label("Webhook")
            .relative()
            .pt(px(20.))
            .child(div().absolute().top(px(10.)).left_0().right_0().bottom_0().border_1().border_color(border).rounded(px(10.)))
            .child(text(div(), 500, 13., 20.).absolute().top_0().left(px(13.)).px(px(4.)).bg(ground).child("Webhook"))
            .child(div().relative().p(px(12.)).child(content))
    }

    fn filter(&self, at: usize, filter: &FilterForm, narrow: bool, cx: &mut Context<Editor>) -> AnyElement {
        let (id, (path, value)) = (filter.id, &self.filters[&filter.id]);
        let ops: Vec<SharedString> = FILTER_OPS.iter().map(|(_, label)| SharedString::from(*label)).collect();
        let chosen = FILTER_OPS.iter().position(|(op, _)| *op == filter.op).unwrap_or_default();
        let change = cx.processor(move |editor: &mut Editor, value: SharedString, window, cx| {
            let op = FILTER_OPS.iter().find(|(_, label)| *label == value.as_ref()).map(|(op, _)| *op);
            if let Some((op, filter)) = op.zip(editor.form.filters.iter_mut().find(|filter| filter.id == id)) {
                filter.op = op;
                let hint = if op == FilterOp::IsOneOf { "opened, reopened" } else { "push" };
                editor.filters[&id].1.state.update(cx, |state, cx| state.set_placeholder(hint, window, cx));
                cx.notify();
            }
        });
        let comparison = Select::new(("comparison", at), "Comparison", ops[chosen].clone())
            .labelled()
            .options(ops.iter().map(|label| Choice::new(label.clone(), label.clone())))
            .on_change(move |value, window, cx| change(value.clone(), window, cx));
        let remove = small_button(("remove-filter", at), "Remove", Variant::Ghost).name(format!("Remove filter {}", at + 1)).on_click(cx.listener(move |editor, _, _, cx| {
            editor.form.filters.retain(|filter| filter.id != id);
            editor.filters.remove(&id);
            cx.notify();
        }));
        let cell = |grow: f32| div().min_w_0().when(!narrow, |cell| cell.flex_grow(grow).flex_shrink_1().flex_basis(px(0.)));
        div()
            .id(("filter", at))
            .role(Role::Group)
            .aria_label(format!("Filter {}", at + 1))
            .flex()
            .gap(px(8.))
            .map(|line| if narrow { line.flex_col() } else { line.items_end() })
            .child(cell(1.2).child(Input::new(&path.state, "Request value")))
            .child(cell(0.9).child(comparison))
            .child(cell(1.).child(Input::new(&value.state, "Value").disabled(filter.op == FilterOp::Exists)))
            .child(remove)
            .into_any_element()
    }
}

/// Two fields side by side, or under each other in a narrow window.
fn pair(narrow: bool, left: impl IntoElement, right: impl IntoElement) -> Div {
    let cell = || div().min_w_0().when(!narrow, |cell| cell.flex_1());
    div().flex().gap(px(12.)).map(|line| if narrow { line.flex_col() } else { line.items_start() }).child(cell().child(left)).child(cell().child(right))
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Editor>) -> impl IntoElement {
        let narrow = page_width(window, cx) <= NARROW;
        let form = &self.form;
        let hook = form.kind == TriggerKind::Webhook;
        let names = placeholders(&form.prompt);
        let about = hook.then(|| {
            if names.is_empty() {
                "Name request values as {{body.field}}, {{headers.name}} or {{query.name}}; {{body}} is the whole body.".to_string()
            } else {
                format!("Filled from each request: {}. The values arrive marked as data from outside, not as your instructions.", names.join(", "))
            }
        });
        let mut prompt = Textarea::new(&self.prompt.state, if form.workflow.is_empty() { "Prompt" } else { "Input for the workflow" }).labelled().error(self.error(Field::Prompt));
        if let Some(about) = about {
            prompt = prompt.description(about);
        }
        let when = match form.kind {
            TriggerKind::Interval => {
                let unit = self.pick("unit", "Unit", &Unit::ALL.map(|unit| (unit, unit.label())), form.unit, |form, unit| form.unit = unit, cx);
                pair(narrow, self.input(Part::Every, "Every", Some(Field::Every)), unit).into_any_element()
            }
            TriggerKind::FixedTime => {
                let time = DateField::new(&self.time, "Time").labelled().error(self.error(Field::Time)).description("In this computer's time zone.");
                div().flex().flex_col().gap(px(16.)).child(time).child(self.days(window, cx)).into_any_element()
            }
            TriggerKind::Cron => {
                self.input(Part::Cron, "Cron expression", Some(Field::Cron)).description("Minute, hour, day of month, month, weekday, in this computer's time zone.").into_any_element()
            }
            TriggerKind::Once => DateField::new(&self.run_at, "Day and time").labelled().error(self.error(Field::RunAt)).into_any_element(),
            TriggerKind::Webhook => self.webhook(narrow, cx).into_any_element(),
        };
        let kind = self.pick("kind", "Runs", &KINDS.map(|kind| (kind, kind.label())), form.kind, |form, kind| form.kind = kind, cx);
        let modes = [ThreadMode::NewThread, ThreadMode::Continue, ThreadMode::FreshSession].map(|mode| (mode, thread_mode_label(mode)));
        let open = self.session.as_ref().map(|open| open.id.clone());
        let session = self.pick(
            "thread-mode",
            "Session",
            &modes,
            form.thread_mode,
            move |form, mode| {
                form.thread_mode = mode;
                form.thread = if mode == ThreadMode::NewThread { None } else { form.thread.take().or_else(|| open.clone()) };
            },
            cx,
        );
        let folder = (form.thread_mode == ThreadMode::NewThread).then(|| self.input(Part::Project, "Project folder", None).description("The full path of the folder new sessions start in."));
        let known = self.definitions.as_ref().and_then(|(held, _)| held.data(cx)).filter(|known| !known.is_empty()).cloned();
        let workflow = known.map(|known| {
            let files: Vec<String> = std::iter::once(String::new()).chain(known.iter().map(|definition| definition.file.clone())).collect();
            let none = (SharedString::default(), SharedString::from("None: send the prompt"));
            let options = std::iter::once(none).chain(known.iter().map(|definition| {
                let label = if definition.name.is_empty() { &definition.file } else { &definition.name };
                (definition.file.clone().into(), label.clone().into())
            }));
            let at = files.iter().position(|file| *file == form.workflow).unwrap_or_default();
            self.choice("workflow", "Workflow", options.collect(), at, move |form, at| form.workflow = files[at].clone(), cx)
        });
        let cancel = Button::new("cancel").variant(Variant::Ghost).label("Cancel").disabled(self.saving).on_click(cx.listener(|editor, _, window, cx| editor.close(window, cx)));
        let save = Button::new("save")
            .variant(Variant::Primary)
            .label(if form.id.is_some() { "Save task" } else { "Add task" })
            .loading(self.saving)
            .on_click(cx.listener(|editor, _, window, cx| editor.save(window, cx)));
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(self.input(Part::Title, "Name", Some(Field::Title)))
            .child(prompt)
            .child(kind)
            .child(when)
            .child(session)
            .children(self.thread(cx))
            .children(folder)
            .children(workflow)
            .child(self.input(Part::Concurrency, "Runs at once", Some(Field::Concurrency)).description("More runs than this wait their turn."))
            .child(footer().pt(px(4.)).child(cancel).child(save))
    }
}
