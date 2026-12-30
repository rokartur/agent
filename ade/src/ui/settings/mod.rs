//! The settings (`settings-*.ts*`): T3 Code's settings shell over this app's own settings. A grouped navigation with its
//! search, a breadcrumb header, the sentence that says whose settings these are, and one column of sections. The pages
//! generated from `Settings` write each key to this device's settings.json or the chat project's override and mark where
//! its value comes from. A page another area draws comes from that area (`others.rs`).
//! The shell is adapted from T3 Code, apps/web/src/routes/_chat.settings.tsx and
//! apps/web/src/components/settings/SettingsBreadcrumb.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

mod about;
mod archive;
pub mod background;
mod background_model;
pub mod behavior;
mod body;
mod bots;
mod catalog;
pub mod chat;
pub mod codex_visual;
mod device;
mod fields;
pub mod forms;
mod general;
pub mod generators;
pub mod hosts;
pub mod inheritance;
mod labs;
pub mod layout;
pub mod limits;
pub mod memory;
mod messages;
mod nav;
pub mod nav_model;
mod others;
#[cfg(test)]
mod page_tests;
pub mod policy;
mod projects;
pub mod routes;
mod scopes;
pub mod search;
pub mod sections;
mod sidebar;
pub mod snapshots;
mod start;
mod threads;

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;
use std::time::Instant;

use ade_host::linked_hosts::LinkedHostsView;
use ade_host::settings::{SettingField, SettingsView, reset_project_overrides, set_setting, set_setting_text, settings_view};
use ade_host::window::SessionInfo;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, FocusHandle, Focusable, KeyDownEvent, Pixels, Role, ScrollHandle, SharedString, Subscription, Task, WeakEntity, Window, div, point, px};

use self::fields::Ask;
use self::inheritance::Override;
use self::layout::{Frame, press};
use self::nav::Navigation;
use self::routes::{Location, resolve};
use self::scopes::Picked;
use self::search::Row;
use self::sections::{GENERAL, Section};
pub use self::start::install;
use super::nav::{Go, go, shown};
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::motion::Glide;
use crate::ui::kit::overlay;
use crate::ui::kit::tooltip::{Keys, Tooltip};
use crate::ui::tabs::Area;
use crate::ui::{data, navigation};
use crate::{host, prefs};

/// The last folder of a path: how the page names a project.
pub fn folder_name(path: &str) -> String {
    path.split(['/', '\\']).rfind(|part| !part.is_empty()).unwrap_or(path).to_string()
}

/// Where a section is shown, for whoever draws it.
#[derive(Clone)]
pub struct Place {
    pub section: SharedString,
    /// The project whose own settings the page edits, None at this device's.
    pub project: Option<String>,
    /// The project of the chat, whatever the scope is.
    pub chat_project: Option<String>,
    pub session: Option<SessionInfo>,
    page: WeakEntity<SettingsPage>,
}

impl Place {
    /// Shows a page of the settings or a row of it: `/settings/tools#mcp`, or a section's name.
    pub fn open(&self, target: &str, window: &mut Window, cx: &mut App) {
        let _ = self.page.update(cx, |page, cx| page.reveal(target, window, cx));
    }

    /// Leaves the settings.
    pub fn close(&self, window: &mut Window, cx: &mut App) {
        go(Go::Panes, window, cx);
    }
}

/// The sections and the rows the search knows.
#[derive(Clone)]
struct Shape {
    sections: Rc<Vec<Section>>,
    rows: Rc<Vec<Row>>,
}

type View = Held<SettingsView>;

/// The row a link or a search result asked for, on its way into view.
struct Landing {
    since: Instant,
    tries: usize,
}

/// How long a link's row may take to appear, in frames: a section or its keys are still being read.
const REVEAL_FRAMES: usize = 180;

