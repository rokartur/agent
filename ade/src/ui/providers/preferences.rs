//! Settings → Providers → Agent CLI preferences: the order providers are tried in, the models' context windows and
//! Headroom (`agent-preferences.tsx`).

use std::rc::Rc;

use ade_host::tool_settings::RoutingEdit;
use gpui_kit::component::input as kit;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Focusable as _, Role, SharedString, Window, div, px};
use serde_json::Value;

use super::parts::{bring, failed, keys, line, long_list, mask, muted, put, quiet, small};
use super::{custom, defaults};
use crate::look::{look, radius, text};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Header, body};
use crate::ui::kit::input::Input;
use crate::ui::kit::segmented_control::SegmentedControl;
use crate::ui::kit::switch::Switch;
use crate::ui::settings::forms::Draft;
use crate::ui::settings::layout::{Frame, follow, narrower};
use crate::ui::settings::limits::{self, Group, routing, saving};

const PART: &str = "agent-preferences";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Panel {
    Order,
    Windows,
    Url,
    Token,
}

impl Panel {
    fn title(self) -> &'static str {
        match self {
            Panel::Order => "Provider order",
            Panel::Windows => "Context windows",
            Panel::Url => "Headroom URL",
            Panel::Token => "Headroom token",
        }
    }
}

fn save(change: RoutingEdit, cx: &mut App) {
    if !saving(PART, cx).read(cx).busy {
        limits::save(PART, change, |_| {}, cx).detach();
    }
}

fn list(data: &Value) -> Vec<SharedString> {
    data.as_array().into_iter().flatten().filter_map(|name| Some(SharedString::from(name.as_str()?.to_string()))).collect()
}

pub fn preferences(locked: bool, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let held = routing(cx);
    follow(&held, window, cx);
    let Some(data) = held.data(cx).cloned() else { return held.error(cx).cloned().map(|error| failed(error, cx).into_any_element()) };
    let locked = locked || data["managed"] == true;
    let now = saving(PART, cx);
    let (busy, error) = (now.read(cx).busy, now.read(cx).error.clone());
    let off = locked || busy;
    // The dialog says what went wrong while it is open.
    let asking = window.use_keyed_state("panel", cx, |_, _| false);
    let open = |panel: Panel| {
        let asking = asking.clone();
        small(panel.title(), panel.title(), Variant::Secondary).disabled(off).on_click(move |_, window, cx| show(panel, &asking, window, cx)).into_any_element()
    };
    let url = data["url"].as_str().filter(|url| !url.is_empty()).unwrap_or("Local proxy");
    let token = if data["has_token"] == true { "Token saved" } else { "No token" };
    let headroom = Switch::new("headroom", data["headroom"] == true).name("Use Headroom").disabled(off).on_change(|enabled, _, cx| save(RoutingEdit::Headroom { enabled }, cx));
    let service = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .child(headroom)
        .child(text(div(), 400, 14., 20.).child("Use Headroom"))
        .child(open(Panel::Url))
        .child(open(Panel::Token))
        .child(quiet(format!("{url} · {token}"), cx).min_w_0());
    let mut parts = vec![
        text(div(), 400, 16., 24.).id("title").role(Role::Heading).aria_level(2).child("Agent CLI preferences").into_any_element(),
        muted("Changes apply to new sessions on this device.", cx).into_any_element(),
        line([open(Panel::Order), open(Panel::Windows)]).items_center().into_any_element(),
        service.into_any_element(),
    ];
    parts.extend(defaults::agent_defaults("providers", locked, window, cx));
    parts.extend(limits::section(Group::Accounts, locked, window, cx));
    parts.extend(limits::section(Group::HeadroomEnv, locked, window, cx));
    let fixed = off || list(&data["locked"]).iter().any(|key| key == "custom_providers");
    parts.extend(custom::section(&data["custom"], &held, busy, fixed, |cx| save(RoutingEdit::OpenCustomProviders, cx), window, cx));
    if !error.is_empty() && !*asking.read(cx) {
        parts.push(failed(error, cx).into_any_element());
    }
    let inset = Frame::of(window, cx).inset;
    let page = div().id("Agent CLI preferences").role(Role::Region).aria_label("Agent CLI preferences").flex().flex_col().gap(px(8.)).px(px(inset)).pb(px(12.)).children(parts);
    Some(narrower(2. * inset, page).into_any_element())
}

