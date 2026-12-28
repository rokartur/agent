//! The settings' navigation: the search field over the sections in their groups, and beside a narrow page an icon rail
//! whose search opens over the page. `/` and mod+f focus the search, the arrows move over the sections and the results.
//! Adapted from T3 Code, apps/web/src/components/settings/SettingsSidebarNav.tsx at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::collections::HashMap;

use gpui_kit::component::input::{Escape, Input, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, Entity, FocusHandle, Focusable as _, KeyDownEvent, Role, ScrollHandle, SharedString, Subscription, Window, div, px};

use super::layout::{Frame, NAVIGATION, RAIL, press};
use super::nav_model::{EscapeStep, SearchKey, escape_step, focus_target, search_key};
use super::search::{Row, search};
use super::sections::{Section, label, nav_entry, nav_groups};
use super::{SettingsPage, Shape};
use crate::i18n::tr;
use crate::look::{fade, look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::kbd::Kbd;
use crate::ui::kit::placeholder::tinted;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::kit::{focus_ring, focus_visible, modal};

pub(super) struct Navigation {
    pub(super) query: Entity<InputState>,
    active: usize,
    /// A narrow page shows the whole navigation over itself, for the search.
    unfolded: bool,
    /// The highlighted result moved by the keyboard, so it scrolls into view; the pointer does not scroll.
    follow: bool,
    entries: HashMap<SharedString, FocusHandle>,
    pub(super) focus: FocusHandle,
    scroll: ScrollHandle,
    _typed: Subscription,
}

impl Navigation {
    pub fn new(window: &mut Window, cx: &mut Context<SettingsPage>) -> Navigation {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search", cx)));
        let typed = cx.subscribe_in(&query, window, |page, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                page.nav.active = 0;
                cx.notify();
            }
            InputEvent::PressEnter { .. } => page.search_pressed("enter", window, cx),
            InputEvent::Focus => cx.notify(),
            InputEvent::Blur => page.left_navigation(window, cx),
        });
        Navigation { query, active: 0, unfolded: false, follow: false, entries: HashMap::new(), focus: cx.focus_handle(), scroll: ScrollHandle::new(), _typed: typed }
    }

    /// It lies over the page, for the search of a narrow one.
    pub fn over(&self) -> bool {
        self.unfolded
    }

    fn searching(&self, cx: &App) -> bool {
        !self.query.read(cx).value().trim().is_empty()
    }
}

