//! Settings → Keybindings (`keys-settings.tsx`), after T3 Code's KeybindingsSettings.tsx at 3f4e5a2: every rule of
//! keybindings.json and every command, grouped and searchable, each edited in place (its key recorded, its condition
//! typed) with the commands the key would collide with, Reset to default, Unassign and Remove, a new keybinding, and
//! the file itself. The page is its sections alone, for the settings' column to hold.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base;
use gpui_kit::component::input::{Escape, Input as Field, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, ElementId, Entity, FocusHandle, Focusable, Pixels, Role, SharedString, Stateful, Subscription, Window, canvas, div, px, transparent_black};

use super::rules::{self, Context as Commands, Edit, Input, KeyState};
use super::settings_model::{self as model, KeyRow};
use super::{Command, MAC, Recorded, Recording, commands, file};
use crate::i18n::{tr, tr_with};
use crate::look::{duration, fade, look, mix_srgb, mono_family, page_width, radius, shadow, text};
use crate::prefs;
use crate::ui::icons::icon;
use crate::ui::kit::badge::Badge;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::combobox::{Choice, Combobox};
use crate::ui::kit::kbd::Kbd;
use crate::ui::kit::menu::{Item, Menu};
use crate::ui::kit::overlay::Align;
use crate::ui::kit::switch::Switch;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::kit::tooltip::{Tooltip, tip};
use crate::ui::kit::{focus_ring, focus_ring_from, focus_visible, known_by};
use crate::ui::settings::layout::anchor;

/// A row's key and condition as the editor has them.
#[derive(Clone, Debug, Default, PartialEq)]
struct Draft {
    key: String,
    when: String,
}

/// The id of the row a new keybinding is drafted in.
const NEW: &str = "new";

/// From this width on a row has its controls beside its text, `@container settings-row (min-width: 32rem)`.
const WIDE: Pixels = px(512.);

