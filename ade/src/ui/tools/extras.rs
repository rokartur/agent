//! Plugins (`agent plugin`, `disabled_plugins`, `plugin_settings`), language servers (`lsp`), web search and Code mode
//! (`tool-settings-extras.tsx`). The keys are global in the CLI, since they run commands.

use std::rc::Rc;

use ade_host::tool_settings::{
    LspInput, LspRow, PluginAction, PluginRow, PluginSettingRow, PluginSettingValue, PluginValue, PluginsView, ToolSettingsView, tool_settings_lsp_save, tool_settings_plugin_run,
    tool_settings_plugin_set_enabled, tool_settings_plugin_setting, tool_settings_set_code_mode, tool_settings_set_native_web_search,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Focusable as _, SharedString, Task, Window, div, px};

use super::hooks;
use super::layout::{Confirm, Row, about, code, controls, cross, facts, group, iconed, note, section, small, state_badge, target};
use super::model::{list_of, plain_name, plugin_text};
use super::page::Tools;
use crate::look::{look, mono_family, text};
use crate::ui::kit::badge::Tone;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Header, body};
use crate::ui::kit::input::Input;
use crate::ui::kit::switch::Switch;
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::providers::parts::{mask, put, typed};
use crate::ui::settings::forms::{Draft, starts_at};

pub fn sections(tools: &Tools, view: &Rc<ToolSettingsView>, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let of = tools.clone();
    let search = Switch::new("on", view.native_web_search).name("Use provider search").on_change(move |on, _, cx| of.run("Saving web search", move |_| tool_settings_set_native_web_search(on), cx));
    let words = "WebSearch sends plain queries to the provider's own search when it has one, which can cost extra. Off, it uses only the local search chain.";
    let search = Row::new("provider search", "Use provider search").description(words).control(search).into_any_element();
    let of = tools.clone();
    let mode = Switch::new("on", view.code_mode).name("Code mode").on_change(move |on, _, cx| {
        let what = if on { "Turning Code mode on" } else { "Turning Code mode off" };
        of.run(what, move |_| tool_settings_set_code_mode(on), cx);
    });
    let words = "Offer models the Code tool: one JavaScript script that makes several tool calls in a single step. Sessions pick it up when they start.";
    let mode = Row::new("code tool", "Code tool").description(words).control(mode).into_any_element();
    vec![
        plugins(tools, &view.plugins, window, cx),
        hooks::section(tools, &view.hooks, window, cx),
        languages(tools, &view.lsp, cx),
        section("tools-web-search", "Web search", cx).child(group(vec![search], cx)).into_any_element(),
        section("tools-code-mode", "Code mode", cx).child(group(vec![mode], cx)).into_any_element(),
    ]
}

