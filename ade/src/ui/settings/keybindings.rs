//! Settings → Keybindings, after T3 Code's KeybindingsSettings.tsx at 3f4e5a2: every rule of keybindings.json and every
//! command, grouped and searchable, each editable in place (its key recorded, its when condition typed) with the
//! commands the key would collide with, Reset to default, Unassign and Remove, a new keybinding, and the file itself
//! (`keys-settings.tsx`, `settings-keybindings.tsx`).
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::component::input::{Escape, InputEvent};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, FocusHandle, Role, SharedString, Subscription, Window, div, px};

use super::Place;
use super::layout::{Group, Row, Section, glyph_button, hover_group};
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, text};
use crate::prefs;
use crate::ui::icons::icon;
use crate::ui::keys::rules::{self, Context, Document, Edit, KeyState};
use crate::ui::keys::settings_model::{self as model, KeyRow};
use crate::ui::keys::{self, Command, Recorded, Recording, file};
use crate::ui::kit::badge::Badge;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dropdown_menu::dropdown_menu;
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::kbd::Kbd;
use crate::ui::kit::menu::Item;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::switch::Switch;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::kit::tooltip::Tooltip;

/// A row's key and condition as the editor has them; the row's own until changed.
#[derive(Clone, Debug, Default, PartialEq)]
struct Draft {
    key: String,
    when: String,
}

/// The id of the row a new keybinding is drafted in.
const NEW: &str = "new";

struct Page {
    search: Entity<InputState>,
    /// The rows of the rules they were built from: building them takes a frame.
    rows: Option<(Rc<KeyState>, Rc<Vec<KeyRow>>)>,
    drafts: HashMap<SharedString, Draft>,
    adding: bool,
    /// As in T3 Code, a new keybinding names no command until one is picked.
    command: Option<Command>,
    saving: Option<SharedString>,
    recording: Option<(SharedString, FocusHandle, Recording)>,
    _typed: Subscription,
}

/// The state and the window's context the rows were drawn with.
#[derive(Clone)]
struct Now {
    page: Entity<Page>,
    state: Rc<KeyState>,
    context: &'static Context,
    rows: Rc<Vec<KeyRow>>,
    read_only: bool,
}

/// An unassigned row starts empty under its default condition, which a new key there takes, as in T3 Code.
fn baseline(row: Option<&KeyRow>) -> Draft {
    match row {
        None => Draft::default(),
        Some(row) if row.unassigned => Draft { key: String::new(), when: row.default.as_ref().map(|(_, when)| when.clone()).unwrap_or_default() },
        Some(row) => Draft { key: row.key.clone(), when: row.when.clone() },
    }
}

/// What is wrong with a draft, as the editor says it under the row, and whether it keeps it from being saved.
fn problem(rows: &[KeyRow], command: &str, draft: &Draft, mac: bool, cx: &App) -> Option<(bool, String)> {
    if let Some(invalid) = rules::when_error(&draft.when) {
        return Some((true, tr(invalid, cx).to_string()));
    }
    let when = rules::parse_when(&draft.when);
    let unknown = model::unknown_conditions(when.as_ref());
    let unknown = (!unknown.is_empty()).then(|| unknown_text(&unknown));
    if draft.key.trim().is_empty() {
        return unknown.map(|text| (false, text));
    }
    let stroke = match rules::parse_key(&draft.key, mac) {
        Ok(stroke) => stroke,
        Err(error) => return Some((true, error)),
    };
    let conflicts = model::conflicts(rows, command, &stroke, when.as_ref(), mac);
    let said: Vec<_> = unknown.into_iter().chain((!conflicts.is_empty()).then(|| conflict_text(&conflicts))).collect();
    (!said.is_empty()).then(|| (false, said.join(" ")))
}

fn unknown_text(names: &[&str]) -> String {
    format!("Unknown condition{}: {}", if names.len() == 1 { "" } else { "s" }, names.join(", "))
}

