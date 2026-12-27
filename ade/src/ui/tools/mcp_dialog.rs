//! The form of an MCP server on the Agent CLI's `mcp.json` entries (`tool-settings-mcp-dialog.tsx`): a name, how the
//! CLI reaches the server (a command or a URL), its arguments one per line, its variables or headers, and the file it is
//! written to. A stored value the page never received shows as saved; leaving it empty keeps it.

use std::rc::Rc;

use ade_host::tool_settings::{McpScope, tool_settings_mcp_save};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Focusable as _, Role, SharedString, Window, div, px};

use super::layout::{cross, iconed};
use super::mcp::path_of;
use super::model::{Field, HIDDEN, Original, Pair, Problem, ServerDraft, draft_problem, save_input, scope_label};
use super::page::Tools;
use crate::look::{look, text};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::input::Input;
use crate::ui::kit::segmented_control::SegmentedControl;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::switch::Switch;
use crate::ui::kit::textarea::Textarea;
use crate::ui::providers::parts::{Lines, Told, lines, mask, text_of};
use crate::ui::settings::forms::{Act, Draft, starts_at};

pub enum Mode {
    /// `source` names the agents a found server comes from.
    Add {
        draft: ServerDraft,
        source: Option<String>,
    },
    Edit(Original),
}

/// What the form keeps beside its fields' texts.
struct Form {
    scope: McpScope,
    http: bool,
    enabled: bool,
    /// Each with a number of its own, so a field stays the same one when a line over it goes.
    env: Vec<(usize, Pair)>,
    headers: Vec<(usize, Pair)>,
    next: usize,
    problem: Option<Problem>,
    saving: bool,
}

impl Form {
    fn of(draft: &ServerDraft) -> Form {
        let numbered = |pairs: &[Pair], from: usize| pairs.iter().cloned().enumerate().map(|(at, pair)| (from + at, pair)).collect();
        Form {
            scope: draft.scope,
            http: draft.http,
            enabled: draft.enabled,
            env: numbered(&draft.env, 0),
            headers: numbered(&draft.headers, draft.env.len()),
            next: draft.env.len() + draft.headers.len(),
            problem: None,
            saving: false,
        }
    }

    fn pairs(&mut self) -> &mut Vec<(usize, Pair)> {
        if self.http { &mut self.headers } else { &mut self.env }
    }
}

/// The fields of one variable or header.
struct Fields {
    id: usize,
    name: Entity<Draft>,
    value: Entity<Draft>,
    saved: bool,
}

struct Texts {
    name: Entity<Draft>,
    command: Entity<Draft>,
    args: Entity<Lines>,
    cwd: Entity<Draft>,
    url: Entity<Draft>,
    env: Vec<Fields>,
    headers: Vec<Fields>,
}

impl Texts {
    fn of(form: &Entity<Form>, first: &ServerDraft, window: &mut Window, cx: &mut App) -> Texts {
        let told = Told::of(window, cx);
        let (env, headers) = (form.read(cx).env.clone(), form.read(cx).headers.clone());
        let mut fields = |pairs: Vec<(usize, Pair)>, header: bool| -> Vec<Fields> {
            let hint = if header { "Authorization" } else { "API_KEY" };
            pairs
                .into_iter()
                .map(|(id, pair)| {
                    let name = Draft::of(&format!("pair {id}"), &pair.name, hint, window, cx);
                    let value = Draft::of(&format!("value {id}"), &pair.value, if pair.saved { "Saved. Type to replace it." } else { "Value or ${NAME}" }, window, cx);
                    if header || pair.saved {
                        mask(&value, window, cx);
                    }
                    Fields { id, name, value, saved: pair.saved }
                })
                .collect()
        };
        let (env, headers) = (fields(env, false), fields(headers, true));
        Texts {
            name: Draft::of("name", &first.name, "", window, cx),
            command: Draft::of("command", &first.command, "npx", window, cx),
            args: lines("args", &first.args, "", 3, &told, window, cx),
            cwd: Draft::of("cwd", &first.cwd, "Relative to the file's folder", window, cx),
            url: Draft::of("url", &first.url, "https://", window, cx),
            env,
            headers,
        }
    }