pub struct SettingsPage {
    focus: FocusHandle,
    body: FocusHandle,
    /// The page beside the navigation, its head too.
    main: FocusHandle,
    /// Where the page was asked to open: read again as the keys arrive, until the user goes somewhere.
    initial: Option<String>,
    navigated: Option<Location>,
    project_scope: bool,
    /// A project another than the chat's whose value of a key the user asked to see, in this section.
    jump: Option<(SharedString, String, Option<String>)>,
    error: SharedString,
    /// The row each detail page was opened from, by the page's id.
    openers: HashMap<SharedString, SharedString>,
    scroll: ScrollHandle,
    nav: Navigation,
    device: View,
    project: Option<(String, View, Subscription)>,
    mcp: Option<(Option<String>, Held<usize>, Subscription)>,
    links: Held<LinkedHostsView>,
    secrets: Held<bool>,
    picked: Picked,
    /// The section whose rows are on screen.
    drawn: SharedString,
    landing: Option<Landing>,
    glide: Option<(ScrollHandle, Glide, Pixels)>,
    /// What had the focus before the page did, given it back when the page goes.
    before: Option<FocusHandle>,
    _changes: Vec<Subscription>,
}

pub fn view(project: Option<String>, cx: &mut App) -> View {
    let key = format!("settings/view/{}", project.as_deref().unwrap_or_default());
    query::blocking(key, move |app| Ok(settings_view(app.state(), project.clone())), cx)
}

