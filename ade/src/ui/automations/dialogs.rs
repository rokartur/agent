//! The dialogs of the Workflows page: starting a workflow, copying one from T3 Code, and writing its script.

use std::time::Duration;

use ade_host::automations as host_automations;
use ade_host::automations::model::{Definition, DefinitionText};
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Focusable as _, Role, SharedString, Subscription, Task, Window, div, px, relative};
use serde_json::Value;

use super::model::{workflow_file, workflow_template};
use super::parts::{KEY, act};
use super::workflows::WorkflowsPage;
use crate::host;
use crate::look::text;
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, Initial, body};
use crate::ui::kit::input::Input;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::textarea::Textarea;
use crate::ui::projects::raw::{Area, Text, alert, footer, mono, small, small_button};

/// Another editor may add a script to T3 Code's folder while the list of them shows.
const CANDIDATES: Duration = Duration::from_secs(2);

/// What each of these dialogs is made of. One that works is not closed by Escape or a press beside it.
trait Form: Render {
    fn title(&self) -> SharedString;
    fn about(&self) -> SharedString;
    fn is_working(&self) -> bool;
    fn hold(&mut self, handle: Handle);
}

fn show<V: Form>(form: Entity<V>, width: f32, first: Initial, window: &mut Window, cx: &mut App) {
    let (content, asked, name) = (form.clone(), form.clone(), form.read(cx).title());
    let handle = Dialog::new(move |handle, _, cx| {
        let header = Header::new(handle).title(content.read(cx).title()).description(content.read(cx).about());
        div().child(header).child(body().child(content.clone()))
    })
    .name(name)
    .w(px(width))
    .max_w(relative(0.96))
    .initial_focus(first)
    .on_ask(move |_, _, cx| !asked.read(cx).is_working())
    .open(window, cx);
    form.update(cx, |form, _| form.hold(handle));
}

/// Closes the dialog once the view that asks for it is done with its own update.
fn close(handle: &Option<Handle>, window: &mut Window, cx: &mut App) {
    if let Some(handle) = handle.clone() {
        window.defer(cx, move |window, cx| handle.close(window, cx));
    }
}

pub fn start(definition: &Definition, page: Entity<WorkflowsPage>, window: &mut Window, cx: &mut App) {
    let definition = definition.clone();
    let form = cx.new(|cx| Start::new(definition, page, window, cx));
    let first = Initial::This(form.read(cx).input.state.focus_handle(cx));
    show(form, 576., first, window, cx);
}

/// What a run is started with.
struct Start {
    definition: Definition,
    page: Entity<WorkflowsPage>,
    input: Area,
    folder: Text,
    key: Text,
    working: bool,
    handle: Option<Handle>,
}

impl Form for Start {
    fn title(&self) -> SharedString {
        let definition = &self.definition;
        format!("Run {}", if definition.name.is_empty() { &definition.file } else { &definition.name }).into()
    }

    fn about(&self) -> SharedString {
        if self.definition.description.is_empty() { "Starts a new session that runs the script.".into() } else { self.definition.description.clone().into() }
    }

    fn is_working(&self) -> bool {
        self.working
    }

    fn hold(&mut self, handle: Handle) {
        self.handle = Some(handle);
    }
}

