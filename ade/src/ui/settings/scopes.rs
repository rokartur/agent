//! The scopes over the linked computers: the menu of them, what the page reads and changes on each, which ones it leaves
//! out and why, and what became of the last change. While no computer is linked the page has this device and the chat's
//! project alone. Adapted from T3 Code, apps/web/src/components/settings/SettingsScopeSentence.tsx and
//! SettingsScopeNotice.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::collections::HashMap;

use ade_host::linked_hosts::{Change, Edit, HostSettings, linked_hosts_change_settings, linked_hosts_settings, linked_hosts_view};
use ade_host::shell::task;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, FontWeight, Role, SharedString, Subscription, Task, Window, div, px};
use serde_json::Value;

use super::hosts::{
    ALL_HOSTS, Host, HostField, HostPage, ProjectGroup, Read, Step, THIS_DEVICE, Target, checkout_scope, field_of, host_projects, host_scope, merge_pages, plan, project_scope, scope_targets,
    target_name,
};
use super::layout::{Frame, link, native_select, waiting};
use super::{SettingsPage, folder_name};
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::kit::select::Choice;

/// What became of a change on one computer; an empty reason is that it was made.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Outcome {
    pub name: String,
    pub reason: String,
}

/// The host and the project whose settings were asked for.
type Question = (Option<String>, Option<String>);

/// What the page keeps of the scopes.
#[derive(Default)]
pub(super) struct Picked {
    /// The scope picked in the menu; None leaves it to the page: this device or the chat's project.
    scope: Option<String>,
    report: Option<(String, Vec<Outcome>)>,
    asked: HashMap<Question, (Held<HostSettings>, Subscription)>,
}

/// The scopes as they stand.
#[derive(Clone)]
pub(super) struct Scopes {
    /// The menu's value.
    pub value: String,
    pub hosts: Vec<Host>,
    pub projects: Vec<ProjectGroup>,
    /// The other computers' settings the page edits, None while it edits this device's own.
    pub reads: Option<Vec<Read>>,
    pub pages: Vec<HostPage>,
    pub outcomes: Vec<Outcome>,
}

const PREFIX: &str = "host-settings/";

fn key(id: &Option<String>, project: &Option<String>) -> String {
    format!("{PREFIX}{}", serde_json::to_string(&(id, project)).unwrap_or_default())
}

/// What this device's own settings changed: its answer beside the linked computers'. None of them is asked.
pub(super) fn refresh_own(cx: &mut App) {
    query::invalidate("settings", cx);
    query::invalidate(&format!("{PREFIX}[null"), cx);
}

/// The linked computers, under the key every view of them uses.
pub(super) fn links(cx: &mut App) -> Held<ade_host::linked_hosts::LinkedHostsView> {
    query::refresh_on(ade_host::linked_hosts::CHANGED, "linked-hosts", cx);
    query::query("linked-hosts", |app| async move { linked_hosts_view(app.state()).await }, cx)
}

impl SettingsPage {
    fn host_read(&mut self, target: &Target, cx: &mut Context<Self>) -> Read {
        let at = (target.host.id.clone(), target.project.clone());
        let (held, _) = self.picked.asked.entry(at.clone()).or_insert_with(|| {
            let name = key(&at.0, &at.1);
            let held = query::query(
                name,
                move |app| {
                    let (id, project) = at.clone();
                    async move { linked_hosts_settings(app.state(), id, project).await }
                },
                cx,
            );
            let watch = query::watch(&held, cx);
            (held, watch)
        });
        // An answer from before the computer went away is not what it holds now.
        let answer = held.error(cx).map(|error| Err(error.to_string())).or_else(|| held.data(cx).map(|settings| Ok((**settings).clone())));
        Read { target: target.clone(), answer }
    }