pub struct KeysPage {
    focus: FocusHandle,
    search: Entity<InputState>,
    /// The rows of this state of the file, under these defaults.
    rows: Rc<Vec<KeyRow>>,
    listed: Option<(Rc<KeyState>, &'static Commands)>,
    /// What was changed and not saved, by row.
    drafts: HashMap<SharedString, Draft>,
    whens: HashMap<SharedString, (Entity<InputState>, Subscription)>,
    /// The command of the new keybinding, empty until one is picked; None while none is added.
    adding: Option<Command>,
    saving: Option<SharedString>,
    recording: Option<(SharedString, Recording, Subscription)>,
    width: Pixels,
    _search: Subscription,
}

/// What is wrong with a draft, as the editor says it under the row, and whether it cannot be saved.
fn problem(rows: &[KeyRow], command: &str, draft: &Draft, mac: bool, cx: &App) -> Option<(bool, SharedString)> {
    if let Some(error) = rules::when_error(&draft.when) {
        return Some((true, tr(error, cx)));
    }
    let when = rules::parse_when(&draft.when);
    let unknown = model::unknown_text(&model::unknown_conditions(when.as_ref()));
    let conflicts = if draft.key.trim().is_empty() {
        None
    } else {
        match rules::parse_key(&draft.key, mac) {
            Ok(stroke) => model::conflict_text(&model::conflicts(rows, command, &stroke, when.as_ref(), mac)),
            Err(error) => return Some((true, error.into())),
        }
    };
    let said: Vec<String> = unknown.into_iter().chain(conflicts).collect();
    (!said.is_empty()).then(|| (false, said.join(" ").into()))
}

/// The row's own key and condition. An unassigned row starts empty under its default condition, which a new key there
/// takes, as in T3 Code.
fn baseline(row: Option<&KeyRow>) -> Draft {
    match row {
        None => Draft::default(),
        Some(row) if row.unassigned => Draft { key: String::new(), when: row.default.as_ref().map(|(_, when)| when.clone()).unwrap_or_default() },
        Some(row) => Draft { key: row.key.clone(), when: row.when.clone() },
    }
}

/// A key as T3 Code's KeybindingPill draws it: a cap for each part, in the words of the window's hints.
fn caps(key: &str) -> Option<Div> {
    let stroke = rules::parse_key(key, MAC).ok()?;
    Some(div().flex().flex_none().items_center().gap(px(2.)).children(rules::label_parts(&stroke, MAC).into_iter().map(Kbd::text)))
}

/// Opens keybindings.json, and says so in a toast when it cannot.
pub fn open_file(window: &mut Window, cx: &mut App) {
    let opened = file::open(cx);
    window
        .spawn(cx, async move |cx| {
            let Err(error) = opened.await else { return };
            let _ = cx.update(|window, cx| {
                let why = if error.is_empty() { "The keybindings file was not opened.".into() } else { error };
                toast_stack::show(Toast::error("Unable to open keybindings file").description(why), window, cx);
            });
        })
        .detach();
}

impl KeysPage {
    pub fn new(window: &mut Window, cx: &mut Context<KeysPage>) -> KeysPage {
        super::install(window, cx);
        file::reload(cx);
        let placeholder = tr("Search keybindings", cx);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let typed = cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change | InputEvent::Focus | InputEvent::Blur) {
                cx.notify();
            }
        });
        KeysPage {
            focus: cx.focus_handle(),
            search,
            rows: Rc::default(),
            listed: None,
            drafts: HashMap::new(),
            whens: HashMap::new(),
            adding: None,
            saving: None,
            recording: None,
            width: px(0.),
            _search: typed,
        }
    }

    fn list(&mut self, state: &Rc<KeyState>, context: &'static Commands) {
        if self.listed.as_ref().is_some_and(|(listed, under)| Rc::ptr_eq(listed, state) && std::ptr::eq(*under, context)) {
            return;
        }
        self.rows = Rc::new(model::rows(state, context));
        self.listed = Some((state.clone(), context));
        let rows = self.rows.clone();
        self.whens.retain(|id, _| id == NEW || rows.iter().any(|row| row.id == *id));
    }

    fn row(&self, id: &str) -> Option<&KeyRow> {
        self.rows.iter().find(|row| row.id == id)
    }

    fn draft(&self, id: &SharedString, row: Option<&KeyRow>) -> Draft {
        self.drafts.get(id).cloned().unwrap_or_else(|| baseline(row))
    }

    fn change(&mut self, id: &SharedString, change: impl FnOnce(&mut Draft), cx: &mut Context<KeysPage>) {
        let mut draft = self.draft(id, self.row(id));
        change(&mut draft);
        self.drafts.insert(id.clone(), draft);
        cx.notify();
    }

    fn forget(&mut self, id: &SharedString) {
        self.drafts.remove(id);
        self.whens.remove(id);
        if id == NEW {
            self.adding = None;
        }
    }

    fn record(&mut self, id: SharedString, focus: &FocusHandle, window: &mut Window, cx: &mut Context<KeysPage>) {
        focus.focus(window, cx);
        // Without a key it stops, and the row keeps the key its draft has.
        let left = cx.on_blur(focus, window, |this, _, cx| this.stop(cx));
        let this = cx.weak_entity();
        let keys = super::record(window, cx, move |heard, _, cx| drop(this.update(cx, |this, cx| this.heard(heard, cx))));
        self.recording = Some((id, keys, left));
        cx.notify();
    }

    fn stop(&mut self, cx: &mut Context<KeysPage>) {
        self.recording = None;
        cx.notify();
    }

    fn heard(&mut self, heard: Recorded, cx: &mut Context<KeysPage>) {
        let Some((id, ..)) = self.recording.take() else { return };
        let key = match heard {
            Recorded::Key(key) => match rules::parse_key(&key, MAC) {
                Ok(stroke) => rules::t3_key(&stroke, MAC),
                Err(_) => return cx.notify(),
            },
            // The row's own key again, as T3 Code's Escape in its key field.
            Recorded::Cleared | Recorded::Cancelled => baseline(self.row(&id)).key,
        };
        self.change(&id, |draft| draft.key = key, cx);
    }

    fn apply(&mut self, id: SharedString, edit: impl Fn(&KeyState, &Commands) -> Edit + Send + 'static, removes: bool, window: &mut Window, cx: &mut Context<KeysPage>) {
        let context = super::context(cx);
        let edited = file::edit(move |state| edit(state, context), context, cx);
        self.saving = Some(id.clone());
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let saved = edited.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving = None;
                cx.notify();
                let Err(error) = saved else { return this.forget(&id) };
                let (title, why) = if removes { ("Unable to remove keybinding", "The keybinding was not removed.") } else { ("Unable to save keybinding", "The keybinding was not saved.") };
                let why = if error.is_empty() { tr(why, cx) } else { error.into() };
                toast_stack::show(Toast::error(tr(title, cx)).description(why), window, cx);
            });
        })
        .detach();
    }

    fn save(&mut self, id: SharedString, command: Command, window: &mut Window, cx: &mut Context<KeysPage>) {
        let row = self.row(&id).cloned();
        let Draft { key, when } = self.draft(&id, row.as_ref());
        let input = Input { command, key, when };
        let replaces = row.and_then(|row| row.rule);
        self.apply(id, move |state, context| rules::upsert(state, context, &input, replaces.as_ref()), false, window, cx);
    }
}