impl Start {
    fn new(definition: Definition, page: Entity<WorkflowsPage>, window: &mut Window, cx: &mut Context<Start>) -> Start {
        let project = page.read(cx).project.clone();
        // Enter in a field sends its form.
        let heard = |form: &mut Start, event: &InputEvent, _: SharedString, window: &mut Window, cx: &mut Context<Start>| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                form.start(window, cx);
            }
        };
        Start {
            definition,
            page,
            input: Area::new("", "", 4, window, cx, |_, _, _, _| {}),
            folder: Text::new(project, "None: a session without a project", window, cx, heard),
            key: Text::new("", "Optional", window, cx, heard),
            working: false,
            handle: None,
        }
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Start>) {
        if self.working {
            return;
        }
        self.working = true;
        cx.notify();
        let (file, input) = (self.definition.file.clone(), self.input.value(cx).to_string());
        let (folder, key) = (self.folder.value(cx).trim().to_string(), Some(self.key.value(cx).trim().to_string()).filter(|key| !key.is_empty()));
        let agent = self.page.read(cx).agent.clone();
        let starting = act(&self.page, "Starting the workflow", move |app| host_automations::workflow_start(app, file, input, key, folder, agent), cx);
        cx.spawn_in(window, async move |this, cx| {
            let started = starting.await;
            let _ = this.update_in(cx, |form, window, cx| {
                form.working = false;
                cx.notify();
                if let Ok(run) = started {
                    form.page.update(cx, |page, cx| page.show_run(run.id, cx));
                    close(&form.handle, window, cx);
                }
            });
        })
        .detach();
    }
}

impl Render for Start {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Start>) -> impl IntoElement {
        let input = Textarea::new(&self.input.state, "Input").labelled().description("Handed to the script as its arguments. Leave it empty when the script takes none.");
        let key = Input::new(&self.key.state, "Key").labelled().description("A second start with the same key opens the first run instead of making another.");
        let cancel = Button::new("cancel").variant(Variant::Ghost).label("Cancel").disabled(self.working).on_click(cx.listener(|form, _, window, cx| close(&form.handle, window, cx)));
        let start = Button::new("start").variant(Variant::Primary).label("Start run").loading(self.working).on_click(cx.listener(|form, _, window, cx| form.start(window, cx)));
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(input)
            .child(Input::new(&self.folder.state, "Project folder").labelled())
            .child(key)
            .child(footer().pt(px(4.)).child(cancel).child(start))
    }
}

pub fn import(page: Entity<WorkflowsPage>, window: &mut Window, cx: &mut App) {
    let form = cx.new(|cx| Import::new(page, window, cx));
    show(form, 832., Initial::First, window, cx);
}

/// A script of `~/.t3/workflows` as it was read.
struct Preview {
    text: SharedString,
    hash: String,
}

struct Import {
    page: Entity<WorkflowsPage>,
    candidates: Option<Vec<String>>,
    unlisted: Option<SharedString>,
    file: Option<String>,
    preview: Option<Preview>,
    unread: Option<SharedString>,
    script: Area,
    /// The read of the preview while it goes on; another file drops it.
    reading: Option<Task<()>>,
    working: bool,
    problem: Option<SharedString>,
    handle: Option<Handle>,
    _listing: Task<()>,
}

impl Form for Import {
    fn title(&self) -> SharedString {
        "Import from T3 Code".into()
    }

    fn about(&self) -> SharedString {
        "Review a TypeScript file from ~/.t3/workflows. Agent saves a separate copy with triggers off and leaves the original unchanged.".into()
    }

    fn is_working(&self) -> bool {
        self.working
    }

    fn hold(&mut self, handle: Handle) {
        self.handle = Some(handle);
    }
}

impl Import {
    fn new(page: Entity<WorkflowsPage>, window: &mut Window, cx: &mut Context<Import>) -> Import {
        let _listing = cx.spawn(async move |this, cx| {
            loop {
                let Ok(listing) = this.update(cx, |_, cx| host::call(|app| host_automations::workflow_import(app, None, None), cx)) else { return };
                let listed = listing.await.and_then(|names| serde_json::from_value::<Vec<String>>(names).map_err(|error| error.to_string()));
                let told = this.update(cx, |form, cx| {
                    match listed {
                        Ok(names) => (form.candidates, form.unlisted) = (Some(names), None),
                        Err(error) => form.unlisted = Some(error.into()),
                    }
                    cx.notify();
                });
                if told.is_err() {
                    return;
                }
                cx.background_executor().timer(CANDIDATES).await;
            }
        });
        Import {
            page,
            candidates: None,
            unlisted: None,
            file: None,
            preview: None,
            unread: None,
            script: Area::new("", "", 12, window, cx, |_, _, _, _| {}),
            reading: None,
            working: false,
            problem: None,
            handle: None,
            _listing,
        }
    }