    /// None while linked environments are off or nothing is linked. No computer is asked before a section shows a scope.
    pub(super) fn scopes(&mut self, project: Option<&str>, cx: &mut Context<Self>) -> Option<Scopes> {
        let view = self.links.data(cx).filter(|view| view.enabled && !view.links.is_empty())?.clone();
        let own = Host { id: None, name: tr("This device", cx).to_string() };
        let hosts: Vec<Host> = std::iter::once(own).chain(view.links.iter().map(|link| Host { id: Some(link.id.clone()), name: link.label.clone() })).collect();
        let devices: Vec<Read> = hosts.iter().map(|host| self.host_read(&Target { host: host.clone(), project: None }, cx)).collect();
        let projects = host_projects(&devices);
        let targets = self.picked.scope.as_ref().map_or_else(Vec::new, |scope| scope_targets(scope, &hosts, &projects));
        let of_projects = targets.iter().any(|target| target.project.is_some());
        let here = projects.iter().flat_map(|group| &group.checkouts).find(|target| target.host.id.is_none() && target.project.as_deref() == project);
        let value = match (&self.picked.scope, self.project_scope && project.is_some()) {
            (Some(scope), _) if !targets.is_empty() => scope.clone(),
            (_, true) => here.map_or("project".into(), checkout_scope),
            _ => THIS_DEVICE.into(),
        };
        let reads = (!targets.is_empty()).then(|| {
            if of_projects {
                targets.iter().map(|target| self.host_read(target, cx)).collect()
            } else {
                devices.into_iter().filter(|read| targets.iter().any(|target| target.host.id == read.target.host.id)).collect::<Vec<_>>()
            }
        });
        let outcomes = self.picked.report.as_ref().filter(|(scope, _)| *scope == value).map(|(_, outcomes)| outcomes.clone()).unwrap_or_default();
        Some(Scopes { value, hosts, projects, pages: reads.as_deref().map(merge_pages).unwrap_or_default(), reads, outcomes })
    }

    /// Asks this device and the computers that did not answer once more.
    fn ask_again(&mut self, cx: &mut Context<Self>) {
        let stale: Vec<_> = self.picked.asked.iter().filter(|((id, _), (held, _))| id.is_none() || held.error(cx).is_some()).map(|(_, (held, _))| held.clone()).collect();
        for held in stale {
            held.update(cx, |query, cx| query.refetch(cx));
        }
    }

    pub(super) fn select_scope(&mut self, value: &str, scopes: &Scopes, project: Option<&str>, cx: &mut Context<Self>) {
        self.ask_again(cx);
        let picked = scope_targets(value, &scopes.hosts, &scopes.projects);
        // This device and the chat's project have the whole page, not only what another computer may change.
        let own = match &picked[..] {
            [only] => only.host.id.is_none() && (only.project.is_none() || only.project.as_deref() == project),
            _ => false,
        };
        self.picked.report = None;
        self.picked.scope = (!picked.is_empty() && !own).then(|| value.to_string());
        if self.picked.scope.is_none() {
            self.project_scope = value == "project" || (own && picked[0].project.is_some());
        }
        cx.notify();
    }