impl SettingsPage {
    pub fn new(at: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> SettingsPage {
        let (device, links) = (view(None, cx), scopes::links(cx));
        let ask = |app: ade_host::shell::AppHandle| async move {
            let view = ade_host::secret_provider::secret_provider(app, serde_json::json!({ "action": "read" })).await?;
            Ok(view["enabled"] == true)
        };
        let secrets = query::query("secret-provider/enabled", ask, cx);
        let (sessions, window_shown) = (data::sessions(cx), shown(window, cx));
        let changes = vec![
            query::watch(&device, cx),
            query::watch(&links, cx),
            query::watch(&secrets, cx),
            query::watch(&sessions, cx),
            cx.observe(&window_shown, |_, _, cx| cx.notify()),
            cx.observe_window_bounds(window, |_, _, cx| cx.notify()),
            // The page hears its keys, Escape first, also when what had the keyboard is gone.
            // A closing list or dialog gives the focus back in the same step, which may come after this frame. Where nothing
            // has it there is nothing to wait for, and the key that drew this frame is the page's already.
            cx.on_focus_lost(window, |page, window, cx| {
                let lost = window.focused(cx);
                if lost.is_none() || overlay::lost_in(&page.focus, window, cx) {
                    return page.focus.focus(window, cx);
                }
                cx.defer_in(window, move |page, window, cx| {
                    if window.focused(cx) == lost {
                        page.focus.focus(window, cx);
                    }
                });
            }),
            cx.on_release_in(window, |page, window, cx| {
                if let Some(before) = page.before.take().filter(|_| !window.has_focus() || page.focus.contains_focused(window, cx)) {
                    before.focus(window, cx);
                }
            }),
        ];
        layout::clear(window, cx);
        let mut page = SettingsPage {
            focus: cx.focus_handle(),
            body: cx.focus_handle(),
            main: cx.focus_handle(),
            initial: at,
            navigated: None,
            project_scope: false,
            jump: None,
            error: SharedString::default(),
            openers: HashMap::new(),
            scroll: ScrollHandle::new(),
            nav: Navigation::new(window, cx),
            device,
            project: None,
            mcp: None,
            links,
            secrets,
            picked: Picked::default(),
            drawn: SharedString::default(),
            landing: None,
            glide: None,
            before: window.focused(cx),
            _changes: changes,
        };
        page.project_scope = page.chat(window, cx).1.is_some();
        // Another program may have written the settings since they were read last.
        query::invalidate("settings/view/", cx);
        page
    }

    /// Where F6 stops: the navigation with its search, and the page.
    pub fn areas(&self, cx: &App) -> [Area; 2] {
        [Area { within: self.nav.focus.clone(), first: Some(self.nav.query.focus_handle(cx)) }, Area { within: self.main.clone(), first: None }]
    }

    /// Goes to a page or a row, as `Page::Settings` names it.
    pub fn reveal(&mut self, at: &str, window: &mut Window, cx: &mut Context<Self>) {
        let shape = self.shape(window, cx);
        let to = resolve(Some(at), &shape.sections, &shape.rows);
        self.open(to.section, to.hash, window, cx);
        if !self.focus.contains_focused(window, cx) {
            self.focus.focus(window, cx);
        }
    }

    fn open(&mut self, section: SharedString, hash: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let shape = self.shape(window, cx);
        let current = self.location(&shape).section;
        if section != current {
            self.error = SharedString::default();
            // A detail page opened from a row of its parent keeps that row: its way back lands there.
            if shape.sections.iter().any(|known| known.id == section && known.parent == Some(&*current)) {
                match layout::focused_row(window, cx) {
                    Some(row) => drop(self.openers.insert(section.clone(), row)),
                    None => drop(self.openers.remove(&section)),
                }
            }
            // What was pressed goes with its page, and the keys of the settings are heard from inside them only.
            if self.body.contains_focused(window, cx) {
                self.focus.focus(window, cx);
            }
        }
        self.navigated = Some(Location { section, hash });
        cx.notify();
    }

    fn location(&self, shape: &Shape) -> Location {
        self.navigated.clone().unwrap_or_else(|| resolve(self.initial.as_deref(), &shape.sections, &shape.rows))
    }

    /// The session of the chat, and its project when it has one.
    fn chat(&self, window: &Window, cx: &mut App) -> (Option<SessionInfo>, Option<String>) {
        let id = shown(window, cx).read(cx).session.clone();
        let chat = id.and_then(|id| data::session(&id, cx));
        let project = chat.as_ref().map(|chat| chat.project.clone()).filter(|project| !project.is_empty() && !navigation::is_scratch(project));
        (chat, project)
    }

    fn shape(&mut self, window: &Window, cx: &mut Context<Self>) -> Shape {
        let chat_project = self.chat(window, cx).1;
        let view = self.device.data(cx).or_else(|| self.project.as_ref()?.1.data(cx)).cloned();
        let phones = ade_host::features::phones();
        let secrets = self.secrets.data(cx).is_some_and(|on| **on);
        let known = sections::merge(sections::built_in(phones), sections::own(cfg!(target_os = "macos"), secrets));
        // A page only other computers' settings have, such as each agent's starting mode, is there while they are shown.
        let scopes = self.scopes(chat_project.as_deref(), cx);
        let extra = scopes.iter().flat_map(|scopes| &scopes.pages).map(|page| page.title.clone());
        let titles: Vec<String> = view.iter().flat_map(|view| &view.pages).map(|page| page.title.clone()).chain(extra).collect();
        let sections = if view.is_some() { sections::with_generated(known, titles.iter().map(String::as_str)) } else { known };
        let mut rows = sections::rows(&sections);
        rows.extend(sections::generated_rows(view.as_deref(), &sections));
        // The chat project's scripts are listed only while the chat has a project.
        rows.retain(|row| chat_project.is_some() || row.id != "project-scripts");
        Shape { sections: Rc::new(sections), rows: Rc::new(rows) }
    }

    fn project_view(&mut self, project: Option<&str>, cx: &mut Context<Self>) -> Option<View> {
        let project = project?;
        if self.project.as_ref().is_none_or(|(of, ..)| of != project) {
            let held = view(Some(project.into()), cx);
            let watch = query::watch(&held, cx);
            self.project = Some((project.into(), held, watch));
        }
        self.project.as_ref().map(|(_, held, _)| held.clone())
    }

    /// How many MCP servers of the scope cannot start; none are looked for beside a chat of another computer.
    fn mcp_errors(&self, cx: &App) -> usize {
        self.mcp.as_ref().and_then(|(_, held, _)| held.data(cx)).map_or(0, |count| **count)
    }

    fn read_mcp(&mut self, chat: Option<&SessionInfo>, project: Option<String>, cx: &mut Context<Self>) {
        if chat.is_some_and(|chat| data::environment_of(&chat.command).is_some()) {
            self.mcp = None;
        } else if self.mcp.as_ref().is_none_or(|(of, ..)| *of != project) {
            let of = project.clone();
            let ask = move |_| {
                let of = of.clone();
                async move { ade_host::tool_settings::tool_settings_view(of).await.map(|view| view.mcp.errors.len()) }
            };
            let held = query::query(format!("tool-settings/errors/{}", project.as_deref().unwrap_or_default()), ask, cx).fresh_for(Duration::from_secs(30), cx);
            let watch = query::watch(&held, cx);
            self.mcp = Some((project, held, watch));
        }
    }

    /// Waits for `change`; its error shows over the page. Whether it was written.
    fn write(&mut self, change: Task<Result<(), String>>, cx: &mut Context<Self>) -> Task<bool> {
        cx.spawn(async move |page, cx| {
            let made = change.await;
            let written = made.is_ok();
            let _ = page.update(cx, |page, cx| {
                page.error = made.err().unwrap_or_default().into();
                scopes::refresh_own(cx);
                cx.notify();
            });
            written
        })
    }

    /// Does what a generated row asks, at this device's scope or the project's.
    fn act(&mut self, scope: Option<String>, selected: Option<String>, field: &SettingField, ask: Ask, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        let path = field.path.clone();
        let change = match ask {
            Ask::Set(value) => host::blocking(move |app| set_setting(app.state(), app.state(), scope, path, value), cx),
            Ask::Type(typed) => host::blocking(move |app| set_setting_text(app.state(), scope, path, typed), cx),
            Ask::ResetOverride => {
                let projects: Vec<String> = self.overrides(field, cx).into_iter().filter_map(|entry| entry.path).collect();
                host::blocking(
                    move |app| match (projects.is_empty(), selected) {
                        (false, _) => reset_project_overrides(app.state(), path, projects),
                        (true, Some(project)) => set_setting(app.state(), app.state(), Some(project), path, None),
                        (true, None) => Ok(()),
                    },
                    cx,
                )
            }
            Ask::OpenProject(project) => {
                let (shape, chat) = (self.shape(window, cx), self.chat(window, cx).1);
                let section = self.location(&shape).section;
                if let Some(project) = project {
                    self.jump = Some((section.clone(), project, chat));
                }
                self.project_scope = true;
                self.open(section, sections::field_anchor(&field.path).into(), window, cx);
                return Task::ready(true);
            }
        };
        self.write(change, cx)
    }

    /// The projects with a value of their own for a key; two of one name are told apart by their paths.
    fn overrides(&self, field: &SettingField, cx: &App) -> Vec<Override> {
        let Some(view) = self.device.data(cx) else { return Vec::new() };
        let entries: Vec<_> = view.project_overrides.iter().filter(|(_, path, _)| *path == field.path).collect();
        let twice = |name: &str| entries.iter().filter(|(path, ..)| folder_name(path) == name).count() > 1;
        let of = |(path, _, value): &&(String, Vec<String>, String)| {
            let name = folder_name(path);
            Override { project: if twice(&name) { path.clone() } else { name }, path: Some(path.clone()), value: value.clone() }
        };
        entries.iter().map(of).collect()
    }

    /// Brings the row a link or a search result asked for into view, once it is on the page.
    fn land(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(landing) = &mut self.landing else { return };
        let id = layout::wanted(window, cx);
        // A row behind the Labs warning waits there until the warning is accepted; the sections above it do not.
        if &*self.drawn == "labs" && !labs::ABOVE.contains(&&*id) && !prefs::get(cx).labs_warning_accepted {
            return;
        }
        landing.tries += 1;
        let last = landing.tries >= REVEAL_FRAMES;
        if id.starts_with("settings-page-") {
            self.body.focus(window, cx);
        } else if let Some(found) = layout::find(&id, landing.since, last, window, cx) {
            let reduced = look(cx).reduced_motion;
            if let Some(scroll) = found.scroll {
                let (view, at) = (scroll.bounds(), scroll.offset().y);
                let to = (at + view.center().y - found.bounds.center().y).clamp(-scroll.max_offset().y, px(0.));
                if reduced {
                    scroll.set_offset(point(scroll.offset().x, to));
                } else {
                    self.glide = Some((scroll, Glide::new(at.into(), to.into(), cx.background_executor().now()), at));
                }
            }
            found.focus.focus(window, cx);
            if !reduced {
                layout::pulse(id, window, cx);
            }
        } else if !last {
            return cx.notify();
        }
        self.landing = None;
        layout::want(SharedString::default(), window, cx);
        // A page opened at a row names it in `initial`; without this it would land there again with every frame.
        let shape = self.shape(window, cx);
        let mut at = self.location(&shape);
        at.hash = SharedString::default();
        self.navigated = Some(at);
        cx.notify();
    }

    /// The scroll on its way to a row; the user's own scroll stops it.
    fn slide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let Some((scroll, glide, last)) = &mut self.glide else { return };
        if (scroll.offset().y - *last).abs() > px(1.) {
            self.glide = None;
            return;
        }
        let (at, done) = glide.at(now);
        *last = px(at);
        scroll.set_offset(point(scroll.offset().x, px(at)));
        if done {
            self.glide = None;
        }
        cx.notify();
        window.refresh();
    }

