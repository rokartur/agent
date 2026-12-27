//! The projects' scope beside the search: All projects, one, or several with Shift; each with its pin and settings,
//! the scope saved as a space, and the computers whose sessions are listed (`ProjectScopeMenu` in
//! `sidebar-filters.tsx`).

use std::collections::BTreeMap;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, ElementId, Entity, Focusable as _, KeyDownEvent, Role, ScrollHandle, SharedString, Stateful, Subscription, Window, base, div, px, relative};

use super::Sidebar;
use super::actions::toggled;
use super::facts::{Project, computer_name};
use super::filters::text_button;
use super::marks::{project_mark, tones};
use super::model::LOCAL;
use super::prefs::{self, active_space, key, save_space};
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::checkbox::Checkbox;
use crate::ui::kit::overlay::Initial;
use crate::ui::kit::popover::Popover;
use crate::ui::kit::{context_menu, focus_ring, focus_visible, tooltip};
use crate::ui::projects;

pub struct Scope {
    open: bool,
    query: Entity<InputState>,
    /// The name of a new space.
    name: Entity<InputState>,
    /// The line that Enter takes.
    line: usize,
    /// Whether the computers are unfolded; until the user says so, they are while one is hidden.
    unfolded: Option<bool>,
    list: ScrollHandle,
    _heard: [Subscription; 2],
}

/// A line of the menu.
#[derive(Clone, Debug, PartialEq)]
enum Line {
    Add,
    All,
    Project(Project),
}

impl Scope {
    pub fn new(window: &mut Window, cx: &mut Context<Sidebar>) -> Scope {
        let (search, save) = (tr("Search projects...", cx), tr("Save these projects as a space", cx));
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(search));
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(save).validate(|name, _| name.encode_utf16().count() <= 40));
        let heard = [
            cx.subscribe_in(&query, window, |sidebar, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    sidebar.scope.line = 0;
                }
                cx.notify();
            }),
            cx.subscribe_in(&name, window, |sidebar, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => sidebar.save_space(window, cx),
                _ => cx.notify(),
            }),
        ];
        Scope { open: false, query, name, line: 0, unfolded: None, list: ScrollHandle::new(), _heard: heard }
    }
}

/// `All environments`, one's name, or how many of them are listed.
fn environments_label(computers: &[String], hidden: &[String], cx: &App) -> SharedString {
    let shown: Vec<&String> = computers.iter().filter(|computer| !hidden.contains(computer)).collect();
    match shown.as_slice() {
        shown if shown.len() == computers.len() => tr("All environments", cx),
        [] => tr("No environments", cx),
        [one] => computer_name(one).to_string().into(),
        shown => tr_with("{count} environments", &[("count", &shown.len().to_string())], cx),
    }
}

impl Sidebar {
    /// The trigger's name: the projects in the scope, then the computers while some are hidden.
    fn scope_label(&self, cx: &App) -> String {
        let projects = self.scoped_labels();
        let mut label = tr("Project scope", cx).to_string();
        if !projects.is_empty() {
            label = format!("{label}: {}", projects.join(", "));
        }
        if self.hides_computers() {
            label = format!("{label} · {}", environments_label(&self.facts.computers, &self.facts.prefs.hidden_environments, cx));
        }
        label
    }

    fn hides_computers(&self) -> bool {
        self.facts.computers.iter().any(|computer| self.facts.prefs.hidden_environments.contains(computer))
    }

    fn project_mark(&self, project: &Project, cx: &App) -> Div {
        project_mark(&project.label, self.facts.prefs.project_icons.get(&project.path).map(String::as_str), project.scratch, cx)
    }

    fn scope_lines(&self, cx: &App) -> Vec<Line> {
        let query = self.scope.query.read(cx).value().trim().to_lowercase();
        let projects = self.facts.projects.iter().filter(|project| query.is_empty() || project.label.to_lowercase().contains(&query)).cloned().map(Line::Project);
        if query.is_empty() { [Line::Add, Line::All].into_iter().chain(projects).collect() } else { projects.collect() }
    }