impl Focusable for KeysPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

// --- The layout of the settings ----------------------------------------------------------------------------------

/// `.settings-section` with its head.
fn section(id: impl Into<ElementId>, title: SharedString, description: Option<SharedString>, window: &Window, cx: &App) -> Stateful<Div> {
    let head = div()
        .flex()
        .flex_col()
        .min_h(px(28.))
        .gap(px(4.))
        .px(inset(window, cx))
        .child(text(div(), 600, 16., 24.).flex().min_h(px(28.)).items_center().child(title.clone()))
        .children(description.map(|line| text(div(), 400, 12., 16.).text_color(look(cx).text_muted).child(line)));
    div().id(id).role(Role::Region).aria_label(title).flex().flex_col().gap(px(10.)).child(head)
}

/// The space at both sides of a row and a head, more from 40 rem of the window on.
/// Whether a row of a page of this width has its controls beside its texts: by what its padding and the line around its
/// group leave of it.
fn is_wide(page: Pixels, window: &Window, cx: &App) -> bool {
    page - inset(window, cx) * 2. - px(2.) >= WIDE
}

fn inset(window: &Window, cx: &App) -> Pixels {
    if page_width(window, cx) >= 640. { px(16.) } else { px(12.) }
}

/// `.settings-group`: rows with a line between them.
fn group(rows: impl IntoIterator<Item = AnyElement>, cx: &App) -> Div {
    let look = look(cx);
    // Mixed with the ground instead of see-through: the engine draws a shadow under its element too, which would show.
    let ground = mix_srgb(look.surface_raised, 0.4, look.background);
    let line = fade(look.border, 0.5);
    let rows = rows.into_iter().enumerate().map(|(index, row)| if index == 0 { row } else { div().border_t_1().border_color(line).child(row).into_any_element() });
    div().rounded(radius::XL).border_1().border_color(fade(look.border, 0.6)).bg(ground).shadow(vec![shadow(0.05, 1., 2., 0.)]).children(rows)
}

/// `text-wrap: pretty`: the last word never stands alone on a line.
pub(super) fn pretty(text: &str) -> SharedString {
    match text.rsplit_once(' ') {
        Some((before, last)) => format!("{before}\u{a0}{last}").into(),
        None => text.to_string().into(),
    }
}

fn title(text_: impl Into<SharedString>) -> Div {
    text(div(), 500, 14., 20.).min_w_0().child(text_.into())
}

impl KeysPage {
    /// `.settings-row`: its texts, and its controls beside them, or under them in a narrow column.
    fn layout(&self, id: impl Into<ElementId>, texts: Div, controls: Div, window: &Window, cx: &App) -> Stateful<Div> {
        let wide = is_wide(self.width, window, cx);
        div()
            .id(id)
            .px(inset(window, cx))
            .py(px(12.))
            .flex()
            .map(|row| if wide { row.items_center().gap(px(32.)) } else { row.flex_col().gap(px(12.)) })
            // The controls of a new row take a second line before its condition is squeezed away.
            .child(texts.flex().flex_col().gap(px(4.)).min_w_0().when(wide, |texts| texts.flex_1().min_w(px(140.))))
            .child(controls.flex().flex_wrap().min_w_0().items_center().gap(px(8.)).map(|controls| if wide { controls.justify_end() } else { controls.w_full() }))
    }

