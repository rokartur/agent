//! The keys of a generated page as rows: each written to this device's settings.json or the chat project's override,
//! marked with where its value comes from, with a reset while it is set at this scope. A key the policy locks is drawn
//! disabled. The environment's values arrive masked and are typed blind. Also the list of MCP servers.
//! The layers button is adapted from T3 Code, apps/web/src/components/settings/SettingInheritance.tsx at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::rc::Rc;

use ade_host::settings::{FieldKind, McpEntry, SettingField};
use gpui_kit::component::input::{Escape, InputEvent, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Focusable as _, Role, SharedString, Subscription, Task, Window, div, px};
use serde_json::Value;

use super::hosts::{HostField, host_values};
use super::inheritance::{Inheritance, Input as Chain, LayerKey, Override, State, display_value, inheritance};
use super::layout::{Combo, Frame, Group, Press, Row, Then, advanced, hairline, link, native_select, press};
use super::policy;
use super::sections::{field_anchor, is_advanced, is_replaced};
use crate::i18n::{tr, tr_with};
use crate::look::{fade, look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::markdown::prose;
use crate::ui::kit::popover::{Align, Popover, closes};
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::switch::Switch;
use crate::ui::kit::tabular;
use crate::ui::kit::textarea::Textarea;
use crate::ui::kit::tooltip::Tooltip;

/// What a row asks of the page.
#[derive(Clone, Debug)]
pub(super) enum Ask {
    /// None goes back to what the layers under the scope say.
    Set(Option<Value>),
    /// A text field's value as it was typed.
    Type(String),
    /// Drops the projects' own values.
    ResetOverride,
    /// Shows the key at a project's scope.
    OpenProject(Option<String>),
}

/// Answers whether the change was written.
pub(super) type Act = Rc<dyn Fn(&SettingField, Ask, &mut Window, &mut App) -> Task<bool>>;
/// The same for a key of other computers.
type HostAct = Rc<dyn Fn(&HostField, Ask, &mut Window, &mut App) -> Task<bool>>;
type Overrides<'a> = Box<dyn Fn(&SettingField) -> Vec<Override> + 'a>;
type Add = Rc<dyn Fn(String, String, &mut Window, &mut App) -> Task<bool>>;

pub(super) struct Rows<'a> {
    pub fields: &'a [SettingField],
    pub project_scope: bool,
    /// The chat project's folder name, when it has a project.
    pub project: Option<String>,
    /// The same keys read at device scope, under a project's own.
    pub device: Option<&'a [SettingField]>,
    /// The projects that override a key, while the page shows this device.
    pub overrides: Overrides<'a>,
    pub act: Act,
}

/// The rows of a generated page. Lists and maps a menu elsewhere edits fold under Advanced where plain keys lead.
pub(super) fn generated(rows: Rows, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let shown: Vec<FieldRow> = rows
        .fields
        .iter()
        .filter(|field| !is_replaced(field))
        .map(|field| FieldRow {
            chain: Some(inheritance(Chain {
                project_scope: rows.project_scope,
                project: rows.project.as_deref(),
                field,
                device: rows.device.and_then(|device| device.iter().find(|other| other.path == field.path)),
                overrides: (rows.overrides)(field),
            })),
            field: field.clone(),
            host: None,
            project_scope: rows.project_scope,
            act: rows.act.clone(),
        })
        .collect();
    if shown.is_empty() {
        return None;
    }
    let (plain, folded): (Vec<_>, Vec<_>) = shown.into_iter().partition(|row| !is_advanced(&row.field));
    let group = Group::new();
    if plain.is_empty() || folded.is_empty() {
        return Some(group.children(plain.into_iter().chain(folded)).into_any_element());
    }
    let targets: Vec<SharedString> = folded.iter().map(|row| field_anchor(&row.field.path).into()).collect();
    let fold = advanced(&targets, |_, _| folded.into_iter().map(IntoElement::into_any_element).collect(), window, cx);
    Some(group.children(plain).child(fold).into_any_element())
}