/// The plugin command on its way, and what the last one printed.
#[derive(Clone, Default)]
struct Command {
    running: Option<(&'static str, String)>,
    output: String,
}

fn run(tools: &Tools, command: &Entity<Command>, action: PluginAction, target: &str, cx: &mut App) -> Task<bool> {
    let (name, what) = match action {
        PluginAction::Install => ("install", "Installing the plugin"),
        PluginAction::Update => ("update", "Updating the plugin"),
        PluginAction::Remove => ("remove", "Removing the plugin"),
    };
    put(command, Command { running: Some((name, target.into())), output: String::new() }, cx);
    let (target, printed) = (target.to_string(), command.clone());
    let ran = tools.act(what, move |_| tool_settings_plugin_run(action, target), move |output, cx| put(&printed, Command { running: None, output }, cx), cx);
    let command = command.clone();
    cx.spawn(async move |cx| {
        let done = ran.await;
        if !done {
            cx.update(|cx| put(&command, Command::default(), cx));
        }
        done
    })
}

fn plugins(tools: &Tools, view: &PluginsView, window: &mut Window, cx: &mut App) -> AnyElement {
    let command = window.use_keyed_state("plugin command", cx, |_, _| Command::default());
    let Command { running, output } = command.read(cx).clone();
    let mut rows = vec![install(tools, &command, &running, window, cx)];
    if !view.cli {
        let why = view.cli_error.as_ref().map_or(".".to_string(), |error| format!(": {error}"));
        rows.push(note(format!("The agent command was not found{why} Bundled plugins can't be listed, and install, update and remove need it."), true, window, cx).into_any_element());
    }
    if !output.is_empty() {
        let command = command.clone();
        let hide = cross("hide output", "Hide the output").on_click(move |_, _, cx| put(&command, Command::default(), cx));
        let printed = div().min_w_0().font_family(mono_family(cx)).child(output);
        rows.push(note(div().flex().items_start().justify_between().gap(px(8.)).child(printed).child(hide), false, window, cx).into_any_element());
    }
    if view.plugins.is_empty() {
        rows.push(note("No plugins installed or bundled.", false, window, cx).into_any_element());
    }
    rows.extend(view.plugins.iter().map(|row| plugin(tools, &command, &running, view.cli, row, cx)));
    let words = format!("Installed in `{}`. Installing, updating and removing run the Agent CLI's own `agent plugin`; sessions load the change when they next start.", view.dir);
    let rows = group(rows, cx);
    section("tools-plugins", "Plugins", cx).description(about(words, cx)).child(rows).into_any_element()
}

type Running = Option<(&'static str, String)>;

fn busy(running: &Running, action: &str, target: &str) -> bool {
    running.as_ref().is_some_and(|(own, of)| *own == action && of == target)
}

fn install(tools: &Tools, command: &Entity<Command>, running: &Running, window: &mut Window, cx: &mut App) -> AnyElement {
    let draft = Draft::of("plugin folder", "", "/path/to/plugin", window, cx);
    let folder = typed(&draft, cx);
    let ready = !folder.is_empty() && running.is_none();
    let submit: Rc<dyn Fn(String, &mut Window, &mut App)> = {
        let (tools, command, draft) = (tools.clone(), command.clone(), draft.clone());
        Rc::new(move |folder, window, cx| {
            let (done, draft) = (run(&tools, &command, PluginAction::Install, folder.trim(), cx), draft.clone());
            window
                .spawn(cx, async move |cx| {
                    if done.await {
                        let _ = cx.update(|window, cx| Draft::sent(&draft, &folder, window, cx));
                    }
                })
                .detach();
        })
    };
    Draft::on_submit(&draft, ready.then(|| submit.clone()), cx);
    let input = draft.read(cx).input.clone();
    let loading = busy(running, "install", &folder);
    let button = small("install", "Install", Variant::Secondary).disabled(!ready).loading(loading).on_click(move |_, window, cx| submit(folder.clone(), window, cx));
    let form = div().data("tag", "form").flex().items_start().gap(px(8.)).child(div().w(px(256.)).child(Input::new(&input, "Plugin folder"))).child(button);
    Row::new("install", "Install from a folder").description("The full path of a folder that holds plugin.json.").control(form).into_any_element()
}

fn plugin(tools: &Tools, command: &Entity<Command>, running: &Running, cli: bool, row: &PluginRow, cx: &App) -> AnyElement {
    let name = &row.name;
    let off = !cli || running.is_some();
    let does = |id: &'static str, label: &'static str, variant, action: PluginAction| {
        let (tools, command, name) = (tools.clone(), command.clone(), name.clone());
        small(id, label, variant).disabled(off).loading(busy(running, id, &name)).on_click(move |_, _, cx| run(&tools, &command, action, &name, cx).detach()).into_any_element()
    };
    let mut buttons = Vec::new();
    if row.installed {
        if !row.settings.is_empty() {
            let (tools, name) = (tools.clone(), name.clone());
            buttons.push(small("settings", "Settings…", Variant::Ghost).on_click(move |_, window, cx| plugin_settings(&tools, &name, window, cx)).into_any_element());
        }
        if row.source.is_some() || row.bundled {
            buttons.push(does("update", "Update", Variant::Ghost, PluginAction::Update));
        }
        let (of, on, own) = (tools.clone(), command.clone(), name.clone());
        let remove = small("remove", "Remove", Variant::Ghost).disabled(off).on_click(move |_, window, cx| {
            let ask = Confirm {
                title: format!("Remove {own}?").into(),
                description: Some("agent plugin remove deletes its folder from ~/.agents/plugins. Its settings stay in settings.json.".into()),
                label: "Remove".into(),
                danger: true,
                more: None,
            };
            let (of, on, own) = (of.clone(), on.clone(), own.clone());
            ask.open(move |_, cx| run(&of, &on, PluginAction::Remove, &own, cx), window, cx);
        });
        buttons.push(remove.into_any_element());
        let (of, own) = (tools.clone(), name.clone());
        let switch = Switch::new("on", row.enabled).name(format!("Plugin {name} on")).on_change(move |on, _, cx| {
            let own = own.clone();
            let what = if on { "Turning the plugin on" } else { "Turning the plugin off" };
            of.run(what, move |_| tool_settings_plugin_set_enabled(own, on), cx);
        });
        buttons.push(switch.into_any_element());
    } else {
        buttons.push(does("install", "Install", Variant::Secondary, PluginAction::Install));
    }
    let (label, tone) = match (&row.error, row.installed, row.enabled) {
        (Some(_), ..) => ("Broken", Tone::Danger),
        (None, true, true) => ("On", Tone::Success),
        (None, true, false) => ("Off", Tone::Neutral),
        (None, false, _) => ("Not installed", Tone::Neutral),
    };
    let secondary = look(cx).text_secondary;
    let version = (!row.version.is_empty()).then(|| text(div(), 400, 12., 16.).text_color(secondary).child(row.version.clone()));
    let words = row.error.clone().unwrap_or_else(|| if row.description.is_empty() { "No description.".into() } else { row.description.clone() });
    let listed = |label: &str, names: &[String], before: &str| {
        let names: Vec<String> = names.iter().map(|name| format!("{before}{name}")).collect();
        (!names.is_empty()).then(|| div().child(format!("{label}: {}", names.join(", "))).into_any_element())
    };
    let lines = [
        row.author.as_ref().map(|author| div().child(format!("By {author}")).into_any_element()),
        listed("Commands", &row.commands, "/"),
        listed("Tools", &row.tools, ""),
        listed("Sign-in providers", &row.providers, ""),
        row.source.as_ref().map(|source| target("source", format!("From {source}"), cx).into_any_element()),
    ];
    Row::new(SharedString::from(format!("plugin {name}")), name.clone())
        .label(format!("Plugin {name}"))
        .badge(version)
        .badge(Some(state_badge("state", label, tone)))
        .badge(row.bundled.then(|| state_badge("bundled", "Bundled", Tone::Neutral)))
        .description(words)
        .status(Some(facts(lines.into_iter().flatten())))
        .control(controls(buttons))
        .into_any_element()
}

fn plugin_settings(tools: &Tools, name: &str, window: &mut Window, cx: &mut App) {
    let title: SharedString = format!("{name} settings").into();
    let (tools, name, head) = (tools.clone(), name.to_string(), title.clone());
    let most = window.viewport_size().width * 0.96;
    Dialog::new(move |dialog, window, cx| {
        let view = tools.view(cx);
        let settings = view.iter().flat_map(|view| &view.plugins.plugins).filter(|plugin| plugin.name == name).flat_map(|plugin| &plugin.settings);
        let fields: Vec<_> = settings.map(|setting| plugin_setting(&tools, &name, setting, window, cx)).collect();
        let close = dialog.clone();
        let done = div().flex().justify_end().child(Button::new("done").label("Done").on_click(move |_, window, cx| close.close(window, cx)));
        div()
            .child(Header::new(dialog).title(head.clone()).description("Saved in plugin_settings of ~/.agents/settings.json."))
            .child(body().flex().flex_col().gap(px(16.)).children(fields).child(done))
    })
    .name(title)
    .w(px(512.))
    .max_w(most)
    .open(window, cx);
}

fn plugin_setting(tools: &Tools, plugin: &str, setting: &PluginSettingRow, window: &mut Window, cx: &mut App) -> AnyElement {
    let (plugin, key) = (plugin.to_string(), setting.key.clone());
    if setting.kind == "bool" {
        let label = if setting.description.is_empty() { key.clone() } else { setting.description.clone() };
        let tools = tools.clone();
        let switch = Switch::new(SharedString::from(key.clone()), setting.value == PluginSettingValue::Bool(true)).label(label).on_change(move |on, _, cx| {
            let (plugin, key) = (plugin.clone(), key.clone());
            tools.run("Saving the setting", move |_| tool_settings_plugin_setting(plugin, key, PluginValue::Bool(on)), cx);
        });
        return switch.into_any_element();
    }
    let hidden = setting.value == PluginSettingValue::Hidden;
    let stored = plugin_text(&setting.value);
    let draft = Draft::of(&format!("setting {key}"), &stored, if hidden && setting.set { "Saved. Type to replace it." } else { "" }, window, cx);
    if hidden {
        mask(&draft, window, cx);
    }
    let changed = Draft::text(&draft, cx) != stored;
    let submit: Rc<dyn Fn(String, &mut Window, &mut App)> = {
        let (tools, key, draft) = (tools.clone(), key.clone(), draft.clone());
        Rc::new(move |text, window, cx| {
            let (plugin, key, draft, sent) = (plugin.clone(), key.clone(), draft.clone(), text.clone());
            let saved = tools.act("Saving the setting", move |_| tool_settings_plugin_setting(plugin, key, PluginValue::String(text)), |_, _| {}, cx);
            window
                .spawn(cx, async move |cx| {
                    if saved.await && hidden {
                        let _ = cx.update(|window, cx| Draft::sent(&draft, &sent, window, cx));
                    }
                })
                .detach();
        })
    };
    Draft::on_submit(&draft, changed.then(|| submit.clone()), cx);
    let input = Input::new(&draft.read(cx).input.clone(), key.clone()).labelled();
    let input = if setting.description.is_empty() { input } else { input.description(setting.description.clone()) };
    let save = small("save", "Save", Variant::Secondary).disabled(!changed).on_click(move |_, window, cx| submit(Draft::text(&draft, cx), window, cx));
    div().id(SharedString::from(key)).flex().items_end().gap(px(8.)).child(div().min_w_0().flex_1().child(input)).child(save).into_any_element()
}

fn languages(tools: &Tools, rows: &[LspRow], cx: &App) -> AnyElement {
    let taken: Rc<Vec<String>> = Rc::new(rows.iter().map(|row| row.language.clone()).collect());
    let (of, known) = (tools.clone(), taken.clone());
    let add = iconed("add", "plus", "Add language", Variant::Secondary).on_click(move |_, window, cx| language(&of, None, known.clone(), window, cx));
    let list = rows.iter().map(|row| {
        let name = &row.language;
        let mut buttons = Vec::new();
        let save = |what: &'static str, server: Option<LspInput>| {
            let (tools, name) = (tools.clone(), name.clone());
            move |cx: &mut App| {
                let (name, server) = (name.clone(), server.clone());
                tools.run(what, move |_| tool_settings_lsp_save(name, server), cx);
            }
        };
        if row.customized {
            let (label, what) = if row.builtin { ("Reset", "Resetting the language") } else { ("Remove", "Removing the language") };
            let reset = save(what, None);
            buttons.push(small("reset", label, Variant::Ghost).on_click(move |_, _, cx| reset(cx)).into_any_element());
        }
        let (of, own, known) = (tools.clone(), row.clone(), taken.clone());
        buttons.push(small("edit", "Edit", Variant::Ghost).on_click(move |_, window, cx| language(&of, Some(&own), known.clone(), window, cx)).into_any_element());
        let on = save("Turning the language on", None);
        let off = save("Turning the language off", Some(LspInput { command: String::new(), extensions: row.extensions.clone(), roots: row.roots.clone() }));
        let switch = Switch::new("on", !row.off).name(format!("{name} checks")).disabled(row.off && !row.builtin).on_change(move |checked, _, cx| if checked { on(cx) } else { off(cx) });
        buttons.push(switch.into_any_element());

        let (label, tone, detail) = match (row.off, row.found) {
            (true, _) => ("Off", Tone::Neutral, ""),
            (false, true) => ("Found", Tone::Success, "The program is on this app's PATH."),
            (false, false) => ("Not found", Tone::Warning, "The program is not on this app's PATH; the Agent skips the check."),
        };
        let state = div().id("state").child(state_badge("badge", label, tone));
        let state = if detail.is_empty() { state } else { Tooltip::text(detail).on(state) };
        let status = (!row.off).then(|| {
            let extensions: Vec<String> = row.extensions.iter().map(|extension| format!(".{extension}")).collect();
            let roots = if row.roots.is_empty() { String::new() } else { format!(" · root marked by {}", row.roots.join(", ")) };
            div().child(format!("{}{roots}", extensions.join(" ")))
        });
        let line = Row::new(SharedString::from(format!("language {name}")), name.clone())
            .label(format!("Language {name}"))
            .badge(Some(state))
            .badge(row.customized.then(|| state_badge("changed", if row.builtin { "Changed" } else { "Added" }, Tone::Info)))
            .status(status)
            .control(controls(buttons));
        // The lower baseline of code makes a line of a paragraph half a pixel taller.
        if row.off { line.description("Turned off.") } else { line.described(code(row.command.clone(), cx).line_height(px(18.5))) }.into_any_element()
    });
    let words = "After each edit the Agent asks the language's server for errors in the file. An empty command turns a language off.";
    section("tools-lsp", "Language servers", cx).description(about(words, cx)).action(add).child(group(list.collect(), cx)).into_any_element()
}

/// The form of a language's server; without `row` it adds one.
fn language(tools: &Tools, row: Option<&LspRow>, taken: Rc<Vec<String>>, window: &mut Window, cx: &mut App) {
    #[derive(Default)]
    struct State {
        /// Under the language, or under its extensions.
        problem: Option<(bool, &'static str)>,
        saving: bool,
    }
    let state = cx.new(|_| State::default());
    let title: SharedString = row.map_or("Add a language server".into(), |row| format!("{} server", row.language).into());
    let (adding, first) = (row.is_none(), row.cloned());
    let (tools, asked, head) = (tools.clone(), state.clone(), title.clone());
    let most = window.viewport_size().width * 0.96;
    Dialog::new(move |dialog, window, cx| {
        let stored = |of: fn(&LspRow) -> String| first.as_ref().map(of).unwrap_or_default();
        let name = Draft::of("language", &stored(|row| row.language.clone()), "zig", window, cx);
        let command = Draft::of("command", &stored(|row| row.command.clone()), "zls", window, cx);
        let extensions = Draft::of("extensions", &stored(|row| row.extensions.join(", ")), "zig, zon", window, cx);
        let roots = Draft::of("roots", &stored(|row| row.roots.join(", ")), "", window, cx);
        let submit: Rc<dyn Fn(&mut Window, &mut App)> = {
            let (tools, state, dialog, taken) = (tools.clone(), state.clone(), dialog.clone(), taken.clone());
            let (name, command, extensions, roots) = (name.clone(), command.clone(), extensions.clone(), roots.clone());
            Rc::new(move |window, cx| {
                let (name, command) = (typed(&name, cx), typed(&command, cx));
                let extensions: Vec<String> = list_of(&Draft::text(&extensions, cx)).into_iter().map(|own| own.strip_prefix('.').map(str::to_string).unwrap_or(own)).collect();
                let problem = if !plain_name(&name, 40) {
                    Some((true, "Use up to 40 letters, digits, - and _."))
                } else if adding && taken.contains(&name) {
                    Some((true, "This language is listed already: edit it."))
                } else if !command.is_empty() && extensions.is_empty() {
                    Some((false, "List at least one file extension, such as rs."))
                } else {
                    None
                };
                let saving = problem.is_none();
                put(&state, State { problem, saving }, cx);
                if !saving {
                    return;
                }
                let server = LspInput { command, extensions, roots: list_of(&Draft::text(&roots, cx)) };
                let saved = tools.act("Saving the language server", move |_| tool_settings_lsp_save(name, Some(server)), |_, _| {}, cx);
                let (state, dialog) = (state.clone(), dialog.clone());
                window
                    .spawn(cx, async move |cx| {
                        let saved = saved.await;
                        let _ = cx.update(|window, cx| {
                            put(&state, State::default(), cx);
                            if saved {
                                dialog.close(window, cx);
                            }
                        });
                    })
                    .detach();
            })
        };
        if adding {
            starts_at(&name.read(cx).input.focus_handle(cx), window, cx);
        }
        let State { problem, saving } = state.read(cx);
        let (problem, saving) = (*problem, *saving);
        for draft in [&name, &command, &extensions, &roots] {
            let submit = submit.clone();
            Draft::on_submit(draft, (!saving).then(|| -> Rc<dyn Fn(String, &mut Window, &mut App)> { Rc::new(move |_, window, cx| submit(window, cx)) }), cx);
        }
        let input = |draft: &Entity<Draft>, label: &'static str| Input::new(&draft.read(cx).input.clone(), label).labelled();
        let wrong = |of: bool| problem.filter(|(field, _)| *field == of).map(|(_, words)| words);
        let close = dialog.clone();
        let buttons = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .pt(px(4.))
            .child(Button::new("cancel").variant(Variant::Ghost).label("Cancel").disabled(saving).on_click(move |_, window, cx| close.close(window, cx)))
            .child(Button::new("save").label("Save").loading(saving).on_click(move |_, window, cx| submit(window, cx)));
        let form = body()
            .flex()
            .flex_col()
            .gap(px(12.))
            .children(adding.then(|| input(&name, "Language").error(wrong(true))))
            .child(input(&command, "Command").description("The program and its arguments. Leave it empty to turn the language off."))
            .child(input(&extensions, "File extensions").description("Separated by commas or spaces.").error(wrong(false)))
            .child(input(&roots, "Root markers").description("Files that mark the project's root, such as build.zig."))
            .child(buttons);
        div().child(Header::new(dialog).title(head.clone()).description("Saved in lsp of ~/.agents/settings.json. The command speaks LSP on stdin and stdout.")).child(form)
    })
    .name(title)
    .w(px(512.))
    .max_w(most)
    .on_ask(move |_, _, cx| !asked.read(cx).saving)
    .open(window, cx);
}
