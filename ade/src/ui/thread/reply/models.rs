//! The models of `/model`: a field that finds them, their providers, and the effort each would run with
//! (`session-models.tsx`). The field keeps the focus; its keys walk the list.

use std::collections::HashSet;
use std::rc::Rc;

use ade_host::ipc::{SessionChoice, SessionModel, SessionReply};
use gpui_kit::component::input as field;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, FocusHandle, Focusable as _, Render, Role, SharedString, Subscription, Window, div, px};

use super::WIDTH;
use super::parts::{Desk, GROUPS, NextGroup, PreviousGroup, Rows, bind_groups, inner, status};
use crate::look::{look, radius, text};
use crate::ui::keys;
use crate::ui::kit::focus_ring;
use crate::ui::thread::controls::plain_button;

/// The providers in the order of the settings; the panel lists pinned models first.
fn providers(models: &[SessionModel]) -> Vec<String> {
    let mut seen = HashSet::new();
    let in_order = models.iter().filter(|model| !model.pinned).chain(models.iter().filter(|model| model.pinned));
    in_order.map(|model| &model.provider).filter(|name| !name.is_empty() && seen.insert(name.as_str())).cloned().collect()
}

fn model<'a>(models: &'a [SessionModel], row: &SessionChoice) -> Option<&'a SessionModel> {
    let id = row.command.strip_prefix("/model set ")?;
    models.iter().find(|model| model.id == id)
}

/// The rows for `query`. The first search is the terminal's own fuzzy one, whose rows the answer holds; once it is
/// edited all models are searched, `whole`.
fn found<'a>(first: &str, query: &str, provider: &str, answer: &'a [SessionChoice], whole: &'a [SessionChoice], models: &[SessionModel]) -> Vec<&'a SessionChoice> {
    let rows = if query == first || first.is_empty() { answer } else { whole };
    let wanted = query.trim().to_lowercase();
    rows.iter()
        .filter(|row| query == first || row.label.to_lowercase().contains(&wanted))
        .filter(|row| provider.is_empty() || model(models, row).is_some_and(|model| model.provider == provider))
        .collect()
}

/// The next level to the left or to the right of `level`.
fn next(levels: &[String], level: &str, left: bool) -> Option<String> {
    if levels.is_empty() {
        return None;
    }
    let at = levels.iter().position(|one| one == level).map_or(-1, |at| at as isize);
    let to = (at + if left { -1 } else { 1 }).clamp(0, levels.len() as isize - 1);
    levels.get(to as usize).cloned()
}

pub struct Models {
    desk: Desk,
    reply: Rc<SessionReply>,
    first: String,
    query: Entity<InputState>,
    provider: String,
    index: usize,
    /// The effort chosen for the marked model, not yet run.
    level: Option<String>,
    pins: Option<Vec<SessionModel>>,
    whole: Option<Result<Vec<SessionChoice>, String>>,
    asking: bool,
    saving: bool,
    error: SharedString,
    rows: Rows,
    _heard: Subscription,
}

