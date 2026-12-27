//! Skills and skill profiles (`tool-settings-skills.tsx`), with the Agent CLI's rules: hiding a skill writes
//! `disabled_skills`, a repo switch hides or shows every skill it brought, and a skill a profile holds loads only while
//! that profile is on. Hiding a suggestion in the composer leaves the CLI and other environments alone.

use std::collections::BTreeSet;
use std::rc::Rc;

use ade_core::event::Event;
use ade_host::thread::session_records;
use ade_host::tool_settings::{ProfileRow, SkillChange, SkillRow, SkillsView, ToolSettingsView, tool_settings_skills_change};
use ade_host::window::SessionInfo;
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Focusable as _, Role, SharedString, Task, Window, div, px};

use super::layout::{Confirm, Row, about, code, controls, facts, group, iconed, note, section, small, state_badge, target};
use super::model::{counted, matches_skill, plain_name, skill_state};
use super::page::Tools;
use super::{provider_skills, visibility};
use crate::look::{look, text};
use crate::query;
use crate::ui::kit::badge::Tone;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::checkbox::Checkbox;
use crate::ui::kit::dialog::{Dialog, Header, body};
use crate::ui::kit::input::Input;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::segmented_control::SegmentedControl;
use crate::ui::kit::switch::Switch;
use crate::ui::providers::parts::{alert, put, typed};
use crate::ui::settings::forms::{Draft, Submit, starts_at};
use crate::ui::settings::layout::follow;

const NAME: &str = "Use up to 40 letters, digits, - and _.";
const TAKEN: &str = "A profile with this name exists.";

fn change(tools: &Tools, what: &str, change: SkillChange, cx: &mut App) -> Task<bool> {
    let project = tools.project.clone();
    tools.act(what, move |_| tool_settings_skills_change(project, change), |_, _| {}, cx)
}

pub fn sections(tools: &Tools, view: &Rc<ToolSettingsView>, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let search = Draft::of("search skills", "", "Search skills", window, cx);
    let query = Draft::text(&search, cx);
    let skills = &view.skills;
    let shown: Vec<&SkillRow> = skills.skills.iter().filter(|skill| matches_skill(skill, &query)).collect();
    let names: Vec<String> = shown.iter().map(|skill| skill.name.clone()).collect();
    vec![
        installed(tools, skills, &shown, &search, &query, window, cx),
        provider_skills::section(tools, &names, window, cx),
        suggestions(tools.scope.as_ref(), skills, &query, window, cx),
        profiles(tools, skills, window, cx),
    ]
}

fn installed(tools: &Tools, view: &SkillsView, shown: &[&SkillRow], search: &Entity<Draft>, query: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut words = format!("{} from `~/.agents/skills`", counted(view.skills.len(), "skill"));
    if view.context_source != ".agents" {
        words.push_str(" and `~/.claude/skills`");
    }
    if tools.project.is_some() {
        words.push_str(if view.project_loaded { " and this project" } else { "; this project's skills load once you trust it" });
    }
    words.push_str(". Hiding a skill hides it in every project.");
    let active: Vec<&str> = view.profiles.iter().filter(|profile| profile.active).map(|profile| profile.name.as_str()).collect();
    if !active.is_empty() {
        words.push_str(&format!(" Active profiles: {}.", active.join(", ")));
    }

    let of = tools.clone();
    let wins = SegmentedControl::new("wins", "Skill name clashes", ["Project wins", "Global wins"], usize::from(view.conflict_priority == "global")).idle(look(cx).text_secondary);
    let wins = wins.on_choose(move |at, _, cx| {
        let value = if at == 0 { "project" } else { "global" };
        change(&of, "Changing which skill wins", SkillChange::ConflictPriority { value: value.into() }, cx).detach();
    });
    let title = "When a project skill has a global skill's name";
    let mut rows = vec![Row::new("clash", title).description("The Agent CLI loads one of the two. This is its conflict_priority.").control(wins).into_any_element()];
    rows.extend(view.repos.iter().map(|source| repo(tools, view, source)));
    if view.skills.is_empty() {
        rows.push(note("No skills installed. Add some with npx skills add owner/repo.", false, window, cx).into_any_element());
    } else if shown.is_empty() {
        rows.push(note(format!("No skill matches “{query}”."), false, window, cx).into_any_element());
    } else {
        let items = shown.iter().enumerate().map(|(at, skill)| div().id(("skill", at)).role(Role::ListItem).child(item(tools, skill, cx)));
        let list = div().id("skills").role(Role::List).aria_label("Skills").flex().flex_col().children(items);
        rows.push(ScrollArea::plain("list", ScrollbarAxis::Vertical).max_h(px(448.)).child(list).into_any_element());
    }
    let field = div().w(px(224.)).child(Input::new(&search.read(cx).input.clone(), "Search skills").search());
    let rows = group(rows, cx);
    section("tools-skills", "Skills", cx).description(about(words, cx)).action(field).child(rows).into_any_element()
}

