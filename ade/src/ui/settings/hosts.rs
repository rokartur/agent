//! Settings of several computers at once: whose settings a scope names, the same key read on each of them as one row,
//! and a change made on each. Each computer checks the change itself (`ade_host::linked_hosts`, ADR 0010);
//! here is only what the page shows of their answers. The scopes are T3 Code's
//! (apps/web/src/components/settings/SettingsScopeContext.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc,
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt): every computer, one
//! computer, a project on every computer that has it, and one checkout of it.

use ade_host::linked_hosts::{Edit, HostSettings};
use ade_host::settings::SettingField;
use gpui_kit::SharedString;
use serde_json::{Value, json};

use super::inheritance::display_value;

/// A computer whose settings the page can edit; `id` is none for this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Host {
    pub id: Option<String>,
    pub name: String,
}

/// One settings file or project override: a computer, and its project when the scope is one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub host: Host,
    pub project: Option<String>,
}

/// What a computer answered, or why it did not; `None` while it is still asked.
#[derive(Clone, Debug)]
pub struct Read {
    pub target: Target,
    pub answer: Option<Result<HostSettings, String>>,
}

impl Read {
    pub fn settings(&self) -> Option<&HostSettings> {
        self.answer.as_ref()?.as_ref().ok()
    }
}

/// A project on every computer that has a checkout of it.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectGroup {
    pub key: String,
    pub name: String,
    pub checkouts: Vec<Target>,
}

pub const ALL_HOSTS: &str = "all";
pub const THIS_DEVICE: &str = "device";

pub fn host_scope(id: Option<&str>) -> String {
    id.map_or_else(|| THIS_DEVICE.into(), |id| format!("host:{id}"))
}

pub fn project_scope(key: &str) -> String {
    format!("project:{key}")
}

pub fn checkout_scope(target: &Target) -> String {
    format!("checkout:{}", json!([target.host.id, target.project]))
}

/// The projects of `reads`, each with its checkouts: the same repository on two computers is one project.
pub fn host_projects(reads: &[Read]) -> Vec<ProjectGroup> {
    let mut groups: Vec<ProjectGroup> = Vec::new();
    for read in reads {
        for project in read.settings().map_or(&[][..], |settings| &settings.projects) {
            // A folder without a remote is not the same project as one of that name elsewhere.
            let key = if project.key.is_empty() { json!([read.target.host.id, project.path]).to_string() } else { project.key.clone() };
            let checkout = Target { host: read.target.host.clone(), project: Some(project.path.clone()) };
            match groups.iter_mut().find(|group| group.key == key) {
                Some(group) => group.checkouts.push(checkout),
                None => groups.push(ProjectGroup { key, name: project.name.clone(), checkouts: vec![checkout] }),
            }
        }
    }
    groups.sort_by_cached_key(|group| (group.name.to_lowercase(), group.key.clone()));
    groups
}

/// The files `scope` edits. Empty for a scope that is gone: a computer forgotten, a project removed.
pub fn scope_targets(scope: &str, hosts: &[Host], projects: &[ProjectGroup]) -> Vec<Target> {
    let whole = |host: &Host| Target { host: host.clone(), project: None };
    if scope == ALL_HOSTS {
        return hosts.iter().map(whole).collect();
    }
    if let Some(host) = hosts.iter().find(|host| host_scope(host.id.as_deref()) == scope) {
        return vec![whole(host)];
    }
    if let Some(group) = projects.iter().find(|group| project_scope(&group.key) == scope) {
        return group.checkouts.clone();
    }
    projects.iter().flat_map(|group| &group.checkouts).find(|target| checkout_scope(target) == scope).cloned().into_iter().collect()
}

/// A computer's name, with its folder where the project has two checkouts there.
pub fn target_name(target: &Target, targets: &[&Target]) -> String {
    let twice = targets.iter().filter(|other| other.host.id == target.host.id).count() > 1;
    match &target.project {
        Some(project) if twice => format!("{} ({project})", target.host.name),
        _ => target.host.name.clone(),
    }
}