fn conflict_text(titles: &[SharedString]) -> String {
    let shown = titles.iter().take(3).map(SharedString::to_string).collect::<Vec<_>>().join(", ");
    format!("Conflicts with {shown}{}.", if titles.len() > 3 { ", and more" } else { "" })
}

impl Now {
    fn draft(&self, row: Option<&KeyRow>, cx: &App) -> Draft {
        self.page.read(cx).drafts.get(&id_of(row)).cloned().unwrap_or_else(|| baseline(row))
    }

    fn write(&self, row: Option<&KeyRow>, change: impl FnOnce(&mut Draft), cx: &mut App) {
        let mut draft = self.draft(row, cx);
        change(&mut draft);
        self.page.update(cx, |page, cx| {
            page.drafts.insert(id_of(row), draft);
            cx.notify();
        });
    }

    fn update(&self, change: impl FnOnce(&mut Page), cx: &mut App) {
        self.page.update(cx, |page, cx| {
            change(page);
            cx.notify();
        });
    }

    fn apply(&self, id: SharedString, edit: impl Fn(&KeyState) -> Edit + Send + 'static, saves: bool, window: &mut Window, cx: &mut App) {
        self.update(|page| page.saving = Some(id.clone()), cx);
        let (saved, page) = (file::edit(edit, self.context, cx), self.page.clone());
        window
            .spawn(cx, async move |cx| {
                let saved = saved.await;
                let _ = cx.update(|window, cx| {
                    page.update(cx, |page, cx| {
                        page.saving = None;
                        if saved.is_ok() {
                            page.drafts.remove(&id);
                            if id == NEW {
                                (page.adding, page.command) = (false, None);
                            }
                        }
                        cx.notify();
                    });
                    if let Err(error) = saved {
                        let (title, words) = if saves { ("Unable to save keybinding", "The keybinding was not saved.") } else { ("Unable to remove keybinding", "The keybinding was not removed.") };
                        let words = if error.is_empty() { tr(words, cx) } else { error.into() };
                        toast_stack::show(Toast::error(tr(title, cx)).description(words), window, cx);
                    }
                });
            })
            .detach();
    }

    fn save(&self, row: Option<&KeyRow>, command: &Command, window: &mut Window, cx: &mut App) {
        let draft = self.draft(row, cx);
        let input = rules::Input { command: command.clone(), key: draft.key, when: draft.when };
        let (row, context, id) = (row.cloned(), self.context, id_of(row));
        let edit = move |now: &KeyState| match &row {
            Some(row) => row.save(now, context, &input),
            None => rules::upsert(now, context, &input, None),
        };
        self.apply(id, edit, true, window, cx);
    }

    /// The key pressed next is the draft's. Escape, and backspace that records nothing, stop it and put the row's own key
    /// back, as T3 Code's Escape in its key field does.
    fn record(&self, row: Option<&KeyRow>, focus: FocusHandle, window: &mut Window, cx: &mut App) {
        let (now, row, id, mac) = (self.clone(), row.cloned(), id_of(row), self.context.mac);
        focus.focus(window, cx);
        let recording = keys::record(window, cx, move |recorded, _, cx| {
            let key = match recorded {
                // In T3 Code's words; None for a key no rule can name, which changes nothing.
                Recorded::Key(key) => rules::parse_key(&key, mac).ok().map(|stroke| rules::t3_key(&stroke, mac)),
                Recorded::Cleared | Recorded::Cancelled => Some(baseline(row.as_ref()).key),
            };
            if let Some(key) = key {
                now.write(row.as_ref(), |draft| draft.key = key, cx);
            }
            // Dropped after this call, which it owns.
            let page = now.page.clone();
            cx.defer(move |cx| {
                page.update(cx, |page, cx| {
                    page.recording = None;
                    cx.notify();
                })
            });
        });
        self.update(|page| page.recording = Some((id, focus, recording)), cx);
    }
}

fn id_of(row: Option<&KeyRow>) -> SharedString {
    row.map_or_else(|| NEW.into(), |row| row.id.clone())
}