impl Models {
    pub fn new(desk: Desk, first: String, reply: Rc<SessionReply>, window: &mut Window, cx: &mut Context<Models>) -> Models {
        bind_groups(cx);
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Filter models").default_value(first.clone()));
        let heard = cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.search(cx);
            }
        });
        let rows = Rows::new(reply.choices.len(), cx);
        Models { desk, reply, first, query, provider: String::new(), index: 0, level: None, pins: None, whole: None, asking: false, saving: false, error: SharedString::default(), rows, _heard: heard }
    }

    pub fn first(&self, cx: &App) -> FocusHandle {
        self.query.focus_handle(cx)
    }

    fn models(&self) -> &[SessionModel] {
        self.pins.as_deref().or(self.reply.model_options.as_deref()).unwrap_or_default()
    }

    fn found(&self, cx: &App) -> Vec<&SessionChoice> {
        let whole = self.whole.as_ref().and_then(|whole| whole.as_ref().ok()).map_or(&[][..], Vec::as_slice);
        found(&self.first, &self.query.read(cx).value(), &self.provider, &self.reply.choices, whole, self.models())
    }

    /// Starts from the top with other rows.
    fn restart(&mut self, cx: &mut Context<Models>) {
        (self.index, self.level) = (0, None);
        self.rows.reset(self.found(cx).len(), cx);
        cx.notify();
    }

    fn search(&mut self, cx: &mut Context<Models>) {
        if !self.first.is_empty() && self.query.read(cx).value() != self.first && !self.asking && !matches!(self.whole, Some(Ok(_))) {
            self.asking = true;
            let asked = self.desk.ask("/model", cx);
            cx.spawn(async move |this, cx| {
                let answer = asked.await;
                let _ = this.update(cx, |this, cx| {
                    this.asking = false;
                    this.whole = Some(answer.map(|reply| reply.choices));
                    this.restart(cx);
                });
            })
            .detach();
        }
        self.restart(cx);
    }

    fn show(&mut self, provider: String, cx: &mut Context<Models>) {
        self.provider = provider;
        self.restart(cx);
    }

    fn pick(&mut self, at: usize, window: &mut Window, cx: &mut Context<Models>) {
        if self.saving || self.desk.pending(cx) {
            return;
        }
        let Some(row) = self.found(cx).get(at).copied().cloned() else { return };
        let command = match (&self.level, model(self.models(), &row)) {
            (Some(level), Some(model)) if at == self.index => format!("/model --choose {level} {}", model.id),
            _ => row.command,
        };
        self.desk.run(command, window, cx);
    }

    fn walk(&mut self, up: bool, cx: &mut Context<Models>) {
        let last = self.found(cx).len().saturating_sub(1);
        let to = if up { self.index.saturating_sub(1) } else { (self.index + 1).min(last) };
        if to != self.index && !self.saving && !self.desk.pending(cx) {
            (self.index, self.level) = (to, None);
            self.rows.redraw();
            self.rows.list.scroll_to_reveal_item(to);
            cx.notify();
        }
    }

    fn stage(&mut self, left: bool, cx: &mut Context<Models>) {
        if self.saving || self.desk.pending(cx) {
            return;
        }
        let level = self.found(cx).get(self.index).and_then(|row| model(self.models(), row)).and_then(|model| next(&model.levels, self.level.as_deref().unwrap_or(&model.current), left));
        if level.is_some() {
            self.level = level;
            self.rows.redraw();
            cx.notify();
        }
    }

    /// Pins the marked model, or takes its pin off; false when no model is marked, and the key goes on.
    fn pin(&mut self, cx: &mut Context<Models>) -> bool {
        let Some(id) = self.found(cx).get(self.index).and_then(|row| model(self.models(), row)).map(|model| model.id.clone()) else { return false };
        if self.saving || self.desk.pending(cx) {
            return true;
        }
        (self.saving, self.error) = (true, SharedString::default());
        cx.notify();
        let asked = self.desk.ask(format!("/model --pin {id}"), cx);
        cx.spawn(async move |this, cx| {
            let answer = asked.await.and_then(|reply| reply.model_options.ok_or_else(|| "The agent did not return updated pins.".into()));
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                match answer {
                    Ok(pins) => this.pins = Some(pins),
                    Err(error) => this.error = error.into(),
                }
                this.rows.redraw();
                cx.notify();
            });
        })
        .detach();
        true
    }

    /// The next provider, after the last one all of them.
    fn turn(&mut self, cx: &mut Context<Models>) -> bool {
        let mut tabs = vec![String::new()];
        tabs.extend(providers(self.models()));
        if tabs.len() < 2 {
            return false;
        }
        let at = tabs.iter().position(|name| *name == self.provider).unwrap_or(0);
        self.show(tabs[(at + 1) % tabs.len()].clone(), cx);
        true
    }

    fn draw(&self, at: usize, cx: &mut Context<Models>) -> AnyElement {
        let found = self.found(cx);
        let Some(row) = found.get(at) else { return div().into_any_element() };
        let (lit, chosen, model) = (look(cx).surface_muted, at == self.index, model(self.models(), row));
        let star = if model.is_some_and(|model| model.pinned) { "★ " } else { "" };
        let level = model.filter(|_| chosen).map(|model| format!(" · {}", self.level.as_deref().unwrap_or(&model.current))).unwrap_or_default();
        let words = SharedString::from(format!("{star}{}{level}", row.label));
        div()
            .id(("model", at))
            .data("index", at)
            .role(Role::ListBoxOption)
            .aria_label(words.clone())
            .aria_selected(chosen)
            .rounded(radius::MD)
            .p(px(8.))
            .cursor_pointer()
            .hover(move |row| row.bg(lit))
            .when(chosen, |row| row.bg(lit))
            .on_click(cx.listener(move |this, _, window, cx| this.pick(at, window, cx)))
            .child(words)
            .into_any_element()
    }
}