/// One key over the computers that have it.
#[derive(Clone, Debug)]
pub struct HostField {
    /// The key as the row shows it. Where the computers differ its value is null.
    pub field: SettingField,
    /// The computers hold different values: none of them is shown as the row's.
    pub mixed: bool,
    /// Each computer with the key, as it holds it.
    pub on: Vec<(Target, SettingField)>,
}

#[derive(Clone)]
pub struct HostPage {
    pub title: String,
    pub note: Option<String>,
    pub fields: Vec<HostField>,
}

/// A value that differs where the values do: a masked variable counts by its name.
fn comparable(field: &SettingField) -> Value {
    if field.path[0] == "env" { field.own.clone().into() } else { field.value.clone() }
}

fn merge_field(on: Vec<(Target, SettingField)>) -> HostField {
    let first = &on[0].1;
    let mixed = on.iter().any(|(_, field)| comparable(field) != comparable(first));
    let all_locked = on.iter().all(|(_, field)| field.locked);
    let offered: Vec<&SettingField> = on.iter().map(|(_, field)| field).filter(|field| all_locked || !field.locked).collect();
    let mut field = first.clone();
    if mixed {
        field.value = Value::Null;
    }
    if mixed || on.iter().any(|(_, other)| other.own != first.own) {
        field.own = String::new();
    }
    // What one computer does not take is not offered for all of them.
    field.choices = offered[0].choices.iter().filter(|choice| offered.iter().all(|other| other.choices.contains(choice))).cloned().collect();
    field.set_here = on.iter().any(|(_, field)| field.set_here);
    field.locked = all_locked;
    HostField { field, mixed, on }
}

/// The pages of the computers that answered, as one: each key once, in the first computer's order.
pub fn merge_pages(reads: &[Read]) -> Vec<HostPage> {
    type On = Vec<(Target, SettingField)>;
    let mut pages: Vec<(String, Option<String>, Vec<On>)> = Vec::new();
    for read in reads {
        for page in read.settings().map_or(&[][..], |settings| &settings.pages) {
            let at = pages.iter().position(|(title, ..)| *title == page.title).unwrap_or_else(|| {
                pages.push((page.title.clone(), page.note.clone(), Vec::new()));
                pages.len() - 1
            });
            for field in &page.fields {
                let entry = (read.target.clone(), field.clone());
                match pages[at].2.iter_mut().find(|on| on[0].1.path == field.path) {
                    Some(on) => on.push(entry),
                    None => pages[at].2.push(vec![entry]),
                }
            }
        }
    }
    pages.into_iter().map(|(title, note, fields)| HostPage { title, note, fields: fields.into_iter().map(merge_field).collect() }).collect()
}

/// `field` as the computers of `reads` hold it; on none of them when no page has it any more.
pub fn field_of(reads: &[Read], field: HostField) -> HostField {
    let found = merge_pages(reads).into_iter().flat_map(|page| page.fields).find(|other| other.field.path == field.field.path);
    found.unwrap_or(HostField { on: Vec::new(), ..field })
}

/// What one computer holds of a key, for a row that shows several: "Studio: On".
pub struct HostValue {
    pub name: String,
    pub value: String,
    pub overrides: bool,
}

pub fn host_values(field: &HostField) -> Vec<HostValue> {
    let targets: Vec<&Target> = field.on.iter().map(|(target, _)| target).collect();
    let value = |(target, own): &(Target, SettingField)| HostValue { name: target_name(target, &targets), value: display_value(own), overrides: target.project.is_some() && own.set_here };
    field.on.iter().map(value).collect()
}

/// What one computer of a scope is to do with a change.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Send(Target),
    /// It keeps its value, and why; empty where there is nothing to do.
    Skip(String),
}