    /// Everything as it stands in the form now.
    fn draft(&self, form: &Form, first: &ServerDraft, cx: &App) -> ServerDraft {
        let pairs = |fields: &[Fields]| fields.iter().map(|pair| Pair { name: Draft::text(&pair.name, cx), value: Draft::text(&pair.value, cx), saved: pair.saved }).collect();
        ServerDraft {
            name: Draft::text(&self.name, cx),
            scope: form.scope,
            http: form.http,
            command: Draft::text(&self.command, cx),
            args: text_of(&self.args, cx),
            cwd: Draft::text(&self.cwd, cx),
            url: Draft::text(&self.url, cx),
            url_hidden: first.url_hidden,
            env: pairs(&self.env),
            headers: pairs(&self.headers),
            enabled: form.enabled,
            extra_keys: first.extra_keys.clone(),
        }
    }
}

struct Server {
    tools: Tools,
    first: ServerDraft,
    original: Option<Original>,
}

pub fn open(tools: &Tools, mode: Mode, window: &mut Window, cx: &mut App) {
    let (first, original, source) = match mode {
        Mode::Add { draft, source } => (draft, None, source),
        Mode::Edit(original) => (ServerDraft::from_spec(&original.name, original.scope, &original.spec), Some(original), None),
    };
    let title: SharedString = original.as_ref().map_or("Add MCP server".into(), |original| format!("Edit {}", original.name).into());
    let words: SharedString = match source {
        Some(source) => format!("From {source}. Its file stays as it is; values written into it are not copied, so enter them again.").into(),
        None => "Agent sessions get it when they next start or /reload. The terminal CLI reads the same file.".into(),
    };
    let form = cx.new(|_| Form::of(&first));
    let (server, saving) = (Rc::new(Server { tools: tools.clone(), first, original }), form.clone());
    let head = title.clone();
    let most = window.viewport_size().width * 0.96;
    Dialog::new(move |dialog, window, cx| {
        let content = content(&server, &form, dialog, window, cx);
        div().child(Header::new(dialog).title(head.clone()).description(words.clone())).child(body().child(content))
    })
    .name(title)
    .w(px(576.))
    .max_w(most)
    .on_ask(move |_, _, cx| !saving.read(cx).saving)
    .open(window, cx);
}

fn edit(form: &Entity<Form>, cx: &mut App, change: impl FnOnce(&mut Form)) {
    form.update(cx, |form, cx| {
        change(form);
        cx.notify();
    });
}

fn submit(server: &Server, form: &Entity<Form>, draft: &ServerDraft, dialog: &Handle, window: &mut Window, cx: &mut App) {
    if form.read(cx).saving {
        return;
    }
    let original = server.original.as_ref();
    let taken: Vec<String> = server
        .tools
        .view(cx)
        .map(|view| {
            let path = path_of(&view, draft.scope);
            let own = original.filter(|original| original.scope == draft.scope).map(|original| original.name.as_str());
            view.mcp.servers.iter().filter(|row| row.origins.contains(&path) && Some(row.name.as_str()) != own).map(|row| row.name.clone()).collect()
        })
        .unwrap_or_default();
    let problem = draft_problem(draft, &taken, original.is_some());
    let fine = problem.is_none();
    edit(form, cx, |form| (form.problem, form.saving) = (problem, fine));
    if !fine {
        return;
    }
    let input = save_input(draft, server.tools.project.clone(), original);
    let what = if original.is_some() { "Saving the server" } else { "Adding the server" };
    let saved = server.tools.act(what, move |_| tool_settings_mcp_save(input), |_, _| {}, cx);
    let (form, dialog) = (form.clone(), dialog.clone());
    window
        .spawn(cx, async move |cx| {
            let saved = saved.await;
            let _ = cx.update(|window, cx| {
                edit(&form, cx, |form| form.saving = false);
                if saved {
                    dialog.close(window, cx);
                }
            });
        })
        .detach();
}