fn repo(tools: &Tools, view: &SkillsView, source: &str) -> AnyElement {
    let skills: Vec<&SkillRow> = view.skills.iter().filter(|skill| skill.source.as_deref() == Some(source)).collect();
    let on = skills.iter().any(|skill| !skill.disabled);
    let (of, repo) = (tools.clone(), source.to_string());
    let switch = Switch::new("on", on).name(format!("Skills from {source}")).on_change(move |_, _, cx| {
        let what = if on { "Hiding the repo's skills" } else { "Showing the repo's skills" };
        change(&of, what, SkillChange::ToggleRepo { source: repo.clone() }, cx).detach();
    });
    let words = format!("{} installed with npx skills from this repo.", counted(skills.len(), "skill"));
    Row::new(SharedString::from(format!("repo {source}")), source.to_string()).code().label(format!("Repo {source}")).description(words).control(switch).into_any_element()
}

fn item(tools: &Tools, skill: &SkillRow, cx: &App) -> AnyElement {
    let (label, tone) = skill_state(skill);
    let own = (!skill.model_invocable).then(|| state_badge("only", format!("Only by /skill:{}", skill.name), Tone::Neutral));
    let shadows = skill.shadows.as_ref().map(|path| div().child(format!("Wins over the skill of the same name in {path}.")).into_any_element());
    let held = (!skill.profiles.is_empty()).then(|| div().child(format!("In profiles: {}", skill.profiles.join(", "))).into_any_element());
    let (of, name, hidden) = (tools.clone(), skill.name.clone(), skill.disabled);
    let switch = Switch::new("on", !hidden).name(format!("Show {name}")).on_change(move |_, _, cx| {
        let what = if hidden { "Showing the skill" } else { "Hiding the skill" };
        change(&of, what, SkillChange::ToggleSkill { name: name.clone() }, cx).detach();
    });
    let words = if skill.description.is_empty() { "No description.".to_string() } else { skill.description.clone() };
    Row::new("row", skill.name.clone())
        .label(format!("Skill {}", skill.name))
        .badge(Some(state_badge("state", label, tone)))
        .badge(Some(state_badge("where", if skill.global { "Global" } else { "Project" }, Tone::Neutral)))
        .badge(own)
        .description(words)
        .status(Some(facts([Some(target("path", skill.path.clone(), cx).into_any_element()), shadows, held].into_iter().flatten())))
        .control(switch)
        .into_any_element()
}

fn profiles(tools: &Tools, view: &SkillsView, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut rows = vec![new_profile(tools, view, window, cx)];
    rows.extend(view.profiles.iter().map(|profile| {
        let name = profile.name.clone();
        let button = |id: &'static str, label: &'static str, act: fn(&Tools, &str, &mut Window, &mut App)| {
            let (tools, name) = (tools.clone(), name.clone());
            small(id, label, Variant::Ghost).on_click(move |_, window, cx| act(&tools, &name, window, cx)).into_any_element()
        };
        let (of, own, active) = (tools.clone(), name.clone(), profile.active);
        let switch = Switch::new("active", active).name(format!("Profile {name} active")).on_change(move |_, _, cx| {
            let what = if active { "Turning the profile off" } else { "Turning the profile on" };
            change(&of, what, SkillChange::ToggleProfile { name: own.clone() }, cx).detach();
        });
        let buttons = [button("choose", "Choose skills…", choose), button("rename", "Rename", rename), button("delete", "Delete", delete), switch.into_any_element()];
        let words = if profile.entries.is_empty() { "Empty: choose its skills.".to_string() } else { profile.entries.join(", ") };
        Row::new(SharedString::from(format!("profile {name}")), name.clone())
            .label(format!("Profile {name}"))
            .badge(active.then(|| state_badge("state", "Active", Tone::Info)))
            .description(words)
            .control(controls(buttons))
            .into_any_element()
    }));
    let words = "A profile is a set of skills and repos. A skill a profile holds loads only while one of its profiles is active; a skill no profile holds loads unless hidden.";
    let rows = group(rows, cx);
    section("tools-skill-profiles", "Skill profiles", cx).description(about(words, cx)).child(rows).into_any_element()
}

