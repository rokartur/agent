//! The strip of the right panel and what it shows without a tab, after T3 Code's `RightPanelTabs` (MIT,
//! `web/public/licenses/t3-code-MIT.txt`).

use std::rc::Rc;

use ade_core::layout::Tab;
use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, KeyDownEvent, MouseButton, Role, ScrollHandle, SharedString, Window, div, point, px};

use super::layout::{Group, Id, Region};
use super::view::title;
use crate::i18n::tr;
use crate::look::page::{self, length};
use crate::look::{fade, look, radius, title_height};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dropdown_menu::dropdown_menu;
use crate::ui::kit::file_glyph::file_glyph;
use crate::ui::kit::menu::Item;
use crate::ui::kit::strip::Strip;
use crate::ui::kit::surface::accent;
use crate::ui::kit::{dialog, focus_ring, focus_visible, overlay, tooltip};
use crate::ui::nav::{Go, go};
use crate::ui::navigation::is_scratch;
use crate::ui::tabs::Status;
use crate::ui::workspace::Workspace;
use crate::ui::{browser, data, keys};

/// Something the panel can open: a row of the plus menu and of the empty panel, `key` its letter in both.
pub struct PanelItem {
    pub label: &'static str,
    pub icon: &'static str,
    pub key: &'static str,
    pub off: Option<Off>,
    pub go: Rc<dyn Fn(&mut Window, &mut App)>,
}

/// Why it cannot be opened now, in the menu and in the empty panel.
#[derive(Clone, Copy)]
pub struct Off {
    pub menu: &'static str,
    pub empty: &'static str,
}

const NO_REPOSITORY: Off = Off { menu: "Diff is only available for threads in Git repositories.", empty: "Available for Git repositories." };
const NO_FORGE: Off = Off { menu: "Pull requests are only available for projects on this computer.", empty: "Available for projects on this computer." };
const NO_LINKS: Off = Off { menu: "Linked items are only available for projects on this computer.", empty: "Available for projects on this computer." };
const NO_MESSAGE: Off = Off { menu: "Side chats start after the first message.", empty: "Available after the first message." };

/// Moves the tabs by three quarters of what is seen of them.
fn step(handle: &ScrollHandle, by: f32) {
    let seen = handle.bounds().size.width;
    let left = -handle.offset().x + (seen * 0.75).max(px(120.)) * by;
    handle.set_offset(point(-left.clamp(px(0.), handle.max_offset().x), px(0.)));
}

impl Workspace {
    pub fn panel_items(&self) -> Vec<PanelItem> {
        let Some(chat) = self.chat() else { return Vec::new() };
        let id = chat.id.clone();
        let item = |label, icon, key, off: Option<Off>, to: Go| PanelItem { label, icon, key, off, go: Rc::new(move |window: &mut Window, cx: &mut App| go(to.clone(), window, cx)) };
        let here = data::is_local_project(chat) && chat.remote_host.is_none() && chat.remote_cwd.is_none();
        let mut items = vec![
            item("Browser", "globe", "B", None, Go::BrowserTab { url: None, profile: None }),
            item("Terminal", "square-terminal", "T", None, Go::Terminal { owner: Some(id.clone()), panel: true }),
            item("Files", "files", "F", None, Go::Command("ade::ShowFiles".into())),
            item("Diff", "file-diff", "D", is_scratch(&chat.project).then_some(NO_REPOSITORY), Go::Tab(Tab::Diff)),
            item("Pull request", "git-pull-request", "P", (!here).then_some(NO_FORGE), Go::Tab(Tab::PullRequest { session: id.clone() })),
            item("Linked items", "link", "L", (!here).then_some(NO_LINKS), Go::Tab(Tab::LinkedItems { session: id.clone() })),
        ];
        if ade_host::features::phones() {
            items.push(item("Device", "smartphone", "M", None, Go::FloatDevice(false)));
        }
        items.push(item("Subagents", "bot", "A", None, Go::Tab(Tab::Subagents { session: id })));
        if chat.side_parent.is_none() && chat.private.is_none() {
            items.push(item("Side chat", "side-chat", "S", chat.pristine.then_some(NO_MESSAGE), Go::Command("ade::SideChat".into())));
        }
        items
    }