    /// Makes `edit` on every computer of the scope that can take it; whether any did.
    pub(super) fn change_hosts(&mut self, scopes: &Scopes, field: Option<&HostField>, edit: Edit, cx: &mut Context<Self>) -> Task<bool> {
        let Some(reads) = scopes.reads.clone() else { return Task::ready(false) };
        let (missing, reading) = (tr("It does not have this setting.", cx), tr("It has not answered yet.", cx));
        let (scope, field) = (scopes.value.clone(), field.cloned());
        // A reset passes over a computer that sets nothing, so it goes by what each holds now.
        let reset = matches!(edit, Edit::Set { value: Value::Null, .. }) && field.is_some();
        let made = host::call(
            move |app| async move {
                let (mut reads, mut field) = (reads, field);
                if reset {
                    let asked = reads.into_iter().map(|read| {
                        let (app, target) = (app.clone(), read.target.clone());
                        let answer = task::spawn(async move { linked_hosts_settings(app.state(), target.host.id, target.project).await });
                        (read.target, answer)
                    });
                    reads = Vec::new();
                    for (target, answer) in asked.collect::<Vec<_>>() {
                        reads.push(Read { target, answer: Some(answer.await.unwrap_or_else(|error| Err(error.to_string()))) });
                    }
                    field = field.map(|field| field_of(&reads, field));
                }
                let sent = plan(&reads, field.as_ref(), &edit, missing, reading).into_iter().map(|(name, step)| {
                    let (app, edit) = (app.clone(), edit.clone());
                    let answer = task::spawn(async move {
                        match step {
                            Step::Skip(reason) => reason,
                            Step::Send(target) => linked_hosts_change_settings(app.state(), target.host.id, Change { project: target.project, edit }).await.err().unwrap_or_default(),
                        }
                    });
                    (name, answer)
                });
                let mut outcomes = Vec::new();
                for (name, answer) in sent.collect::<Vec<_>>() {
                    outcomes.push(Outcome { name, reason: answer.await.unwrap_or_else(|error| error.to_string()) });
                }
                outcomes
            },
            cx,
        );
        cx.spawn(async move |page, cx| {
            let outcomes = made.await;
            let written = outcomes.iter().any(|outcome| outcome.reason.is_empty());
            let _ = page.update(cx, |page, cx| {
                page.picked.report = Some((scope, outcomes));
                query::invalidate(PREFIX, cx);
                cx.notify();
            });
            written
        })
    }

    /// The menu of the scopes: the computers, the projects on them, and the checkouts of a project that has several.
    pub(super) fn scope_menu(&self, scopes: &Scopes, project: Option<&str>, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let heading = |words: &'static str, cx: &App| Choice::new(format!("heading {words}"), tr(words, cx)).disabled(true);
        let one = |target: &Target, group: &ProjectGroup, cx: &App| {
            let among: Vec<&Target> = group.checkouts.iter().collect();
            tr_with("{project} on {computer}", &[("project", &group.name), ("computer", &target_name(target, &among))], cx)
        };
        let mut choices = vec![heading("Computers", cx), Choice::new(ALL_HOSTS, tr("All computers", cx))];
        choices.extend(scopes.hosts.iter().map(|host| Choice::new(host_scope(host.id.as_deref()), host.name.clone())));
        let (several, single): (Vec<_>, Vec<_>) = scopes.projects.iter().partition(|group| group.checkouts.len() > 1);
        if !scopes.projects.is_empty() || scopes.value == "project" {
            choices.push(heading("Projects", cx));
            choices.extend((scopes.value == "project").then(|| Choice::new("project", folder_name(project.unwrap_or_default()))));
            let count = |group: &&ProjectGroup| Choice::new(project_scope(&group.key), tr_with("{project}, {count} checkouts", &[("project", &group.name), ("count", &group.checkouts.len())], cx));
            choices.extend(several.iter().map(count));
            choices.extend(single.iter().map(|group| Choice::new(checkout_scope(&group.checkouts[0]), one(&group.checkouts[0], group, cx))));
        }
        if !several.is_empty() {
            choices.push(heading("Checkouts", cx));
            choices.extend(several.iter().flat_map(|group| group.checkouts.iter().map(|target| Choice::new(checkout_scope(target), one(target, group, cx)))));
        }
        let (page, held, of) = (cx.weak_entity(), scopes.clone(), project.map(String::from));
        let change = move |value: &SharedString, _: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| page.select_scope(value, &held, of.as_deref(), cx));
        };
        native_select("scope", tr("Scope", cx), scopes.value.clone(), choices, change).max_w_full().into_any_element()
    }

    /// The computers this scope could not read, which keep their values, and what became of the last change on each.
    pub(super) fn host_notes(&self, scopes: &Scopes, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let reads = scopes.reads.as_deref().unwrap_or_default();
        let targets: Vec<&Target> = reads.iter().map(|read| &read.target).collect();
        let mut notes = Vec::new();
        if reads.iter().any(|read| read.answer.is_none()) {
            notes.push(waiting(tr("Reading settings…", cx), window, cx));
        }
        let away: Vec<Div> = reads
            .iter()
            .filter_map(|read| {
                let error = read.answer.as_ref()?.as_ref().err()?;
                let words = format!("{} {error}", tr("keeps its settings.", cx));
                Some(div().child(div().font_weight(FontWeight::BOLD).child(target_name(&read.target, &targets))).child(words))
            })
            .collect();
        if !away.is_empty() {
            let again = link("again", tr("Try again", cx), window, cx).on_click(cx.listener(|page, _, _, cx| page.ask_again(cx)));
            notes.push(host_note(cx).id("computers left out").role(Role::List).aria_label(tr("Computers left out", cx)).children(away).child(div().flex().child(again)).into_any_element());
        }
        if !scopes.outcomes.is_empty() {
            let (made, kept): (Vec<_>, Vec<_>) = scopes.outcomes.iter().partition(|outcome| outcome.reason.is_empty());
            let names = made.iter().map(|outcome| outcome.name.as_str()).collect::<Vec<_>>().join(", ");
            let saved = (!made.is_empty()).then(|| div().child(tr_with("Saved on {computers}.", &[("computers", &names)], cx)));
            let role = if kept.is_empty() { Role::Status } else { Role::Alert };
            let kept = kept.iter().map(|outcome| div().child(tr_with("Not changed on {computer}: {reason}", &[("computer", &outcome.name), ("reason", &outcome.reason)], cx)));
            notes.push(host_note(cx).id("outcomes").role(role).children(saved).children(kept.collect::<Vec<_>>()).into_any_element());
        }
        notes
    }

    /// A page this scope has nothing to edit on, and the way to where it has.
    pub(super) fn host_scope_notice(&self, words: &str, scopes: &Scopes, project: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (held, of) = (scopes.clone(), project.map(String::from));
        let button = link("show this device", tr("Show this device", cx), window, cx).on_click(cx.listener(move |page, _, _, cx| page.select_scope(THIS_DEVICE, &held, of.as_deref(), cx)));
        host_note(cx).child(tr(words, cx)).child(div().flex().child(button)).into_any_element()
    }
}