fn new_profile(tools: &Tools, view: &SkillsView, window: &mut Window, cx: &mut App) -> AnyElement {
    let draft = Draft::of("new profile", "", "frontend", window, cx);
    let problem = window.use_keyed_state("profile problem", cx, |_, _| "");
    let create: Submit = {
        let (tools, draft, problem) = (tools.clone(), draft.clone(), problem.clone());
        let taken: Vec<String> = view.profiles.iter().map(|profile| profile.name.clone()).collect();
        Rc::new(move |name, window, cx| {
            let name = name.trim().to_string();
            let wrong = if !plain_name(&name, 40) {
                NAME
            } else if taken.contains(&name) {
                TAKEN
            } else {
                ""
            };
            put(&problem, wrong, cx);
            if !wrong.is_empty() {
                return;
            }
            let made = change(&tools, "Creating the profile", SkillChange::CreateProfile { name: name.clone() }, cx);
            let (tools, draft) = (tools.clone(), draft.clone());
            window
                .spawn(cx, async move |cx| {
                    if made.await {
                        let _ = cx.update(|window, cx| {
                            Draft::sent(&draft, &name, window, cx);
                            choose(&tools, &name, window, cx);
                        });
                    }
                })
                .detach();
        })
    };
    let empty = typed(&draft, cx).is_empty();
    Draft::on_submit(&draft, (!empty).then(|| create.clone()), cx);
    let (input, of) = (draft.read(cx).input.clone(), draft.clone());
    let button = iconed("create", "plus", "Create", Variant::Secondary).disabled(empty).on_click(move |_, window, cx| create(Draft::text(&of, cx), window, cx));
    let form = div().flex().items_start().gap(px(8.)).child(div().w(px(176.)).child(Input::new(&input, "Profile name").error(Some(*problem.read(cx))))).child(button);
    Row::new("new profile row", "New profile").control(form).into_any_element()
}

fn delete(tools: &Tools, name: &str, window: &mut Window, cx: &mut App) {
    let ask =
        Confirm { title: format!("Delete {name}?").into(), description: Some("The profile and its list go; the skills stay installed.".into()), label: "Delete".into(), danger: true, more: None };
    let (tools, name) = (tools.clone(), name.to_string());
    ask.open(move |_, cx| change(&tools, "Deleting the profile", SkillChange::DeleteProfile { name: name.clone() }, cx), window, cx);
}

fn choose(tools: &Tools, name: &str, window: &mut Window, cx: &mut App) {
    let (tools, name) = (tools.clone(), name.to_string());
    let title: SharedString = format!("Skills in {name}").into();
    let (head, most) = (title.clone(), window.viewport_size().width * 0.96);
    Dialog::new(move |dialog, window, cx| {
        let content = tools.view(cx).map(|view| {
            // One just made is not in the files as they were read last.
            let made = ProfileRow { name: name.clone(), entries: Vec::new(), active: false };
            chosen(&tools, &view.skills, view.skills.profiles.iter().find(|profile| profile.name == name).unwrap_or(&made), window, cx)
        });
        let close = dialog.clone();
        let done = div().flex().justify_end().pt(px(4.)).child(Button::new("done").label("Done").on_click(move |_, window, cx| close.close(window, cx)));
        let header = Header::new(dialog).title(head.clone()).description("A repo entry covers every skill from it, including ones installed later.");
        div().child(header).child(body().flex().flex_col().gap(px(12.)).children(content.into_iter().flatten()).child(done))
    })
    .name(title)
    .w(px(576.))
    .max_w(most)
    .open(window, cx);
}