/// Who `edit` goes to, once each. One that did not answer, has no such key or locks it keeps its value; nothing is
/// kept to try again later.
pub fn plan(reads: &[Read], field: Option<&HostField>, edit: &Edit, missing: SharedString, reading: SharedString) -> Vec<(String, Step)> {
    let targets: Vec<&Target> = reads.iter().map(|read| &read.target).collect();
    let step = |read: &Read| {
        match &read.answer {
            Some(Ok(_)) => {}
            Some(Err(error)) => return Step::Skip(error.clone()),
            None => return Step::Skip(reading.to_string()),
        }
        let own = field.map(|field| field.on.iter().find(|(target, _)| *target == read.target).map(|(_, own)| own));
        match own {
            Some(None) => Step::Skip(missing.to_string()),
            Some(Some(own)) if own.locked => Step::Skip(own.marker.clone()),
            // A reset has nothing to do where the scope sets nothing, and is not refused there for want of a right.
            Some(Some(own)) if !own.set_here && matches!(edit, Edit::Set { value: Value::Null, .. }) => Step::Skip(String::new()),
            _ => Step::Send(read.target.clone()),
        }
    };
    reads.iter().map(|read| (target_name(&read.target, &targets), step(read))).collect()
}

#[cfg(test)]
mod tests {
    use ade_host::linked_hosts::HostProject;
    use ade_host::settings::{FieldKind, SettingsGroup};

    use super::*;

    fn host(id: &str, name: &str) -> Host {
        Host { id: (!id.is_empty()).then(|| id.into()), name: name.into() }
    }

    fn here() -> Host {
        host("", "This device")
    }

    fn studio() -> Host {
        host("s", "Studio")
    }

    fn field(change: impl FnOnce(&mut SettingField)) -> SettingField {
        let mut field = super::super::sections::tests::field(&["keep_awake"], "Keep awake", true.into());
        (field.kind, field.marker) = (FieldKind::Switch, "true, from default".into());
        change(&mut field);
        field
    }

    fn answered(host: Host, project: Option<&str>, fields: Vec<SettingField>, projects: Vec<HostProject>) -> Read {
        let settings = HostSettings { pages: vec![SettingsGroup { title: "General".into(), note: None, fields }], projects, ..Default::default() };
        Read { target: Target { host, project: project.map(Into::into) }, answer: Some(Ok(settings)) }
    }

    fn read(host: Host, field: SettingField) -> Read {
        answered(host, None, vec![field], Vec::new())
    }

    fn away() -> Read {
        Read { target: Target { host: host("a", "Attic"), project: None }, answer: Some(Err("Attic did not answer.".into())) }
    }

    fn only(reads: &[Read]) -> HostField {
        merge_pages(reads).remove(0).fields.remove(0)
    }

    #[test]
    fn equal_values_are_one_and_different_ones_are_mixed() {
        let same = only(&[read(here(), field(|_| {})), read(studio(), field(|_| {})), away()]);
        assert_eq!((same.mixed, &same.field.value, same.on.len()), (false, &json!(true), 2));
        let mixed = only(&[read(here(), field(|_| {})), read(studio(), field(|field| (field.value, field.set_here) = (false.into(), true)))]);
        assert_eq!((mixed.mixed, &mixed.field.value, mixed.field.set_here, mixed.field.locked), (true, &Value::Null, true, false));
        assert_eq!(host_values(&mixed).iter().map(|entry| format!("{}: {}", entry.name, entry.value)).collect::<Vec<_>>(), ["This device: On", "Studio: Off"]);
    }