/// The rows of a page read on other computers, every key they answered with: no page of theirs draws one apart.
pub(super) fn of_hosts(fields: &[HostField], project_scope: bool, act: HostAct) -> Option<AnyElement> {
    let row = |host: &HostField| {
        let (of, act) = (host.clone(), act.clone());
        FieldRow { field: host.field.clone(), host: Some(host.clone()), chain: None, project_scope, act: Rc::new(move |_, ask, window, cx| act(&of, ask, window, cx)) }
    };
    (!fields.is_empty()).then(|| Group::new().children(fields.iter().map(row)).into_any_element())
}

/// T3 Code's words for a key, in place of its name: the title, and what it does on this device and in a project.
fn words(field: &SettingField) -> Option<(&'static str, &'static str, &'static str)> {
    (field.path == ["enableAgentBrowserAccess"]).then_some((
        "Agent browser access",
        "Allow agents to use the shared browser. Projects can override it.",
        "Allow agents in this project to use the shared browser. Applies when the agent session next starts.",
    ))
}

#[derive(IntoElement)]
struct FieldRow {
    field: SettingField,
    /// The key as other computers hold it: their own words say where it comes from, not this device's chain.
    host: Option<HostField>,
    chain: Option<Inheritance>,
    project_scope: bool,
    act: Act,
}

const SCRIPTS: &str = "Set up to 50 actions as a JSON array. Project actions here override device defaults, then t3.json. Leave empty to inherit or enter [] to disable inherited scripts. Automatic setup needs Full access and approval.";
const NAMING: [&str; 2] = [
    "Manual keeps the original branch. Static uses up to five words from the first request with the branch name prefix (default t3). Semantic asks the model for a matching prefix. Custom uses your instructions. Both can cost an extra model call and fall back to Static.",
    "Automatic names can expose request text in Git. They apply after the first successful turn in a new, unpushed local worktree. Private chats are excluded. Only your settings can enable this.",
];

impl RenderOnce for FieldRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let FieldRow { field, host, chain, project_scope, act } = self;
        let id: SharedString = field_anchor(&field.path).into();
        let words = words(&field);
        let title: SharedString = words.map_or_else(|| field.label.clone().into(), |(title, ..)| tr(title, cx));
        let scripts = field.path[0] == "defaultProjectScripts";
        // The value of a list, a map or the environment needs the row's whole width.
        let wide = scripts || field.path[0] == "env" || is_advanced(&field);
        let set = {
            let (field, act) = (field.clone(), act.clone());
            Rc::new(move |value: Option<Value>, window: &mut Window, cx: &mut App| act(&field, Ask::Set(value), window, cx).detach())
        };
        let mixed = host.as_ref().is_some_and(|host| host.mixed);
        let says: SharedString = match &host {
            Some(host) if host.on.len() > 1 => host_status(host, cx).1,
            _ => field.marker.clone().into(),
        };
        // The engine's text field cannot be described: the group of its row is, in its place.
        let group = (scripts || !matches!(field.kind, FieldKind::Switch | FieldKind::Choice)).then(|| says.clone());
        let control = match field.kind {
            FieldKind::Switch | FieldKind::Choice if mixed => mixed_select(&field, title.clone(), set.clone(), window, cx).described_by(says).into_any_element(),
            FieldKind::Switch => {
                let set = set.clone();
                Switch::new("switch", field.value == true)
                    .name(title.clone())
                    .described_by(says)
                    .disabled(field.locked)
                    .on_change(move |on, window, cx| set(Some(on.into()), window, cx))
                    .into_any_element()
            }
            FieldKind::Choice => {
                let set = set.clone();
                let choices = field.choices.iter().map(|choice| Choice::new(choice.clone(), choice.clone()));
                let select = Select::new("choice", field.label.clone(), field.value.as_str().unwrap_or_default().to_string())
                    .options(choices)
                    .described_by(says)
                    .disabled(field.locked)
                    .on_change(move |value, window, cx| set(Some(value.to_string().into()), window, cx));
                Combo(select).into_any_element()
            }
            _ if scripts => Scripts { field: field.clone(), mixed, says, act: act.clone() }.into_any_element(),
            _ => TextRow { field: field.clone(), mixed, says, act: act.clone() }.into_any_element(),
        };
        let bare = field.marker.is_empty() && host.as_ref().is_none_or(|host| host.on.len() <= 1);
        let marker = |cx: &App| -> AnyElement { if field.locked { policy::linked("marker", field.marker.clone(), cx) } else { SharedString::from(field.marker.clone()).into_any_element() } };
        let status = match &host {
            Some(host) if host.on.len() > 1 => host_status(host, cx).0,
            Some(_) => SharedString::from(field.marker.clone()).into_any_element(),
            None => marker(cx),
        };
        let named = (field.path.join(".") == "worktree.branchNamingMode").then(|| format!("{} {}", tr(NAMING[0], cx), tr(NAMING[1], cx)).into());
        let help = if scripts { Some(SharedString::from(SCRIPTS)) } else { named };
        let secondary = look(cx).text_secondary;
        let row = Row::new(title).id(id).status((!bare).then_some(status)).says(group).roomy();
        let row = match words {
            Some((_, device, project)) => row.description(tr(if project_scope { project } else { device }, cx)),
            None => row,
        };
        let row = if field.set_here && !field.locked {
            let label = if project_scope { tr("Reset to inherited value", cx) } else { tr("Reset to default", cx) };
            row.reset(label, move |window, cx| set(None, window, cx))
        } else {
            row
        };
        let row = match chain {
            Some(chain) => {
                let quiet = !matches!(chain.state, State::Overridden | State::Locked) && chain.overridden_by.is_empty();
                row.inheritance(layers(chain, field, act), quiet)
            }
            None => row,
        };
        let row = row.children(help.map(|help| prose(help, 14., 20., secondary)));
        if wide { row.child(control) } else { row.control(control) }
    }
}