fn host_note(cx: &App) -> Div {
    text(div(), 400, 12., 16.).flex().flex_col().gap(px(4.)).border_1().border_color(look(cx).border).rounded(radius::LG).px(px(12.)).py(px(8.))
}

/// Where a change at this scope goes, in the words the host has for this device.
pub(super) fn host_notice(scopes: &Scopes, cx: &App) -> Option<SharedString> {
    Some(match &scopes.reads.as_deref()? {
        [] => return None,
        [only] => match &only.target.project {
            None => tr_with("Saved in settings.json on {computer}. A project's own settings win over these.", &[("computer", &only.target.host.name)], cx),
            Some(project) => tr_with("Saved for {project} on {computer} only. These win over its settings.json.", &[("project", &folder_name(project)), ("computer", &only.target.host.name)], cx),
        },
        [first, ..] if first.target.project.is_none() => tr("Saved in settings.json on each computer. A project's own settings win over these.", cx),
        _ => tr("Saved for this project only, on each computer that has it. These win over that computer's settings.json.", cx),
    })
}

/// "Applying settings for …" and where a change is saved.
pub(super) fn sentence(choice: impl IntoElement, notice: Option<SharedString>, window: &Window, cx: &mut App) -> AnyElement {
    let frame = Frame::of(window, cx);
    text(div(), 400, 14., 20.)
        .flex()
        .flex_col()
        .gap(px(6.))
        .px(px(frame.inset))
        .text_color(look(cx).text_muted)
        .child(div().flex().min_w_0().flex_wrap().items_center().gap_x(px(6.)).gap_y(px(4.)).child(tr("Applying settings for", cx)).child(choice))
        .children(notice.filter(|notice| !notice.is_empty()).map(|notice| text(div(), 400, 12., 16.).child(notice)))
        .into_any_element()
}
