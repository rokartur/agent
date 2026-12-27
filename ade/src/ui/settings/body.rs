//! What the page shows of a section: whose settings these are, the keys the host generates for it, and its own rows.

use std::rc::Rc;

use ade_host::linked_hosts::Edit;
use ade_host::settings::{SettingField, add_mcp_server, remove_mcp_server};
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, FocusHandle, Role, ScrollHandle, SharedString, Task, WeakEntity, Window, div, px};
use serde_json::Value;

use super::fields::{self, Act, Ask, McpServers, Rows};
use super::hosts::HostField;
use super::layout::{COLUMN, Frame, Section as Titled, embedded, hairline, note, problem, waiting};
use super::scopes::{Scopes, host_notice, sentence};
use super::sections::{GENERAL, Section, is_replaced};
use super::{Place, SettingsPage, about, archive, chat, folder_name, general, labs, messages, others, policy, threads};
use crate::host;
use crate::i18n::tr;
use crate::look::{look, radius, text};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::{focus_ring, focus_visible};

pub(super) use super::general::restore_defaults;

impl SettingsPage {
    pub(super) fn content(&mut self, section: &Section, place: Place, selected: Option<String>, scopes: Option<Scopes>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let frame = Frame::of(window, cx);
        let remote = scopes.clone().filter(|scopes| scopes.reads.is_some());
        let held = match &place.project {
            Some(_) => self.project.as_ref().map(|(_, held, _)| held.clone()),
            None => Some(self.device.clone()),
        };
        let view = held.as_ref().and_then(|held| held.data(cx)).cloned();
        let unread = held.as_ref().and_then(|held| held.error(cx)).cloned();

        let title = tr(&section.title, cx);
        let draws_view = section.generated.is_some() || section.id == "mcp-servers";
        let failed = if !self.error.is_empty() { Some(self.error.clone()) } else { unread.clone().filter(|_| draws_view && remote.is_none()) };
        let alert = failed.map(|failed| {
            let words = policy::linked("problem words", failed.clone(), cx);
            problem(failed, cx).child(words).px(px(frame.inset)).into_any_element()
        });

        let mut strip = Vec::new();
        if !section.device {
            let choice = match &scopes {
                Some(scopes) => self.scope_menu(scopes, selected.as_deref(), window, cx),
                None => self.scope_tabs(selected.as_deref(), window, cx),
            };
            let notice = match &remote {
                Some(remote) => host_notice(remote, cx),
                None => view.as_ref().map(|view| view.notice.clone().into()),
            };
            strip.push(sentence(choice, notice, window, cx));
            strip.extend(remote.iter().flat_map(|remote| self.host_notes(remote, window, cx)).collect::<Vec<_>>());
        }

        let on = |scopes: &Scopes| scopes.pages.iter().find(|page| section.generated.as_ref().is_some_and(|title| *title == page.title)).cloned();
        let page_note = |words: String| text(div(), 400, 12., 18.).px(px(frame.inset)).text_color(look(cx).text_muted).child(words).into_any_element();
        let (mut notes, mut generated, mut empty) = (None, None, false);
        if remote.is_none() {
            let found = |view: &ade_host::settings::SettingsView| view.pages.iter().find(|page| section.generated.as_ref().is_some_and(|title| *title == page.title)).cloned();
            let own = view.as_deref().and_then(found);
            let device = self.device.data(cx).and_then(|view| found(view));
            notes = own.as_ref().or(device.as_ref().filter(|_| place.project.is_some())).and_then(|page| page.note.clone()).map(page_note);
            let mut keys = own.as_ref().map(|page| page.fields.clone()).unwrap_or_default();
            // A key only the device has is deliberately absent from the project's: it stays visible, with the value in
            // effect and nothing to change.
            if let (Some(_), Some(_), Some(device)) = (&place.project, &view, &device) {
                let only = tr("Only editable in device settings.", cx);
                let missing: Vec<SettingField> = device.fields.iter().filter(|field| !keys.iter().any(|own| own.path == field.path)).cloned().collect();
                keys.extend(missing.into_iter().map(|field| SettingField { marker: if field.locked { field.marker.clone() } else { only.to_string() }, locked: true, set_here: false, ..field }));
            }
            let there = own.is_some() || !keys.is_empty();
            let has_keys = keys.iter().any(|field| !is_replaced(field));
            empty = there && !has_keys;
            if has_keys {
                let (page, scope, of) = (cx.weak_entity(), place.project.clone(), selected.clone());
                let act: Act = {
                    let page = page.clone();
                    Rc::new(move |field, ask, window, cx| page.update(cx, |page, cx| page.act(scope.clone(), of.clone(), field, ask, window, cx)).unwrap_or(Task::ready(false)))
                };
                let overridden: Vec<_> = keys.iter().map(|field| (field.path.clone(), if place.project.is_none() { self.overrides(field, cx) } else { Vec::new() })).collect();
                let rows = Rows {
                    fields: &keys,
                    project_scope: place.project.is_some(),
                    project: selected.as_deref().map(folder_name),
                    device: device.as_ref().filter(|_| place.project.is_some()).map(|page| &page.fields[..]),
                    overrides: Box::new(move |field| overridden.iter().find(|(path, _)| *path == field.path).map(|(_, entries)| entries.clone()).unwrap_or_default()),
                    act,
                };
                // The scope is part of the rows' place: a draft typed at one scope is not the other's.
                let key: SharedString = format!("scope {}", place.project.as_deref().unwrap_or_default()).into();
                generated =
                    window.with_id(key.clone(), |window| fields::generated(rows, window, cx)).map(|rows| Titled::new(title.clone()).hidden().child(div().id(key).child(rows)).into_any_element());
            }
        } else if let Some(page) = remote.as_ref().and_then(on) {
            notes = page.note.map(page_note);
        }

        let own = match &remote {
            Some(remote) => self.remote_body(section, remote, selected.as_deref(), title.clone(), window, cx),
            None => {
                let reading = view.is_none() && unread.is_none();
                let servers = (section.id == "mcp-servers").then(|| match &view {
                    Some(view) => self.servers(view.mcp_servers.clone(), place.project.clone(), title.clone(), cx),
                    None if reading => waiting(tr("Reading settings…", cx), window, cx),
                    None => div().into_any_element(),
                });
                match servers {
                    Some(servers) => vec![servers],
                    None => {
                        let mut own = own_rows(section, &place, window, cx);
                        let known = !own.is_empty();
                        if !known && generated.is_none() && !empty && reading {
                            own.push(waiting(tr("Reading settings…", cx), window, cx));
                        }
                        if empty && !known {
                            own.push(note(tr("This page has no settings yet.", cx), window, cx).into_any_element());
                        }
                        own
                    }
                }
            }
        };
        let name: SharedString = format!("settings page {}", section.id).into();
        let gutter = px(frame.gutter);
        if section.fill {
            let line = hairline(cx);
            let top = (alert.is_some() || !strip.is_empty()).then(|| centered().flex_none().gap(px(8.)).pt(px(24.)).px(gutter).children(alert).children(strip));
            let bottom = generated.map(|rows| {
                let list = ScrollArea::plain("more", ScrollbarAxis::Vertical).max_h(gpui_kit::relative(0.4)).flex_none().border_t_1().border_color(line);
                list.child(centered().gap(px(8.)).pt(px(12.)).pb(px(16.)).px(gutter).child(rows))
            });
            return div()
                .id(name)
                .flex()
                .min_w_0()
                .min_h_0()
                .flex_1()
                .flex_col()
                .children(top)
                .child(div().id("body").track_focus(&self.body).flex().min_w_0().min_h_0().flex_1().flex_col().children(own))
                .children(bottom)
                .into_any_element();
        }
        let column = centered().id("body").track_focus(&self.body).gap(px(32.)).pt(px(24.)).pb(px(48.)).px(gutter).children(alert).children(strip).children(notes).children(generated).children(own);
        ScrollArea::plain(name, ScrollbarAxis::Vertical).track_scroll(&self.scroll).flex_1().child(column).into_any_element()
    }

