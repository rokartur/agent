//! The commands the Agent CLI runs before a tool call, at its start and after an edit, and the lifecycle hooks of its
//! settings files (`tool-settings-extras.tsx`). The hooks are global in the CLI; a project only brings its
//! `.agents/edit-hooks.json`, which runs once the project is trusted.

use ade_host::tool_settings::{EditHooksFile, HooksView, ToolHookInput, tool_settings_edit_hooks_save, tool_settings_hooks_save};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Entity, Role, SharedString, Window, div, px};
use serde_json::json;

use super::layout::{Row, about, code, cross, group, iconed, prose, section as titled, small, state_badge};
use super::page::Tools;
use crate::i18n::tr;
use crate::look::{look, mono_family, text};
use crate::ui::kit::badge::Tone;
use crate::ui::kit::button::Variant;
use crate::ui::kit::input::Input;
use crate::ui::kit::textarea::Textarea;
use crate::ui::providers::parts::{Told, lines, names, put, text_of, typed};
use crate::ui::settings::forms::Draft;

/// The hooks of the form: what each was stored as, with a number of its own.
struct List {
    rows: Vec<(usize, String, String)>,
    next: usize,
}

pub fn section(tools: &Tools, view: &HooksView, window: &mut Window, cx: &mut App) -> AnyElement {
    let stored: Vec<(&str, &str)> = view.before_tool.iter().map(|hook| (hook.matches.as_str(), hook.command.as_str())).collect();
    // A save, or another program writing settings.json, brings new hooks: the form starts again from them.
    let id = ElementId::Name(format!("hooks {}", json!([stored, view.on_start])).into());
    window.with_id(id, |window| form(tools, view, window, cx))
}

fn form(tools: &Tools, view: &HooksView, window: &mut Window, cx: &mut App) -> AnyElement {
    let list = window.use_keyed_state("list", cx, |_, _| List {
        rows: view.before_tool.iter().enumerate().map(|(id, hook)| (id, hook.matches.clone(), hook.command.clone())).collect(),
        next: view.before_tool.len(),
    });
    let (told, saving) = (Told::of(window, cx), window.use_keyed_state("saving", cx, |_, _| false));
    let start = lines("start", &view.on_start.join("\n"), "npm update -g some-tool", 3, &told, window, cx);
    let rows = list.read(cx).rows.clone();
    let fields: Vec<(usize, Entity<Draft>, Entity<Draft>)> = rows
        .into_iter()
        .map(|(id, matches, command)| {
            let matches = Draft::of(&format!("match {id}"), &matches, "Bash(git push*)", window, cx);
            (id, matches, Draft::of(&format!("command {id}"), &command, "./scripts/check-push.sh", window, cx))
        })
        .collect();
    let hooks: Vec<(String, String)> = fields.iter().map(|(_, matches, command)| (typed(matches, cx), typed(command, cx))).collect();
    let on_start = names(&text_of(&start, cx));
    let same = hooks.len() == view.before_tool.len() && hooks.iter().zip(&view.before_tool).all(|(hook, stored)| hook.0 == stored.matches && hook.1 == stored.command);
    let dirty = !same || on_start != view.on_start;
    let errors: Vec<Option<String>> = hooks
        .iter()
        .enumerate()
        .map(|(at, hook)| view.before_tool.get(at).filter(|stored| hook.0 == stored.matches && hook.1 == stored.command).and_then(|stored| stored.error.clone()))
        .collect();

    let (of, busy) = (tools.clone(), saving.clone());
    let save = small("save hooks", "Save hooks", Variant::Primary).disabled(!dirty).loading(*saving.read(cx)).on_click(move |_, _, cx| {
        let before = hooks.iter().map(|(matches, command)| ToolHookInput { matches: matches.clone(), command: command.clone() }).collect();
        let on_start = on_start.clone();
        put(&busy, true, cx);
        let (saved, busy) = (of.act("Saving the hooks", move |_| tool_settings_hooks_save(before, on_start), |_, _| {}, cx), busy.clone());
        cx.spawn(async move |cx| {
            saved.await;
            cx.update(|cx| put(&busy, false, cx));
        })
        .detach();
    });

    let more = list.clone();
    let add = iconed("add hook", "plus", "Add hook", Variant::Ghost).on_click(move |_, _, cx| {
        more.update(cx, |list, cx| {
            list.rows.push((list.next, String::new(), String::new()));
            list.next += 1;
            cx.notify();
        });
    });
    let danger = look(cx).danger;
    let items = fields.iter().zip(errors).enumerate().map(|(at, ((id, matches, command), error))| {
        let input = |draft: &Entity<Draft>, label: &'static str| {
            let input = Input::new(&draft.read(cx).input.clone(), label);
            if at == 0 { input.labelled() } else { input }
        };
        let (list, own) = (list.clone(), *id);
        let remove = cross("remove", format!("Remove hook {}", Draft::text(matches, cx))).on_click(move |_, _, cx| {
            list.update(cx, |list, cx| {
                list.rows.retain(|(id, ..)| *id != own);
                cx.notify();
            });
        });
        let line = div()
            .flex()
            .items_end()
            .gap(px(8.))
            .child(div().min_w_0().flex_basis(px(0.)).flex_grow(2.).child(input(matches, "Match")))
            .child(div().min_w_0().flex_basis(px(0.)).flex_grow(3.).child(input(command, "Command")))
            .child(remove);
        let error = error.map(|error| problem(error, danger));
        div().id(("hook", own)).flex().flex_col().gap(px(4.)).child(line).children(error)
    });
    let items = (!fields.is_empty()).then(|| div().flex().flex_col().gap(px(8.)).pt(px(12.)).children(items));
    let words = format!("Match a tool by name, or one call with `Tool(pattern)`, where * matches anything. Patterns work on {}.", view.pattern_tools.join(", "));
    let before = Row::new("before", "Before a tool call").description(prose(words)).control(add).children(items);
    let field = Textarea::new(&start.read(cx).input.clone(), "Start commands");
    let at_start = Row::new("start", "When the Agent starts").description("Shell commands the terminal Agent runs in the background at start, one per line.").child(div().pt(px(12.)).child(field));
    let mut parts = vec![before.into_any_element(), at_start.into_any_element(), lifecycle(view, cx)];
    if let Some(project) = &tools.project {
        for (at, file) in view.edit_hooks.iter().enumerate() {
            parts.push(window.with_id(("edit hooks", at), |window| edit_hooks(tools, project, file, at == 0, window, cx)));
        }
    }
    let words = "Commands the Agent CLI runs, kept in `~/.agents/settings.json`. A before_tool hook that fails, crashes or times out refuses the call.";
    let rows = group(parts, cx);
    titled("tools-hooks", "Hooks", cx).description(about(prose(words), cx)).action(save).child(rows).into_any_element()
}