/// A key as T3 Code's KeybindingPill draws it: a cap for each part, in the words of the window's hints.
fn caps(key: &str, mac: bool) -> Option<AnyElement> {
    let stroke = rules::parse_key(key, mac).ok()?;
    Some(div().flex().items_center().gap(px(2.)).children(rules::label_parts(&stroke, mac).into_iter().map(Kbd::text)).into_any_element())
}

/// A key as the editor names it to assistive tech: the hint's words.
fn spoken(key: &str, mac: bool) -> String {
    rules::parse_key(key, mac).map(|stroke| rules::label(&stroke, mac)).unwrap_or_default()
}

/// Opens keybindings.json, and says so in a toast when it cannot.
pub fn open_file(window: &mut Window, cx: &mut App) {
    let opened = file::open(cx);
    window
        .spawn(cx, async move |cx| {
            if let Err(error) = opened.await {
                let words = if error.is_empty() { "The keybindings file was not opened.".into() } else { error };
                let _ = cx.update(|window, cx| toast_stack::show(Toast::error("Unable to open keybindings file").description(words), window, cx));
            }
        })
        .detach();
}

pub(super) fn rows(_: &Place, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    // Read again: the file may have been saved while the host could not watch it.
    window.use_keyed_state("reload", cx, |_, cx| cx.defer(file::reload));
    let held = file::held(cx);
    let path = held.data(cx).map(|file| file.path.clone()).filter(|path| !path.is_empty()).unwrap_or_else(|| "~/.agents/app/keybindings.json".into());
    let Some(state) = keys::state(cx) else { return Vec::new() };
    let context = keys::context(cx);
    let page = window.use_keyed_state("keybindings", cx, |window, cx| {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search keybindings", cx)));
        let typed = cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Page { search, rows: None, drafts: HashMap::new(), adding: false, command: None, saving: None, recording: None, _typed: typed }
    });
    // Leaving the button that records stops it.
    if page.read(cx).recording.as_ref().is_some_and(|(_, focus, _)| !focus.is_focused(window)) {
        page.update(cx, |page, _| page.recording = None);
    }
    let rows = match &page.read(cx).rows {
        Some((of, rows)) if Rc::ptr_eq(of, &state) => rows.clone(),
        _ => {
            let rows = Rc::new(model::rows(&state, context));
            page.update(cx, |page, _| page.rows = Some((state.clone(), rows.clone())));
            rows
        }
    };
    let broken = matches!(state.document, Document::Broken(_));
    let now = Now { page: page.clone(), state, context, rows, read_only: broken };

    let mut parts = vec![head(&now, path.into(), window, cx)];
    if page.read(cx).adding {
        parts.push(new_row(&now, window, cx));
    }
    let query = page.read(cx).search.read(cx).value();
    let groups = model::groups(model::filter((*now.rows).clone(), &query, context.mac));
    if groups.is_empty() {
        let words = text(div(), 400, 14., 20.).px(px(16.)).py(px(48.)).text_center().text_color(look(cx).text_secondary).child(tr("No keybindings match your search.", cx));
        parts.push(Group::new().child(words).into_any_element());
    }
    for group in groups {
        let id = format!("keybindings-{}", group.title.to_lowercase().replace(" & ", "-"));
        let rows: Vec<_> = group.rows.iter().map(|row| div().id(row.id.clone()).child(window.with_id(row.id.clone(), |window| key_row(&now, row, window, cx))).into_any_element()).collect();
        parts.push(Section::new(tr(group.title, cx)).id(id).child(Group::new().children(rows)).into_any_element());
    }
    parts
}