fn chosen(tools: &Tools, view: &SkillsView, profile: &ProfileRow, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let search = Draft::of("search", "", "", window, cx);
    let query = Draft::text(&search, cx);
    let toggle = |edit: SkillChange| {
        let tools = tools.clone();
        move |_: bool, _: &mut Window, cx: &mut App| change(&tools, "Changing the profile", edit.clone(), cx).detach()
    };
    let has = |entry: &str| profile.entries.iter().any(|known| known == entry);
    let mut parts = Vec::new();
    if !view.repos.is_empty() {
        let boxes = view.repos.iter().map(|source| {
            let edit = SkillChange::ToggleProfileRepo { profile: profile.name.clone(), source: source.clone() };
            Checkbox::new(SharedString::from(format!("repo {source}")), has(source)).label(source.clone()).on_change(toggle(edit))
        });
        let title = text(div(), 500, 14., 20.).mb(px(4.)).child("Repos");
        parts.push(div().id("repos").role(Role::Group).aria_label("Repos").flex().flex_col().gap(px(6.)).child(title).children(boxes).into_any_element());
    }
    parts.push(Input::new(&search.read(cx).input.clone(), "Search skills").search().labelled().into_any_element());
    let shown: Vec<_> = view.skills.iter().filter(|skill| matches_skill(skill, &query)).collect();
    let none = shown.is_empty().then(|| text(div(), 400, 12., 16.).text_color(look(cx).text_secondary).child("No skill matches."));
    let boxes = shown.into_iter().map(|skill| {
        let whole = skill.source.as_deref().is_some_and(has);
        let edit = SkillChange::ToggleProfileSkill { profile: profile.name.clone(), skill: skill.name.clone() };
        let check = Checkbox::new(SharedString::from(skill.path.clone()), has(&skill.name) || whole).label(skill.name.clone()).on_change(toggle(edit));
        match &skill.source {
            Some(source) => check.description(format!("{source}{}", if whole { " (through its repo)" } else { "" })),
            None => check,
        }
    });
    let list = div().id("skills").role(Role::Group).aria_label("Skills").flex().flex_col().gap(px(6.)).children(boxes).children(none);
    parts.push(ScrollArea::plain("list", ScrollbarAxis::Vertical).max_h(px(320.)).child(list).into_any_element());
    parts
}

fn rename(tools: &Tools, from: &str, window: &mut Window, cx: &mut App) {
    #[derive(Default)]
    struct State {
        problem: &'static str,
        working: bool,
    }
    let state = cx.new(|_| State::default());
    let (tools, from, asked) = (tools.clone(), from.to_string(), state.clone());
    let title: SharedString = format!("Rename {from}").into();
    let (head, most) = (title.clone(), window.viewport_size().width * 0.96);
    Dialog::new(move |dialog, window, cx| {
        let draft = Draft::of("name", &from, "", window, cx);
        let submit: Submit = {
            let (tools, from, state, dialog) = (tools.clone(), from.clone(), state.clone(), dialog.clone());
            Rc::new(move |name, window, cx| {
                let name = name.trim().to_string();
                let taken = name != from && tools.view(cx).is_some_and(|view| view.skills.profiles.iter().any(|profile| profile.name == name));
                let problem = if !plain_name(&name, 40) {
                    NAME
                } else if taken {
                    TAKEN
                } else {
                    ""
                };
                if !problem.is_empty() {
                    return put(&state, State { problem, working: false }, cx);
                }
                if name == from {
                    return dialog.close(window, cx);
                }
                put(&state, State { problem: state.read(cx).problem, working: true }, cx);
                let renamed = change(&tools, "Renaming the profile", SkillChange::RenameProfile { from: from.clone(), to: name }, cx);
                let (state, dialog) = (state.clone(), dialog.clone());
                window
                    .spawn(cx, async move |cx| {
                        let renamed = renamed.await;
                        let _ = cx.update(|window, cx| {
                            put(&state, State { problem: state.read(cx).problem, working: false }, cx);
                            if renamed {
                                dialog.close(window, cx);
                            }
                        });
                    })
                    .detach();
            })
        };
        let State { problem, working } = state.read(cx);
        let (problem, working) = (*problem, *working);
        Draft::on_submit(&draft, (!working).then(|| submit.clone()), cx);
        let (input, close) = (draft.read(cx).input.clone(), dialog.clone());
        starts_at(&input.focus_handle(cx), window, cx);
        let cancel = Button::new("cancel").variant(Variant::Ghost).label("Cancel").disabled(working).on_click(move |_, window, cx| close.close(window, cx));
        let send = Button::new("rename").label("Rename").loading(working).on_click(move |_, window, cx| submit(Draft::text(&draft, cx), window, cx));
        let form = body().flex().flex_col().gap(px(12.)).child(Input::new(&input, "Name").labelled().error(Some(problem))).child(div().flex().justify_end().gap(px(8.)).child(cancel).child(send));
        div().child(Header::new(dialog).title(head.clone()).description("Active profiles keep their state under the new name.")).child(form)
    })
    .name(title)
    .w(px(448.))
    .max_w(most)
    .on_ask(move |_, _, cx| !asked.read(cx).working)
    .open(window, cx);
}