    pub fn scope_trigger(&self, cx: &mut Context<Self>) -> AnyElement {
        let label = SharedString::from(self.scope_label(cx));
        let scoped: Vec<&Project> = self.facts.projects.iter().filter(|project| self.facts.prefs.project_scope.contains(&project.path)).collect();
        let background = look(cx).background;
        let marks: AnyElement = match scoped.as_slice() {
            [] => icon("list-filter", 16.).into_any_element(),
            [one] => self.project_mark(one, cx).into_any_element(),
            [first, second, ..] => {
                // The second stands over the first's edge, in a line of the ground.
                let line = gpui_kit::BoxShadow { color: background, offset: Default::default(), blur_radius: px(0.), spread_radius: px(1.), inset: false };
                div().flex().items_center().child(self.project_mark(first, cx)).child(self.project_mark(second, cx).ml(px(-6.)).shadow(vec![line])).into_any_element()
            }
        };
        let info = look(cx).info;
        let dot = self.hides_computers().then(|| div().absolute().top(px(4.)).right(px(4.)).size(px(6.)).rounded_full().bg(info));
        let (this, panel) = (cx.weak_entity(), cx.entity());
        let search = self.scope.query.focus_handle(cx);
        Popover::new("scope")
            .trigger(move |trigger| Trigger { label, open: trigger.open, focus: trigger.focus, marks, dot })
            .content(move |_, window, cx| panel.update(cx, |sidebar, cx| sidebar.scope_panel(window, cx).into_any_element()))
            .name(tr("Projects", cx))
            .initial_focus(Initial::This(search))
            .open(self.scope.open)
            .on_change(move |open, window, cx| {
                let _ = this.update(cx, |sidebar, cx| sidebar.open_scope(open, window, cx));
            })
            .into_any_element()
    }

    fn open_scope(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.scope.open = open;
        if open {
            self.scope.query.update(cx, |field, cx| field.set_value("", window, cx));
            // They stay as they opened: the last box checked does not fold the list under the pointer.
            self.scope.unfolded = Some(self.hides_computers());
            // The first of the scope, or All projects.
            let first = self.facts.prefs.project_scope.first();
            let at = first.map(|first| self.facts.projects.iter().position(|project| project.path == *first).map_or(0, |at| at + 2));
            self.scope.line = at.unwrap_or(1);
        }
        cx.notify();
    }

    fn choose_line(&mut self, line: &Line, more: bool, window: &mut Window, cx: &mut Context<Self>) {
        let scope = match line {
            Line::Add => {
                self.open_scope(false, window, cx);
                return window.defer(cx, projects::add);
            }
            Line::All => Vec::new(),
            Line::Project(project) if more => return prefs::set(key::PROJECT_SCOPE, toggled(&self.facts.prefs.project_scope, &project.path), cx),
            Line::Project(project) => vec![project.path.clone()],
        };
        prefs::set(key::PROJECT_SCOPE, scope, cx);
        self.open_scope(false, window, cx);
    }