    /// This device and the chat's project, while no computer is linked.
    fn scope_tabs(&self, project: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tabs = std::iter::once((tr("This device", cx), false)).chain(project.map(|project| (folder_name(project).into(), true)));
        let list: Vec<_> = tabs.collect();
        let count = list.len();
        let handles: Vec<FocusHandle> = window.use_keyed_state("scope tabs", cx, |_, cx| [cx.focus_handle(), cx.focus_handle()].to_vec()).read(cx).clone();
        let look = look(cx);
        let (border, strong_border, muted, over, strong) = (look.border, look.border_strong, look.text_muted, look.surface_muted, look.foreground);
        let keys = handles.clone();
        let tabs = list.into_iter().enumerate().map(|(index, (label, of_project))| {
            let chosen = self.project_scope == of_project || (count == 1);
            let ring = focus_visible(&handles[index], window).then(|| focus_ring(radius::MD, 1., 1., cx));
            text(gpui_kit::base::Button::new(("scope", index)), 500, 14., 20.)
                .track_focus(&handles[index])
                .accessibility_label(label.clone())
                .role(Role::Tab)
                .aria_selected(chosen)
                .relative()
                .max_w_full()
                .h(px(28.))
                .px(px(10.))
                .rounded(radius::MD)
                .border_1()
                .border_color(if chosen { strong_border } else { border })
                .text_color(if chosen { strong } else { muted })
                .when(chosen, |tab| tab.bg(over))
                .cursor_pointer()
                .hover(move |style| style.bg(over).text_color(strong))
                .on_click(cx.listener(move |page, _, _, cx| {
                    page.project_scope = of_project;
                    cx.notify();
                }))
                .child(div().min_w_0().truncate().child(label))
                .children(ring)
        });
        let tabs: Vec<_> = tabs.collect();
        div()
            .id("scope tabs")
            .role(Role::TabList)
            .aria_label(tr("Scope", cx))
            .flex()
            .min_w_0()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .on_key_down(cx.listener(move |page, event: &gpui_kit::KeyDownEvent, window, cx| {
                let Some(at) = keys[..count].iter().position(|tab| tab.is_focused(window)).filter(|_| count > 1) else { return };
                let to = match event.keystroke.key.as_str() {
                    "left" => (at + count - 1) % count,
                    "right" => (at + 1) % count,
                    "home" => 0,
                    "end" => count - 1,
                    _ => return,
                };
                cx.stop_propagation();
                keys[to].focus(window, cx);
                page.project_scope = to == 1;
                cx.notify();
            }))
            .children(tabs)
            .into_any_element()
    }

