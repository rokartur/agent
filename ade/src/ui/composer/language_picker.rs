//! The language of the code block the caret is in (`composer-code-language.tsx`), after T3 Code's
//! `ComposerCodeBlockLanguagePicker.tsx` at 3f4e5a2: a button that names it and a searchable list that rewrites the
//! block's opening fence. Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, FocusHandle, Focusable as _, Keystroke, Role, ScrollHandle, SharedString, Subscription, Window, div, px};

use super::markdown::{CODE_LANGUAGES, code_language, code_language_label, filter_code_languages};
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, text};
use crate::ui::icons::icon;
use crate::ui::keys;
use crate::ui::kit::popover::{Align, Popover, Side};
use crate::ui::kit::search_field::SearchField;
use crate::ui::kit::tooltip::tip;
use crate::ui::kit::{focus_ring, focus_visible};

type Change = Rc<dyn Fn(&str, &mut Window, &mut App)>;

pub struct LanguagePicker {
    /// The first word of the block's info string; empty for plain text.
    pub language: String,
    change: Change,
    open: Option<Open>,
}

struct Open {
    search: Entity<InputState>,
    picked: usize,
    scroll: ScrollHandle,
    _heard: [Subscription; 2],
}

/// The list as the picker shows it: the languages it knows, with the block's own first when it is none of them. Also
/// says which of them is the block's.
fn choices(language: &str, query: &str) -> (String, Vec<(String, String)>) {
    let known = code_language(language);
    let current = known.map_or(language, |at| CODE_LANGUAGES[at].0).to_string();
    let own = (known.is_none() && current.to_lowercase().contains(&query.trim().to_lowercase())).then(|| (current.clone(), current.clone()));
    let matches = filter_code_languages(query).into_iter().map(|(id, label)| (id.to_string(), label.to_string()));
    (current, own.into_iter().chain(matches).collect())
}

impl LanguagePicker {
    pub fn new(change: impl Fn(&str, &mut Window, &mut App) + 'static) -> LanguagePicker {
        LanguagePicker { language: String::new(), change: Rc::new(change), open: None }
    }

    fn turn(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open = open.then(|| {
            let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search languages", cx)));
            let written = cx.subscribe(&search, |this, _, event, cx| {
                if let (InputEvent::Change, Some(open)) = (event, &mut this.open) {
                    open.picked = 0;
                    open.scroll.set_offset(Default::default());
                    cx.notify();
                }
            });
            let this = cx.entity().downgrade();
            let keys = cx.intercept_keystrokes(move |event, window, cx| {
                if !keys::taken(cx) && this.update(cx, |this, cx| this.key(&event.keystroke, window, cx)).unwrap_or(false) {
                    keys::take(cx);
                }
            });
            Open { search, picked: 0, scroll: ScrollHandle::new(), _heard: [written, keys] }
        });
        cx.notify();
    }

    fn key(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(open) = &mut self.open else { return false };
        let search = open.search.read(cx);
        if !search.focus_handle(cx).is_focused(window) || search.is_composing() || stroke.modifiers.modified() {
            return false;
        }
        let (_, items) = choices(&self.language, &search.value());
        if items.is_empty() {
            return false;
        }
        let active = open.picked.min(items.len() - 1);
        match stroke.key.as_str() {
            "down" => open.picked = (active + 1) % items.len(),
            "up" => open.picked = (active + items.len() - 1) % items.len(),
            "enter" => {
                self.choose(&items[active].0.clone(), window, cx);
                return true;
            }
            _ => return false,
        }
        open.scroll.scroll_to_item(open.picked);
        cx.notify();
        true
    }

    fn choose(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let current = choices(&self.language, "").0;
        self.turn(false, window, cx);
        if id != current {
            let (change, id) = (self.change.clone(), id.to_string());
            // The field that hears it reads this picker as it draws.
            window.defer(cx, move |window, cx| change(&id, window, cx));
        }
    }