    fn pressed(&mut self, event: &KeyDownEvent, owns_escape: bool, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        let typing = window.context_stack().iter().any(|context| context.contains("Input"));
        let find = keys.key == "f" && keys.modifiers.secondary(cx) && !keys.modifiers.shift && !keys.modifiers.alt;
        if find || (keys.key == "/" && !keys.modifiers.modified() && !typing) {
            self.focus_search(window, cx);
            return cx.stop_propagation();
        }
        // A held key that already closed a popup or cleared the search does not go on to close the page.
        if keys.key == "escape" && !event.is_held && !(owns_escape && self.body.contains_focused(window, cx)) {
            cx.stop_propagation();
            go(Go::Panes, window, cx);
        }
    }

    fn header(&mut self, shape: &Shape, section: &Section, frame: Frame, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let parent = section.parent.and_then(|parent| shape.sections.iter().find(|known| known.id == parent));
        let back = parent.map(|parent| {
            let label = tr_with("Back to {section}", &[("section", &tr(&parent.title, cx))], cx);
            let (parent, row) = (parent.id.clone(), self.openers.get(&section.id).cloned().unwrap_or_else(|| section.id.clone()));
            header_button("back", "arrow-left", label, None, window, cx)
                .data("class", "settings-close")
                .on_click(cx.listener(move |page, _, window, cx| page.open(parent.clone(), row.clone(), window, cx)))
        });
        let done = header_button("done", "x", tr("Done", cx), Some(Keys::Pressed("escape".into())), window, cx).data("class", "settings-close").on_click(|_, window, cx| go(Go::Panes, window, cx));
        let restore = (section.id == GENERAL).then(|| body::restore_defaults(window, cx));
        let (border, muted, strong) = (look(cx).border, look(cx).text_muted, look(cx).foreground);
        let gap = if frame.inset == 16. { 12. } else { 8. };
        let crumbs = text(div(), 500, 14., 20.)
            .id("breadcrumb")
            .role(Role::Navigation)
            .aria_label(tr("Settings breadcrumb", cx))
            .flex()
            .min_w_0()
            .flex_1()
            .items_center()
            .gap(px(gap))
            .text_color(muted)
            .child(div().flex_none().child(tr("Settings", cx)))
            .child(nav::chevron(cx))
            .child(div().id("settings-breadcrumb-current").data("aria-current", "page").min_w_0().truncate().text_color(strong).child(tr(&section.title, cx)));
        div()
            .flex()
            .h(px(48.))
            .flex_none()
            .items_center()
            .gap(px(12.))
            .border_b_1()
            .border_color(border)
            .pl(px(20.))
            .pr(px(8.))
            .children(back)
            .child(crumbs)
            .child(div().flex().flex_none().items_center().gap(px(4.)).children(restore).child(done))
    }
}