    #[test]
    fn a_choice_is_offered_only_when_every_computer_that_may_change_takes_it() {
        let mode = |choices: &[&str], locked| {
            field(|field| (field.kind, field.value, field.choices, field.locked) = (FieldKind::Choice, "ask".into(), choices.iter().map(|choice| choice.to_string()).collect(), locked))
        };
        assert_eq!(only(&[read(here(), mode(&["ask", "auto"], false)), read(studio(), mode(&["ask"], false))]).field.choices, ["ask"]);
        let one_locked = only(&[read(here(), mode(&["ask", "auto"], false)), read(studio(), mode(&[], true))]);
        assert_eq!((one_locked.field.choices.len(), one_locked.field.locked), (2, false));
        assert!(only(&[read(studio(), mode(&["ask"], true))]).field.locked);
    }

    #[test]
    fn a_projects_override_is_told_from_what_the_computer_says() {
        let reads = [answered(here(), Some("/work/app"), vec![field(|field| field.set_here = true)], Vec::new()), answered(studio(), Some("/srv/app"), vec![field(|_| {})], Vec::new())];
        assert_eq!(host_values(&only(&reads)).iter().map(|entry| entry.overrides).collect::<Vec<_>>(), [true, false]);
    }

    #[test]
    fn a_scope_names_the_files_it_edits() {
        let project = |path: &str, key: &str| HostProject { path: path.into(), name: "app".into(), key: key.into() };
        let reads = [answered(here(), None, Vec::new(), vec![project("/work/app", "k"), project("/tmp/app", "")]), answered(studio(), None, Vec::new(), vec![project("/srv/app", "k")])];
        let hosts = [here(), studio(), host("a", "Attic")];
        let groups = host_projects(&reads);
        // Checkouts of one repository are one project; a folder without a remote is its own.
        let mut counts: Vec<usize> = groups.iter().map(|group| group.checkouts.len()).collect();
        counts.sort();
        assert_eq!(counts, [1, 2]);
        let paths = |scope: &str| scope_targets(scope, &hosts, &groups).into_iter().map(|target| target.project).collect::<Vec<_>>();
        assert_eq!(paths(&project_scope("k")), [Some("/work/app".to_string()), Some("/srv/app".into())]);
        let checkout = Target { host: studio(), project: Some("/srv/app".into()) };
        assert_eq!(scope_targets(&checkout_scope(&checkout), &hosts, &groups), [checkout]);
        assert_eq!(scope_targets(ALL_HOSTS, &hosts, &[]).len(), 3);
        assert_eq!(scope_targets(&host_scope(Some("s")), &hosts, &[]), [Target { host: studio(), project: None }]);
        assert!(scope_targets(&host_scope(Some("gone")), &hosts, &[]).is_empty());
    }

    #[test]
    fn two_checkouts_on_one_computer_are_told_apart_by_their_folders() {
        let target = |path: &str| Target { host: here(), project: Some(path.into()) };
        let (work, tmp) = (target("/work/app"), target("/tmp/app"));
        assert_eq!(target_name(&work, &[&work, &tmp]), "This device (/work/app)");
        assert_eq!(target_name(&work, &[&work]), "This device");
    }

    #[test]
    fn a_change_goes_to_each_computer_that_can_take_it_and_a_reset_to_those_that_set_it() {
        let edit = |value: Value| Edit::Set { path: vec!["keep_awake".into()], value };
        let reads = [
            read(here(), field(|_| {})),
            read(studio(), field(|field| field.set_here = true)),
            away(),
            read(host("l", "Lab"), field(|field| (field.locked, field.marker) = (true, "Locked by Orchard".into()))),
            answered(host("o", "Old"), None, Vec::new(), Vec::new()),
        ];
        let key = only(&reads);
        let steps = |value| plan(&reads, Some(&key), &edit(value), "missing".into(), "reading".into()).into_iter().map(|(_, step)| step).collect::<Vec<_>>();
        let send = |at: usize| Step::Send(reads[at].target.clone());
        let skip = |reason: &str| Step::Skip(reason.into());
        assert_eq!(steps(false.into()), [send(0), send(1), skip("Attic did not answer."), skip("Locked by Orchard"), skip("missing")]);
        assert_eq!(steps(Value::Null)[..2], [skip(""), send(1)]);
    }
}
