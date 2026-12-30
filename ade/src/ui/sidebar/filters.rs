//! What narrows the list and what acts on the picked rows, over the list: the spaces, the status, agent and project
//! chips, the selection's bar, and the notices, errors and words of an empty list (`sidebar-filters.tsx`,
//! `sidebar.tsx`).

use std::collections::BTreeMap;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, ElementId, Role, SharedString, Stateful, Toggled, Window, base, div, px};

use super::Sidebar;
use super::facts::has_filter;
use super::marks::tones;
use super::prefs::{self, active_space, key};
use crate::i18n::{tr, tr_with};
use crate::look::{fade, look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::{focus_ring, focus_visible, tooltip};
use crate::ui::projects;

const STATUSES: [&str; 6] = ["Needs you", "Working", "Waiting", "Done", "Failed", "Idle"];

/// A button of the selection's bar: a glyph of 16 px, a little over the middle as the web's line of text has it.
fn icon_button(id: &'static str, label: &'static str, glyph: &str, window: &mut Window, cx: &mut App) -> base::Button {
    let focus = window.use_keyed_state(id, cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., 1., cx));
    let look = look(cx);
    let (over, foreground) = (look.surface_muted, look.foreground);
    let button = base::Button::new(id)
        .track_focus(&focus)
        .accessibility_label(tr(label, cx))
        .relative()
        .flex()
        .flex_none()
        .items_start()
        .h(px(32.5))
        .px(px(6.))
        .pt(px(6.))
        .rounded(radius::MD)
        .text_color(look.text_secondary)
        .hover(move |button| button.bg(over).text_color(foreground))
        .child(icon(glyph, 16.))
        .children(ring);
    tooltip::tip(button, tr(label, cx))
}

/// `.sb-text-button`.
pub fn text_button(id: impl Into<ElementId>, label: SharedString, window: &mut Window, cx: &mut App) -> base::Button {
    let id = id.into();
    let focus = window.use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let ring = focus_visible(&focus, window).then(|| focus_ring(radius::SM, 0., -2., cx));
    let over = tones(cx).hover;
    text(base::Button::new(id), 500, 12., 16.)
        .track_focus(&focus)
        .accessibility_label(label.clone())
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h(px(24.))
        .px(px(6.))
        .rounded(radius::SM)
        .text_color(look(cx).foreground)
        .hover(move |button| button.bg(over))
        .child(label)
        .children(ring)
}

/// `.sb-chips`: a line of small round buttons.
fn row() -> Div {
    div().flex().flex_none().flex_wrap().gap(px(4.)).px(px(8.)).pb(px(4.))
}

impl Sidebar {
    /// The spaces, the chips and the selection's bar, each while there is a reason for it.
    pub fn narrowing(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let spaces = (!self.is_empty(cx) && !self.facts.prefs.spaces.is_empty()).then(|| self.space_bar(window, cx).into_any_element());
        let chips = (self.chips || has_filter(&self.view)).then(|| self.chips_row(window, cx).into_any_element());
        let selection = (!self.picked.is_empty()).then(|| self.selection_bar(window, cx).into_any_element());
        [spaces, chips, selection].into_iter().flatten().collect()
    }