fn head(now: &Now, path: SharedString, window: &mut Window, cx: &mut App) -> AnyElement {
    let page = now.page.read(cx);
    let (search, adding) = (page.search.clone(), page.adding);
    let idle = page.saving.is_none() && page.recording.is_none() && !adding && page.drafts.is_empty();
    let title = tr("Use ADE navigation shortcuts", cx);
    let words = "Press {keys} with J to search sessions, G to choose a workspace, or B to choose a branch. Custom shortcuts take priority.";
    let switch = Switch::new("switch", prefs::get(cx).ade_navigation_keys).name(title.clone()).disabled(!idle).on_change(|on, _, cx| prefs::change(cx, |prefs| prefs.ade_navigation_keys = on));
    let keys = if now.context.mac { "⌘⇧" } else { "Ctrl+Shift" };
    let navigation = Row::new(title).id("ade-navigation-keys").description(tr_with(words, &[("keys", &keys)], cx)).control(switch);

    let (warning, secondary) = (look(cx).warning, look(cx).text_secondary);
    let issues = now.state.issues();
    let problems = (!issues.is_empty()).then(|| {
        let more = issues.len().saturating_sub(3);
        let more = (more > 0).then(|| div().child(tr_with("{count} more problems.", &[("count", &more)], cx)));
        let lines = issues.iter().take(3).map(|issue| div().child(issue.message.clone()));
        text(div(), 400, 14., 20.).id("issues").role(Role::Alert).px(px(12.)).text_color(warning).children(lines).children(more)
    });
    let old = "Agent 0.1.138 and older read only a key or null for each command: while keybindings.json holds rules with conditions, they keep their default keys.";
    let old = (!now.read_only && !rules::old_agent_reads(&now.state.document)).then(|| text(div(), 400, 12., 16.).id("old").role(Role::Status).px(px(12.)).text_color(secondary).child(tr(old, cx)));

    let look = look(cx);
    let (muted, strong) = (look.text_muted, look.foreground);
    let focused = gpui_kit::Focusable::focus_handle(search.read(cx), cx).is_focused(window);
    let typed = search.clone();
    let name = tr("Search keybindings", cx);
    let field = div()
        .flex()
        .h(px(32.))
        .min_w_0()
        .flex_1()
        .items_center()
        .gap(px(8.))
        .rounded(radius::CONTROL)
        .border_1()
        .border_color(if focused { look.ring } else { gpui_kit::transparent_black() })
        .when(!focused, |field| field.hover(|style| style.border_color(look.border_strong)))
        .bg(look.control_surface)
        .px(px(10.))
        .child(div().flex_none().text_color(if focused { strong } else { muted }).child(icon("search", 16.)))
        .child(Input::new(&search, name).w_full().min_h(px(0.)).h(px(20.)).p(px(0.)).border_0().bg(gpui_kit::transparent_black()).shadow_none())
        // Escape clears it, then leaves it.
        .capture_action(move |_: &Escape, window, cx| {
            cx.stop_propagation();
            if typed.read(cx).value().is_empty() {
                window.blur(cx);
            } else {
                typed.update(cx, |input, cx| input.set_value("", window, cx));
            }
        });
    let add = now.clone();
    let add = Button::new("add").size_of(Size::Sm).variant(Variant::Secondary).icon("plus", 16.).label(tr("Add keybinding", cx)).disabled(now.read_only || adding).on_click(move |_, _, cx| add.update(|page| page.adding = true, cx));
    let label = tr("Open keybindings.json", cx);
    let open = Button::new("open file").size_of(Size::Sm).variant(Variant::Secondary).icon("file", 16.).name(label.clone()).tooltip(label).on_click(|_, window, cx| open_file(window, cx));
    let tools = div().flex().items_center().gap(px(8.)).px(px(12.)).child(field).child(add).child(open);
    Section::new(tr("Keybindings", cx)).id("keybindings").description(path).child(Group::new().child(navigation)).children(problems).children(old).child(tools).into_any_element()
}