    /// The tabs of a group in the right dock. The first one stands in the window's title row and ends with the plus.
    pub(super) fn panel_strip(&self, group: &Group, first: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let id = group.id;
        let scroll = window.use_keyed_state(("strip-scroll", id), cx, |_, _| (ScrollHandle::new(), None::<(usize, usize, bool)>));
        let (handle, revealed) = scroll.read(cx).clone();
        let (hidden, most) = (-handle.offset().x, handle.max_offset().x);
        // The buttons at the end of the strip come once it is too long, and leave less room for the tab.
        let shown = (group.active, group.tabs.len(), most > px(1.));
        if revealed != Some(shown) {
            // The last one brings the plus after it along.
            handle.scroll_to_item(if first && group.active + 1 == group.tabs.len() { group.tabs.len() } else { group.active });
            scroll.update(cx, |scroll, _| scroll.1 = Some(shown));
        }
        let (before, after) = (hidden > px(1.), hidden < most - px(1.));
        let background = look(cx).background;
        let mut tabs =
            div().id(("strip", id)).data("strip", id).role(Role::TabList).relative().flex().min_w_0().items_center().gap(page::px(4.)).h(page::px(40.)).overflow_x_scroll().track_scroll(&handle);
        for index in 0..group.tabs.len() {
            tabs = tabs.child(self.tab(group, index, Region::Right, window, cx));
        }
        if first {
            tabs = tabs.children(self.panel_menu(cx));
        }
        // What is out of sight follows from the widths, which this frame finds. It is a child too, so it comes after the
        // tabs, which are scrolled to by their place.
        let tabs = tabs.on_prepaint({
            let handle = handle.clone();
            move |_, window, _| {
                if handle.max_offset().x != most {
                    window.request_animation_frame();
                }
            }
        });
        let boxes = self.boxes.clone();
        // Outside the strip's own scrolling, which would move the measure along.
        let seen = div()
            .relative()
            .flex()
            .min_w_0()
            .on_prepaint(move |bounds, _, _| boxes.borrow_mut().entry(id).or_default().strip = bounds)
            .child(tabs)
            .when(before, |seen| seen.child(Strip::fade(background, 24., false)))
            .when(after, |seen| seen.child(Strip::fade(background, 24., true)));
        let this = cx.entity_id();
        let chevron = |name: &'static str, glyph: &'static str, by: f32, on: bool, cx: &App| {
            let handle = handle.clone();
            Button::new(glyph).size_of(Size::Sm).variant(Variant::Ghost).size(page::px(24.)).min_h_0().p_0().icon(glyph, length(16.)).disabled(!on).name(tr(name, cx)).tooltip(tr(name, cx)).on_click(
                move |_, _, cx| {
                    step(&handle, by);
                    cx.notify(this);
                },
            )
        };
        let ends = (most > px(1.)).then(|| {
            div()
                .id(("strip-ends", id))
                .role(Role::Group)
                .aria_label(tr("Scroll panel tabs", cx))
                .flex()
                .flex_none()
                .items_center()
                .gap(page::px(2.))
                .child(chevron("Scroll tabs left", "chevron-left", -1., before, cx))
                .child(chevron("Scroll tabs right", "chevron-right", 1., after, cx))
        });
        div().flex().flex_1().min_w_0().items_center().gap(page::px(4.)).child(seen).children(ends).into_any_element()
    }