    /// One click between saved sets of projects.
    fn space_bar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let prefs = self.facts.prefs.clone();
        let active = active_space(&prefs.spaces, &prefs.project_scope).map(|space| space.name.clone());
        let mut chips = vec![self.space_chip("space:".into(), tr("All", cx), prefs.project_scope.is_empty(), Vec::new(), window, cx)];
        for space in &prefs.spaces {
            chips.push(self.space_chip(format!("space:{}", space.name), space.name.clone().into(), active.as_ref() == Some(&space.name), space.projects.clone(), window, cx));
        }
        row().id("spaces").role(Role::Group).aria_label(tr("Spaces", cx)).children(chips)
    }

    fn space_chip(&self, id: String, name: SharedString, on: bool, projects: Vec<String>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let id = SharedString::from(id);
        let focus = window.use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(px(12.), 0., 1., cx));
        let look = look(cx);
        let titled = !projects.is_empty();
        let chip = text(base::Button::new(ElementId::Name(id)), 400, 12., 16.)
            .track_focus(&focus)
            .accessibility_label(name.clone())
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(24.))
            .max_w(px(160.))
            .px(px(8.))
            .rounded_full()
            .bg(look.surface_muted)
            .text_color(if on { look.chip_ink } else { look.foreground })
            .when(on, |chip| chip.shadow(super::row::edge(look.border_strong)))
            .on_click(move |_, _, cx| prefs::set(key::PROJECT_SCOPE, projects.clone(), cx))
            .child(div().min_w_0().truncate().child(name.clone()))
            .children(ring);
        if titled { tooltip::tip(chip, name).into_any_element() } else { chip.into_any_element() }
    }

    fn chips_row(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let rows = || self.facts.groups.iter().flat_map(|group| &group.rows);
        let statuses = STATUSES.map(|status| (status.to_string(), tr(status, cx))).to_vec();
        let agents: BTreeMap<String, SharedString> = rows().map(|row| (row.agent.clone(), row.agent.clone().into())).collect();
        let projects: BTreeMap<String, SharedString> = rows().map(|row| (row.project.clone(), row.project_label.clone().into())).collect();
        let filter = self.view.filter();
        let chips = [
            self.chip("Status", filter.status, statuses, |view, value| view.status = value, cx),
            self.chip("Agent", filter.agent, agents.into_iter().collect(), |view, value| view.agent = value, cx),
            self.chip("Project", filter.project, projects.into_iter().collect(), |view, value| view.project = value, cx),
        ];
        let clear = has_filter(&self.view).then(|| {
            text_button("clear-filters", tr("Clear filters", cx), window, cx)
                .on_click(cx.listener(|sidebar, _, window, cx| sidebar.show(|view| (view.status, view.agent, view.project) = (None, None, None), window, cx)))
        });
        row().children(chips).children(clear)
    }

    fn chip(
        &self,
        name: &'static str,
        value: Option<String>,
        choices: Vec<(String, SharedString)>,
        put: fn(&mut ade_core::sidebar::View, Option<String>),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = look(cx);
        let on = value.is_some();
        let this = cx.weak_entity();
        let options = std::iter::once(Choice::new("", tr(name, cx))).chain(choices.into_iter().map(|(value, label)| Choice::new(value, label)));
        let chosen = value.unwrap_or_default();
        let chip = Select::new(name, tr(name, cx), chosen).options(options).padded(8.).on_change(move |value, window, cx| {
            let value = Some(value.to_string()).filter(|value| !value.is_empty());
            let _ = this.update(cx, |sidebar, cx| sidebar.show(|view| put(view, value), window, cx));
        });
        text(chip, 400, 12., 16.)
            .h(px(24.))
            .min_h(px(24.))
            .rounded(px(12.))
            .bg(look.surface_muted)
            .text_color(if on { look.chip_ink } else { look.foreground })
            .when(on, |chip| chip.shadow(super::row::edge(look.border_strong)))
    }

    /// What can be done with every picked row at once.
    fn selection_bar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        use ade_core::store::Section;
        let rows: Vec<_> = self.picked.iter().filter_map(|id| self.facts.thread(id)).collect();
        let every = |is: &dyn Fn(&super::model::Thread) -> bool| !rows.is_empty() && rows.iter().all(|row| is(row));
        let archived = every(&|thread| thread.row.archived);
        let pinned = every(&|thread| thread.row.section == Section::Pinned);
        let settled = every(&|thread| thread.row.section == Section::Settled);
        let count = tr_with("{n} selected", &[("n", &self.picked.len().to_string())], cx);
        let ids = |sidebar: &Sidebar| sidebar.picked.clone();
        let bar = text(div(), 400, 12., 16.)
            .id("selection")
            .role(Role::Toolbar)
            .aria_label(tr("Selected sessions", cx))
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            .mx(px(8.))
            .mb(px(4.))
            .px(px(8.))
            .py(px(4.))
            .rounded(radius::MD)
            .bg(look(cx).surface_muted)
            .child(div().flex_grow_1().flex_shrink_0().whitespace_nowrap().child(count));
        let tools = (!archived).then(|| {
            let pin = icon_button("pin-selected", if pinned { "Unpin selected" } else { "Pin selected" }, "pin", window, cx)
                .on_click(cx.listener(move |sidebar, _, window, cx| if pinned { sidebar.unpin(ids(sidebar), window, cx) } else { sidebar.pin(ids(sidebar), window, cx) }));
            let snooze = icon_button("snooze-selected", "Snooze selected", "clock", window, cx).on_click(cx.listener(move |sidebar, _, window, cx| sidebar.ask_snooze(ids(sidebar), window, cx)));
            let settle = icon_button("settle-selected", if settled { "Un-settle selected" } else { "Settle selected" }, "check", window, cx)
                .on_click(cx.listener(move |sidebar, _, window, cx| if settled { sidebar.unsettle(ids(sidebar), window, cx) } else { sidebar.settle(ids(sidebar), window, cx) }));
            [pin, snooze, settle]
        });
        let archive = text_button("archive-selected", tr(if archived { "Unarchive" } else { "Archive" }, cx), window, cx)
            .on_click(cx.listener(move |sidebar, _, window, cx| if archived { sidebar.set_archived(ids(sidebar), false, window, cx) } else { sidebar.archive(ids(sidebar), window, cx) }));
        let read = icon_button("read-selected", "Mark read", "eye", window, cx).on_click(cx.listener(move |sidebar, _, window, cx| sidebar.mark(ids(sidebar), false, window, cx)));
        let clear = icon_button("clear-selection", "Clear selection", "close", window, cx).on_click(cx.listener(|sidebar, _, window, cx| {
            sidebar.picked.clear();
            sidebar.changed(window, cx);
        }));
        bar.children(tools.into_iter().flatten()).child(archive).child(read).child(clear)
    }

    /// Notices of threads, what went wrong, and what an empty list says. They stand over the list, or scroll with it
    /// under the bots.
    pub fn notes(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut notes = Vec::new();
        if let Some(listing) = self.listing.as_ref().filter(|listing| !listing.notices.is_empty()) {
            let lines = listing.notices.iter().map(|notice| {
                let (id, focus) = (notice.id.clone(), window.use_keyed_state(SharedString::from(format!("notice:{}", notice.id)), cx, |_, cx| cx.focus_handle()).read(cx).clone());
                let ring = focus_visible(&focus, window).then(|| focus_ring(radius::SM, 0., 1., cx));
                base::Button::new(ElementId::Name(notice.id.clone().into()))
                    .data("class", "sb-notice")
                    .track_focus(&focus)
                    .accessibility_label(notice.text.clone())
                    .relative()
                    .w_full()
                    .on_click(cx.listener(move |sidebar, _, window, cx| sidebar.open(&id, window, cx)))
                    .child(div().w_full().truncate().child(notice.text.clone()))
                    .children(ring)
            });
            let lines: Vec<_> = lines.collect();
            let notices = text(div(), 400, 12., 16.).id("notices").role(Role::Status).flex().flex_none().flex_col().gap(px(2.)).mx(px(8.)).mb(px(4.)).px(px(8.)).py(px(4.));
            notes.push(notices.rounded(radius::MD).bg(fade(look(cx).warning, 0.12)).children(lines).into_any_element());
        }
        if !self.message.is_empty() {
            let dismiss = text_button("dismiss", tr("Dismiss", cx), window, cx).on_click(cx.listener(|sidebar, _, _, cx| {
                sidebar.message = SharedString::default();
                cx.notify();
            }));
            notes.push(message("message", self.message.clone(), cx).child(dismiss).into_any_element());
        }
        if let Some(error) = self.listed.listing.held.error(cx).cloned() {
            let retry = text_button("retry", tr("Retry", cx), window, cx).on_click(cx.listener(|sidebar, _, _, cx| sidebar.listed.listing.held.update(cx, |query, cx| query.refetch(cx))));
            notes.push(message("failed", error, cx).child(retry).into_any_element());
        }
        // The rows of the last view stay until those of the next are here, and so does the word that there are none.
        if self.listing.is_some() && !self.facts.any_rows {
            notes.push(self.nothing(window, cx).into_any_element());
        }
        notes
    }

    fn nothing(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let filters = self.filtering(cx);
        let (empty, scope, hides) = (self.is_empty(cx), self.scoped_labels(), !self.facts.prefs.hidden_environments.is_empty());
        let says = if self.unread_only(cx) {
            tr("Nothing unread", cx)
        } else if filters {
            tr("No matching sessions", cx)
        } else if empty {
            tr("No projects yet", cx)
        } else if hides {
            tr("No threads in the selected environments", cx)
        } else if !scope.is_empty() {
            tr_with("No threads in {projects} yet", &[("projects", &scope.join(", "))], cx)
        } else {
            tr("No threads yet", cx)
        };
        let button = |id: &'static str, label: &'static str, glyph: Option<&'static str>, window: &mut Window, cx: &mut Context<Self>| {
            let focus = window.use_keyed_state(id, cx, |_, cx| cx.focus_handle()).read(cx).clone();
            let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 1., 1., cx));
            let look = look(cx);
            let over = look.surface_muted;
            text(base::Button::new(id), 500, 11., 16.)
                .track_focus(&focus)
                .accessibility_label(tr(label, cx))
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .h(px(26.))
                .px(px(10.))
                .rounded(radius::MD)
                .border_1()
                .border_color(look.border)
                .text_color(look.text_muted)
                .hover(move |button| button.bg(over))
                .children(glyph.map(|glyph| div().ml(px(-4.)).child(icon(glyph, 12.))))
                .child(tr(label, cx))
                .children(ring)
        };
        let add = empty.then(|| button("add-project", "Add project", Some("plus"), window, cx).on_click(|_, window, cx| projects::add(window, cx)));
        let every = (!filters && !empty && !scope.is_empty())
            .then(|| button("all-projects", "Show all projects", None, window, cx).on_click(|_, _, cx| prefs::set(key::PROJECT_SCOPE, Vec::<String>::new(), cx)));
        let computers = (!filters && !empty && hides)
            .then(|| button("all-environments", "Show all environments", None, window, cx).on_click(|_, _, cx| prefs::set(key::HIDDEN_ENVIRONMENTS, Vec::<String>::new(), cx)));
        let color = fade(look(cx).text_muted, 0.6);
        text(div(), 400, 12., 16.).id("nothing").flex().flex_none().flex_col().items_center().gap(px(8.)).pt(px(24.)).text_color(color).child(says).children(add).children(every).children(computers)
    }
}

/// `.sb-message`: what went wrong, with the button after it.
pub fn message(id: &'static str, says: SharedString, cx: &App) -> Stateful<Div> {
    text(div(), 400, 12., 16.)
        .id(id)
        .role(Role::Alert)
        .aria_label(says.clone())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .mx(px(8.))
        .mb(px(4.))
        .px(px(8.))
        .py(px(4.))
        .text_color(look(cx).danger)
        .child(div().flex_1().min_w_0().child(says))
}