/// The layers button of a row: the chain its value comes down, and at device scope the projects that override it.
fn layers(chain: Inheritance, field: SettingField, act: Act) -> impl IntoElement {
    Layers { chain, field, act }
}

#[derive(IntoElement)]
struct Layers {
    chain: Inheritance,
    field: SettingField,
    act: Act,
}

impl RenderOnce for Layers {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let Layers { chain, field, act } = self;
        let summary = chain.summary.text(cx);
        let accent = chain.state == State::Overridden || !chain.overridden_by.is_empty();
        let name = tr_with("{overrideSummary}. Show where this value comes from", &[("overrideSummary", &summary)], cx);
        let look = look(cx);
        let (color, over, strong) = (if accent { look.window_primary } else { look.text_muted }, look.surface_muted, look.foreground);
        let tip = summary.clone();
        Popover::new("layers")
            .align(Align::Start)
            .w(px(320.))
            .p_0()
            .trigger(move |trigger| {
                let button = gpui_kit::base::Button::new("layers trigger").track_focus(&trigger.focus).accessibility_label(name).size(px(20.)).flex_none().rounded(radius::SM).cursor_pointer();
                let button = button.text_color(color).hover(move |style| style.bg(over).text_color(strong)).when(trigger.open, |button| button.bg(over).text_color(strong)).child(icon("layers", 12.));
                Tooltip::text(tip).focus(&trigger.focus).on(button)
            })
            .content(move |popup, window, cx| {
                let part = || div().px(px(12.)).py(px(10.));
                let first = if chain.layers.is_empty() { part().child(super::layout::described(summary, cx)) } else { part().child(chain_list(&chain, cx)) };
                let border = crate::look::look(cx).border;
                let close = Rc::new(closes(popup));
                let overridden = (!chain.overridden_by.is_empty()).then(|| part().border_t_1().border_color(border).child(overridden_by(&chain.overridden_by, &field, act, close, window, cx)));
                // Out to the popup's own edge, which is the box the web gives this name.
                div()
                    .id("chain")
                    .data("class", "settings-inheritance")
                    .m(px(-1.))
                    .border_1()
                    .border_color(gpui_kit::transparent_black())
                    .max_h(px(512.))
                    .overflow_y_scroll()
                    .child(first)
                    .children(overridden)
            })
    }
}