    fn list(this: &Entity<Self>, cx: &mut App) -> impl IntoElement + use<> {
        let look = look(cx);
        let (back, muted) = (look.surface_muted, look.text_secondary);
        let picker = this.read(cx);
        let Some(open) = &picker.open else { return div() };
        let (current, items) = choices(&picker.language, &open.search.read(cx).value());
        let list = div().flex().flex_col().gap(px(4.)).child(SearchField::new(&open.search, tr("Search languages", cx)));
        if items.is_empty() {
            return list.child(text(div(), 400, 12., 16.).px(px(8.)).py(px(6.)).text_color(muted).child(tr("No matching languages.", cx)));
        }
        let active = open.picked.min(items.len() - 1);
        let rows = items.into_iter().enumerate().map(|(at, (id, label))| {
            let (own, over, picked) = (id == current, this.clone(), this.clone());
            text(div(), 400, 12., 16.)
                .id(at)
                .role(Role::ListBoxOption)
                .aria_selected(at == active)
                .flex()
                .flex_none()
                .h(px(28.))
                .items_center()
                .gap(px(8.))
                .rounded(radius::MD)
                .px(px(8.))
                .cursor_pointer()
                .when(at == active, |row| row.bg(back))
                .on_mouse_move(move |_, _, cx| {
                    over.update(cx, |this, cx| {
                        if let Some(open) = this.open.as_mut().filter(|open| open.picked != at) {
                            open.picked = at;
                            cx.notify();
                        }
                    });
                })
                .on_click(move |_, window, cx| picked.update(cx, |this, cx| this.choose(&id, window, cx)))
                .child(div().flex_1().min_w_0().truncate().child(SharedString::from(label)))
                .children(own.then(|| div().flex_none().child(icon("check", 14.))))
        });
        list.child(div().id("languages").role(Role::ListBox).aria_label(tr("Code languages", cx)).flex().flex_col().max_h(px(224.)).overflow_y_scroll().track_scroll(&open.scroll).children(rows))
    }
}

/// Its button, drawn in the focus handle the popover gives it.
fn button(label: SharedString, focus: &FocusHandle, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let ring = focus_visible(focus, window).then(|| focus_ring(radius::MD, 0., 1., cx));
    let look = look(cx);
    let foreground = look.foreground;
    let button = text(div(), 400, 12., 16.)
        .id("language")
        .relative()
        .role(Role::Button)
        .aria_label(tr_with("Code language: {label}", &[("label", &label)], cx))
        .track_focus(&focus.clone().tab_stop(true))
        .flex()
        .h(px(24.))
        .max_w(px(192.))
        .items_center()
        .gap(px(4.))
        .rounded(radius::MD)
        .px(px(6.))
        .text_color(look.text_secondary)
        .cursor_pointer()
        .hover(move |style| style.text_color(foreground))
        .child(div().min_w_0().truncate().child(label))
        .child(div().flex_none().opacity(0.6).child(icon("chevron-down", 12.)))
        .children(ring);
    tip(button, tr("Code language", cx))
}

#[derive(IntoElement)]
struct Trigger {
    label: SharedString,
    focus: FocusHandle,
}

impl RenderOnce for Trigger {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        button(self.label, &self.focus, window, cx)
    }
}

impl Render for LanguagePicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = match code_language_label(&self.language) {
            "" => tr("Plain text", cx),
            label => SharedString::from(label.to_string()),
        };
        let (this, turned) = (cx.entity(), cx.entity().downgrade());
        Popover::new("code-language")
            .open(self.open.is_some())
            .on_change(move |open, window, cx| {
                let _ = turned.update(cx, |this, cx| this.turn(open, window, cx));
            })
            .trigger(move |trigger| Trigger { label, focus: trigger.focus })
            .content(move |_, _, cx| Self::list(&this, cx))
            .side(Side::Top)
            .align(Align::End)
            .w(px(224.))
            .p(px(6.))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_the_list_does_not_have_stands_first() {
        let (current, items) = choices("ts", "");
        assert_eq!(current, "typescript");
        assert_eq!(items.len(), CODE_LANGUAGES.len());
        let (current, items) = choices("befunge", "");
        assert_eq!((current.as_str(), items[0].0.as_str()), ("befunge", "befunge"));
        assert_eq!(items.len(), CODE_LANGUAGES.len() + 1);
        assert!(choices("befunge", "rust").1.iter().all(|(id, _)| id != "befunge"));
    }
}