fn when_field(now: &Now, row: Option<&KeyRow>, name: Option<SharedString>, window: &mut Window, cx: &mut App) -> AnyElement {
    let draft = now.draft(row, cx);
    let state = window.use_keyed_state("when", cx, |window, cx| {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(draft.when.clone()).placeholder(tr("Always", cx)));
        let (now, row) = (now.clone(), row.cloned());
        let typed = cx.subscribe(&input, move |_: &mut (Entity<InputState>, Subscription), input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let typed = input.read(cx).value().to_string();
                if typed != now.draft(row.as_ref(), cx).when {
                    now.write(row.as_ref(), |draft| draft.when = typed, cx);
                }
            }
        });
        (input, typed)
    });
    let input = state.read(cx).0.clone();
    // A draft that was saved or left puts the row's own condition back.
    if *input.read(cx).value() != *draft.when {
        input.update(cx, |input, cx| input.set_value(draft.when, window, cx));
    }
    let label = match name {
        Some(name) => tr_with("Edit when clause for {command}", &[("command", &name)], cx),
        None => tr("Edit when clause for new keybinding", cx),
    };
    let look = look(cx);
    let (border, mono, muted) = (look.border, look.mono.clone(), look.text_muted);
    let field = Input::new(&input, label).disabled(now.read_only).w(px(224.)).min_h(px(24.)).h(px(24.)).px(px(6.)).rounded(radius::MD).border_color(border).bg(gpui_kit::transparent_black()).font(mono).text_size(px(12.));
    div().flex().h(px(24.)).min_w_0().items_center().gap(px(6.)).child(text(div(), 400, 12., 12.).text_color(muted).child(tr("When", cx))).child(field).into_any_element()
}