    /// The icon of a tab, which turns into the button that closes it under the pointer.
    pub(super) fn tab_mark(&self, tab: &Tab, label: &SharedString, status: &Status, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let previewed = self.previewed(tab);
        let glyph = match (tab, &previewed) {
            (_, Some(path)) => file_glyph(path, cx),
            _ => icon(status.icon.unwrap_or(super::view::tab_icon(tab)), length(12.)).into_any_element(),
        };
        let colors = look(cx);
        let turn = status.reader.as_ref().map(SharedString::as_str);
        let dot = match turn {
            _ if status.working => Some((colors.text_muted, "Agent working")),
            Some("Working") => Some((colors.text_muted, "Agent working")),
            Some("Needs approval") => Some((colors.info, "Needs approval")),
            Some("Needs your input") => Some((colors.info, "Needs your input")),
            _ => None,
        };
        let dot = dot.map(|(color, says)| div().id("working").role(Role::Image).aria_label(tr(says, cx)).absolute().top(page::px(0.)).right(page::px(0.)).size(page::px(6.)).rounded_full().bg(color));
        let place = div().relative().flex().flex_none().items_center().justify_center().size(page::px(16.)).rounded(radius::SM);
        if !super::selection::closable(tab) {
            return place.child(glyph).children(dot).into_any_element();
        }
        let hover = colors.surface_muted;
        let focus = self.chip(&format!("close {}", super::layout::tab_key(tab)), cx).tab_stop(false);
        let seen = focus_visible(&focus, window);
        let closed = tab.clone();
        place
            .id("close")
            .track_focus(&focus)
            .role(Role::Button)
            .aria_label(format!("{} {label}", tr("Close", cx)))
            .cursor_pointer()
            .hover(move |button| button.bg(hover))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |workspace, _, window, cx| {
                cx.stop_propagation();
                workspace.request_close(vec![closed.clone()], window, cx);
            }))
            .child(div().relative().when(seen, |glyph| glyph.opacity(0.)).group_hover("tab", |glyph| glyph.opacity(0.)).child(glyph).children(dot))
            .child(div().absolute().inset_0().flex().items_center().justify_center().when(!seen, |cross| cross.opacity(0.)).group_hover("tab", |cross| cross.opacity(1.)).child(icon("x", length(12.))))
            .when(seen, |button| button.child(focus_ring(radius::SM, 0., 0., cx)))
            .into_any_element()
    }

    /// The panel without a tab: what it can open, each at the press of its letter.
    pub(super) fn launcher(&self, group: Id, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let items = self.panel_items();
        let ground = self.chip("launcher", cx);
        let pointed = window.use_keyed_state(("launcher", group), cx, |_, _| None::<&'static str>);
        let rows: Vec<_> = items.iter().map(|item| self.chip(&format!("launcher {}", item.key), cx)).collect();
        let focused = rows.iter().position(|row| row.is_focused(window)).map(|row| items[row].key);
        let lit = focused.or(*pointed.read(cx));
        let colors = look(cx);
        let (foreground, muted, over) = (colors.foreground, colors.text_muted, fade(accent(colors), 0.6));
        let cap = |key: &'static str| {
            let cap = div().flex().flex_none().items_center().justify_center().h(page::px(20.)).min_w(page::px(20.)).px(page::px(4.)).rounded(radius::SM);
            page::text(cap, 500, 12., 16.).text_color(muted).bg(fade(foreground, 0.07)).child(key)
        };
        let profiles = browser::profiles(cx);
        let choices: Vec<_> = items.iter().zip(&rows).filter(|(item, _)| item.off.is_none()).map(|(item, row)| (item.key, row.clone(), item.go.clone())).collect();
        let heading = page::text(div(), 500, 14., 20.).id("heading").mb(page::px(12.)).text_center().role(Role::Heading).child(tr("Open a surface", cx));
        let listed = items.iter().zip(&rows).map(|(item, focus)| {
            let several = item.key == "B" && profiles.len() > 1;
            let row = div()
                .id(item.key)
                .track_focus(focus)
                .role(Role::Button)
                .aria_label(tr(item.label, cx))
                .relative()
                .flex()
                .w_full()
                .items_center()
                .h(page::px(32.))
                .px(page::px(10.))
                .gap(page::px(10.))
                .rounded(radius::LG)
                .child(icon(item.icon, length(16.)))
                .child(div().flex_1().min_w_0().truncate().when(several, |name| name.pr(page::px(28.))).child(tr(item.label, cx)))
                .child(cap(item.key))
                .when(focus_visible(focus, window), |row| row.child(focus_ring(radius::LG, 0., 0., cx)));
            if let Some(off) = item.off {
                return tooltip::tip(row.aria_disabled(true).opacity(0.5), tr(off.empty, cx)).into_any_element();
            }
            let (go, key, pointed) = (item.go.clone(), item.key, pointed.clone());
            let row = row
                .cursor_pointer()
                .when(lit == Some(key), |row| row.bg(over))
                .hover(move |row| row.bg(over))
                .on_hover(move |inside, _, cx| {
                    pointed.update(cx, |pointed, cx| {
                        *pointed = inside.then_some(key);
                        cx.notify();
                    });
                })
                .on_click(move |_, window, cx| go(window, cx));
            div().relative().child(row).when(several, |place| place.child(self.launcher_profiles(cx))).into_any_element()
        });
        let list = div().flex().flex_col().gap(page::px(2.)).children(listed);
        page::text(div(), 400, 14., 20.)
            .id("launcher")
            .track_focus(&ground)
            .role(Role::Group)
            .aria_label(tr("Open a surface", cx))
            .data("surface-launcher-keys", choices.iter().map(|(key, ..)| *key).collect::<String>())
            .flex()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .overflow_y_scroll()
            .px(page::px(24.))
            .pb(title_height())
            .text_color(foreground)
            .on_key_down(cx.listener(move |_, event: &KeyDownEvent, window, cx| {
                let modifiers = event.keystroke.modifiers;
                if modifiers.platform || modifiers.control || modifiers.alt || choices.is_empty() {
                    return;
                }
                let at = choices.iter().position(|(key, row, _)| if ground.is_focused(window) { lit == Some(*key) } else { row.is_focused(window) });
                if at.is_none() && !ground.is_focused(window) {
                    return;
                }
                let last = choices.len() - 1;
                let next = match event.keystroke.key.as_str() {
                    "down" | "right" => at.map_or(0, |at| if at == last { 0 } else { at + 1 }),
                    "up" | "left" => at.map_or(last, |at| if at == 0 { last } else { at - 1 }),
                    "enter" => {
                        if let Some(at) = at.filter(|_| ground.is_focused(window)) {
                            cx.stop_propagation();
                            choices[at].2(window, cx);
                        }
                        return;
                    }
                    _ => return,
                };
                cx.stop_propagation();
                choices[next].1.focus(window, cx);
                cx.notify();
            }))
            .child(div().w_full().max_w(page::px(320.)).py(page::px(24.)).child(heading).child(list))
            .into_any_element()
    }

    fn launcher_profiles(&self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let name = tr("Open browser in a profile", cx);
        let menu = dropdown_menu("launcher-profiles")
            .trigger(move |trigger| {
                Button::new("open")
                    .track_focus(&trigger.focus)
                    .size_of(Size::Sm)
                    .variant(Variant::Ghost)
                    .size(page::px(24.))
                    .min_h_0()
                    .p_0()
                    .icon("chevron-down", length(14.))
                    .name(name)
                    .expanded(trigger.open)
            })
            .content(move |items, _, cx| items.max_w(px(224.)).items(Workspace::profile_rows(&this, cx)));
        div().absolute().right(page::px(32.)).top(page::px(4.)).child(menu).into_any_element()
    }

    pub(super) fn is_launcher(&self) -> bool {
        self.is_open(Region::Right)
            && self.chat().is_some()
            && self.panes.as_ref().and_then(|panes| panes.right.as_ref()).is_some_and(|dock| dock.node.groups().iter().all(|group| group.tabs.is_empty()))
    }

    /// The letter of something the empty panel offers, pressed where nothing takes typing.
    pub fn launcher_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        const TYPING: [&str; 6] = ["Input", "Composer", "Terminal", "Editor", "Browser", "Select"];
        let modifiers = event.keystroke.modifiers;
        if modifiers.platform || modifiers.control || modifiers.alt || event.is_held || keys::taken(cx) || self.is_covered() || !self.is_launcher() {
            return false;
        }
        if dialog::any_open(window, cx) || overlay::any_open(window, cx) || window.context_stack().iter().any(|context| TYPING.iter().any(|name| context.contains(name))) {
            return false;
        }
        let Some(item) = self.panel_items().into_iter().find(|item| item.off.is_none() && item.key.eq_ignore_ascii_case(&event.keystroke.key)) else { return false };
        // The workspace is being updated now, and what opens updates it.
        window.defer(cx, move |window, cx| (item.go)(window, cx));
        true
    }

    /// The name of the panel for a screen reader.
    pub(super) fn panel_name(&self, shown: Option<&Tab>, cx: &App) -> SharedString {
        let name = tr("Workspace panel", cx);
        match shown {
            Some(tab) => format!("{name}: {}", self.tab_label(tab, cx)).into(),
            None => name,
        }
    }

    pub(super) fn tab_label(&self, tab: &Tab, cx: &App) -> SharedString {
        let said = self.tabs.get(&super::layout::tab_key(tab)).and_then(|open| open.status.as_ref()).and_then(|status| status.read(cx).title.clone());
        match (said, tab) {
            (Some(title), _) if !title.is_empty() => title,
            (_, Tab::Lane { .. }) => self.place(tab).map_or_else(|| tr("Session", cx), |session| session.title.clone().into()),
            _ => title(tab, cx),
        }
    }

    /// A row for each browser profile, which opens a tab in it.
    pub(crate) fn profile_rows(this: &gpui_kit::WeakEntity<Workspace>, cx: &App) -> Vec<Item> {
        let rows = browser::profiles(cx).into_iter().map(|(id, name)| {
            let this = this.clone();
            Item::new(name).min_h(px(28.)).on_select(move |window, cx| {
                let _ = this.update(cx, |workspace, cx| workspace.browser_tab(None, Some(id.clone()), window, cx));
            })
        });
        rows.collect()
    }
}