    /// `.settings-row-description`.
    fn description(cx: &App) -> Div {
        text(div(), 400, 12., 18.).max_w(px(672.)).text_color(look(cx).text_muted)
    }

    // --- Parts of a row ----------------------------------------------------------------------------------------------

    fn when_field(&mut self, id: &SharedString, name: Option<&SharedString>, draft: &Draft, off: bool, window: &mut Window, cx: &mut Context<KeysPage>) -> Div {
        let state = match self.whens.get(id) {
            Some((state, _)) => state.clone(),
            None => {
                let (always, when, of) = (tr("Always", cx), draft.when.clone(), id.clone());
                let state = cx.new(|cx| InputState::new(window, cx).placeholder(always).default_value(when));
                let typed = cx.subscribe(&state, move |this, state, event: &InputEvent, cx| {
                    let when = state.read(cx).value().to_string();
                    if matches!(event, InputEvent::Change) && this.draft(&of, this.row(&of)).when != when {
                        this.change(&of, |draft| draft.when = when, cx);
                    }
                });
                self.whens.insert(id.clone(), (state.clone(), typed));
                state
            }
        };
        let label = match name {
            Some(name) => tr_with("Edit when clause for {command}", &[("command", name)], cx),
            None => tr("Edit when clause for new keybinding", cx),
        };
        let focus = state.focus_handle(cx);
        let ring = (focus.is_focused(window) && !off).then(|| focus_ring(radius::MD, 1., 1., cx));
        let look = look(cx);
        let field = Field::new(&state).appearance(false).bordered(false).focus_bordered(false).disabled(off).aria_label(label);
        let field = text(field, 400, 12., 16.).h_auto().p_0().font_family(mono_family(cx));
        div()
            .flex()
            .h(px(24.))
            .min_w_0()
            .items_center()
            .gap(px(6.))
            .child(text(div(), 400, 12., 12.).id("when").text_color(look.text_muted).on_click(move |_, window, cx| focus.focus(window, cx)).child(tr("When", cx)))
            .child(
                div()
                    .data("field", "")
                    .relative()
                    .flex()
                    .items_center()
                    .h(px(24.))
                    .w(px(224.))
                    .px(px(6.))
                    // Half a pixel lower, where Blink stands the text of a field.
                    .pt(px(1.))
                    .min_w_0()
                    .rounded(radius::MD)
                    .border_1()
                    .border_color(look.border)
                    .text_color(look.foreground)
                    .when(off, |field| field.opacity(0.6))
                    .child(field)
                    .children(ring),
            )
    }

    fn problem_line(problem: &Option<(bool, SharedString)>, cx: &App) -> Option<impl IntoElement + use<>> {
        let (blocking, said) = problem.clone()?;
        let role = if blocking { Role::Alert } else { Role::Status };
        Some(text(div(), 400, 12., 16.).id("problem").role(role).aria_label(said.clone()).text_color(look(cx).warning).child(pretty(&said)))
    }