    fn choose(&mut self, file: String, window: &mut Window, cx: &mut Context<Import>) {
        self.problem = None;
        if self.file.as_ref() != Some(&file) {
            (self.file, self.preview) = (Some(file), None);
            self.read(window, cx);
        }
        cx.notify();
    }

    fn read(&mut self, window: &mut Window, cx: &mut Context<Import>) {
        let Some(file) = self.file.clone() else { return };
        self.problem = None;
        if self.preview.is_none() {
            self.unread = None;
        }
        cx.notify();
        let reading = host::call(move |app| host_automations::workflow_import(app, Some(file), None), cx);
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let read = reading.await;
            let _ = this.update_in(cx, |form, window, cx| {
                form.reading = None;
                match read {
                    Ok(script) => {
                        let field = |path: &str| script.pointer(path).and_then(Value::as_str).unwrap_or_default().to_string();
                        let preview = Preview { text: field("/text").into(), hash: field("/definition/hash") };
                        form.script.state.update(cx, |state, cx| state.set_value(preview.text.clone(), window, cx));
                        (form.preview, form.unread) = (Some(preview), None);
                    }
                    Err(error) => form.unread = Some(error.into()),
                }
                cx.notify();
            });
        }));
    }

    fn is_duplicate(&self, cx: &App) -> bool {
        let known = &self.page.read(cx).definitions;
        self.file.as_ref().is_some_and(|file| known.data(cx).is_some_and(|known| known.iter().any(|definition| definition.file == *file)))
    }

    fn copy(&mut self, window: &mut Window, cx: &mut Context<Import>) {
        let (Some(file), Some(preview)) = (self.file.clone(), &self.preview) else { return };
        let hash = preview.hash.clone();
        (self.working, self.problem) = (true, None);
        cx.notify();
        let copying = act(&self.page, "Importing the workflow", move |app| host_automations::workflow_import(app, Some(file), Some(hash)), cx);
        cx.spawn_in(window, async move |this, cx| {
            let copied = copying.await;
            let _ = this.update_in(cx, |form, window, cx| {
                form.working = false;
                cx.notify();
                match copied {
                    Ok(_) => close(&form.handle, window, cx),
                    Err(error) => form.problem = Some(error),
                }
            });
        })
        .detach();
    }
}

impl Render for Import {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Import>) -> impl IntoElement {
        let line = |line: &'static str| small(div()).child(line);
        let heard = |id: &'static str, line: SharedString| small(div()).id(id).role(Role::Alert).child(line);
        let duplicate = self.is_duplicate(cx);
        let names = self.candidates.clone().unwrap_or_default();
        let files: Vec<_> = names
            .into_iter()
            .enumerate()
            .map(|(at, name)| {
                let variant = if self.file.as_ref() == Some(&name) { Variant::Secondary } else { Variant::Ghost };
                small_button(("candidate", at), name.clone(), variant).disabled(self.working).on_click(cx.listener(move |form, _, window, cx| form.choose(name.clone(), window, cx)))
            })
            .collect();
        let files = div().id("candidates").role(Role::Group).aria_label("Available workflows").flex().flex_wrap().gap(px(4.)).children(files);
        let mut content = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .children((self.candidates.is_none() && self.unlisted.is_none()).then(|| line("Looking for workflows…")))
            .children(self.unlisted.clone().map(|error| heard("unlisted", error)))
            .children(self.candidates.as_ref().is_some_and(Vec::is_empty).then(|| line("No TypeScript workflows found.")))
            .child(ScrollArea::plain("candidate-list", ScrollbarAxis::Vertical).max_h(px(128.)).child(files));
        if self.file.is_some() {
            let script = self.preview.is_some().then(|| mono(text(Textarea::new(&self.script.state, "Script preview").labelled().read_only(true), 400, 12., 18.), cx));
            content = content
                .children(self.unread.clone().map(|error| heard("unread", error)))
                .children((self.preview.is_none() && self.unread.is_none()).then(|| line("Loading preview…")))
                .children(script)
                .children(duplicate.then(|| heard("duplicate", "A workflow with this file name already exists.".into())))
                .children(self.problem.clone().map(|problem| heard("problem", problem)));
        }
        let reload = self.file.is_some().then(|| {
            Button::new("reload")
                .variant(Variant::Ghost)
                .label("Reload preview")
                .disabled(self.working || self.reading.is_some())
                .on_click(cx.listener(|form, _, window, cx| form.read(window, cx)))
        });
        let cancel = Button::new("cancel").variant(Variant::Ghost).label("Cancel").disabled(self.working).on_click(cx.listener(|form, _, window, cx| close(&form.handle, window, cx)));
        let copy = Button::new("copy")
            .variant(Variant::Primary)
            .label("Import copy")
            .loading(self.working)
            .disabled(self.preview.is_none() || duplicate || self.reading.is_some() || self.unread.is_some() || self.problem.is_some())
            .on_click(cx.listener(|form, _, window, cx| form.copy(window, cx)));
        content.child(footer().children(reload).child(cancel).child(copy))
    }
}

