//! Settings → Projects: how the sidebar groups and orders projects, the import of others and the scripts of the chat's
//! project (`ProjectOrderSettings` of `settings-page.tsx`).

use std::collections::{BTreeMap, BTreeSet};

use ade_host::sidebar::views::sidebar_repositories;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, SharedString, Window, div, px};
use serde_json::Value;

use super::layout::{Group, Row, Section, block, hairline, native_select, press};
use super::sidebar::listed;
use super::{Place, others};
use crate::i18n::tr;
use crate::look::{look, text};
use crate::query;
use crate::ui::kit::select::Choice;
use crate::ui::sidebar::prefs::{self, Grouping, ProjectSort, ThreadSort, key};

const GROUPINGS: [(Grouping, &str, &str); 3] =
    [(Grouping::Repository, "repository", "Group by repository"), (Grouping::RepositoryPath, "repository_path", "Group by repository path"), (Grouping::Separate, "separate", "Keep separate")];
const PROJECT_SORTS: [(ProjectSort, &str, &str); 3] =
    [(ProjectSort::UpdatedAt, "updated_at", "Recently updated"), (ProjectSort::CreatedAt, "created_at", "Recently created"), (ProjectSort::Manual, "manual", "Manual")];
const THREAD_SORTS: [(ThreadSort, &str, &str); 2] = [(ThreadSort::UpdatedAt, "updated_at", "Recently updated"), (ThreadSort::CreatedAt, "created_at", "Recently created")];
const INHERIT: &str = "inherit";

pub(super) fn rows(title: SharedString, place: &Place, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let order = Group::new().id("project-order").child(order(window, cx));
    let import = Group::new().id("import-projects").child(block().child(others::import_projects(window, cx)));
    let mut body = vec![Section::new(title).hidden().child(order).child(import).into_any_element()];
    if let Some(project) = &place.chat_project {
        let scripts = others::project_scripts(project, window, cx);
        body.push(Section::new(tr("Project scripts", cx)).id("project-scripts").child(scripts).into_any_element());
    }
    body
}

fn choices<T: Copy>(all: &[(T, &'static str, &'static str)], cx: &App) -> Vec<Choice> {
    all.iter().map(|(_, value, label)| Choice::new(*value, tr(label, cx))).collect()
}

fn value_of<T: Copy + PartialEq>(all: &[(T, &'static str, &'static str)], now: T) -> &'static str {
    all.iter().find(|(each, ..)| *each == now).map_or("", |(_, value, _)| value)
}

fn named<T: Copy>(all: &[(T, &'static str, &'static str)], value: &str) -> Option<T> {
    all.iter().find(|(_, each, _)| *each == value).map(|(each, ..)| *each)
}

/// The repositories that can have a grouping of their own: those of the known projects, and those that have one.
fn repositories(hints: Option<&Value>, overrides: &BTreeMap<String, Grouping>) -> Vec<String> {
    // host/owner/name, with more parts for a repository in a group of groups.
    let part = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c));
    let valid = |key: &&str| key.len() <= 512 && key.split('/').count() >= 3 && key.split('/').all(part);
    let known = hints.and_then(Value::as_object).into_iter().flatten().filter_map(|(_, hint)| hint["key"].as_str()).filter(valid).map(str::to_owned);
    known.chain(overrides.keys().cloned()).collect::<BTreeSet<_>>().into_iter().collect()
}

/// The overrides after `repository` chose `value`; None when nothing knows the value.
fn overriding(overrides: &BTreeMap<String, Grouping>, repository: &str, value: &str) -> Option<BTreeMap<String, Grouping>> {
    let mut next = overrides.clone();
    match named(&GROUPINGS, value) {
        Some(grouping) => next.insert(repository.into(), grouping),
        None if value == INHERIT => next.remove(repository),
        None => return None,
    };
    Some(next)
}