fn chain_list(chain: &Inheritance, cx: &mut App) -> impl IntoElement + use<> {
    let effective = chain.layers.iter().position(|layer| layer.effective);
    let rows = chain.layers.iter().enumerate().map(|(index, layer)| {
        let label = if matches!(layer.key, LayerKey::Device | LayerKey::Default) { tr(&layer.label, cx) } else { layer.label.clone() };
        // A layer over the one in effect sets nothing; one under it may be hidden by it.
        let over = effective.is_none_or(|effective| index < effective);
        let value: SharedString = layer.value.clone().map(Into::into).unwrap_or_else(|| if over { tr("Inherits", cx) } else { SharedString::default() });
        let look = look(cx);
        let mark = div().size(px(14.)).flex_none().text_color(look.window_primary).children(layer.effective.then(|| icon("check", 14.)));
        let name = div().min_w_0().flex_1().truncate().child(label).when(layer.effective, |name| name.font_weight(gpui_kit::FontWeight::MEDIUM).text_color(look.foreground));
        let value = div().flex().flex_none().items_center().gap(px(6.)).font_features(tabular()).child(div().max_w(px(128.)).truncate().child(value)).child(mark);
        let row = div().id(index).when(layer.effective, |row| row.data("effective", "").bg(fade(look.foreground, 0.06)));
        row.flex().items_center().gap(px(12.)).rounded(radius::MD).px(px(8.)).py(px(4.)).child(name).child(value)
    });
    let rows: Vec<_> = rows.collect();
    text(div(), 400, 14., 20.).id("layers").data("class", "settings-inheritance-layers").flex().flex_col().text_color(look(cx).text_muted).children(rows)
}

type Close = Rc<dyn Fn(&gpui_kit::ClickEvent, &mut Window, &mut App)>;

fn overridden_by(entries: &[Override], field: &SettingField, act: Act, close: Close, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let muted = look(cx).text_muted;
    let reset = {
        let (field, act, close) = (field.clone(), act.clone(), close.clone());
        let label = if entries.len() == 1 { tr("Reset it", cx) } else { tr("Reset all", cx) };
        link("reset overrides", label, window, cx).on_click(move |event, window, cx| {
            close(event, window, cx);
            act(&field, Ask::ResetOverride, window, cx).detach();
        })
    };
    let head = text(div(), 400, 12., 16.).flex().items_center().justify_between().gap(px(12.)).px(px(8.)).text_color(muted).child(tr("Overridden by", cx)).child(reset);
    let rows: Vec<_> = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let (field, act, close, path) = (field.clone(), act.clone(), close.clone(), entry.path.clone());
            let open = link(("override", index), entry.project.clone(), window, cx).on_click(move |event, window, cx| {
                close(event, window, cx);
                act(&field, Ask::OpenProject(path.clone()), window, cx).detach();
            });
            let open = match &entry.path {
                Some(path) => Tooltip::text(path.clone()).on(open),
                None => open,
            };
            div().flex().items_center().gap(px(12.)).px(px(8.)).py(px(4.)).child(div().flex().min_w_0().flex_1().child(open)).child(div().max_w(px(128.)).truncate().child(entry.value.clone()))
        })
        .collect();
    div().child(head).child(text(div(), 400, 14., 20.).mt(px(2.)).text_color(muted).children(rows))
}

/// What each computer holds of a key: one line while they agree, and one for each where they differ or override. With
/// the same in words, for who has the row read out.
fn host_status(host: &HostField, cx: &App) -> (AnyElement, SharedString) {
    let values = host_values(host);
    if !host.mixed && !values.iter().any(|entry| entry.overrides) {
        // A text field shows only what the scope itself sets, and not even that when one of the computers does not.
        let value = if host.field.kind == FieldKind::Text && host.field.own.is_empty() { display_value(&host.field) } else { String::new() };
        let words = if value.is_empty() { tr("The same on each computer", cx) } else { tr_with("{value}, the same on each computer", &[("value", &value)], cx) };
        return (words.clone().into_any_element(), words);
    }
    let line = |entry: &super::hosts::HostValue| {
        let source = if entry.overrides { "{computer}: {value}, set for this project" } else { "{computer}: {value}" };
        tr_with(source, &[("computer", &entry.name), ("value", &entry.value)], cx)
    };
    let mixed = host.mixed.then(|| tr("Mixed", cx));
    let lines: Vec<SharedString> = values.iter().map(line).collect();
    let says = mixed.iter().chain(&lines).map(SharedString::as_ref).collect::<Vec<_>>().join(" ");
    let mixed = mixed.map(|mixed| div().font_weight(gpui_kit::FontWeight::BOLD).child(mixed));
    (div().flex().flex_wrap().gap_x(px(12.)).children(mixed).children(lines).into_any_element(), says.into())
}