/// Writes a new script, or the one of `file`.
pub fn edit(file: Option<String>, page: Entity<WorkflowsPage>, window: &mut Window, cx: &mut App) {
    let is_new = file.is_none();
    let form = cx.new(|cx| Script::new(file, page, window, cx));
    let first = if is_new { Initial::This(form.read(cx).name.state.focus_handle(cx)) } else { Initial::First };
    show(form, 832., first, window, cx);
}

struct Script {
    page: Entity<WorkflowsPage>,
    file: Option<String>,
    /// The file it is saved as; empty while the name makes none.
    target: String,
    /// The saved script, read again until the first edit: then a newer one must not be taken in silence.
    saved: Option<(Held<DefinitionText>, Subscription)>,
    /// The hash of the text in the field, which a save names so it never overwrites an edit made elsewhere.
    hash: Option<String>,
    edited: bool,
    name: Text,
    script: Area,
    problem: Option<SharedString>,
    working: bool,
    handle: Option<Handle>,
}

impl Form for Script {
    fn title(&self) -> SharedString {
        self.file.as_ref().map_or("New workflow".into(), |file| format!("Edit {file}").into())
    }

    fn about(&self) -> SharedString {
        if self.target.ends_with(".ts") {
            "Export a T3.workflow definition. Save workflow leaves script triggers off. Save and enable triggers allows automatic runs on schedules, webhook deliveries, new issues and new pull requests. Tracker triggers read the selected projects every minute. Treat incoming content as untrusted.".into()
        } else {
            "Use a .ts name for TypeScript, or start a JavaScript workflow with export const meta = { name, description, phases }.".into()
        }
    }

    fn is_working(&self) -> bool {
        self.working
    }

    fn hold(&mut self, handle: Handle) {
        self.handle = Some(handle);
    }
}

impl Script {
    fn new(file: Option<String>, page: Entity<WorkflowsPage>, window: &mut Window, cx: &mut Context<Script>) -> Script {
        let name = Text::new("", "", window, cx, |form: &mut Script, event, name, window, cx| match event {
            InputEvent::Change => {
                form.target = workflow_file(&name);
                // The template carries the name until the script is the user's.
                if !form.edited {
                    form.script.state.update(cx, |state, cx| state.set_value(workflow_template(&name), window, cx));
                }
                cx.notify();
            }
            InputEvent::PressEnter { .. } => form.save(false, window, cx),
            _ => {}
        });
        let saved = file.clone().map(|file| {
            let key = format!("{KEY}/definition/{file}");
            query::invalidate(&key, cx);
            let held = query::query(key, move |app| host_automations::workflow_definition(app, file.clone()), cx);
            let watching = cx.observe_in(&*held, window, |form: &mut Script, _, window, cx| {
                form.take(window, cx);
                cx.notify();
            });
            (held, watching)
        });
        let template = if file.is_none() { workflow_template("") } else { String::new() };
        let script = Area::new(template, "", 18, window, cx, |form: &mut Script, _, _, _| form.edited = true);
        let mut form = Script { page, target: file.clone().unwrap_or_default(), file, saved, hash: None, edited: false, name, script, problem: None, working: false, handle: None };
        form.take(window, cx);
        form
    }