fn order(window: &mut Window, cx: &mut App) -> AnyElement {
    let prefs = prefs::prefs(cx);
    // A key of its own: the sidebar keeps the same answer in another shape.
    let hints = query::query("settings-repositories", |app| async move { sidebar_repositories(app.state()).await }, cx);
    super::layout::follow(&hints, window, cx);
    let keys = repositories(hints.data(cx).map(|hints| &**hints), &prefs.grouping_overrides);

    let title = tr("Project grouping", cx);
    let select = native_select(
        "grouping",
        title.clone(),
        value_of(&GROUPINGS, prefs.grouping),
        choices(&GROUPINGS, cx),
        |value, _, cx| {
            if let Some(grouping) = named(&GROUPINGS, value) {
                prefs::set(key::GROUPING, grouping, cx);
            }
        },
    );
    let grouping = Row::new(title).beside().description(tr("Combine matching repositories across environments.", cx)).control(select).into_any_element();

    let title = tr("Project order", cx);
    let select = native_select(
        "project order",
        title.clone(),
        value_of(&PROJECT_SORTS, prefs.project_sort),
        choices(&PROJECT_SORTS, cx),
        |value, _, cx| {
            if let Some(sort) = named(&PROJECT_SORTS, value) {
                prefs::set(key::PROJECT_SORT, sort, cx);
            }
        },
    );
    let projects = Row::new(title).beside().description(tr("In Manual order, drag project folders in the sidebar.", cx)).control(select).into_any_element();

    let title = tr("Thread order", cx);
    let select = native_select(
        "thread order",
        title.clone(),
        value_of(&THREAD_SORTS, prefs.thread_sort),
        choices(&THREAD_SORTS, cx),
        |value, _, cx| {
            if let Some(sort) = named(&THREAD_SORTS, value) {
                prefs::set(key::THREAD_SORT, sort, cx);
            }
        },
    );
    let threads = Row::new(title).beside().control(select).into_any_element();

    if keys.is_empty() {
        return listed([grouping, projects, threads], cx).into_any_element();
    }
    let overrides = own(&keys, &prefs.grouping_overrides, window, cx);
    // The web draws a line only between rows that touch, and the overrides stand between these two.
    let line = hairline(cx);
    let faint = look(cx).border_subtle;
    let row = |row: AnyElement| div().border_b_1().border_color(faint).child(row);
    div().flex().flex_col().child(row(grouping)).child(overrides).child(row(projects)).child(div().border_t_1().border_color(line).child(threads)).into_any_element()
}

/// The repositories under a line that folds them, closed at first as a `<details>` is.
fn own(keys: &[String], overrides: &BTreeMap<String, Grouping>, window: &mut Window, cx: &mut App) -> AnyElement {
    let open = window.use_keyed_state("repository overrides", cx, |_, _| false);
    let shown = *open.read(cx);
    let label = tr("Repository overrides", cx);
    let foreground = look(cx).foreground;
    let summary = press("summary", label.clone(), px(0.), 0., window, cx).aria_expanded(shown).justify_start().on_click(move |_, _, cx| {
        open.update(cx, |open, cx| {
            *open = !*open;
            cx.notify();
        });
    });
    let summary = text(summary, 400, 14., 20.).w_full().gap(px(4.)).text_color(foreground).child(if shown { "▾" } else { "▸" }).child(label);
    let words = tr("Overrides the global grouping for this repository.", cx);
    let rows: Vec<_> = keys
        .iter()
        .filter(|_| shown)
        .map(|repository| {
            let now = overrides.get(repository).map_or(INHERIT, |grouping| value_of(&GROUPINGS, *grouping));
            let of = repository.clone();
            let id: SharedString = format!("grouping {repository}").into();
            let mut choices = choices(&GROUPINGS, cx);
            choices.insert(0, Choice::new(INHERIT, tr("Use global grouping", cx)));
            let select = native_select(
                id,
                repository.clone(),
                now,
                choices,
                move |value, _, cx| {
                    if let Some(next) = overriding(&prefs::prefs(cx).grouping_overrides, &of, value) {
                        prefs::set(key::GROUPING_OVERRIDES, next, cx);
                    }
                },
    );
            Row::new(repository.clone()).beside().description(words.clone()).control(select).into_any_element()
        })
        .collect();
    let (last, faint) = (rows.len().saturating_sub(1), look(cx).border_subtle);
    let row = |(at, row): (usize, AnyElement)| div().when(at < last, |line| line.border_b_1().border_color(faint)).child(row);
    div().flex().flex_col().child(summary).children(rows.into_iter().enumerate().map(row)).into_any_element()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn repositories_are_those_of_projects_and_those_with_an_override() {
        let hints =
            json!({ "a": { "key": "github.com/o/two", "relative": "" }, "b": { "key": "github.com/o/one", "relative": "x" }, "c": { "key": "two/parts" }, "d": null, "e": { "key": "a/b/c d" } });
        let overrides = BTreeMap::from([("gitlab.com/g/s/three".to_string(), Grouping::Separate), ("github.com/o/one".to_string(), Grouping::Separate)]);
        assert_eq!(repositories(Some(&hints), &overrides), ["github.com/o/one", "github.com/o/two", "gitlab.com/g/s/three"]);
        assert!(repositories(None, &BTreeMap::new()).is_empty());
    }

    #[test]
    fn an_override_is_set_replaced_and_given_back() {
        let one = overriding(&BTreeMap::new(), "h/o/r", "separate").unwrap();
        assert_eq!(one["h/o/r"], Grouping::Separate);
        let two = overriding(&one, "h/o/r", "repository_path").unwrap();
        assert_eq!(two["h/o/r"], Grouping::RepositoryPath);
        assert!(overriding(&two, "h/o/r", "inherit").unwrap().is_empty());
        assert!(overriding(&two, "h/o/r", "other").is_none());
    }
}