    /// The key and its Save, as T3 Code's KeybindingKeyControl: caps at rest, the prompt while recording.
    #[allow(clippy::too_many_arguments)]
    fn key_control(
        &self,
        id: &SharedString,
        command: &Command,
        name: Option<&SharedString>,
        draft: &Draft,
        saves: bool,
        blocked: bool,
        off: bool,
        window: &mut Window,
        cx: &mut Context<KeysPage>,
    ) -> [Option<AnyElement>; 2] {
        let busy = self.saving.as_ref() == Some(id);
        let save = saves.then(|| {
            let (id, command) = (id.clone(), command.clone());
            Button::new((ElementId::from(id.clone()), "save"))
                .size_of(Size::Sm)
                .label(tr(if busy { "Saving" } else { "Save" }, cx))
                .disabled(off || busy || blocked || command.is_empty() || draft.key.trim().is_empty())
                .on_click(cx.listener(move |this, _, window, cx| this.save(id.clone(), command.clone(), window, cx)))
                .into_any_element()
        });
        let active = self.recording.as_ref().is_some_and(|(recording, ..)| recording == id);
        let stroke = rules::parse_key(&draft.key, MAC).ok().filter(|_| !active);
        let state = match &stroke {
            _ if active => tr("Press shortcut", cx),
            Some(stroke) => rules::label(stroke, MAC).into(),
            None => tr("Unassigned", cx),
        };
        let label = match name {
            Some(name) => tr_with("Keybinding for {command}: {shortcut}", &[("command", name), ("shortcut", &state)], cx),
            None => tr_with("Keybinding for new keybinding: {shortcut}", &[("shortcut", &state)], cx),
        };
        let focus = window.use_keyed_state((ElementId::from(id.clone()), "key focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let visible = focus_visible(&focus, window) && !off;
        let from = if active { look(cx).text_muted } else { look(cx).text_secondary };
        let ring = focus_ring_from((ElementId::from(id.clone()), "key ring"), from, FADE, visible, radius::MD, 1., 1., window, cx);
        let mono = mono_family(cx);
        let look = look(cx);
        let (border, over, muted) = (look.border, look.surface_muted, look.text_muted);
        let edge = if visible {
            look.ring
        } else if active {
            border
        } else {
            transparent_black()
        };
        let click = {
            let (id, focus) = (id.clone(), focus.clone());
            cx.listener(move |this, _, window, cx| if active { this.stop(cx) } else { this.record(id.clone(), &focus, window, cx) })
        };
        let key = text(base::Button::new((ElementId::from(id.clone()), "key")), 400, 14., 20.)
            .track_focus(&focus)
            .child(known_by([("keybinding-capture", String::new())]))
            .accessibility_label(label)
            .disabled(off)
            .relative()
            .flex()
            .flex_none()
            .h(px(28.))
            .items_center()
            .justify_center()
            .rounded(radius::MD)
            .border_1()
            .border_color(edge)
            .px(px(6.))
            .text_color(look.text_secondary)
            .transition_colors(FADE)
            .when(active, |key| text(key, 400, 12., 16.).w(px(176.)).justify_start().font_family(mono).text_color(muted))
            .when(off, |key| key.opacity(0.6))
            .when(!off, |key| key.cursor_pointer().hover(move |style| if visible { style.bg(over) } else { style.border_color(border).bg(over) }))
            .on_click(click)
            .map(|key| match stroke.and_then(|_| caps(&draft.key)) {
                Some(caps) => key.child(caps),
                None => key.child(state),
            })
            .children(ring);
        [save, Some(key.into_any_element())]
    }

    /// As T3 Code's KeybindingHoverRowMenu: there while the row is pointed at or holds the focus, or the menu is open.
    fn row_menu(&self, row: &KeyRow, group: SharedString, held: bool, off: bool, cx: &mut Context<KeysPage>) -> Option<Menu> {
        if off || !(row.can_reset() || row.can_unassign() || row.can_remove()) {
            return None;
        }
        let (busy, label) = (self.saving.as_ref() == Some(&row.id), tr_with("Actions for {command}", &[("command", &row.title)], cx));
        let (this, of) = (cx.weak_entity(), row.clone());
        let look = look(cx);
        let (secondary, foreground, over) = (look.text_secondary, look.foreground, look.surface_muted);
        let menu = Menu::new((ElementId::from(row.id.clone()), "menu")).align(Align::End).disabled(busy).trigger(move |trigger| {
            base::Button::new("actions")
                .track_focus(&trigger.focus)
                .accessibility_label(label)
                .disabled(busy)
                .flex()
                .flex_none()
                .size(px(28.))
                .items_center()
                .justify_center()
                .rounded(radius::MD)
                .text_color(secondary)
                .opacity(if held || trigger.open { 1. } else { 0. })
                .group_hover(group, |style| style.opacity(1.))
                .when(!busy, |button| button.cursor_pointer().hover(move |style| style.bg(over).text_color(foreground)))
                .child(icon("ellipsis", 16.))
        });
        type Change = fn(&KeyRow, &KeyState, &Commands) -> Edit;
        Some(menu.content(move |items, _, cx| {
            let item = |text: &str, change: Change, removes: bool| {
                let (this, row) = (this.clone(), of.clone());
                Item::new(tr(text, cx)).disabled(busy).on_select(move |window, cx| {
                    let row = row.clone();
                    let _ = this.update(cx, |this, cx| this.apply(row.id.clone(), move |state, context| change(&row, state, context), removes, window, cx));
                })
            };
            items
                .items(of.can_reset().then(|| item("Reset to default", KeyRow::reset, false)))
                .items(of.can_unassign().then(|| item("Unassign", KeyRow::unassign, false).danger()))
                .items(of.can_remove().then(|| item("Remove", KeyRow::remove, true).danger()))
        }))
    }

    // --- The rows ----------------------------------------------------------------------------------------------------

    fn key_row(&mut self, row: &KeyRow, off: bool, window: &mut Window, cx: &mut Context<KeysPage>) -> AnyElement {
        let draft = self.draft(&row.id, Some(row));
        let dirty = draft != baseline(Some(row));
        let problem = problem(&self.rows, &row.command, &draft, MAC, cx);
        let name = Some(&row.title);
        let condition =
            if row.unassigned && !dirty { div().child(tr("No keyboard shortcut assigned. Click Unassigned to set one.", cx)) } else { self.when_field(&row.id, name, &draft, off, window, cx) };
        let focus = window.use_keyed_state((ElementId::from(row.id.clone()), "row focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let badge = row.custom.then(|| Badge::new((ElementId::from(row.id.clone()), "custom"), tr("Custom", cx)).small());
        let head = title(row.title.clone()).id("title").flex().min_h(px(20.)).items_center().gap(px(8.)).children(badge);
        let head = div().flex().child(tip(head, row.command.clone()));
        let texts = div().child(head).child(Self::description(cx).child(condition)).children(Self::problem_line(&problem, cx));
        let blocked = problem.is_some_and(|(blocking, _)| blocking);
        let menu = self.row_menu(row, row.id.clone(), focus.contains_focused(window, cx), off, cx);
        let controls = div().children(menu).children(self.key_control(&row.id, &row.command, name, &draft, dirty, blocked, off, window, cx).into_iter().flatten());
        let line = self.layout(row.id.clone(), texts, controls, window, cx).group(row.id.clone()).track_focus(&focus.tab_stop(false)).role(Role::Group).aria_label(row.title.clone());
        // A link of the settings names the command.
        anchor(div(), format!("keybinding-{}", row.command), window, cx).data("keybinding-row", &row.command).child(line).into_any_element()
    }

    fn new_row(&mut self, command: &Command, off: bool, window: &mut Window, cx: &mut Context<KeysPage>) -> AnyElement {
        let id = SharedString::from(NEW);
        let draft = self.draft(&id, None);
        let title_of = super::context(cx).spec(command).map(|spec| spec.title.clone());
        let problem = if command.is_empty() { None } else { problem(&self.rows, command, &draft, MAC, cx) };
        let named = tr("New keybinding", cx);
        let texts = div().child(title(named.clone())).child(Self::description(cx).child(self.when_field(&id, title_of.as_ref(), &draft, off, window, cx))).children(Self::problem_line(&problem, cx));
        // T3 Code lists each command's keys beside it.
        let mut choices: Vec<_> = super::commands(cx).iter().collect();
        choices.sort_by_key(|spec| spec.title.to_lowercase());
        let choices = choices.into_iter().map(|spec| {
            let keys = self.rows.iter().filter(|row| row.command == spec.id && row.rule.is_some() && !row.unassigned).filter_map(|row| caps(&row.key));
            let row = div().flex().w_full().items_center().justify_between().gap(px(8.)).child(div().min_w_0().truncate().child(spec.title.clone()));
            // The web's keys stand in a line of text, which sets them a pixel lower than the middle.
            let keys = div().relative().top(px(1.)).flex().flex_none().items_center().gap(px(4.)).children(keys);
            // Found by its title, its id and T3 Code's name for it.
            let words = commands::T3_ALIASES.iter().filter(|(_, id)| spec.id == *id).map(|(name, _)| *name).chain([spec.id.as_ref()]);
            Choice::new(spec.id.clone(), spec.title.clone()).keywords(words.map(|word| word.to_string())).row(row.child(keys))
        });
        let this = cx.weak_entity();
        let picker =
            Combobox::new("command", tr("Command", cx), command.clone()).placeholder(tr("Search", cx)).options(choices).disabled(off).auto_focus().w(px(256.)).on_change(move |command, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.adding = Some(command.clone());
                    cx.notify();
                });
            });
        let blocked = problem.is_some_and(|(blocking, _)| blocking);
        let busy = self.saving.as_deref() == Some(NEW);
        let focus = window.use_keyed_state("cancel focus", cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., 1., cx));
        let colors = look(cx);
        let (foreground, over) = (colors.foreground, colors.surface_muted);
        let cancel = base::Button::new("cancel")
            .track_focus(&focus)
            .accessibility_label(tr("Cancel new keybinding", cx))
            .disabled(busy)
            .relative()
            .flex()
            .flex_none()
            .size(px(28.))
            .items_center()
            .justify_center()
            .rounded(radius::MD)
            .text_color(colors.text_secondary)
            .when(busy, |button| button.opacity(0.6))
            .when(!busy, |button| button.cursor_pointer().hover(move |style| style.bg(over).text_color(foreground)))
            .on_click(cx.listener(|this, _, _, cx| {
                if this.recording.as_ref().is_some_and(|(id, ..)| id == NEW) {
                    this.recording = None;
                }
                this.forget(&NEW.into());
                cx.notify();
            }))
            .child(icon("close", 14.))
            .children(ring);
        let controls = div()
            .child(picker)
            .children(self.key_control(&id, command, title_of.as_ref(), &draft, true, blocked, off, window, cx).into_iter().flatten())
            .child(Tooltip::text(tr("Cancel", cx)).focus(&focus).on(cancel));
        let row = self.layout(id, texts, controls, window, cx).role(Role::Group).aria_label(named).into_any_element();
        group([row], cx).into_any_element()
    }