impl SettingsPage {
    #[cfg(test)]
    pub(super) fn nav_query(&self, cx: &App) -> String {
        self.nav.query.read(cx).value().to_string()
    }

    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.nav.query.update(cx, |query, cx| query.set_value("", window, cx));
        self.nav.active = 0;
        cx.notify();
    }

    /// `/` and the find shortcut.
    pub(super) fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.nav.unfolded = Frame::of(window, cx).narrow;
        self.nav.query.update(cx, |query, cx| {
            query.focus(window, cx);
            query.select_all(window, cx);
        });
        cx.notify();
    }

    /// The overlay of a narrow page goes once the focus left it, unless something is typed in it.
    fn left_navigation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.defer_in(window, |page, window, cx| {
            if page.nav.unfolded && !page.nav.searching(cx) && !page.nav.focus.contains_focused(window, cx) {
                page.nav.unfolded = false;
                cx.notify();
            }
        });
    }

    fn choose(&mut self, section: SharedString, hash: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_search(window, cx);
        self.nav.unfolded = false;
        self.open(section, hash, window, cx);
    }

    fn results(&self, shape: &Shape, cx: &App) -> Vec<Row> {
        let query = self.nav.query.read(cx).value();
        search(&query, &shape.rows, |section| tr(&label(&shape.sections, section), cx), |source| tr(source, cx)).into_iter().cloned().collect()
    }

    fn search_pressed(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let shape = self.shape(window, cx);
        let empty = self.nav.query.read(cx).value().is_empty();
        let results = if self.nav.searching(cx) { self.results(&shape, cx) } else { Vec::new() };
        let active = self.nav.active.min(results.len().saturating_sub(1));
        match search_key(key, empty, false, results.len(), active) {
            Some(SearchKey::Clear) => self.clear_search(window, cx),
            Some(SearchKey::Move(to)) => {
                (self.nav.active, self.nav.follow) = (to, true);
                cx.notify();
            }
            Some(SearchKey::Open(at)) => {
                let row = results[at].clone();
                self.choose(row.section.clone(), row.anchor().clone(), window, cx);
            }
            None => cx.propagate(),
        }
    }

    fn navigation_key(&mut self, event: &KeyDownEvent, shape: &Shape, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if key == "escape" {
            match escape_step(true, self.nav.searching(cx), self.nav.unfolded) {
                EscapeStep::ClearSearch => self.clear_search(window, cx),
                EscapeStep::CollapseSearch => {
                    self.nav.unfolded = false;
                    self.focus.focus(window, cx);
                    cx.notify();
                }
                // Closing is the page's.
                EscapeStep::Close => return,
            }
            return cx.stop_propagation();
        }
        if event.keystroke.modifiers.modified() {
            return;
        }
        let entries: Vec<&FocusHandle> = nav_groups(&shape.sections).iter().flat_map(|group| &group.sections).filter_map(|section| self.nav.entries.get(&section.id)).collect();
        let Some(at) = entries.iter().position(|entry| entry.is_focused(window)) else { return };
        if let Some(to) = focus_target(key, at, entries.len()) {
            entries[to].focus(window, cx);
            cx.stop_propagation();
        }
    }

    pub(super) fn navigation(&mut self, shape: &Shape, current: &str, frame: Frame, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        // A window that became wide has no overlay to keep.
        self.nav.unfolded &= frame.narrow;
        let whole = !frame.narrow || self.nav.unfolded;
        let searching = whole && self.nav.searching(cx);
        let body = if searching { self.found(shape, window, cx).into_any_element() } else { self.groups(shape, current, whole, frame.narrow, window, cx).into_any_element() };
        let active = searching.then(|| self.results(shape, cx)).and_then(|results| results.get(self.nav.active.min(results.len().saturating_sub(1))).map(result_id));
        let search = whole.then(|| self.search_field(searching, active, window, cx));
        let (border, back, corners) = (look(cx).border, look(cx).surface, modal::Place::of(window, cx).corners());
        let keys = shape.clone();
        div()
            .id("settings navigation")
            .data("class", "settings-nav")
            .role(Role::Navigation)
            .aria_label(tr("Settings pages", cx))
            .track_focus(&self.nav.focus)
            .flex()
            .flex_col()
            .flex_none()
            .min_h_0()
            .border_r_1()
            .border_color(border)
            .bg(back)
            .rounded_l(corners)
            .map(|nav| match (frame.narrow, self.nav.unfolded) {
                (true, true) => nav.absolute().inset_0().occlude(),
                (true, false) => nav.w(px(RAIL)),
                (false, _) => nav.w(px(NAVIGATION)),
            })
            .on_key_down(cx.listener(move |page, event, window, cx| page.navigation_key(event, &keys, window, cx)))
            .when(frame.narrow && self.nav.unfolded, |nav| {
                // A press on the overlay's own surface leaves it.
                nav.on_click(cx.listener(|page, _, window, cx| {
                    page.clear_search(window, cx);
                    page.nav.unfolded = false;
                    page.focus.focus(window, cx);
                }))
            })
            .child(
                ScrollArea::plain("settings pages", ScrollbarAxis::Vertical).track_scroll(&self.nav.scroll).flex_1().child(div().flex().flex_col().gap(px(8.)).p(px(8.)).children(search).child(body)),
            )
    }

    fn search_field(&mut self, searching: bool, active: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let focused = self.nav.query.focus_handle(cx).is_focused(window);
        let mut input = Input::new(&self.nav.query).appearance(false).bordered(false).focus_bordered(false).aria_label(tr("Search settings", cx)).role(Role::EditableComboBox);
        *input.style() = text(gpui_kit::StyleRefinement::default(), 400, 14., 20.).h(px(20.)).p_0();
        let end = if searching {
            let clear = press("clear search", tr("Clear settings search", cx), radius::SM, 1., window, cx);
            let (over, strong) = (look(cx).surface_muted, look(cx).foreground);
            clear
                .size(px(20.))
                .flex_none()
                .hover(move |style| style.bg(over).text_color(strong))
                .on_click(cx.listener(|page, _, window, cx| {
                    page.clear_search(window, cx);
                    page.nav.query.update(cx, |query, cx| query.focus(window, cx));
                }))
                .child(icon("x", 12.))
                .into_any_element()
        } else {
            Kbd::cap("/").into_any_element()
        };
        let color = if focused { look(cx).foreground } else { look(cx).text_muted };
        let faint = fade(look(cx).text_muted, 0.8);
        let ring = focused.then(|| focus_ring(radius::MD, 0., 0., cx));
        text(div(), 500, 14., 20.)
            .id("settings search")
            .data("field", "")
            .data("aria-expanded", searching)
            .when_some(active, |field, active| field.data("aria-activedescendant", active))
            .relative()
            .flex()
            .h(px(32.))
            .items_center()
            .gap(px(8.))
            .rounded(radius::MD)
            .px(px(8.))
            .text_color(color)
            // The arrows walk the results; the field has one line, so they do nothing else in it.
            .capture_action(cx.listener(|page, _: &MoveUp, window, cx| page.search_moved("up", window, cx)))
            .capture_action(cx.listener(|page, _: &MoveDown, window, cx| page.search_moved("down", window, cx)))
            .on_action(cx.listener(|page, _: &Escape, window, cx| page.search_pressed("escape", window, cx)))
            .child(icon("search", 16.))
            .child(div().min_w_0().flex_1().child(tinted(input, &self.nav.query, Some(faint))))
            .child(end)
            .children(ring)
    }

    fn search_moved(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.search_pressed(key, window, cx);
    }

    fn found(&mut self, shape: &Shape, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let results = self.results(shape, cx);
        let muted = look(cx).text_muted;
        if results.is_empty() {
            let words = tr("No settings found", cx);
            return text(div(), 400, 12., 16.).id("no settings").role(Role::Status).aria_label(words.clone()).px(px(8.)).py(px(24.)).text_center().text_color(muted).child(words).into_any_element();
        }
        self.nav.active = self.nav.active.min(results.len() - 1);
        let (active, follow) = (self.nav.active, std::mem::take(&mut self.nav.follow));
        let rows = results.into_iter().enumerate().map(|(index, row)| {
            let section = shape.sections.iter().find(|section| section.id == row.section);
            let (title, place) = (tr(&row.title, cx), tr(section.map_or(&*row.section, |section| &section.title), cx));
            let marked = index == active;
            let glyph = section.map_or("settings-2", |section| section.icon);
            let words =
                div().flex().min_w_0().flex_1().flex_col().child(div().truncate().child(title.clone())).child(text(div(), 400, 11., 16.).truncate().text_color(fade(muted, 0.75)).child(place.clone()));
            let scroll = self.nav.scroll.clone();
            let item = entry(result_id(&row), format!("{title}, {place}").into(), marked, false, None, window, cx).h_auto().min_h(px(40.)).py(px(6.)).child(icon(glyph, 16.)).child(words);
            let item = item
                .role(Role::ListBoxOption)
                .aria_selected(marked)
                .on_mouse_move(cx.listener(move |page, _, _, cx| {
                    if page.nav.active != index {
                        page.nav.active = index;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |page, _, window, cx| page.choose(row.section.clone(), row.anchor().clone(), window, cx)));
            div().child(item).when(marked && follow, |item| {
                use gpui_kit::base::ElementExt as _;
                item.on_prepaint(move |bounds, window, _| {
                    let (view, at) = (scroll.bounds(), scroll.offset());
                    let over = (view.top() - bounds.top()).max(px(0.)) - (bounds.bottom() - view.bottom()).max(px(0.));
                    if over != px(0.) {
                        scroll.set_offset(gpui_kit::point(at.x, at.y + over));
                        window.refresh();
                    }
                })
            })
        });
        let rows: Vec<_> = rows.collect();
        div().id("settings-search-results").role(Role::ListBox).aria_label(tr("Settings search results", cx)).flex().flex_col().gap(px(4.)).children(rows).into_any_element()
    }

    fn groups(&mut self, shape: &Shape, current: &str, whole: bool, narrow: bool, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let current = nav_entry(&shape.sections, current);
        let groups = nav_groups(&shape.sections);
        let errors = self.mcp_errors(cx);
        let search = (!whole).then(|| {
            let button = entry("search settings".into(), tr("Search settings", cx), false, true, None, window, cx);
            button.on_click(cx.listener(|page, _, window, cx| page.focus_search(window, cx))).child(icon("search", 16.))
        });
        let has_tools = groups.iter().any(|group| group.sections.iter().any(|section| section.id == "tools"));
        let review = (errors > 0 && has_tools).then(|| {
            let danger = look(cx).danger;
            let words = format!("MCP errors ({errors})");
            let name: SharedString = "Review MCP errors".into();
            let button = entry("mcp errors".into(), name.clone(), false, !whole, None, window, cx).bg(fade(danger, 0.1)).text_color(danger).child("!").when(whole, |button| button.child(words));
            Tooltip::text(name).on(button.on_click(cx.listener(|page, _, window, cx| page.open("tools".into(), "tools-mcp".into(), window, cx))))
        });
        let (muted, border) = (look(cx).text_muted, look(cx).border);
        let mut parts = Vec::new();
        for (index, group) in groups.iter().enumerate() {
            let heading = (whole && !group.hidden).then(|| text(div(), 500, 12., 16.).px(px(8.)).text_color(fade(muted, 0.8)).child(tr(group.heading, cx)));
            let items: Vec<_> = group.sections.iter().map(|section| self.item(section, *section.id == *current, whole, window, cx).into_any_element()).collect();
            let list = div().flex().flex_col().gap(px(4.)).children(items);
            let part = div().id(("group", index)).role(Role::Group).aria_label(tr(group.heading, cx)).flex().flex_col().gap(px(4.)).children(heading).child(list);
            parts.push(part.when(narrow && index > 0, |part| part.border_t_1().border_color(border).pt(px(16.))));
        }
        div().flex().flex_col().gap(px(16.)).children(search).children(review).children(parts)
    }

    fn item(&mut self, section: &Section, current: bool, whole: bool, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let focus = self.nav.entries.entry(section.id.clone()).or_insert_with(|| cx.focus_handle()).clone();
        let (id, title) = (section.id.clone(), tr(&section.title, cx));
        let button = entry(format!("/settings/{id}").into(), title.clone(), false, !whole, Some(&focus), window, cx);
        let (back, strong) = (fade(look(cx).foreground, 0.07), look(cx).foreground);
        let button = button
            .when(current, |button| button.bg(back).text_color(strong).hover(move |style| style.bg(back)).aria_selected(true).data("aria-current", "page"))
            .data("settings-section", format!("/settings/{id}"))
            .on_click(cx.listener(move |page, _, window, cx| page.choose(id.clone(), SharedString::default(), window, cx)))
            .child(div().id("icon").data("settings-icon", "").flex().flex_none().child(icon(section.icon, 16.)));
        if whole { button.child(div().min_w_0().truncate().child(title)) } else { Tooltip::text(title).focus(&focus).on(button) }
    }
}

fn result_id(row: &Row) -> SharedString {
    format!("settings-search-result-{}-{}", row.section, row.id).into()
}

/// A line of the navigation; a `bare` one holds an icon alone.
fn entry(id: SharedString, name: SharedString, marked: bool, bare: bool, focus: Option<&FocusHandle>, window: &mut Window, cx: &mut App) -> gpui_kit::base::Button {
    let button = match focus {
        Some(focus) => {
            let ring = focus_visible(focus, window).then(|| focus_ring(radius::LG, 0., -2., cx));
            gpui_kit::base::Button::new(id).track_focus(focus).accessibility_label(name).relative().rounded(radius::LG).cursor_pointer().children(ring)
        }
        None => press(id, name, radius::LG, -2., window, cx),
    };
    let look = look(cx);
    let (over, strong) = (look.surface_muted, look.foreground);
    text(button, 500, 14., 20.)
        .w_full()
        .min_w_0()
        .h(px(32.))
        .gap(px(8.))
        .map(|line| if bare { line.justify_center() } else { line.justify_start().px(px(10.)) })
        .text_color(if marked { strong } else { fade(look.text_muted, 0.8) })
        .when(marked, |line| line.bg(over))
        .hover(move |style| style.bg(over).text_color(strong))
}

/// The breadcrumb's separator: a chevron as pale as in the web, which fades it as a picture.
pub(super) fn chevron(cx: &App) -> Div {
    div().text_color(fade(look(cx).text_muted, 0.7)).child(icon("chevron-right", 14.))
}
