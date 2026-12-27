//! The stash on the composer: its badge, and the drawer the badge opens, after T3 Code's `ComposerStashBadge.tsx` and
//! `ComposerStashMenu.tsx` at 3f4e5a2. The drawer leaves the focus in the message field and takes the keys that steer
//! it: the arrows, Enter to take a draft out, mod+Backspace to delete one, Escape to close. Copyright (c) 2026 T3 Tools
//! Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Bounds, Context, Div, Entity, EventEmitter, Keystroke, MouseButton, Pixels, Role, ScrollHandle, SharedString, Stateful, Window, div, px};

use super::actions::{keys, share_of_window, tool};
use super::layout::NARROW_VIEW;
use super::queue_list::attachments;
use super::stash::{Entry, Stash, age, stash};
use crate::i18n::{tr, tr_with};
use crate::look::{duration, fade, look, page_width, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::overlay::{Align, Initial, Side};
use crate::ui::kit::popover::Popover;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::{tabular, tooltip};

pub enum StashEvent {
    Restore(String),
}

pub struct StashDrawer {
    session: String,
    stash: Entity<Stash>,
    pub open: bool,
    /// The entry the keys act on.
    at: Option<String>,
    /// When it opened: the ages do not run while it is read.
    now: u64,
    pub shortcut: Option<SharedString>,
    /// The composer's form: the drawer sits on its top edge, 22 px in from each side.
    pub anchor: Bounds<Pixels>,
    scroll: ScrollHandle,
}

impl EventEmitter<StashEvent> for StashDrawer {}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

/// A row of T3 Code's `ComposerBanner`: a column for the icon (24 px, 28 px in a narrow view), the text, the actions.
fn row(glyph: Option<AnyElement>, narrow: bool, muted: gpui_kit::Hsla) -> Div {
    let side = if narrow { 28. } else { 24. };
    text(div(), 400, 12., 16.)
        .flex()
        .w_full()
        .min_w_0()
        .min_h(px(side))
        .items_center()
        .gap(px(4.))
        .child(div().flex().flex_none().w(px(side)).items_center().justify_center().text_color(muted).children(glyph))
}

fn count_of(count: usize, muted: gpui_kit::Hsla) -> Div {
    div().flex().min_w(px(24.)).justify_center().font_weight(gpui_kit::FontWeight::MEDIUM).font_features(tabular()).text_color(muted).child(count.to_string())
}

/// The message field keeps the focus: the drawer is steered from it.
fn keeps_focus(element: Stateful<Div>) -> Stateful<Div> {
    element.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

impl StashDrawer {
    pub fn new(session: &str, cx: &mut Context<StashDrawer>) -> StashDrawer {
        let stash = stash(cx);
        cx.observe(&stash, |_, _, cx| cx.notify()).detach();
        StashDrawer { session: session.into(), stash, open: false, at: None, now: now(), shortcut: None, anchor: Bounds::default(), scroll: ScrollHandle::new() }
    }

    pub fn toggle(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.open != open {
            (self.open, self.at, self.now) = (open, None, now());
            cx.notify();
        }
    }

    fn active(&self, list: &[Entry]) -> Option<usize> {
        let at = self.at.as_ref().and_then(|id| list.iter().position(|entry| entry.id == *id));
        at.or((!list.is_empty()).then_some(0))
    }

    fn delete(&mut self, id: &str, cx: &mut Context<Self>) {
        let now = now();
        self.stash.update(cx, |stash, cx| stash.take(id, now, cx));
    }

    /// A key of the message field while the drawer is open; true when it was the drawer's.
    pub fn key(&mut self, stroke: &Keystroke, repeated: bool, cx: &mut Context<Self>) -> bool {
        if !self.open {
            return false;
        }
        let keys = stroke.modifiers;
        if stroke.key == "escape" {
            self.toggle(false, cx);
            return true;
        }
        let list = self.stash.read(cx).list.clone();
        let Some(active) = self.active(&list) else { return false };
        match stroke.key.as_str() {
            "down" | "up" if !keys.modified() => {
                let next = if stroke.key == "down" { (active + 1) % list.len() } else { (active + list.len() - 1) % list.len() };
                self.at = Some(list[next].id.clone());
                self.scroll.scroll_to_item(next);
                cx.notify();
                true
            }
            "enter" if !keys.modified() => {
                if !repeated {
                    cx.emit(StashEvent::Restore(list[active].id.clone()));
                }
                true
            }
            "backspace" if keys.secondary(cx) && !keys.shift && !keys.alt => {
                if !repeated {
                    self.delete(&list[active].id, cx);
                }
                true
            }
            _ => false,
        }
    }

    /// The tab on the composer's top edge that says how many drafts are set aside, and opens them.
    fn badge(&self, narrow: bool, cx: &App) -> Option<Stateful<Div>> {
        let count = self.stash.read(cx).list.len();
        let look = look(cx);
        let (over, bright) = (fade(look.foreground, 0.05), look.foreground);
        (count > 0).then(|| {
            row(Some(icon("bookmark", 12.).into_any_element()), narrow, look.text_muted)
                .id("stash-badge")
                .data("prompt-stash-badge", "")
                .role(Role::Button)
                .aria_label(tr_with("Stashed prompts: {count}. Open stash.", &[("count", &count)], cx))
                .aria_expanded(self.open)
                .cursor_pointer()
                .rounded(radius::XL)
                .text_color(if self.open { look.foreground } else { look.text_muted })
                .transition_colors(duration::STANDARD)
                .hover(move |style| style.bg(over).text_color(bright))
                .child(div().flex_1().min_w_0().child(tr("Stash", cx)))
                .child(count_of(count, look.text_muted))
        })
    }

    fn entry(&self, entry: &Entry, active: bool, narrow: bool, cx: &mut Context<Self>) -> AnyElement {
        let look = look(cx).tokens.clone();
        let id = SharedString::from(entry.id.clone());
        let snippet = entry.preview();
        let (over, picked, dropped) = (entry.id.clone(), entry.id.clone(), entry.id.clone());
        let lost = !entry.files.is_empty() && !self.stash.read(cx).has_files(&entry.id, self.now);
        let count = entry.files.len();
        let files = (count > 0).then(|| {
            if lost {
                return div().flex_none().text_color(look.warning).child(tr_with("{files} unavailable", &[("files", &attachments(count, cx))], cx)).into_any_element();
            }
            let files = div().id("files").flex().flex_none().items_center().gap(px(4.)).text_color(look.text_muted).child(icon("paperclip", 12.)).child(count.to_string());
            tooltip::tip(files, attachments(count, cx)).into_any_element()
        });
        let delete = tr("Delete stashed prompt", cx);
        let line = row(Some(icon("file-text", 12.).into_any_element()), narrow, look.text_muted)
            .id(id)
            .role(Role::Button)
            .aria_label(tr_with("Restore stashed prompt: {prompt}", &[("prompt", &snippet)], cx))
            .cursor_pointer()
            .rounded(radius::SM)
            .when(active, |row| row.bg(look.surface_muted))
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.at.as_ref() != Some(&over) {
                    this.at = Some(over.clone());
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(StashEvent::Restore(picked.clone()))))
            .child(div().flex_1().min_w_0().truncate().text_color(fade(look.foreground, 0.8)).child(snippet))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .gap(px(4.))
                    .children(files)
                    .when(entry.session != self.session, |end| end.child(div().flex_none().text_color(look.text_muted).child(tr("Another session", cx))))
                    .when(!narrow, |end| end.child(div().flex_none().text_color(look.text_muted).font_features(tabular()).child(age(entry.at, self.now))))
                    .child(tool("delete", delete.clone(), delete, "close").on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.delete(&dropped, cx);
                    }))),
            );
        keeps_focus(line).into_any_element()
    }

    fn list(&mut self, narrow: bool, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let look = look(cx).tokens.clone();
        let list = self.stash.read(cx).list.clone();
        let active = self.active(&list);
        let over = fade(look.foreground, 0.05);
        let head = row(Some(icon("bookmark", 12.).into_any_element()), narrow, look.text_muted)
            .id("close")
            .role(Role::Button)
            .aria_label(tr("Close stash", cx))
            .aria_expanded(true)
            .flex_none()
            .cursor_pointer()
            .rounded(radius::XL)
            .hover(move |style| style.bg(over))
            .on_click(cx.listener(|this, _, _, cx| this.toggle(false, cx)))
            .child(div().flex_1().min_w_0().text_color(look.text_muted).child(tr("Stash", cx)))
            .child(count_of(list.len(), look.text_muted))
            .child(div().flex().flex_none().size(px(24.)).items_center().justify_center().text_color(look.text_muted).child(icon("chevron-down", 14.)));
        let rows = div().flex().flex_col().gap(px(1.));
        let rows = if list.is_empty() {
            let hint = self.shortcut.clone().map(|shortcut| {
                // The sentence goes around its keys.
                let sentence = tr_with("Press {key} with a prompt in the composer to stash it.", &[("key", &"\u{0}")], cx);
                let (before, after) = sentence.split_once('\u{0}').map_or((sentence.to_string(), String::new()), |(before, after)| (before.into(), after.into()));
                let words = |part: String| part.split_inclusive(' ').map(|word| div().whitespace_nowrap().child(word.replace(' ', "\u{a0}")).into_any_element()).collect::<Vec<_>>();
                let mut line = words(before);
                line.push(keys(&shortcut, look.text_muted));
                line.extend(words(after));
                line
            });
            let words = tr("Nothing stashed yet.", cx).split_inclusive(' ').map(|word| div().whitespace_nowrap().child(word.replace(' ', "\u{a0}")).into_any_element()).collect::<Vec<_>>();
            rows.child(
                row(None, narrow, look.text_muted)
                    .child(div().flex().flex_wrap().flex_1().min_w_0().pr(px(6.)).text_color(look.text_muted).children(words).when_some(hint, |line, hint| line.child("\u{a0}").children(hint))),
            )
        } else {
            rows.children(list.iter().enumerate().map(|(at, entry)| self.entry(entry, active == Some(at), narrow, cx)).collect::<Vec<_>>())
        };
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(keeps_focus(head))
            .child(ScrollArea::plain("stashed", ScrollbarAxis::Vertical).name(tr("Stashed prompts", cx)).track_scroll(&self.scroll).max_h(share_of_window(0.4, 384., window)).child(rows))
            .into_any_element()
    }
}

impl Render for StashDrawer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = page_width(window, cx) < NARROW_VIEW;
        let width = self.anchor.size.width - px(44.);
        let list = self.open.then(|| self.list(narrow, window, cx));
        let this = cx.entity();
        let badge = self.badge(narrow, cx);
        let shown = badge.is_some();
        let tab = super::drawer(div(), cx).flex_none().max_w_full().px(px(4.)).py(px(5.));
        let popover = Popover::new("stash")
            .trigger(move |trigger| match badge {
                Some(badge) => tab.child(keeps_focus(badge.track_focus(&trigger.focus.tab_stop(true)))),
                None => div().absolute().size_0().track_focus(&trigger.focus),
            })
            .name(tr("Stash", cx))
            .anchor(self.anchor)
            .open(self.open)
            .content(move |_, _, _| div().children(list))
            .on_change(move |open, _, cx| this.update(cx, |drawer, cx| drawer.toggle(open && shown, cx)))
            .side(Side::Top)
            .align(Align::Center)
            .offset(0.)
            .initial_focus(Initial::None)
            .w(width)
            .min_w(px(0.))
            .max_w(width)
            .p(px(4.));
        super::drawer(popover, cx)
    }
}