    /// The search, Add keybinding and the file.
    fn tools(&self, off: bool, window: &mut Window, cx: &mut Context<KeysPage>) -> Div {
        let focus = self.search.focus_handle(cx);
        let focused = focus.is_focused(window);
        let ring = focused.then(|| focus_ring(radius::CONTROL, 1., 0., cx));
        let name = tr("Search keybindings", cx);
        let look = look(cx);
        let strong = look.border_strong;
        let narrow = page_width(window, cx) < 640.;
        let field = text(Field::new(&self.search).appearance(false).bordered(false).focus_bordered(false).role(Role::SearchInput).aria_label(name), 400, 14., 20.).h_auto().p_0();
        let search = div()
            .id("search")
            .relative()
            .flex()
            .min_w_0()
            .map(|search| if narrow { search.w_full() } else { search.flex_1() })
            .items_center()
            .gap(px(8.))
            .rounded(radius::CONTROL)
            .border_1()
            .border_color(if focused { look.ring } else { transparent_black() })
            .bg(look.control_surface)
            .px(px(10.))
            .transition_colors(FADE)
            .when(!focused, |search| search.hover(move |style| style.border_color(strong)))
            // T3 Code's search: Escape clears it, then leaves it.
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                if !this.search.read(cx).value().is_empty() || super::held(cx) {
                    this.search.update(cx, |search, cx| search.set_value("", window, cx));
                    cx.notify();
                } else {
                    window.blur(cx);
                }
            }))
            .child(icon("search", 16.).text_color(if focused { look.foreground } else { look.text_muted }))
            .child(div().flex().flex_1().min_w_0().h(px(32.)).pt(px(1.)).items_center().child(field))
            .children(ring);
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .child(search)
            .child(Button::new("add").size_of(Size::Sm).variant(Variant::Secondary).disabled(off || self.adding.is_some()).icon("plus", 16.).label(tr("Add keybinding", cx)).on_click(cx.listener(
                |this, _, _, cx| {
                    this.adding = Some(Command::default());
                    cx.notify();
                },
            )))
            .child(
                Button::new("open")
                    .size_of(Size::Sm)
                    .variant(Variant::Secondary)
                    .name(tr("Open keybindings.json", cx))
                    .tooltip(tr("Open keybindings.json", cx))
                    .icon("file", 16.)
                    .on_click(|_, window, cx| open_file(window, cx)),
            )
    }
}