    fn scope_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let lines = self.scope_lines(cx);
        let line = lines.get(self.scope.line).cloned();
        match event.keystroke.key.as_str() {
            _ if context_menu::asked_by(event) => match line {
                Some(Line::Project(project)) => self.scope_settings(project.path, window, cx),
                _ => return,
            },
            "down" => self.scope.line = (self.scope.line + 1).min(lines.len().saturating_sub(1)),
            "up" => self.scope.line = self.scope.line.saturating_sub(1),
            "enter" => match line {
                Some(line) => self.choose_line(&line, event.keystroke.modifiers.shift, window, cx),
                None => return,
            },
            _ => return,
        }
        self.scope.list.scroll_to_item(self.scope.line);
        cx.stop_propagation();
        cx.notify();
    }

    fn scope_settings(&mut self, project: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_scope(false, window, cx);
        self.open_project_settings(project, window, cx);
    }

    fn scope_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let search = super::dialogs::field(&self.scope.query, "Search projects", window, cx)
            .flex_none()
            .shadow(Vec::new())
            .m(px(4.))
            .capture_key_down(cx.listener(|sidebar, event, window, cx| sidebar.scope_key(event, window, cx)));
        let lines = self.scope_lines(cx);
        let list = if lines.is_empty() {
            text(div(), 400, 12., 16.).px(px(8.)).py(px(12.)).text_center().text_color(look(cx).text_muted).child(tr("No matching projects.", cx)).into_any_element()
        } else {
            let lines: Vec<_> = lines.into_iter().enumerate().map(|(index, line)| self.scope_line(index, line, cx)).collect();
            div().id("projects").role(Role::ListBox).aria_label(tr("Projects", cx)).flex_1().min_h_0().p(px(4.)).overflow_y_scroll().track_scroll(&self.scope.list).children(lines).into_any_element()
        };
        let space = (!self.facts.prefs.project_scope.is_empty()).then(|| self.space_form(window, cx));
        let computers = (self.facts.computers.len() > 1 || self.hides_computers()).then(|| self.environments(window, cx));
        let height = (window.viewport_size().height * 0.7).min(px(384.));
        div().flex().flex_col().w(px(256.)).max_h(height).child(search).child(list).children(space).children(computers)
    }

    fn scope_line(&self, index: usize, line: Line, cx: &mut Context<Self>) -> Stateful<Div> {
        let (over, secondary) = (tones(cx).hover, look(cx).text_secondary);
        let on = index == self.scope.line;
        let (name, chosen, sign) = match &line {
            Line::Add => (tr("Add project", cx), None, icon("folder-plus", 16.).into_any_element()),
            Line::All => (tr("All projects", cx), Some(self.facts.prefs.project_scope.is_empty()), icon("folder", 16.).into_any_element()),
            Line::Project(project) => (project.label.clone().into(), Some(self.facts.prefs.project_scope.contains(&project.path)), self.project_mark(project, cx).into_any_element()),
        };
        let (success, ground) = (look(cx).success, look(cx).surface_raised);
        let dot = (chosen == Some(true)).then(|| div().absolute().right(px(-3.)).bottom(px(-3.)).size(px(7.)).rounded_full().border(px(1.5)).border_color(ground).bg(success));
        let sign = div().relative().flex().flex_none().when(chosen.is_some(), |sign| sign.text_color(secondary)).child(sign).children(dot);
        let ends = if let Line::Project(project) = &line { Some(self.line_buttons(index, project, on, cx)) } else { None };
        let (taken, asked) = (line.clone(), line);
        text(div(), 400, 13., 20.)
            .id(("line", index))
            .role(Role::ListBoxOption)
            .aria_label(name.clone())
            .when_some(chosen, |row, chosen| row.aria_selected(chosen))
            .group("scope-line")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(32.))
            .px(px(8.))
            .rounded(radius::MD)
            .when(on, |row| row.bg(over))
            .hover(move |row| row.bg(over))
            .on_mouse_move(cx.listener(move |sidebar, _, _, cx| {
                if sidebar.scope.line != index {
                    sidebar.scope.line = index;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |sidebar, event: &gpui_kit::ClickEvent, window, cx| sidebar.choose_line(&taken, event.modifiers().shift, window, cx)))
            .on_mouse_down(
                gpui_kit::MouseButton::Right,
                cx.listener(move |sidebar, _, window, cx| {
                    if let Line::Project(project) = &asked {
                        cx.stop_propagation();
                        sidebar.scope_settings(project.path.clone(), window, cx);
                    }
                }),
            )
            .child(sign)
            .child(div().data("class", "sb-scope-name").flex_1().min_w_0().truncate().child(name))
            .children(ends)
    }

    /// The pin and the settings of a project, shown on the line under the pointer.
    fn line_buttons(&self, index: usize, project: &Project, on: bool, cx: &mut Context<Self>) -> Div {
        let (muted, foreground) = (look(cx).text_muted, look(cx).foreground);
        let button = |id: &'static str, label: SharedString, glyph: &str| {
            let button = base::Button::new((id, index))
                .tab_stop(false)
                .accessibility_label(label.clone())
                .flex()
                .items_center()
                .justify_center()
                .h(px(20.))
                .px(px(6.))
                .rounded(radius::MD)
                .text_color(muted)
                .hover(move |button| button.text_color(foreground))
                .child(icon(glyph, 14.));
            tooltip::tip(button, label)
        };
        let pinned = project.pinned;
        let (pin, set) = (project.path.clone(), project.path.clone());
        let pin = button("pin", tr(if pinned { "Unpin project" } else { "Pin project" }, cx), "pin").on_click(cx.listener(move |sidebar, _, window, cx| {
            cx.stop_propagation();
            sidebar.pin_project(pin.clone(), !pinned, window, cx);
        }));
        let settings = button("settings", tr_with("Project settings for {project}", &[("project", &project.label)], cx), "settings").on_click(cx.listener(move |sidebar, _, window, cx| {
            cx.stop_propagation();
            sidebar.scope_settings(set.clone(), window, cx);
        }));
        div().flex().flex_none().gap(px(2.)).opacity(if on { 1. } else { 0. }).group_hover("scope-line", |buttons| buttons.opacity(1.)).child(pin).child(settings)
    }

    /// Names the scope as a space, or deletes the space the scope is.
    fn space_form(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let line = look(cx).border;
        let form = text(div(), 400, 12., 16.).flex().flex_none().items_center().gap(px(4.)).pt(px(4.)).pr(px(8.)).pb(px(4.)).pl(px(4.)).border_t_1().border_color(line);
        let prefs = &self.facts.prefs;
        if let Some(space) = active_space(&prefs.spaces, &prefs.project_scope).cloned() {
            let spaces: Vec<_> = prefs.spaces.iter().filter(|each| **each != space).cloned().collect();
            let delete = text_button("delete-space", tr("Delete space", cx), window, cx).on_click(move |_, _, cx| prefs::set(key::SPACES, spaces.clone(), cx));
            return form.child(div().flex_1().min_w_0().px(px(8.)).truncate().child(space.name)).child(delete).into_any_element();
        }
        let named = !self.scope.name.read(cx).value().trim().is_empty();
        let field = super::dialogs::field(&self.scope.name, "Space name", window, cx).flex_1().shadow(Vec::new()).m(px(4.));
        let save = text_button("save-space", tr("Save", cx), window, cx).disabled(!named).on_click(cx.listener(|sidebar, _, window, cx| sidebar.save_space(window, cx)));
        form.child(field).child(save).into_any_element()
    }

    fn save_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.scope.name.read(cx).value().to_string();
        if name.trim().is_empty() {
            return;
        }
        prefs::set(key::SPACES, save_space(&self.facts.prefs.spaces, &name, &self.facts.prefs.project_scope), cx);
        self.scope.name.update(cx, |field, cx| field.set_value("", window, cx));
    }

    fn hide_computers(&mut self, hidden: Vec<String>, cx: &mut Context<Self>) {
        let computers: BTreeMap<String, Vec<String>> = self.facts.projects.iter().map(|project| (project.path.clone(), project.computers.clone())).collect();
        let saved = prefs::set_all(self.facts.prefs.hide_environments(&hidden, &computers), cx);
        cx.spawn(async move |this, cx| {
            if let Err(error) = saved.await {
                let _ = this.update(cx, |sidebar, cx| {
                    sidebar.message = error.into();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// All computers and one check for each; this one is marked.
    fn environments(&self, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let (computers, hidden) = (self.facts.computers.clone(), self.facts.prefs.hidden_environments.clone());
        let shown = computers.iter().filter(|computer| !hidden.contains(computer)).count();
        let all = shown == computers.len();
        let open = self.scope.unfolded.unwrap_or(!all);
        let (border, secondary, foreground, muted, over) = (look(cx).border, look(cx).text_secondary, look(cx).foreground, look(cx).text_muted, tones(cx).hover);
        let focus = window.use_keyed_state("environments-focus", cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., -2., cx));
        let says = environments_label(&computers, &hidden, cx);
        let toggle = text(base::Button::new("environments"), 400, 13., 20.)
            .track_focus(&focus)
            .accessibility_label(says.clone())
            .aria_expanded(open)
            .relative()
            .flex()
            .items_center()
            .gap(px(8.))
            .w_full()
            .h(px(32.))
            .px(px(8.))
            .rounded(radius::MD)
            .text_color(secondary)
            .hover(move |button| button.bg(over).text_color(foreground))
            .on_click(cx.listener(move |sidebar, _, _, cx| {
                sidebar.scope.unfolded = Some(!open);
                cx.notify();
            }))
            .child(icon("hard-drive", 16.))
            .child(div().flex_1().min_w_0().truncate().child(says))
            .child(icon(if open { "chevron-up" } else { "chevron-down" }, 14.))
            .children(ring);
        let line = |id: ElementId| text(div(), 400, 13., 20.).id(id).flex().items_center().gap(px(8.)).h(px(28.)).px(px(8.)).rounded(radius::MD).hover(move |line| line.bg(over));
        let lines = open.then(|| {
            let every = computers.clone();
            let this = cx.weak_entity();
            let check = Checkbox::new("all", all).indeterminate(!all && shown > 0).name(tr("All environments", cx)).on_change(move |on, _, cx| {
                let hidden = if on { Vec::new() } else { every.clone() };
                let _ = this.update(cx, |sidebar, cx| sidebar.hide_computers(hidden, cx));
            });
            let first = line("environment-all".into()).child(check).child(tr("All environments", cx));
            let rest = computers.iter().enumerate().map(|(index, computer)| {
                let (this, of, now) = (cx.weak_entity(), computer.clone(), hidden.clone());
                let name = SharedString::from(computer_name(computer).to_string());
                let check = Checkbox::new(("environment", index), !hidden.contains(computer)).name(name.clone()).on_change(move |on, _, cx| {
                    let mut hidden: Vec<String> = now.iter().filter(|each| **each != of).cloned().collect();
                    if !on {
                        hidden.push(of.clone());
                    }
                    let _ = this.update(cx, |sidebar, cx| sidebar.hide_computers(hidden, cx));
                });
                let tag = (computer == LOCAL).then(|| text(div(), 400, 11., 16.).flex_none().text_color(muted).child(tr("This machine", cx)));
                line(("environment-line", index).into()).child(check).child(icon("hard-drive", 14.)).child(div().flex_1().min_w_0().truncate().child(name)).children(tag)
            });
            div().id("environment-lines").role(Role::Group).aria_label(tr("Filter environments", cx)).flex().flex_col().child(first).children(rest.collect::<Vec<_>>())
        });
        div().id("environments-box").flex_none().border_t_1().border_color(border).p(px(4.)).line_height(relative(1.)).child(toggle).children(lines)
    }
}

/// The button that opens the menu, one of the title bar's tools with a sign of the scope in it.
#[derive(IntoElement)]
struct Trigger {
    label: SharedString,
    open: bool,
    focus: gpui_kit::FocusHandle,
    marks: AnyElement,
    dot: Option<Div>,
}

impl RenderOnce for Trigger {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ring = focus_visible(&self.focus, window).then(|| focus_ring(radius::LG, 0., 1., cx));
        let look = look(cx);
        let (over, held, foreground) = (crate::look::fade(look.foreground, 0.07), crate::look::fade(look.foreground, 0.12), look.foreground);
        let button = base::Button::new("scope-trigger")
            .track_focus(&self.focus)
            .accessibility_label(self.label.clone())
            .aria_expanded(self.open)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(28.))
            .rounded(radius::LG)
            .transition_colors(std::time::Duration::from_millis(120))
            .hover(move |button| button.bg(over).text_color(foreground))
            .active(move |button| button.bg(held))
            .child(self.marks)
            .children(self.dot)
            .children(ring);
        tooltip::tip(button, self.label)
    }
}
