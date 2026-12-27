//! The shortcut sheet (`shortcuts.tsx`): every command with its keys, and a recorder that rebinds it in
//! keybindings.json.

use gpui_kit::base::{self, ScrollbarAxis};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, ElementId, FocusHandle, Role, ScrollHandle, SharedString, Subscription, Window, div, px, relative};

use super::rules::{self, KeyState, Stroke};
use super::settings::pretty;
use super::{Command, MAC, Recorded, Recording, file};
use crate::look::{look, radius, text};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::scroll_area::{Kind, Scrollbars};
use crate::ui::kit::tooltip;
use crate::ui::kit::{focus_ring, focus_visible, known_by};

pub fn open(window: &mut Window, cx: &mut App) -> Handle {
    let sheet = cx.new(|_| Sheet { recording: None, error: SharedString::default(), scroll: ScrollHandle::new() });
    Dialog::new(move |dialog, _, _| div().child(Header::new(dialog).title("Keyboard shortcuts").description("Saved to ~/.agents/app/keybindings.json.")).child(body().child(sheet.clone())))
        .name("Keyboard shortcuts")
        .w(px(640.))
        .max_w(relative(0.9))
        .open(window, cx)
}

struct Sheet {
    recording: Option<(Command, Recording, Subscription)>,
    error: SharedString,
    scroll: ScrollHandle,
}

/// The command already on one of `strokes` where `id` runs, by the rules in force and their conditions, as the sheet
/// tells it.
fn conflict(state: &KeyState, id: &str, strokes: &[Stroke], cx: &App) -> Option<SharedString> {
    let context = super::context(cx);
    let when = context.spec(id)?.when.as_ref();
    let (stroke, other) = strokes.iter().find_map(|stroke| Some((stroke, rules::conflict(&state.rules, id, stroke, when, MAC)?)))?;
    let title = context.spec(&other.command).map_or(&other.command, |spec| &spec.title);
    Some(format!("{} is already assigned to {title}. Choose another shortcut or remove that binding first.", rules::label(stroke, MAC)).into())
}

fn default_strokes(id: &str, cx: &App) -> Vec<Stroke> {
    super::context(cx).defaults_of(id).into_iter().map(|rule| rule.stroke).collect()
}

impl Sheet {
    fn record(&mut self, id: Command, focus: &FocusHandle, window: &mut Window, cx: &mut Context<Sheet>) {
        self.error = SharedString::default();
        focus.focus(window, cx);
        let left = cx.on_blur(focus, window, |this, _, cx| this.stop(cx));
        let this = cx.weak_entity();
        let keys = super::record(window, cx, move |heard, _, cx| drop(this.update(cx, |this, cx| this.heard(heard, cx))));
        self.recording = Some((id, keys, left));
        cx.notify();
    }

    fn stop(&mut self, cx: &mut Context<Sheet>) {
        self.recording = None;
        cx.notify();
    }

    fn heard(&mut self, heard: Recorded, cx: &mut Context<Sheet>) {
        // Backspace with nothing recorded stops; Remove takes a key away.
        let Recorded::Key(key) = heard else { return self.stop(cx) };
        let (Some((id, ..)), Some(state), Ok(stroke)) = (&self.recording, super::state(cx), rules::parse_key(&key, MAC)) else { return };
        let id = id.clone();
        // A conflicting key leaves it recording for another try.
        if let Some(taken) = conflict(&state, &id, std::slice::from_ref(&stroke), cx) {
            self.error = taken;
            return cx.notify();
        }
        // The default key recorded again is the default, alternates and all, as Reset leaves it.
        let default = default_strokes(&id, cx).first() == Some(&stroke);
        self.save(id, Some(key), default, cx);
    }