fn problem(words: String, danger: gpui_kit::Hsla) -> AnyElement {
    text(div(), 400, 12., 16.).id("problem").role(Role::Alert).aria_label(words.clone()).text_color(danger).child(words).into_any_element()
}

fn lifecycle(view: &HooksView, cx: &App) -> AnyElement {
    let secondary = look(cx).text_secondary;
    let title = tr("Lifecycle hooks", cx);
    let body = if view.lifecycle.is_empty() {
        text(div(), 400, 12., 16.).pt(px(12.)).text_color(secondary).child(tr("No lifecycle hooks are configured.", cx)).into_any_element()
    } else {
        let items = view.lifecycle.iter().enumerate().map(|(at, hook)| {
            let matcher = if hook.matcher.is_empty() { "*" } else { &hook.matcher };
            let skipped = (!hook.runs).then(|| state_badge("skipped", tr("Skipped until you trust the project", cx), Tone::Warning));
            div()
                .id(("hook", at))
                .role(Role::ListItem)
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().flex().flex_wrap().items_center().gap(px(8.)).child(format!("{} · {matcher}", hook.event)).children(skipped))
                .child(code(hook.command.clone(), cx))
                .child(div().text_color(secondary).child(hook.path.clone()))
        });
        text(div(), 400, 12., 16.).id("lifecycle list").role(Role::List).aria_label(title.clone()).flex().flex_col().gap(px(8.)).pt(px(12.)).children(items).into_any_element()
    };
    let words = "Commands under hooks in the settings files of the Agent CLI and Claude Code, for events like PreToolUse, PostToolUse, UserPromptSubmit and Stop. Edit them in their file.";
    Row::new("lifecycle", title).description(tr(words, cx)).child(body).into_any_element()
}

const EXAMPLE: &str = "{\n  \"onStop\": {\n    \"**/*.rs\": \"rustfmt {files}\"\n  }\n}\n";

/// `own` is the project's `.agents/edit-hooks.json`, the one the page writes; files of folders above it are shown as
/// they are.
fn edit_hooks(tools: &Tools, project: &str, file: &EditHooksFile, own: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let (told, saving) = (Told::of(window, cx), window.use_keyed_state("saving", cx, |_, _| false));
    let editor = lines(&file.path, if file.exists { &file.text } else { EXAMPLE }, "", 6, &told, window, cx);
    let now = text_of(&editor, cx);
    let save = own.then(|| {
        let (tools, project, busy) = (tools.clone(), project.to_string(), saving.clone());
        let button = small("save", if file.exists { "Save" } else { "Create" }, Variant::Secondary).loading(*saving.read(cx)).disabled(file.exists && now == file.text);
        button.on_click(move |_, _, cx| {
            put(&busy, true, cx);
            let (project, text, busy) = (project.clone(), now.clone(), busy.clone());
            let saved = tools.act("Saving the edit hooks", move |_| tool_settings_edit_hooks_save(project, text), |_, _| {}, cx);
            cx.spawn(async move |cx| {
                saved.await;
                cx.update(|cx| put(&busy, false, cx));
            })
            .detach();
        })
    });
    let (danger, secondary, mono) = (look(cx).danger, look(cx).text_secondary, mono_family(cx));
    let field = Textarea::new(&editor.read(cx).input.clone(), "edit-hooks.json").read_only(!own).font_family(mono).text_size(px(12.)).line_height(px(16.));
    let rules = file.rules.iter().map(|rule| div().child(prose(format!("`{}` → {}", rule.glob, rule.commands.join(" && ")))));
    let rules = (!file.rules.is_empty()).then(|| text(div(), 400, 12., 16.).flex().flex_col().gap(px(2.)).text_color(secondary).children(rules));
    let error = file.error.clone().map(|error| problem(error, danger));
    let row = Row::new(SharedString::from(file.path.clone()), "Edit hooks")
        .badge((file.exists && !file.runs).then(|| state_badge("waits", "Waits for trust", Tone::Warning)))
        .badge(file.error.is_some().then(|| state_badge("invalid", "Not valid", Tone::Danger)))
        .description(prose(format!("`{}`: when a turn ends, commands run for the files it edited that match each glob. They run once the project is trusted.", file.path)));
    let row = match save {
        Some(save) => row.control(save),
        None => row,
    };
    row.child(div().flex().flex_col().gap(px(8.)).pt(px(12.)).child(field).children(error).children(rules)).into_any_element()
}