/// Tailwind's own transition.
const FADE: Duration = duration::FAST;

impl Render for KeysPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<KeysPage>) -> impl IntoElement {
        let (context, state) = (super::context(cx), super::state(cx).expect("the page installs the keymap"));
        self.list(&state, context);
        let off = matches!(state.document, rules::Document::Broken(_));
        let navigation = prefs::get(cx).ade_navigation_keys;
        let note = |words: SharedString, size: f32, line: f32, color| text(div(), 400, size, line).px(px(12.)).text_color(color).child(words);

        let keys = if MAC { "⌘⇧" } else { "Ctrl+Shift" };
        let explained = "Press {keys} with J to search sessions, G to choose a workspace, or B to choose a branch. Custom shortcuts take priority.";
        let locked = self.saving.is_some() || self.recording.is_some() || self.adding.is_some() || !self.drafts.is_empty();
        let switch = Switch::new("ade-navigation", navigation)
            .name(tr("Use ADE navigation shortcuts", cx))
            .disabled(locked)
            .on_change(|on, _, cx| prefs::change(cx, |preferences| preferences.ade_navigation_keys = on));
        let texts = div().child(title(tr("Use ADE navigation shortcuts", cx))).child(Self::description(cx).child(pretty(&tr_with(explained, &[("keys", &keys)], cx))));
        let navigation = anchor(div(), "ade-navigation-keys", window, cx).child(self.layout("navigation", texts, div().child(switch), window, cx)).into_any_element();