    fn servers(&self, servers: Vec<ade_host::settings::McpEntry>, project: Option<String>, title: SharedString, cx: &mut Context<Self>) -> AnyElement {
        let (page, of) = (cx.weak_entity(), project.clone());
        let add = {
            let page = page.clone();
            move |name: String, target: String, _: &mut Window, cx: &mut App| {
                let project = project.clone();
                let change = host::blocking(move |app| add_mcp_server(app.state(), project, name, target), cx);
                written(&page, change, cx)
            }
        };
        let remove = move |at: usize, _: &mut Window, cx: &mut App| {
            let project = of.clone();
            let change = host::blocking(move |app| remove_mcp_server(app.state(), project, at), cx);
            written(&page, change, cx).detach();
        };
        Titled::new(title).hidden().child(McpServers { servers, locked: String::new(), add: Rc::new(add), remove: Rc::new(remove) }).into_any_element()
    }

    /// The section as other computers have it.
    fn remote_body(&mut self, section: &Section, remote: &Scopes, selected: Option<&str>, title: SharedString, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let reads = remote.reads.as_deref().unwrap_or_default();
        // One computer's own list or map: several at once have no value to show for all of them.
        let one_only = section.generated.as_deref() == Some("Environment") || section.id == "mcp-servers";
        let change = {
            let (page, scopes) = (cx.weak_entity(), remote.clone());
            move |field: Option<&HostField>, edit: Edit, cx: &mut App| page.update(cx, |page, cx| page.change_hosts(&scopes, field, edit, cx)).unwrap_or(Task::ready(false))
        };
        let mut body = Vec::new();
        if one_only && reads.len() > 1 {
            body.push(self.host_scope_notice("Choose one computer: each has its own list here.", remote, selected, window, cx));
        } else if section.id == "mcp-servers" {
            if let Some(settings) = reads.first().and_then(|read| read.settings()) {
                let names: Vec<String> = settings.mcp_servers.iter().map(|server| server.name.clone()).collect();
                let (add, remove) = (change.clone(), change);
                let list = McpServers {
                    servers: settings.mcp_servers.clone(),
                    locked: settings.mcp_locked.clone(),
                    add: Rc::new(move |name, target, _, cx| add(None, Edit::AddServer { name, target }, cx)),
                    remove: Rc::new(move |at, _, cx| remove(None, Edit::RemoveServer { name: names[at].clone() }, cx).detach()),
                };
                body.push(Titled::new(title).hidden().child(list).into_any_element());
            }
        } else if let Some(page) = remote.pages.iter().find(|page| section.generated.as_ref().is_some_and(|title| *title == page.title)) {
            let act = move |field: &HostField, ask: Ask, _: &mut Window, cx: &mut App| {
                let path = field.field.path.clone();
                match ask {
                    Ask::Set(value) => change(Some(field), Edit::Set { path, value: value.unwrap_or(Value::Null) }, cx),
                    Ask::Type(typed) => change(Some(field), Edit::Type { path, typed }, cx),
                    Ask::ResetOverride | Ask::OpenProject(_) => Task::ready(false),
                }
            };
            let key: SharedString = format!("scope {}", remote.value).into();
            let rows = fields::of_hosts(&page.fields, reads.iter().any(|read| read.target.project.is_some()), Rc::new(act));
            body.extend(rows.map(|rows| Titled::new(title).hidden().child(div().id(key).child(rows)).into_any_element()));
        } else if reads.iter().all(|read| read.answer.is_some()) {
            body.push(self.host_scope_notice("Nothing here can be changed on another computer.", remote, selected, window, cx));
        }
        // What General keeps is this window's own, whichever computer the rest of the page edits.
        if section.id == GENERAL {
            body.extend(general::device(true, window, cx));
        }
        body
    }
}