    /// Saves a key, none, or the default again.
    fn save(&mut self, id: Command, key: Option<String>, default: bool, cx: &mut Context<Sheet>) {
        self.stop(cx);
        let strokes = if default { default_strokes(&id, cx) } else { key.iter().filter_map(|key| rules::parse_key(key, MAC).ok()).collect() };
        if let Some(taken) = super::state(cx).and_then(|state| conflict(&state, &id, &strokes, cx)) {
            self.error = taken;
            return;
        }
        let context = super::context(cx);
        let edit = file::edit(move |state| if default { rules::reset(state, &id) } else { rules::set_key(state, context, &id, key.as_deref()) }, context, cx);
        cx.spawn(async move |this, cx| {
            let saved = edit.await;
            let _ = this.update(cx, |this, cx| {
                this.error = saved.err().unwrap_or_default().into();
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Sheet>) -> impl IntoElement {
        let rows: Vec<_> = super::commands(cx).iter().map(|spec| self.row(&spec.id, &spec.title, window, cx).into_any_element()).collect();
        let look = look(cx);
        let error = (!self.error.is_empty()).then(|| div().id("error").role(Role::Alert).aria_label(self.error.clone()).mb(px(8.)).text_color(look.danger).child(pretty(&self.error)));
        let list = div().id("list").role(Role::List).max_h(window.viewport_size().height * 0.6).overflow_y_scroll().track_scroll(&self.scroll).children(rows);
        div().children(error).child(div().relative().child(list).child(Scrollbars::new("scrollbars", &self.scroll, ScrollbarAxis::Vertical, Kind::System)))
    }
}

impl Sheet {
    fn row(&self, id: &Command, title: &SharedString, window: &mut Window, cx: &mut Context<Sheet>) -> impl IntoElement + use<> {
        let strokes = super::strokes(id, cx);
        let defaults = default_strokes(id, cx);
        let active = self.recording.as_ref().is_some_and(|(recording, ..)| recording == id);
        let shown = match (active, strokes.is_empty()) {
            (true, _) => "Press a key...".into(),
            (_, true) => "None".into(),
            _ => strokes.iter().map(|stroke| rules::label(stroke, MAC)).collect::<Vec<_>>().join(", "),
        };
        let part = |name: &'static str| ElementId::from((ElementId::from(id.clone()), name));
        // One button that records in place, so the keys stay in the dialog after a key lands.
        let focus = window.use_keyed_state(part("focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 1., 1., cx));
        let (accent, border, secondary, foreground) = (look(cx).accent, look(cx).border, look(cx).text_secondary, look(cx).foreground);
        let change = {
            let (id, focus) = (id.clone(), focus.clone());
            cx.listener(move |this, _, window, cx| if active { this.stop(cx) } else { this.record(id.clone(), &focus, window, cx) })
        };
        let record = text(base::Button::new(part("keys")), 400, 12., 16.)
            .track_focus(&focus)
            .accessibility_label(shown.clone())
            .aria_description("Change")
            .relative()
            .flex()
            .flex_none()
            .justify_center()
            .min_w(px(80.))
            .rounded(radius::MD)
            .border_1()
            .border_color(if active { accent } else { border })
            .px(px(8.))
            .py(px(2.))
            .text_color(if active { foreground } else { secondary })
            .cursor_pointer()
            .hover(move |style| style.text_color(foreground))
            .on_click(change)
            .child(shown)
            .children(active.then(|| known_by([("recording", "true".into())])))
            .children(ring);
        let mut plain = |name: &'static str, disabled: bool| {
            let focus = window.use_keyed_state(part(name), cx, |_, cx| cx.focus_handle()).read(cx).clone();
            let ring = (focus_visible(&focus, window) && !disabled).then(|| focus_ring(radius::MD, 0., 1., cx));
            text(base::Button::new(part(name)), 400, 12., 16.)
                .track_focus(&focus)
                .accessibility_label(name)
                .disabled(disabled)
                .relative()
                .flex_none()
                .rounded(radius::MD)
                .px(px(6.))
                .py(px(2.))
                .text_color(secondary)
                .when(disabled, |button| button.opacity(0.4))
                .when(!disabled, |button| button.cursor_pointer().hover(move |style| style.text_color(foreground)))
                .child(name)
                .children(ring)
        };
        let (remove, reset) = (plain("Remove", strokes.is_empty()), plain("Reset", strokes == defaults));
        let (removed, unbound, restored) = (id.clone(), defaults.is_empty(), id.clone());
        div()
            .id(id.clone())
            .role(Role::ListItem)
            .aria_label(title.clone())
            .flex()
            .items_center()
            .gap(px(8.))
            .py(px(4.))
            .child(div().flex_1().min_w_0().truncate().child(title.clone()))
            .child(tooltip::title(record, "Change".into()))
            .child(remove.on_click(cx.listener(move |this, _, _, cx| this.save(removed.clone(), None, unbound, cx))))
            .child(reset.on_click(cx.listener(move |this, _, _, cx| this.save(restored.clone(), None, true, cx))))
    }
}

#[cfg(test)]
#[path = "sheet_tests.rs"]
mod tests;