    /// Takes the saved text with its hash, unless the user has written since.
    fn take(&mut self, window: &mut Window, cx: &mut Context<Script>) {
        if self.edited {
            return;
        }
        let Some(saved) = self.saved.as_ref().and_then(|(held, _)| held.data(cx).cloned()) else { return };
        if self.hash.as_ref() != Some(&saved.definition.hash) {
            self.hash = Some(saved.definition.hash.clone());
            self.script.state.update(cx, |state, cx| state.set_value(saved.text.clone(), window, cx));
        }
    }

    /// The saved script has not been read, so there is nothing to write over.
    fn is_unread(&self) -> bool {
        self.file.is_some() && self.hash.is_none()
    }

    fn save(&mut self, enable: bool, window: &mut Window, cx: &mut Context<Script>) {
        if self.working || self.is_unread() {
            return;
        }
        let script = self.script.value(cx).to_string();
        self.problem = if self.target.is_empty() {
            Some("Name the workflow with letters, digits, - or _.".into())
        } else if script.trim().is_empty() {
            Some("The script is empty.".into())
        } else {
            None
        };
        self.working = self.problem.is_none();
        cx.notify();
        if !self.working {
            return;
        }
        let (target, hash) = (self.target.clone(), self.hash.clone());
        let saving = act(&self.page, "Saving the workflow", move |app| host_automations::workflow_definition_save(app, target, script, hash, Some(enable)), cx);
        cx.spawn_in(window, async move |this, cx| {
            let saved = saving.await;
            let _ = this.update_in(cx, |form, window, cx| {
                form.working = false;
                cx.notify();
                match saved {
                    Ok(_) => close(&form.handle, window, cx),
                    Err(error) => form.problem = Some(error),
                }
            });
        })
        .detach();
    }
}

impl Render for Script {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Script>) -> impl IntoElement {
        let unread = self.is_unread();
        let name = self.file.is_none().then(|| {
            let about = if self.target.is_empty() { "Letters, digits, - and _.".to_string() } else { format!("Saved as {}", self.target) };
            Input::new(&self.name.state, "Name").labelled().description(about)
        });
        let error = self.saved.as_ref().and_then(|(held, _)| held.error(cx).cloned());
        let script = mono(text(Textarea::new(&self.script.state, "Script").labelled().disabled(unread), 400, 12., 18.), cx);
        let cancel = Button::new("cancel").variant(Variant::Ghost).label("Cancel").disabled(self.working).on_click(cx.listener(|form, _, window, cx| close(&form.handle, window, cx)));
        let enable = self.target.ends_with(".ts").then(|| {
            Button::new("enable")
                .variant(Variant::Secondary)
                .label("Save and enable triggers")
                .disabled(self.working || unread)
                .on_click(cx.listener(|form, _, window, cx| form.save(true, window, cx)))
        });
        let save =
            Button::new("save").variant(Variant::Primary).label("Save workflow").loading(self.working).disabled(unread).on_click(cx.listener(|form, _, window, cx| form.save(false, window, cx)));
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .children(name)
            .children(error.map(|error| small(div()).id("unread").role(Role::Alert).child(error)))
            .child(script)
            .children(self.problem.clone().map(|problem| alert("problem", problem, cx)))
            .child(footer().pt(px(4.)).child(cancel).children(enable).child(save))
    }
}