/// A switch or a choice the computers hold different values of: nothing is chosen until one is chosen for all.
fn mixed_select(field: &SettingField, title: SharedString, set: Then<Option<Value>>, _: &mut Window, cx: &mut App) -> Select {
    let switch = field.kind == FieldKind::Switch;
    let choices =
        if switch { vec![Choice::new("true", tr("On", cx)), Choice::new("false", tr("Off", cx))] } else { field.choices.iter().map(|choice| Choice::new(choice.clone(), choice.clone())).collect() };
    let change = move |value: &SharedString, window: &mut Window, cx: &mut App| set(Some(if switch { (*value == "true").into() } else { value.to_string().into() }), window, cx);
    native_select("mixed", title, "", choices, change).placeholder(tr("Mixed", cx)).disabled(field.locked)
}

/// What is typed in a row beside what is stored.
struct Draft<S: 'static> {
    input: Entity<S>,
    stored: SharedString,
    row: (SettingField, Act),
    _typed: Subscription,
}

/// A number's text, or none when it is no number: "1e3" is one, "-2" is not taken.
fn number(typed: &str, whole: bool) -> Option<Value> {
    let number: f64 = typed.trim().parse().ok().filter(|number: &f64| number.is_finite() && *number >= 0.)?;
    if whole || number.fract() == 0. { Some((number.round() as u64).into()) } else { Some(number.into()) }
}

/// A number or text key: written when the field is left or Enter is pressed, so each keystroke is not a write.
#[derive(IntoElement)]
struct TextRow {
    field: SettingField,
    /// The computers hold different values: the field is empty and says so.
    mixed: bool,
    /// Where the value comes from, as the line under the title has it.
    says: SharedString,
    act: Act,
}

impl TextRow {
    fn save(draft: &Entity<Draft<InputState>>, window: &mut Window, cx: &mut App) {
        let this = draft.read(cx);
        let (typed, stored, input, (field, act)) = (this.input.read(cx).value(), this.stored.clone(), this.input.clone(), this.row.clone());
        if typed == stored {
            return;
        }
        if !matches!(field.kind, FieldKind::Number | FieldKind::Whole) {
            let written = act(&field, Ask::Type(typed.to_string()), window, cx);
            if field.path[0] == "env" {
                let draft = draft.downgrade();
                window
                    .spawn(cx, async move |cx| {
                        if !written.await {
                            return;
                        }
                        // Changing a value need not change its mask. The clear text goes, and a newer edit stays.
                        let _ = draft.update_in(cx, |draft, window, cx| {
                            if input.read(cx).value() == typed {
                                input.update(cx, |input, cx| input.set_value(draft.stored.clone(), window, cx));
                            }
                        });
                    })
                    .detach();
            }
            return;
        }
        let value = if typed.trim().is_empty() { None } else { number(&typed, field.kind == FieldKind::Whole) };
        if value.is_none() && !typed.trim().is_empty() {
            return input.update(cx, |input, cx| input.set_value(stored, window, cx));
        }
        act(&field, Ask::Set(value), window, cx).detach();
    }
}