fn show(panel: Panel, asking: &Entity<bool>, window: &mut Window, cx: &mut App) {
    // What went wrong before says nothing of what is asked now.
    saving(PART, cx).update(cx, |saving, _| saving.error = SharedString::default());
    put(asking, true, cx);
    let most = window.viewport_size().width * 0.94;
    let shut = asking.clone();
    Dialog::new(move |dialog, window, cx| {
        let saving = saving(PART, cx);
        let (busy, error) = (saving.read(cx).busy, saving.read(cx).error.clone());
        let held = routing(cx);
        follow(&held, window, cx);
        let data = held.data(cx).cloned().unwrap_or_default();
        let off = busy || data["managed"] == true;
        let close = dialog.clone();
        let content = match panel {
            Panel::Order | Panel::Windows => routing_list(panel == Panel::Order, &data, off, window, cx),
            Panel::Url | Panel::Token => value_form(panel, &data, off, Rc::new(move |window, cx| close.close(window, cx)), window, cx),
        };
        div().child(Header::new(dialog).title(panel.title())).child(body().child(content).children((!error.is_empty()).then(|| failed(error, cx))))
    })
    .name(panel.title())
    .w(px(576.))
    .max_w(most)
    .on_ask(|_, _, cx| !saving(PART, cx).read(cx).busy)
    .on_close(move |_, cx| {
        saving(PART, cx).update(cx, |saving, _| saving.error = SharedString::default());
        put(&shut, false, cx);
    })
    .open(window, cx);
}

fn value_form(panel: Panel, data: &Value, off: bool, close: Rc<dyn Fn(&mut Window, &mut App)>, window: &mut Window, cx: &mut App) -> AnyElement {
    let secret = panel == Panel::Token;
    // The first answer only: a form is not written over while it is typed in.
    let stored = window.use_keyed_state("stored", cx, |_, _| if secret { String::new() } else { data["url"].as_str().unwrap_or_default().to_string() }).read(cx).clone();
    let draft = Draft::of("value", &stored, "", window, cx);
    if secret {
        mask(&draft, window, cx);
    }
    let submit: Rc<dyn Fn(String, &mut Window, &mut App)> = Rc::new(move |value, window, cx| {
        let edit = if secret { RoutingEdit::Token { value } } else { RoutingEdit::Url { value } };
        let (kept, close) = (limits::save(PART, edit, |_| {}, cx), close.clone());
        window
            .spawn(cx, async move |cx| {
                if kept.await.is_ok() {
                    let _ = cx.update(|window, cx| close(window, cx));
                }
            })
            .detach();
    });
    Draft::on_submit(&draft, (!off).then(|| submit.clone()), cx);
    let words = if secret { "Enter a replacement or save an empty field to remove the token." } else { "Leave empty to use the local proxy." };
    let input = Input::new(&draft.read(cx).input.clone(), panel.title()).labelled().description(words);
    let button = Button::new("save").label("Save").disabled(off).on_click(move |_, window, cx| submit(Draft::text(&draft, cx), window, cx));
    div().flex().flex_col().gap(px(12.)).child(div().id("preference").data("agent-preference", "").child(input)).child(div().flex().child(button)).into_any_element()
}

const SORTS: [(&str, &str); 3] = [("default", "Default"), ("alphabetical", "Alphabetical"), ("manual", "Manual")];

#[derive(Default)]
struct Walk {
    second: bool,
    index: usize,
    query: String,
}

/// "200k", or "Auto" for the window the CLI picks itself.
fn window_size(size: Option<f64>) -> String {
    size.filter(|size| *size > 0.).map_or_else(|| "Auto".into(), |size| format!("{}k", size / 1000.))
}