/// The key and its Save, as T3 Code's KeybindingKeyControl: caps at rest, the prompt while recording.
fn key_control(now: &Now, row: Option<&KeyRow>, command: Option<&Command>, name: Option<SharedString>, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let (id, draft, mac) = (id_of(row), now.draft(row, cx), now.context.mac);
    let dirty = draft != baseline(row);
    let blocking = command.and_then(|command| problem(&now.rows, command, &draft, mac, cx)).is_some_and(|(blocking, _)| blocking);
    let page = now.page.read(cx);
    let (saving, active) = (page.saving.as_ref() == Some(&id), page.recording.as_ref().is_some_and(|(recorded, ..)| *recorded == id));
    let shown = if draft.key.trim().is_empty() { String::new() } else { spoken(&draft.key, mac) };
    let state: SharedString = if active {
        tr("Press shortcut", cx)
    } else if shown.is_empty() {
        tr("Unassigned", cx)
    } else {
        shown.clone().into()
    };
    let spelled = match &name {
        Some(name) => tr_with("Keybinding for {command}: {shortcut}", &[("command", name), ("shortcut", &state)], cx),
        None => tr_with("Keybinding for new keybinding: {shortcut}", &[("shortcut", &state)], cx),
    };
    let save = (dirty || row.is_none()).then(|| {
        let able = !now.read_only && !saving && command.is_some() && !draft.key.trim().is_empty() && !blocking;
        let (now, row, command) = (now.clone(), row.cloned(), command.cloned());
        let label = tr(if saving { "Saving" } else { "Save" }, cx);
        let button = Button::new("save").size_of(Size::Sm).label(label).disabled(!able);
        button.on_click(move |_, window, cx| now.save(row.as_ref(), command.as_ref().expect("a command is picked"), window, cx)).into_any_element()
    });
    let focus = window.use_keyed_state("capture", cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let ring = crate::ui::kit::focus_visible(&focus, window);
    let look = look(cx);
    let (secondary, over, line, mono, muted, ring_color) = (look.text_secondary, look.surface_muted, look.border, look.mono.clone(), look.text_muted, look.ring);
    let capture = {
        let (now, row, focus) = (now.clone(), row.cloned(), focus.clone());
        gpui_kit::base::Button::new("record").track_focus(&focus).accessibility_label(spelled).disabled(now.read_only).on_click(move |_, window, cx| {
            if active {
                now.update(|page| page.recording = None, cx);
            } else {
                now.record(row.as_ref(), focus.clone(), window, cx);
            }
        })
    };
    let border = if ring { ring_color } else { gpui_kit::transparent_black() };
    let capture = text(capture, 400, 14., 20.)
        .flex()
        .h(px(28.))
        .min_w(px(96.))
        .items_center()
        .justify_center()
        .rounded(radius::MD)
        .border_1()
        .border_color(border)
        .px(px(6.))
        .text_color(secondary)
        .cursor_pointer()
        .hover(move |style| style.border_color(line).bg(over))
        .when(now.read_only, |button| button.opacity(0.6))
        .when(active, |button| button.w(px(176.)).justify_start().border_color(line).font(mono).text_size(px(12.)).line_height(px(16.)).text_color(muted));
    let capture = match caps(&draft.key, mac).filter(|_| !active && !shown.is_empty()) {
        Some(caps) => capture.child(caps),
        None => capture.child(state),
    };
    save.into_iter().chain([capture.into_any_element()]).collect()
}

/// The condition's field, or why there is none, and what is wrong with the draft under it.
fn details(now: &Now, row: Option<&KeyRow>, command: Option<&Command>, name: Option<SharedString>, window: &mut Window, cx: &mut App) -> AnyElement {
    let draft = now.draft(row, cx);
    let first = if row.is_some_and(|row| row.unassigned) && draft == baseline(row) {
        tr("No keyboard shortcut assigned. Click Unassigned to set one.", cx).into_any_element()
    } else {
        when_field(now, row, name, window, cx)
    };
    let warning = look(cx).warning;
    let said = command.and_then(|command| problem(&now.rows, command, &draft, now.context.mac, cx));
    let said = said.map(|(blocking, words)| text(div(), 400, 12., 16.).id("problem").role(if blocking { Role::Alert } else { Role::Status }).text_color(warning).child(words));
    div().flex().flex_col().gap(px(4.)).child(first).children(said).into_any_element()
}

fn key_row(now: &Now, row: &KeyRow, window: &mut Window, cx: &mut App) -> AnyElement {
    let (command, name) = (Some(&row.command), Some(row.title.clone()));
    let details = details(now, Some(row), command, name.clone(), window, cx);
    // As T3 Code's KeybindingHoverRowMenu: there while the row is pointed at or it holds the focus, or the menu is open.
    let anchor: SharedString = format!("keybinding-{}", row.command).into();
    let menu = row_menu(now, row, hover_group(&anchor), cx);
    let control = key_control(now, Some(row), command, name, window, cx);
    let badge = row.custom.then(|| Badge::new("custom", tr("Custom", cx)).small());
    Row::new(row.title.clone()).id(anchor).badge(badge).description(details).control(div().flex().flex_wrap().items_center().gap(px(8.)).children(menu).children(control)).into_any_element()
}

fn row_menu(now: &Now, row: &KeyRow, hover: SharedString, cx: &mut App) -> Option<AnyElement> {
    if now.read_only || !(row.can_reset() || row.can_unassign() || row.can_remove()) {
        return None;
    }
    let busy = now.page.read(cx).saving.as_ref() == Some(&row.id);
    let label = tr_with("Actions for {command}", &[("command", &row.title)], cx);
    let look = look(cx);
    let (secondary, over, strong) = (look.text_secondary, look.surface_muted, look.foreground);
    let (now, row) = (now.clone(), row.clone());
    let menu = dropdown_menu("actions")
        .trigger(move |trigger| {
            let shown = trigger.open;
            let button = gpui_kit::base::Button::new("open").track_focus(&trigger.focus).accessibility_label(label).disabled(busy);
            button
                .flex()
                .size(px(28.))
                .items_center()
                .justify_center()
                .rounded(radius::MD)
                .text_color(secondary)
                .cursor_pointer()
                .when(!shown, |button| button.opacity(0.).group_hover(hover, |style| style.opacity(1.)))
                .hover(move |style| style.bg(over).text_color(strong))
                .child(icon("ellipsis", 16.))
        })
        .content(move |mut items, _, cx| {
            type Act = fn(&KeyRow, &KeyState, &Context) -> Edit;
            let choices: [(bool, &str, bool, bool, Act); 3] = [
                (row.can_reset(), "Reset to default", false, true, KeyRow::reset),
                (row.can_unassign(), "Unassign", true, true, KeyRow::unassign),
                (row.can_remove(), "Remove", true, false, KeyRow::remove),
            ];
            for (_, label, danger, saves, act) in choices.into_iter().filter(|(able, ..)| *able) {
                let (now, row) = (now.clone(), row.clone());
                let mut item = Item::new(tr(label, cx)).disabled(busy).on_select(move |window, cx| {
                    let (row, context) = (row.clone(), now.context);
                    now.apply(row.id.clone(), move |state| act(&row, state, context), saves, window, cx);
                });
                if danger {
                    item = item.danger();
                }
                items = items.item(item);
            }
            items
        });
    Some(menu.into_any_element())
}

fn new_row(now: &Now, window: &mut Window, cx: &mut App) -> AnyElement {
    let command = now.page.read(cx).command.clone();
    let name = command.as_ref().and_then(|command| now.context.spec(command)).map(|spec| spec.title.clone());
    let mut commands: Vec<_> = now.context.commands.iter().map(|spec| (spec.id.clone(), spec.title.clone())).collect();
    commands.sort_by_key(|(_, title)| title.to_lowercase());
    let choices = commands.into_iter().map(|(id, title)| {
        // Each command's keys stand beside it, as T3 Code lists them.
        let keys = now.rows.iter().filter(|row| row.command == id && row.rule.is_some() && !row.unassigned).filter_map(|row| caps(&row.key, now.context.mac));
        let row = div().flex().w_full().items_center().justify_between().gap(px(8.)).child(div().min_w_0().truncate().child(title.clone())).child(div().flex().flex_none().items_center().gap(px(4.)).children(keys));
        Choice::new(id, title).row(row)
    });
    let pick = now.clone();
    let picker = Select::new("command", tr("Command", cx), command.clone().unwrap_or_default())
        .placeholder(tr("Search", cx))
        .options(choices.collect::<Vec<_>>())
        .disabled(now.read_only)
        .on_change(move |id, _, cx| {
            let id = id.clone();
            pick.update(|page| page.command = Some(id), cx);
        })
        .w(px(256.));
    let details = details(now, None, command.as_ref(), name.clone(), window, cx);
    let control = key_control(now, None, command.as_ref(), name, window, cx);
    let saving = now.page.read(cx).saving.as_deref() == Some(NEW);
    let cancel = {
        let now = now.clone();
        let button = glyph_button("cancel", "x", 14., tr("Cancel new keybinding", cx), window, cx).size(px(28.)).rounded(radius::MD).disabled(saving).on_click(move |_, _, cx| {
            now.update(
                |page| {
                    page.recording = page.recording.take().filter(|(id, ..)| id != NEW);
                    page.drafts.remove(NEW);
                    (page.adding, page.command) = (false, None);
                },
                cx,
            )
        });
        Tooltip::text(tr("Cancel", cx)).on(button)
    };
    let row = Row::new(tr("New keybinding", cx)).description(details).control(div().flex().flex_wrap().items_center().gap(px(8.)).child(picker).children(control).child(cancel));
    Group::new().child(row).into_any_element()
}

/// Warns of a keybindings.json the window cannot use as written, with a way to open it: once per distinct problem, so a
/// reload of the same file says nothing again. The window calls it whenever it draws.
pub fn warn_of_file(window: &mut Window, cx: &mut App) {
    let Some(state) = keys::state(cx) else { return };
    let warned = window.use_keyed_state("keybindings warning", cx, |_, _| None::<String>);
    let message = warned.update(cx, |warned, _| file::warning(state.issues(), warned));
    if let Some(message) = message {
        window.defer(cx, |window, cx| {
            let toast = Toast::warning("Invalid keybindings configuration").description(message).action("Open keybindings.json", |_, window, cx| open_file(window, cx)).id("keybindings-config");
            toast_stack::show(toast, window, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_says_what_it_collides_with() {
        let titles = ["A", "B", "C", "D", "E"].map(SharedString::from);
        assert_eq!(conflict_text(&titles[..2]), "Conflicts with A, B.");
        assert_eq!(conflict_text(&titles), "Conflicts with A, B, C, and more.");
    }
}