impl RenderOnce for TextRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let TextRow { field, mixed, says, act } = self;
        let numeric = matches!(field.kind, FieldKind::Number | FieldKind::Whole);
        let environment = field.path[0] == "env";
        let stored: SharedString = match (mixed, numeric) {
            (true, _) => SharedString::default(),
            (false, true) if field.set_here => field.value.to_string().into(),
            (false, true) => SharedString::default(),
            (false, false) => field.own.clone().into(),
        };
        let draft = window.use_keyed_state("draft", cx, |window, cx| {
            let input = cx.new(|cx| InputState::new(window, cx).default_value(stored.clone()));
            let typed = cx.subscribe_in(&input, window, |_, input, event: &InputEvent, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => window.blur(cx),
                InputEvent::Blur => {
                    let _ = input;
                    let draft = cx.entity();
                    window.defer(cx, move |window, cx| TextRow::save(&draft, window, cx));
                }
                InputEvent::Focus => {}
            });
            Draft { input, stored: stored.clone(), row: (field.clone(), act.clone()), _typed: typed }
        });
        let input = draft.read(cx).input.clone();
        // A reset or a write elsewhere changes what is stored; the field shows it.
        let moved = draft.read(cx).stored != stored;
        draft.update(cx, |draft, _| (draft.stored, draft.row) = (stored.clone(), (field.clone(), act)));
        let placeholder = if mixed {
            tr("Mixed", cx)
        } else if numeric {
            field.value.to_string().into()
        } else {
            SharedString::default()
        };
        let hidden = environment && input.read(cx).value() != stored;
        input.update(cx, |input, cx| {
            if moved {
                input.set_value(stored.clone(), window, cx);
            }
            if input.presentation().placeholder() != &placeholder {
                input.set_placeholder(placeholder, window, cx);
            }
            input.set_masked(hidden && !moved, window, cx);
        });
        let frame = Frame::of(window, cx);
        let (width, held) = (if numeric { 128. } else { 256. }, input.clone());
        let whole = !frame.beside || environment || is_advanced(&field);
        div()
            .map(|slot| if whole { slot.w_full() } else { slot.w(px(width)) })
            .on_action(move |_: &Escape, window, cx| {
                // An unhandled Escape closes the settings; a draft is dropped first.
                if held.read(cx).value() == stored {
                    return cx.propagate();
                }
                held.update(cx, |input, cx| input.set_value(stored.clone(), window, cx));
            })
            .child(Input::new(&input, field.label.clone()).described_by(says).disabled(field.locked).w_full())
    }
}

/// The projects' scripts as JSON, in a field of several lines.
#[derive(IntoElement)]
struct Scripts {
    field: SettingField,
    mixed: bool,
    says: SharedString,
    act: Act,
}

impl RenderOnce for Scripts {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Scripts { field, mixed, says, act } = self;
        let stored: SharedString = if mixed { SharedString::default() } else { field.own.clone().into() };
        let hint = if mixed { tr("Mixed", cx) } else { r#"[{"name":"Build","command":"bun run build","icon":"build"}]"#.into() };
        let draft = window.use_keyed_state("draft", cx, |window, cx| {
            let input = cx.new(|cx| TextareaState::new(window, cx).default_value(stored.clone()).placeholder(hint));
            let typed = cx.subscribe_in(&input, window, |this: &mut Draft<TextareaState>, input, event: &InputEvent, window, cx| {
                let typed = input.read(cx).value();
                if matches!(event, InputEvent::Blur) && typed != this.stored {
                    let (field, act) = this.row.clone();
                    window.defer(cx, move |window, cx| act(&field, Ask::Type(typed.to_string()), window, cx).detach());
                }
            });
            Draft { input, stored: stored.clone(), row: (field.clone(), act.clone()), _typed: typed }
        });
        let input = draft.read(cx).input.clone();
        if draft.read(cx).stored != stored {
            input.update(cx, |input, cx| input.set_value(stored.clone(), window, cx));
        }
        draft.update(cx, |draft, _| (draft.stored, draft.row) = (stored.clone(), (field.clone(), act)));
        let held = input.clone();
        let (border, mono) = (look(cx).border, look(cx).mono.clone());
        // It stood in a line of text on the web, with the room for the line's descenders under it.
        div()
            .pb(px(6.))
            .on_action(move |_: &Escape, window, cx| {
                if held.read(cx).value() == stored {
                    return cx.propagate();
                }
                held.update(cx, |input, cx| input.set_value(stored.clone(), window, cx));
            })
            .child(text(
                Textarea::new(&input, field.label.clone())
                    .described_by(says)
                    .disabled(field.locked)
                    .min_h(px(96.))
                    .w_full()
                    .rounded(radius::MD)
                    .border_color(border)
                    .bg(gpui_kit::transparent_black())
                    .p(px(0.))
                    .font(mono),
                400,
                12.,
                16.,
            ))
    }
}