/// The skills a thread's agent said it has.
async fn suggested(app: ade_host::shell::AppHandle, id: String) -> Result<Vec<String>, String> {
    let read = ade_host::shell::task::spawn_blocking(move || session_records(app.state(), app.state(), id));
    let transcript = read.await.map_err(|error| error.to_string())??;
    let commands = transcript.records.iter().rev().find_map(|record| match &record.event {
        Event::Commands { commands, .. } => Some(commands),
        _ => None,
    });
    Ok(commands.into_iter().flatten().filter_map(|command| command.name.strip_prefix("skill:").map(str::to_string)).collect())
}

fn suggestions(scope: Option<&SessionInfo>, view: &SkillsView, query: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let keys = visibility::keys(scope);
    let environment = visibility::hidden(&keys.environment, cx);
    let project = keys.project.as_ref().map(|key| visibility::hidden(key, cx)).unwrap_or_default();
    let commands = scope.map(|scope| {
        let id = scope.id.clone();
        let held = query::query(format!("suggested-skills/{id}"), move |app| suggested(app, id.clone()), cx);
        follow(&held, window, cx);
        held
    });
    // The storage tells of a change only those who ask.
    window.use_keyed_state("hidden skills", cx, |_, cx| crate::storage::observe(visibility::PREFIX, cx, |_, _, cx| cx.notify()));

    let host = scope.and_then(|scope| scope.remote_host.clone()).filter(|host| !host.is_empty());
    let mut names: BTreeSet<String> = environment.iter().chain(&project).cloned().collect();
    names.extend(commands.iter().filter_map(|held| held.data(cx)).flat_map(|names| names.iter().cloned()));
    if host.is_none() {
        names.extend(view.skills.iter().map(|skill| skill.name.clone()));
    }
    let query = query.trim().to_lowercase();
    names.retain(|name| name.to_lowercase().contains(&query));

    let mut words = format!("Choose which skills appear in the /, $ and : menus for {}", host.as_deref().unwrap_or("this device"));
    if keys.project.is_some()
        && let Some(scope) = scope
    {
        words.push_str(&format!(" and `{}`", scope.remote_cwd.as_ref().filter(|folder| !folder.is_empty()).unwrap_or(&scope.project)));
    }
    words.push_str(". Hiding a suggestion in either place leaves the skill available to the agent.");

    let (failed, reading) = commands.as_ref().map_or((false, false), |held| (held.error(cx).is_some(), held.read(cx).loading && held.data(cx).is_none()));
    let mut rows = Vec::new();
    rows.extend(failed.then(|| alert("Could not read the skills in this thread.").into_any_element()));
    if names.is_empty() && !reading {
        rows.push(note("No matching skill suggestions.", false, window, cx).into_any_element());
    }
    let toggle = |name: &str, key: &str, hidden: bool, place: &str| {
        let (own, key) = (name.to_string(), key.to_string());
        let does = if hidden { "Show" } else { "Hide" };
        small(SharedString::from(place.to_string()), format!("{does} in {place}"), Variant::Ghost)
            .name(format!("{does} in {place}: {name}"))
            .on_click(move |_, _, cx| visibility::set_hidden(&key, &own, !hidden, cx))
            .into_any_element()
    };
    for name in names {
        let (here, there) = (environment.contains(&name), project.contains(&name));
        let own = keys.project.as_ref().map(|key| toggle(&name, key, there, "this project"));
        let buttons = std::iter::once(toggle(&name, &keys.environment, here, "this environment")).chain(own);
        let words = if here || there { "Hidden from suggestions" } else { "Shown when available" };
        rows.push(Row::new(SharedString::from(format!("suggestion {name}")), name).description(words).control(controls(buttons)).into_any_element());
    }
    let rows = group(rows, cx);
    section("tools-skill-suggestions", "Skill suggestions", cx).description(about(words, cx)).child(rows).into_any_element()
}