/// A square button of the header, its name under it.
fn header_button(id: &'static str, glyph: &str, label: SharedString, keys: Option<Keys>, window: &mut Window, cx: &mut App) -> gpui_kit::base::Button {
    let button = press(id, label.clone(), radius::MD, 1., window, cx);
    let (over, strong, muted) = (look(cx).surface_muted, look(cx).foreground, look(cx).text_muted);
    let button = button.size(px(28.)).flex_none().text_color(muted).hover(move |style| style.bg(over).text_color(strong)).child(icon(glyph, 16.));
    Tooltip::text(label).keys(keys).side(gpui_kit::base::Placement::Bottom).on(button)
}

impl Focusable for SettingsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = Frame::of(window, cx);
        let (chat, chat_project) = self.chat(window, cx);
        let shape = self.shape(window, cx);
        let location = self.location(&shape);
        let section = shape.sections.iter().find(|known| known.id == location.section).unwrap_or(&shape.sections[0]).clone();
        if section.id != self.drawn {
            self.drawn = section.id.clone();
            layout::clear(window, cx);
            self.scroll = ScrollHandle::new();
            layout::scrolls(&self.scroll, window, cx);
            self.glide = None;
        }
        if !location.hash.is_empty() && layout::wanted(window, cx) != location.hash {
            layout::want(location.hash.clone(), window, cx);
            self.landing = Some(Landing { since: cx.background_executor().now(), tries: 0 });
        }
        if self.landing.is_some() {
            cx.on_next_frame(window, Self::land);
        }
        if self.glide.is_some() {
            cx.on_next_frame(window, Self::slide);
        }

        // Another project's value a row led to, else the chat's.
        let selected = match &self.jump {
            Some((at, project, chat)) if self.navigated.as_ref().is_some_and(|now| now.section == *at) && *chat == chat_project => Some(project.clone()),
            _ => chat_project.clone(),
        };
        self.project_view(selected.as_deref(), cx);
        self.read_mcp(chat.as_ref(), chat_project.clone().filter(|_| self.project_scope), cx);
        let scopes = if section.device { None } else { self.scopes(selected.as_deref(), cx) };
        let scope = selected.clone().filter(|_| self.project_scope && !section.device);
        let place = Place { section: section.id.clone(), project: scope, chat_project, session: chat, page: cx.weak_entity() };

        let navigation = self.navigation(&shape, &section.id, frame, window, cx).into_any_element();
        let header = self.header(&shape, &section, frame, window, cx).into_any_element();
        let content = self.content(&section, place, selected, scopes, window, cx);
        let owns_escape = section.owns_escape;
        let (slot, over) = if self.nav.over() { (div().w(px(layout::RAIL)).flex_none().into_any_element(), Some(navigation)) } else { (navigation, None) };
        div()
            .id("settings")
            .role(Role::Region)
            .aria_label(tr("Settings", cx))
            .key_context("Settings")
            .track_focus(&self.focus)
            .relative()
            .flex()
            .size_full()
            .min_w_0()
            .min_h_0()
            .text_color(look(cx).foreground)
            .on_key_down(cx.listener(move |page, event, window, cx| page.pressed(event, owns_escape, window, cx)))
            // The overlay of a narrow page's navigation lies over the rest, in the place of its rail.
            .child(slot)
            .child(div().data("class", "settings-main").track_focus(&self.main).flex().min_w_0().min_h_0().flex_1().flex_col().child(header).child(content))
            .children(over)
    }
}

impl super::tabs::TabContent for SettingsPage {}