fn content(server: &Rc<Server>, form: &Entity<Form>, dialog: &Handle, window: &mut Window, cx: &mut App) -> AnyElement {
    let texts = Texts::of(form, &server.first, window, cx);
    let draft = Rc::new(texts.draft(form.read(cx), &server.first, cx));
    let Form { scope, http, enabled, saving, problem, .. } = form.read(cx);
    let (scope, http, enabled, saving, problem) = (*scope, *http, *enabled, *saving, problem.clone());
    let wrong = |field| problem.as_ref().filter(|problem| problem.field == field).map(|problem| problem.message);
    let editing = server.original.is_some();
    if !editing {
        starts_at(&texts.name.read(cx).input.focus_handle(cx), window, cx);
    }
    let secondary = look(cx).text_secondary;

    let send: Act = {
        let (server, form, draft, dialog) = (server.clone(), form.clone(), draft.clone(), dialog.clone());
        Rc::new(move |window, cx| submit(&server, &form, &draft, &dialog, window, cx))
    };
    let singles = [&texts.name, &texts.command, &texts.cwd, &texts.url].into_iter().chain(texts.env.iter().chain(&texts.headers).flat_map(|pair| [&pair.name, &pair.value]));
    for field in singles {
        let send = send.clone();
        Draft::on_submit(field, Some(Rc::new(move |_, window, cx| send(window, cx))), cx);
    }
    let input = |field: &Entity<Draft>, label: &'static str, cx: &App| Input::new(&field.read(cx).input.clone(), label).labelled();

    let mut parts = vec![input(&texts.name, "Name", cx).description("Tools show as mcp__<name>__<tool>.").error(wrong(Field::Name)).into_any_element()];
    if server.tools.project.is_some() {
        let form = form.clone();
        let scopes = [McpScope::Global, McpScope::ProjectAgents, McpScope::Project];
        let choices = scopes.map(|scope| Choice::new(scope_label(scope), scope_label(scope)));
        let pick = Select::new("scope", "Saved in", scope_label(scope)).labelled().options(choices).on_change(move |value, _, cx| {
            if let Some(scope) = scopes.into_iter().find(|scope| scope_label(*scope) == value.as_ref()) {
                edit(&form, cx, |form| form.scope = scope);
            }
        });
        parts.push(pick.into_any_element());
    }
    let of = form.clone();
    let reach =
        SegmentedControl::new("transport", "How the Agent CLI reaches it", ["Command", "URL"], usize::from(http)).idle(secondary).on_choose(move |at, _, cx| edit(&of, cx, |form| form.http = at == 1));
    parts.push(reach.into_any_element());
    if http {
        let words = if server.first.url_hidden && editing {
            "A key in the query is hidden as ••••. Leave the URL as it is to keep it, or type the whole URL again."
        } else {
            "Streamable HTTP. A server that needs OAuth signs in from the CLI's /mcp."
        };
        parts.push(input(&texts.url, "URL", cx).description(words).error(wrong(Field::Url)).into_any_element());
    } else {
        let words = if draft.args.contains(HIDDEN) {
            format!("A hidden argument shows as {HIDDEN}; keep its line to keep it.")
        } else {
            "${NAME} and ${NAME:-default} take a variable from the environment the agent runs in.".into()
        };
        parts.push(input(&texts.command, "Command", cx).error(wrong(Field::Command)).into_any_element());
        parts.push(Textarea::new(&texts.args.read(cx).input.clone(), "Arguments, one per line").labelled().description(words).into_any_element());
        parts.push(input(&texts.cwd, "Working folder", cx).into_any_element());
    }
    let moved = server.original.as_ref().is_some_and(|original| original.name != draft.name.trim() || original.scope != scope || original.spec.url != draft.url.trim());
    parts.push(pairs(form, if http { &texts.headers } else { &texts.env }, http, moved, wrong(Field::Pairs), cx));
    let of = form.clone();
    parts.push(Switch::new("enabled", enabled).label("Enabled in the file").on_change(move |on, _, cx| edit(&of, cx, |form| form.enabled = on)).into_any_element());
    if !server.first.extra_keys.is_empty() {
        parts.push(text(div(), 400, 12., 16.).text_color(secondary).child(format!("Kept as written: {}.", server.first.extra_keys.join(", "))).into_any_element());
    }
    let close = dialog.clone();
    let buttons = div()
        .flex()
        .justify_end()
        .gap(px(8.))
        .pt(px(4.))
        .child(Button::new("cancel").variant(Variant::Ghost).label("Cancel").disabled(saving).on_click(move |_, window, cx| close.close(window, cx)))
        .child(Button::new("save").label(if editing { "Save" } else { "Add server" }).loading(saving).on_click(move |_, window, cx| send(window, cx)));
    div().flex().flex_col().gap(px(16.)).children(parts).child(buttons).into_any_element()
}