fn written(page: &WeakEntity<SettingsPage>, change: Task<Result<(), String>>, cx: &mut App) -> Task<bool> {
    page.update(cx, |page, cx| page.write(change, cx)).unwrap_or(Task::ready(false))
}

fn centered() -> gpui_kit::Div {
    div().flex().w_full().max_w(px(COLUMN)).flex_col().mx_auto()
}

/// What a page that scrolls by itself has under it, two fifths of its height at most.
fn below(rows: Vec<AnyElement>, window: &mut Window, cx: &mut App) -> AnyElement {
    let (line, frame) = (hairline(cx), Frame::of(window, cx));
    // No scrollbar is drawn over what else is under the page.
    let scroll = window.use_keyed_state("below", cx, |_, _| ScrollHandle::new()).read(cx).clone();
    super::layout::scrolls(&scroll, window, cx);
    let list =
        ScrollArea::plain("below", ScrollbarAxis::Vertical).track_scroll(&scroll).max_h(gpui_kit::relative(0.4)).flex_none().w_full().max_w(px(COLUMN)).mx_auto().border_t_1().border_color(line);
    list.child(div().flex().flex_col().gap(px(8.)).pt(px(12.)).pb(px(16.)).px(px(frame.gutter)).children(rows)).into_any_element()
}

/// The section's own rows.
fn own_rows(section: &Section, place: &Place, window: &mut Window, cx: &mut Context<SettingsPage>) -> Vec<AnyElement> {
    let title = tr(&section.title, cx);
    let whole = |body: AnyElement| vec![embedded(title.clone(), body)];
    let locked = place.project.is_some();
    match &*section.id {
        GENERAL => {
            let mut rows = general::device(locked, window, cx);
            rows.push(others::agent_defaults("general", locked, place, window, cx));
            rows
        }
        "chat" => chat::rows(place, window, cx),
        "threads" => threads::rows(place, window, cx),
        "archive" => archive::rows(window, cx),
        "labs" => labs::rows(place, window, cx),
        "about" => about::rows(place, window, cx),
        "open-source-licenses" => about::licenses(window, cx),
        "appearance" => vec![crate::ui::appearance::settings_page(place, window, cx), below(messages::rows(place, window, cx), window, cx)],
        "background" => super::background::rows(place, window, cx),
        "keybindings" => vec![window.use_keyed_state("keybindings page", cx, crate::ui::keys::settings::KeysPage::new).into_any_element()],
        "snap-shot" => super::snapshots::rows(place, window, cx),
        "bots" => super::bots::rows(window, cx),
        "projects" => super::projects::rows(title.clone(), place, window, cx),
        "voice" | "providers" | "devices" | "scheduled-tasks" | "source-control" | "connections" | "access" => whole(others::page(place, window, cx)),
        "tools" | "diagnostics" | "diagnostics-details" | "secrets" | "browser" => vec![others::page(place, window, cx)],
        _ => Vec::new(),
    }
}