/// The MCP servers every session gets when it starts: a command line, or an http URL.
#[derive(IntoElement)]
pub(super) struct McpServers {
    pub servers: Vec<McpEntry>,
    /// Why they cannot be changed; empty when they can.
    pub locked: String,
    pub add: Add,
    pub remove: Then<usize>,
}

impl RenderOnce for McpServers {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let frame = Frame::of(window, cx);
        let locked = !self.locked.is_empty();
        let new = |window: &mut Window, cx: &mut App| cx.new(|cx| InputState::new(window, cx));
        let fields = window.use_keyed_state("new server", cx, |window, cx| [new(window, cx), new(window, cx)]).read(cx).clone();
        let (muted, mono, line) = (look(cx).text_muted, look(cx).mono.clone(), hairline(cx));
        let rows: Vec<_> = self
            .servers
            .iter()
            .enumerate()
            .map(|(index, server)| {
                let remove = self.remove.clone();
                let button = Button::new(("remove", index)).variant(Variant::Ghost).size_of(Size::Sm).disabled(locked).label(tr("Remove", cx)).on_click(move |_, window, cx| remove(index, window, cx));
                text(div(), 400, 14., 20.)
                    .id(SharedString::from(server.name.clone()))
                    .role(Role::ListItem)
                    .aria_label(server.name.clone())
                    .flex()
                    .min_h(px(44.))
                    .items_center()
                    .gap(px(8.))
                    .px(px(frame.inset))
                    .py(px(8.))
                    .when(index > 0, |row| row.border_t_1().border_color(line))
                    .child(div().flex_none().font_weight(gpui_kit::FontWeight::MEDIUM).child(server.name.clone()))
                    .child(div().min_w_0().flex_1().truncate().text_size(px(12.)).font(mono.clone()).text_color(muted).child(server.target.clone()))
                    .child(button)
            })
            .collect();
        let list = (!rows.is_empty()).then(|| div().id("servers").role(Role::List).aria_label(tr("MCP servers", cx)).children(rows));
        let refused = locked.then(|| super::layout::note(self.locked.clone(), window, cx));
        let submit: Press = {
            let (add, fields) = (self.add, fields.clone());
            Rc::new(move |window, cx| {
                if locked {
                    return;
                }
                let [name, target] = [0, 1].map(|at| fields[at].read(cx).value().to_string());
                let (added, fields) = (add(name, target, window, cx), fields.clone());
                window
                    .spawn(cx, async move |cx| {
                        if added.await {
                            let _ = cx.update(|window, cx| fields.iter().for_each(|field| field.update(cx, |field, cx| field.set_value("", window, cx))));
                        }
                    })
                    .detach();
            })
        };
        let enter = submit.clone();
        let form = div()
            .flex()
            .flex_wrap()
            .items_end()
            .gap(px(8.))
            .p(px(12.))
            .px(px(frame.inset))
            .capture_action(move |_: &gpui_kit::component::input::Enter, window, cx| {
                cx.stop_propagation();
                enter(window, cx);
            })
            .child(Input::new(&fields[0], tr("Name", cx)).labelled().w(px(144.)))
            .child(div().min_w(px(192.)).flex_1().child(Input::new(&fields[1], tr("Command and arguments, or an http URL", cx)).labelled()))
            .child(Button::new("add server").variant(Variant::Secondary).disabled(locked).label(tr("Add server", cx)).on_click(move |_, window, cx| submit(window, cx)));
        Group::new().children(list).children(refused).child(form)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_taken_as_it_is_typed_and_nothing_else() {
        assert_eq!(number(" 12 ", true), Some(12.into()));
        assert_eq!(number("12.6", true), Some(13.into()));
        assert_eq!(number("12.5", false), Some(12.5.into()));
        assert_eq!([number("-1", false), number("many", true), number("inf", false)], [None, None, None]);
    }
}