impl Render for Models {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Models>) -> impl IntoElement {
        let look = look(cx);
        let (lit, secondary, border) = (look.surface_muted, look.text_secondary, look.border);
        let names = providers(self.models());
        let tabs = (!names.is_empty()).then(|| {
            let tabs: Vec<_> = std::iter::once(String::new())
                .chain(names)
                .enumerate()
                .map(|(at, name)| {
                    let (chosen, label) = (name == self.provider, SharedString::from(if name.is_empty() { "All".to_string() } else { name.clone() }));
                    text(plain_button(("provider", at), label.clone()), if chosen { 500 } else { 400 }, 12., 16.)
                        // The field keeps the focus and steps through these with Shift+Tab, as the terminal does.
                        .tab_stop(false)
                        .aria_toggled(chosen.into())
                        .flex()
                        .items_center()
                        .min_h(px(28.))
                        .rounded(radius::MD)
                        .px(px(8.))
                        .cursor_pointer()
                        .hover(move |tab| tab.bg(lit))
                        .when(chosen, |tab| tab.bg(lit))
                        .on_mouse_down(gpui_kit::MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_click(cx.listener(move |this, _, _, cx| this.show(name.clone(), cx)))
                        .child(label)
                })
                .collect();
            div().id("providers").role(Role::Toolbar).aria_label("Model providers").flex().flex_wrap().gap(px(4.)).children(tabs)
        });
        let focus = self.query.focus_handle(cx);
        let input = field::Input::new(&self.query).appearance(false).bordered(false).focus_bordered(false).role(Role::EditableComboBox).aria_label("Filter models").h_auto().p_0();
        let input = text(div(), 400, 14., 20.)
            .relative()
            .rounded(radius::MD)
            .border_1()
            .border_color(border)
            .p(px(8.))
            .child(input)
            .when(focus.is_focused(window), |input| input.child(focus_ring(radius::MD, 0., 1., cx)));
        let count = self.found(cx).len();
        let none = (count == 0).then(|| {
            if self.asking {
                return status("loading", "Loading models…").into_any_element();
            }
            match &self.whole {
                Some(Err(error)) => div().id("not-loaded").role(Role::Alert).child(error.clone()).into_any_element(),
                _ => div().child("No matching models.").into_any_element(),
            }
        });
        let draw = cx.processor(|this: &mut Models, at: usize, _, cx| this.draw(at, cx));
        let list = self.rows.draw("models", "Models", 40., window.viewport_size().height * 0.36, inner(WIDTH, window), draw).role(Role::ListBox).children(none);
        let alt = if cfg!(target_os = "macos") { "Option" } else { "Alt" };
        let help =
            if self.saving { "Saving…".to_string() } else { format!("Tab pins or unpins for {alt}+Shift+P. Shift+Tab changes the provider. ← and → change effort. Enter selects. Esc cancels.") };
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .children(tabs)
            .child(
                div()
                    .key_context(GROUPS)
                    .on_action(cx.listener(|this, _: &NextGroup, _, cx| {
                        if !this.pin(cx) {
                            cx.propagate();
                        }
                    }))
                    .on_action(cx.listener(|this, _: &PreviousGroup, _, cx| {
                        if !this.turn(cx) {
                            cx.propagate();
                        }
                    }))
                    .capture_action(cx.listener(|this, _: &field::MoveUp, _, cx| {
                        cx.stop_propagation();
                        this.walk(true, cx);
                    }))
                    .capture_action(cx.listener(|this, _: &field::MoveDown, _, cx| {
                        cx.stop_propagation();
                        this.walk(false, cx);
                    }))
                    .capture_action(cx.listener(|this, _: &field::MoveLeft, _, cx| {
                        cx.stop_propagation();
                        this.stage(true, cx);
                    }))
                    .capture_action(cx.listener(|this, _: &field::MoveRight, _, cx| {
                        cx.stop_propagation();
                        this.stage(false, cx);
                    }))
                    .capture_action(cx.listener(|this, _: &field::Enter, window, cx| {
                        cx.stop_propagation();
                        if !keys::held(cx) {
                            this.pick(this.index, window, cx);
                        }
                    }))
                    .child(input),
            )
            .child(list)
            .child(status("help", help).text_color(secondary))
            .when(!self.error.is_empty(), |models| models.child(div().id("not-pinned").role(Role::Alert).child(self.error.clone())))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn models() -> Vec<SessionModel> {
        let one = |id: &str, provider: &str, pinned: bool| json!({"id": id, "provider": provider, "levels": ["low", "high"], "current": "low", "pinned": pinned});
        serde_json::from_value(json!([one("c", "beta", true), one("a", "alpha", false), one("b", "beta", false), one("d", "", false)])).unwrap()
    }

    fn rows(ids: &[&str]) -> Vec<SessionChoice> {
        ids.iter().map(|id| SessionChoice { label: format!("Model {id}"), command: format!("/model set {id}"), remove: None }).collect()
    }

    #[test]
    fn a_pinned_model_does_not_move_its_provider_to_the_front() {
        assert_eq!(providers(&models()), ["alpha", "beta"]);
    }

    #[test]
    fn an_edited_search_goes_over_all_models() {
        let (models, answer, whole) = (models(), rows(&["c"]), rows(&["c", "a", "b"]));
        let labels = |first: &str, query: &str, provider: &str| {
            found(first, query, provider, &answer, &whole, &models).iter().map(|row| row.command.trim_start_matches("/model set ").to_string()).collect::<Vec<_>>()
        };
        assert_eq!(labels("fuzzy", "fuzzy", ""), ["c"]);
        assert_eq!(labels("fuzzy", "MODEL", ""), ["c", "a", "b"]);
        assert_eq!(labels("fuzzy", "model", "alpha"), ["a"]);
        assert_eq!(labels("", "model a", ""), Vec::<String>::new());
    }

    #[test]
    fn the_effort_stops_at_its_ends() {
        let levels = ["low", "high"].map(String::from);
        assert_eq!((next(&levels, "low", true), next(&levels, "low", false), next(&levels, "high", false)), (Some("low".into()), Some("high".into()), Some("high".into())));
        assert_eq!(next(&[], "low", false), None);
    }
}