        let issues = state.issues();
        let warnings = (!issues.is_empty()).then(|| {
            let more = (issues.len() > 3).then(|| tr_with("{count} more problems.", &[("count", &(issues.len() - 3))], cx));
            let lines = issues.iter().take(3).map(|issue| issue.message.clone().into()).chain(more);
            text(div(), 400, 14., 20.).id("issues").role(Role::Alert).px(px(12.)).text_color(look(cx).warning).children(lines.map(|line: SharedString| div().child(line)))
        });
        let old = "Agent 0.1.138 and older read only a key or null for each command: while keybindings.json holds rules with conditions, they keep their default keys.";
        let old = (!off && !rules::old_agent_reads(&state.document)).then(|| note(pretty(&tr(old, cx)), 12., 16., look(cx).text_secondary));

        let path = file::path(cx).unwrap_or_else(|| "~/.agents/app/keybindings.json".into());
        let first = section("keybindings", tr("Keybindings", cx), Some(path), window, cx).child(group([navigation], cx)).children(warnings).children(old).child(self.tools(off, window, cx));
        let adding = self.adding.clone().map(|command| self.new_row(&command, off, window, cx));

        let query = self.search.read(cx).value();
        let groups = model::groups(model::filter(self.rows.to_vec(), &query, MAC));
        let empty = groups.is_empty().then(|| {
            let line = text(div(), 400, 14., 20.).px(px(16.)).py(px(48.)).text_center().text_color(look(cx).text_secondary).child(tr("No keybindings match your search.", cx));
            group([line.into_any_element()], cx)
        });
        let groups: Vec<_> = groups
            .into_iter()
            .map(|of| {
                let rows: Vec<_> = of.rows.iter().map(|row| self.key_row(row, off, window, cx)).collect();
                let id = of.title.split(' ').next().unwrap_or_default().to_lowercase();
                section(format!("keybindings-{id}"), tr(of.title, cx), None, window, cx).child(group(rows, cx))
            })
            .collect();

        let page = cx.weak_entity();
        let measure = canvas(
            move |bounds, window, cx| {
                let _ = page.update(cx, |page, cx| {
                    if is_wide(page.width, window, cx) != is_wide(bounds.size.width, window, cx) {
                        cx.notify();
                    }
                    page.width = bounds.size.width;
                });
            },
            |_, _, _, _| {},
        );
        div()
            .track_focus(&self.focus)
            .relative()
            .flex()
            .flex_col()
            .w_full()
            .gap(px(32.))
            .child(measure.absolute().top_0().left_0().w_full().h_0())
            .child(first)
            .children(adding)
            .children(empty)
            .children(groups)
    }
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