/// The variables of a command, or the headers of a URL.
fn pairs(form: &Entity<Form>, fields: &[Fields], http: bool, moved: bool, problem: Option<&'static str>, cx: &App) -> AnyElement {
    let (secondary, danger) = (look(cx).text_secondary, look(cx).danger);
    let title = if http { "Headers" } else { "Environment variables" };
    let of = form.clone();
    let more = iconed("more", "plus", if http { "Add header" } else { "Add variable" }, Variant::Ghost).on_click(move |_, _, cx| {
        edit(&of, cx, |form| {
            let id = form.next;
            form.next += 1;
            form.pairs().push((id, Pair::default()));
        });
    });
    let about = match (http, moved, fields.is_empty()) {
        (true, true, _) => Some("Re-enter saved headers before changing the name, address or scope. Clear any saved client secret in OAuth settings first."),
        (true, false, _) => Some("Agent CLI stores header values in a private file on this device. Use ${NAME} to read a value from the environment."),
        (false, _, true) => Some("Name a secret as ${NAME} rather than typing it, so the file holds no key."),
        (false, _, false) => None,
    };
    let rows = fields.iter().map(|pair| {
        let name = Draft::text(&pair.name, cx);
        let whose = match (name.is_empty(), http) {
            (false, _) => name.clone(),
            (true, true) => "the header".into(),
            (true, false) => "the variable".into(),
        };
        let (of, id) = (form.clone(), pair.id);
        let remove = cross("remove", format!("Remove {} {name}", if http { "header" } else { "variable" }));
        let remove = remove.on_click(move |_, _, cx| edit(&of, cx, |form| form.pairs().retain(|(own, _)| *own != id)));
        div()
            .id(("pair", id))
            .flex()
            .items_end()
            .gap(px(8.))
            .child(div().min_w_0().flex_basis(px(0.)).flex_grow(2.).child(Input::new(&pair.name.read(cx).input.clone(), if http { "Header name" } else { "Variable name" })))
            .child(div().min_w_0().flex_basis(px(0.)).flex_grow(3.).child(Input::new(&pair.value.read(cx).input.clone(), format!("Value of {whose}"))))
            .child(remove)
    });
    div()
        .id("pairs")
        .role(Role::Group)
        .aria_label(title)
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().flex().items_center().justify_between().gap(px(8.)).child(text(div(), 500, 14., 20.).child(title)).child(more))
        .children(about.map(|words| text(div(), 400, 12., 16.).text_color(secondary).child(words)))
        .children(rows)
        .children(problem.map(|words| text(div(), 400, 12., 16.).id("problem").role(Role::Alert).aria_label(words).text_color(danger).child(words)))
        .into_any_element()
}