fn routing_list(order: bool, data: &Value, off: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let walk = window.use_keyed_state("walk", cx, |_, _| Walk::default());
    let filter = Draft::of("filter", "", "Filter models", window, cx);
    let combo = window.use_keyed_state("combo", cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let root = window.use_keyed_state("root", cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let second = walk.read(cx).second;
    let search = !order && second;
    let labels = if order { ["Models", "Web search"] } else { ["Providers", "Models"] };
    let query = Draft::text(&filter, cx);
    if walk.read(cx).query != query {
        walk.update(cx, |walk, _| (walk.query, walk.index) = (query.clone(), 0));
    }
    let known = match (search, second) {
        (true, _) => &data["models"],
        (_, true) => &data["search"],
        _ => &data["providers"],
    };
    let mut rows = list(known);
    if search {
        let query = query.to_lowercase();
        rows.retain(|name| name.to_lowercase().contains(&query));
    }
    let rows = Rc::new(rows);
    let selected = walk.read(cx).index.min(rows.len().saturating_sub(1));
    let target = rows.get(selected).cloned();
    let select = {
        let walk = walk.clone();
        move |at: usize, cx: &mut App| {
            walk.update(cx, |walk, cx| {
                walk.index = at;
                cx.notify();
            })
        }
    };
    let enter = {
        let (walk, filter, combo) = (walk.clone(), filter.clone(), combo.clone());
        move |next: bool, window: &mut Window, cx: &mut App| {
            walk.update(cx, |walk, cx| {
                (walk.second, walk.index) = (next, 0);
                cx.notify();
            });
            let handle = if !order && next { filter.read(cx).input.focus_handle(cx) } else { combo.clone() };
            handle.focus(window, cx);
        }
    };
    let last = rows.len().saturating_sub(1);
    let shift = {
        let (select, target) = (select.clone(), target.clone());
        move |up: bool, cx: &mut App| {
            let Some(target) = target.as_ref().filter(|_| !off) else { return };
            if !order {
                return save(RoutingEdit::Window { target: target.to_string(), forward: !up }, cx);
            }
            let next = if up { selected.saturating_sub(1) } else { (selected + 1).min(last) };
            if next != selected {
                select(next, cx);
                save(RoutingEdit::Move { search: second, provider: target.to_string(), up }, cx);
            }
        }
    };
    let pressed = {
        let (combo, filter, enter, select, shift) = (combo.clone(), filter.clone(), enter.clone(), select.clone(), shift.clone());
        move |key: &gpui_kit::Keystroke, window: &mut Window, cx: &mut App| {
            let held = key.modifiers;
            let here = combo.is_focused(window) || filter.read(cx).input.focus_handle(cx).is_focused(window);
            let known = matches!(key.key.as_str(), "tab" | "up" | "down") || (!order && matches!(key.key.as_str(), "left" | "right"));
            if !here || !known || held.platform || held.control || held.alt {
                return false;
            }
            if off {
                return true;
            }
            match key.key.as_str() {
                "tab" => enter(!second, window, cx),
                "up" | "down" if order && held.shift => shift(key.key == "up", cx),
                "up" => select(selected.saturating_sub(1), cx),
                "down" => select((selected + 1).min(last), cx),
                way => shift(way == "left", cx),
            }
            true
        }
    };
    keys(&root, pressed, window, cx);
    // The first control of a dialog has the focus; this one's is the field the keys mean.
    let entered = window.use_keyed_state("entered", cx, |_, _| false);
    if !*entered.read(cx) {
        entered.update(cx, |entered, _| *entered = true);
        let combo = combo.clone();
        window.defer(cx, move |window, cx| window.defer(cx, move |window, cx| combo.focus(window, cx)));
    }
    let sort = order.then(|| {
        let at = SORTS.iter().position(|(value, _)| data["sort"] == *value).unwrap_or(0);
        let control = SegmentedControl::new("sort", "Provider sort", SORTS.map(|(_, label)| SharedString::from(label)), at);
        div().flex().child(control.on_choose(|at, _, cx| save(RoutingEdit::Sort { value: SORTS[at].0.into() }, cx)))
    });
    let tabs = labels.into_iter().enumerate().map(|(at, label)| {
        let (enter, chosen) = (enter.clone(), second == (at == 1));
        small(label, label, if chosen { Variant::Secondary } else { Variant::Ghost }).on_click(move |_, window, cx| enter(at == 1, window, cx)).into_any_element()
    });
    let tabs = line(tabs.collect::<Vec<_>>());
    let field = if search {
        let mut inside = kit::Input::new(&filter.read(cx).input).appearance(false).bordered(false).focus_bordered(false).role(Role::EditableComboBox).aria_label("Filter models");
        *inside.style() = text(gpui_kit::StyleRefinement::default(), 400, 14., 20.).p(px(8.));
        let ring = filter.read(cx).input.focus_handle(cx).is_focused(window).then(|| crate::ui::kit::focus_ring(radius::MD, 1., 1., cx));
        div().relative().rounded(radius::MD).border_1().border_color(look(cx).border).child(inside).children(ring).into_any_element()
    } else {
        let name = format!("Navigate {}", labels[usize::from(second)]);
        let ring = combo.is_focused(window).then(|| crate::ui::kit::focus_ring(radius::MD, 1., 1., cx));
        let quiet = look(cx).text_muted;
        text(div(), 400, 14., 20.)
            .id("combo")
            .role(Role::ComboBox)
            .aria_label(name)
            .aria_expanded(true)
            .aria_value(target.clone().unwrap_or_default())
            .track_focus(&combo.clone().tab_stop(true))
            .relative()
            .rounded(radius::MD)
            .border_1()
            .border_color(look(cx).border)
            .p(px(8.))
            .cursor_text()
            .map(|field| match &target {
                Some(target) => field.child(target.clone()),
                None => field.text_color(quiet).child("Select an entry"),
            })
            .children(ring)
            .into_any_element()
    };
    let most = f32::from(window.viewport_size().height) * 0.34;
    const ROW: f32 = 36.;
    let view = (rows.len() as f32 * ROW).min(most);
    bring("routing", selected, ROW, view, window, cx);
    let (names, sizes, back) = (rows.clone(), data["windows"].clone(), look(cx).surface_muted);
    let draw = move |at: usize, _: &mut Window, _: &mut App| {
        let (name, select) = (names[at].clone(), select.clone());
        let size = (!order).then(|| div().flex_none().child(window_size(sizes[name.as_ref()].as_f64())));
        text(div(), 400, 14., 20.)
            .id("option")
            .role(Role::ListBoxOption)
            .aria_label(name.clone())
            .aria_selected(at == selected)
            .flex()
            .h(px(ROW))
            .justify_between()
            .gap(px(8.))
            .rounded(radius::MD)
            .p(px(8.))
            .cursor_pointer()
            .hover(move |style| style.bg(back))
            .when(at == selected, |row| row.bg(back))
            .on_click(move |_, _, cx| select(at, cx))
            .child(div().min_w_0().truncate().child(name))
            .children(size)
            .into_any_element()
    };
    let listed = if rows.is_empty() {
        div().min_h(px(40.)).child(muted("No matching models.", cx)).into_any_element()
    } else {
        div().min_h(px(40.)).child(long_list("routing", Role::ListBox, rows.len(), ROW, most, draw, window, cx).name(labels[usize::from(second)])).into_any_element()
    };
    let step = |up: bool, label: &'static str, end: usize| {
        let shift = shift.clone();
        small(label, label, Variant::Secondary).disabled(off || target.is_none() || (order && selected == end)).on_click(move |_, _, cx| shift(up, cx)).into_any_element()
    };
    let steps = if order { [step(true, "Move up", 0), step(false, "Move down", last)] } else { [step(true, "Previous size", 0), step(false, "Next size", last)] };
    let moves = if order { "Shift+↑ and Shift+↓ move a provider." } else { "← and → change the window. Auto removes the override." };
    div()
        .track_focus(&root)
        .flex()
        .flex_col()
        .gap(px(12.))
        .children(sort)
        .child(tabs)
        .child(div().id("preference").data("agent-preference", "").child(field))
        .child(listed)
        .child(line(steps))
        .child(quiet(format!("Tab switches lists. {moves} Esc closes."), cx))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_named_in_thousands_or_left_to_the_cli() {
        assert_eq!(window_size(Some(200_000.)), "200k");
        assert_eq!(window_size(Some(1_048_576.)), "1048.576k");
        assert_eq!(window_size(None), "Auto");
    }
}
