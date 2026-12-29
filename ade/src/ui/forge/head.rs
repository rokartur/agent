//! The head of a pull request: its number, title, branches and size, which fold into one line once its text scrolls, the
//! button of its next step, the menu of the others and the tabs under them. Ported from T3 Code
//! (PullRequestDetailCrumbs.tsx, PullRequestDetailLayout.tsx, PullRequestDetailActions.tsx, PullRequestActionsMenu.tsx
//! and PullRequestBaseBranch.tsx at 60c5cdd4). Copyright (c) 2026 T3 Tools Inc. MIT license in
//! web/public/licenses/t3-code-MIT.txt.

use std::rc::Rc;
use std::time::Duration;

use ade_host::forge::{ForgeAction, ForgeItem, ForgeLinkPull};
use gpui_kit::base::{ElementExt as _, Transition, transition};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClipboardItem, Context, Div, Hsla, Role, SharedString, Stateful, Subscription, Task, Window, div, px};

use super::data::{self, text};
use super::detail::{Detail, View, can, is_closed};
use super::links_model::{link_state, quoted, resolve_prompt};
use super::model::is_web;
use super::panel_model::{Primary, as_link, checkout, findings_prompt, methods, moment, primary, repository};
use super::parts::{on_escape, pressable, xs};
use super::thread_links::breakdown;
use crate::i18n::tr;
use crate::look::{Look, duration, fade, look, mono_family, radius, text as sized};
use crate::ui::diagnostics::model::relative_time;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dropdown_menu::dropdown_menu;
use crate::ui::kit::menu::{Item, Items};
use crate::ui::kit::popover::Popover;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::kit::tooltip::{Tooltip, tip};
use crate::ui::kit::{focus_ring, focus_visible, motion, tabular, unseen};
use crate::ui::nav::{self, Forge, Go, Insert};
use crate::ui::thread::times;

/// How long the button waits for the press that confirms it.
const ARMED: Duration = Duration::from_secs(3);
/// The height of the line the head folds into.
const LINE: f32 = 28.;

/// The merge waits for its second press; Escape, a press elsewhere and time let it go.
pub struct Armed {
    _expires: Task<()>,
    _escape: Subscription,
}

/// How long ago, in the words of the page.
pub fn ago(at: &str, cx: &App) -> SharedString {
    relative_time(times::now().saturating_sub(moment(at) as u64), cx).label
}

/// The first letter of a login in a circle: the host gives no picture of its people.
pub fn face(login: &str, size: f32, cx: &App) -> Div {
    let look = look(cx);
    let letter: String = login.chars().take(1).flat_map(char::to_uppercase).collect();
    sized(div(), 500, size * 0.55, size).flex().flex_none().size(px(size)).items_center().justify_center().rounded_full().bg(look.surface_muted).text_color(look.text_secondary).child(letter)
}

pub fn state_color(shown: &ForgeItem, look: &Look) -> Hsla {
    let pull = ForgeLinkPull { draft: shown.item["isDraft"] == true, ..ForgeLinkPull::default() };
    (link_state(&shown.state, Some(&pull)).color)(look)
}

/// What stands between it and a merge, or what became of it.
fn standing(shown: &ForgeItem) -> String {
    match shown.state.as_str() {
        "MERGED" => "Merged.".into(),
        "CLOSED" if shown.provider == "bitbucket" => "Closed without merging. Bitbucket does not reopen a declined pull request: open a new one from the same branch.".into(),
        "CLOSED" => "Closed without merging.".into(),
        _ => shown.blocked.clone().unwrap_or_else(|| "Ready to merge.".into()),
    }
}

/// A row of the menu with a line under its name that says what it does.
fn told(name: &'static str, glyph: &'static str, line: &'static str, cx: &App) -> Item {
    let muted = look(cx).text_muted;
    let words = div().flex().flex_col().min_w_0().child(tr(name, cx)).child(sized(div(), 400, 11., 14.).text_color(muted).child(tr(line, cx)));
    Item::new(tr(name, cx)).items_start().py(px(5.)).child(div().flex_none().pt(px(2.)).child(icon(glyph, 16.))).child(words)
}

impl Detail {
    pub fn head(&mut self, shown: &Rc<ForgeItem>, stale: bool, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let fold = self.fold(window, cx);
        // The whole head leaves in the first half of the way, its line comes in the second.
        let (whole, seen) = if fold < 0.5 { (true, 1. - 2. * fold) } else { (false, 2. * fold - 1.) };
        let (high, measured) = (self.head_high.get(), self.head_high.clone());
        let under = if whole { self.whole(shown, window, cx).on_prepaint(move |bounds, _, _| measured.set(bounds.size.height.into())) } else { self.line(shown, cx) };
        let moved = |part: Div| part.opacity(seen).relative().top(px(4. * (seen - 1.)));
        let crumbs = div()
            .flex()
            .h(px(28.))
            .items_center()
            .gap(px(8.))
            .px(px(16.))
            .children(self.back(cx))
            .child(moved(self.crumbs(shown, whole, window, cx)).flex_1())
            .children(self.stack_menu(cx))
            .children(self.primary_button(shown, window, cx))
            .child(self.menu_button(shown, stale, cx));
        let line = SharedString::from(standing(shown));
        div()
            .flex()
            .flex_none()
            .flex_col()
            .pt(px(6.))
            .child(crumbs)
            .child(div().overflow_hidden().when(fold > 0. && fold < 1., |head| head.h(px(high + (LINE - high) * fold))).child(moved(under)))
            .child(div().id("standing").role(Role::Status).aria_label(line.clone()).absolute().size(px(1.)).child(unseen(line)))
            .into_any_element()
    }

    /// How far the head is folded, 0 to 1. A tab scrolled past the head folds it, one back at its top unfolds it.
    fn fold(&mut self, window: &mut Window, cx: &mut Context<Detail>) -> f32 {
        let high = self.head_high.get();
        // A stop of the guide is read in the diff, which needs the room.
        let guided = self.view == View::Code && self.shown.as_ref().is_some_and(|shown| !self.stops(shown).is_empty());
        let diff = self.diff.as_ref().filter(|_| self.view == View::Code).map(|(diff, _)| f32::from(diff.read(cx).scroll_top()));
        let (scroll, folded) = self.scrolls.entry(self.view).or_default();
        let at = diff.unwrap_or(-f32::from(scroll.offset().y));
        // Folding gives the text the head's height back, so less than that much would scroll it straight to the top again.
        if high > 0. && at > high + 32. {
            *folded = true;
        } else if at < 4. {
            *folded = false;
        }
        let to = if *folded || guided { 1. } else { 0. };
        transition("fold", to, Transition::new(duration::LAYOUT).easing(motion::easing(motion::EASE_OUT)), window, cx)
    }

    pub fn back(&self, cx: &mut Context<Detail>) -> Option<AnyElement> {
        let back = cx.listener(|detail, _, window, cx| detail.ask_page(|page, window, cx| page.back(window, cx), window, cx));
        self.alone.then(|| {
            let button = Button::new("back").variant(Variant::Ghost).size_of(Size::Sm).icon("arrow-left", 16.).name(tr("Back to the list", cx)).tooltip(tr("Back to the list", cx));
            button.w(px(24.)).h(px(24.)).min_h(px(24.)).px(px(0.)).ml(px(-6.)).on_click(back).into_any_element()
        })
    }

    fn crumbs(&self, shown: &ForgeItem, whole: bool, window: &mut Window, cx: &mut Context<Detail>) -> Div {
        let look = look(cx).clone();
        let url = text(&shown.item, "url").to_string();
        let color = state_color(shown, &look);
        let open = tr(if shown.provider == "github" { "Open on GitHub" } else { "Open on host" }, cx);
        let (session, link, off) = (self.session.clone(), url.clone(), !is_web(&url));
        let (number, focus) = pressable("number", open.clone(), (radius::SM, 2.), off, move |_, window, cx| data::open_link(&session, &link, window, cx), window, cx);
        let number = number.flex().flex_none().items_center().gap(px(2.)).text_color(color).hover(|number| number.underline()).child(format!("#{}", self.number)).child(icon("external-link", 12.));
        let number = Tooltip::text(open).focus(&focus).on(number);
        let row = sized(div(), 500, 12., 16.).flex().min_w_0().items_center().gap(px(6.));
        if whole {
            let name = repository(&url).map(|name| div().min_w_0().truncate().text_color(look.text_muted).child(name.to_string()));
            row.children(name).child(number)
        } else {
            row.child(number).child(div().min_w_0().truncate().text_color(look.foreground).child(text(&shown.item, "title").to_string()))
        }
    }

    /// The title, who wrote it and when, and its branches.
    fn whole(&mut self, shown: &Rc<ForgeItem>, window: &mut Window, cx: &mut Context<Detail>) -> Div {
        let look = look(cx).clone();
        let (item, author) = (&shown.item, text(&shown.item["author"], "login"));
        let updated = text(item, "updatedAt");
        let checkout = checkout(&shown.provider, self.number).map(|command| self.copied_line("checkout", command, window, cx));
        let meta = xs(div())
            .flex()
            .mt(px(8.))
            .min_h(px(20.))
            .items_center()
            .gap(px(6.))
            .text_color(look.text_muted)
            .child(face(author, 16., cx))
            .child(sized(div(), 500, 12., 16.).truncate().text_color(look.foreground).child(author.to_string()))
            .when(!updated.is_empty(), |meta| meta.child("·").child(div().flex_none().child(format!("updated {}", ago(updated, cx)))))
            .child(div().flex_1())
            .children(checkout);
        div().px(px(16.)).pt(px(4.)).pb(px(16.)).child(self.title(shown, window, cx)).child(meta).child(self.branches(shown, 12., cx).mt(px(16.)))
    }

    fn title(&mut self, shown: &ForgeItem, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let title = SharedString::from(text(&shown.item, "title").to_string());
        if self.renaming {
            let done = cx.listener(|detail, _, _, cx| {
                detail.renaming = false;
                cx.notify();
            });
            let field = self.field("title", tr("Title", cx), &title, "Rename", |title| ForgeAction::Rename { title }, window, cx);
            let cancel = Button::new("cancel-title").variant(Variant::Ghost).size_of(Size::Sm).label(tr("Cancel", cx)).on_click(done);
            return div().flex().flex_wrap().items_center().gap(px(8.)).child(field).child(cancel).into_any_element();
        }
        let edit = cx.listener(|detail, _, _, cx| {
            detail.renaming = true;
            cx.notify();
        });
        let words = sized(div(), 600, 16., 22.).id("title").role(Role::Heading).aria_level(2).aria_label(title.clone()).min_w_0().line_clamp(2).child(title);
        div()
            .group("title")
            .flex()
            .items_start()
            .gap(px(4.))
            .child(words)
            .when(can(shown, "edit"), |row| row.child(div().flex_none().opacity(0.).group_hover("title", |pencil| pencil.opacity(1.)).child(pencil("edit-title", tr("Edit title", cx)).on_click(edit))))
            .into_any_element()
    }

    /// Where it merges from and to, and how much it changes.
    fn branches(&mut self, shown: &Rc<ForgeItem>, size: f32, cx: &mut Context<Detail>) -> Div {
        let look = look(cx).clone();
        let row = sized(div(), 400, size, 16.)
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(8.))
            .font_family(mono_family(cx))
            .text_color(fade(look.text_muted, 0.7))
            .child(self.base(shown, cx))
            .child(icon("arrow-left", 14.).opacity(0.6))
            .child(div().min_w_0().truncate().child(text(&shown.item, "headRefName").to_string()));
        row.child(div().flex_1()).child(self.size(shown, size == 12., cx))
    }

    fn base(&mut self, shown: &Rc<ForgeItem>, cx: &mut Context<Detail>) -> AnyElement {
        let base = text(&shown.item, "baseRefName").to_string();
        let behind = shown.item["mergeStateStatus"] == "BEHIND";
        let (warning, muted) = (look(cx).warning, look(cx).text_muted);
        let row = {
            let base = base.clone();
            move |row: Stateful<Div>| {
                row.flex()
                    .min_w_0()
                    .max_w(px(200.))
                    .items_center()
                    .gap(px(4.))
                    .text_color(if behind { warning } else { muted })
                    .child(div().min_w_0().truncate().child(base))
                    .when(behind, |row| row.child(icon("triangle-alert", 14.)))
            }
        };
        let updates = can(shown, "update_branch") && !is_closed(shown);
        if !updates && !can(shown, "base") {
            return row(div().id("base")).into_any_element();
        }
        let (this, item) = (cx.weak_entity(), shown.clone());
        let content = move |window: &mut Window, cx: &mut App| {
            let made = this.update(cx, |detail, cx| detail.base_panel(&item, behind, updates, window, cx));
            div().children(made.ok())
        };
        let name = format!("Base branch: {base}");
        Popover::new("base")
            .trigger(move |trigger| {
                let button = div().id("open").role(Role::Button).aria_label(name).aria_expanded(trigger.open).track_focus(&trigger.focus.clone().tab_stop(true)).cursor_pointer();
                row(button).hover(|button| button.underline())
            })
            .content(move |_, window, cx| content(window, cx))
            .p(px(12.))
            .into_any_element()
    }

    fn base_panel(&self, shown: &ForgeItem, behind: bool, updates: bool, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let base = text(&shown.item, "baseRefName");
        let muted = look(cx).text_muted;
        let clean = shown.item["mergeable"] == "MERGEABLE";
        let update = cx.listener(|detail, _, window, cx| detail.act(ForgeAction::UpdateBranch, window, cx));
        let changes = can(shown, "base").then(|| self.field("base", tr("Base branch", cx), base, "Change base", |base| ForgeAction::SetBase { base }, window, cx));
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .when(behind, |panel| panel.child(sized(div(), 500, 13., 18.).child(format!("This branch is out-of-date with {base}."))))
            .when(behind && clean, |panel| panel.child(xs(div()).text_color(muted).child(tr("Changes can be cleanly merged.", cx))))
            .when(updates, |panel| {
                panel.child(div().flex().child(Button::new("update").variant(Variant::Secondary).size_of(Size::Sm).label(tr("Update branch", cx)).disabled(self.busy(cx)).on_click(update)))
            })
            .children(changes)
            .into_any_element()
    }

    /// "7 files +122 -11", which opens the diff and tells what kinds of files they are.
    fn size(&self, shown: &Rc<ForgeItem>, words: bool, cx: &mut Context<Detail>) -> AnyElement {
        let sum = |of: fn(&ade_host::forge::ForgePart) -> u64| shown.breakdown.iter().map(of).sum::<u64>();
        let (files, added, removed) = (sum(|part| part.files.into()), sum(|part| part.added), sum(|part| part.removed));
        if files == 0 {
            return div().into_any_element();
        }
        let look = look(cx).clone();
        let kinds = shown.breakdown.iter().filter(|part| part.files > 0).map(|part| format!("{} {} files +{} -{}", part.kind, part.files, part.added, part.removed)).collect::<Vec<_>>().join(", ");
        let count = if words { format!("{files} file{}", if files == 1 { "" } else { "s" }) } else { files.to_string() };
        let stat = div()
            .id("changes")
            .role(Role::Button)
            .aria_label(format!("Changes: {kinds}"))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .cursor_pointer()
            .text_color(look.text_muted)
            .font_features(tabular())
            .on_click(cx.listener(|detail, _, _, cx| {
                detail.view = View::Code;
                cx.notify();
            }))
            .child(icon("file-text", 14.))
            .child(count)
            .child(div().text_color(look.success).child(format!("+{added}")))
            .child(div().text_color(look.danger).child(format!("-{removed}")));
        let parts = shown.breakdown.clone();
        Tooltip::rich(move |_, cx| {
            let look = crate::look::look(cx);
            div().children(breakdown(&parts, look.text_muted, look))
        })
        .on(stat)
        .into_any_element()
    }

    /// What is left of the head once it is folded.
    fn line(&mut self, shown: &Rc<ForgeItem>, cx: &mut Context<Detail>) -> Div {
        let look = look(cx).clone();
        let updated = text(&shown.item, "updatedAt");
        xs(div())
            .flex()
            .h(px(LINE))
            .pb(px(8.))
            .items_center()
            .gap(px(8.))
            .px(px(16.))
            .text_color(look.text_muted)
            .child(face(text(&shown.item["author"], "login"), 14., cx))
            .when(!updated.is_empty(), |line| line.child(div().flex_none().child(ago(updated, cx))).child(div().flex_none().w(px(1.)).h(px(12.)).bg(look.border)))
            .child(self.branches(shown, 11., cx).flex_1())
    }

    /// A command that is copied by a press on it.
    fn copied_line(&self, id: &'static str, line: String, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let over = look(cx).foreground;
        let copied = line.clone();
        let copy = move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
            toast_stack::show(Toast::success(tr("Copied", cx)).description(copied.clone()), window, cx);
        };
        let (button, focus) = pressable(id, format!("Copy {line}"), (radius::SM, 2.), false, copy, window, cx);
        let button = button.flex_none().font_family(mono_family(cx)).hover(move |button| button.text_color(over)).child(line);
        Tooltip::text(tr("Copy", cx)).focus(&focus).on(button).into_any_element()
    }

    /// The method the next merge takes: the one picked here, else the one last used or named in the settings.
    fn method(&self, shown: &ForgeItem) -> Option<(&'static str, &'static str)> {
        let all = methods(shown);
        let of = |wanted: &str| all.iter().copied().find(|(method, _)| *method == wanted);
        self.method.and_then(of).or_else(|| of(&shown.method)).or_else(|| all.first().copied())
    }

    fn primary_button(&mut self, shown: &ForgeItem, _: &mut Window, cx: &mut Context<Detail>) -> Option<AnyElement> {
        let what = primary(shown)?;
        let look = look(cx).clone();
        let line = SharedString::from(standing(shown));
        let badge = |label: &'static str, color: Hsla| {
            let badge = sized(div(), 500, 12., 16.).id("state").flex().flex_none().h(px(24.)).items_center().gap(px(4.)).rounded(radius::MD).px(px(8.)).bg(fade(color, 0.14)).text_color(color);
            Some(tip(badge.child(icon("git-merge", 14.)).child(tr(label, cx)), line.clone()).into_any_element())
        };
        match what {
            Primary::Merged => return badge("Merged", state_color(shown, &look)),
            Primary::Closed => return badge("Closed", state_color(shown, &look)),
            Primary::Queued => return badge("Auto-merge on", look.info),
            _ => {}
        }
        let (busy, armed) = (self.busy(cx), self.armed.is_some());
        let method = self.method(shown).map_or("Merge", |(_, label)| label);
        let (label, glyph) = match what {
            _ if busy && self.merging => ("Merging...", "git-merge"),
            Primary::Auto if armed => ("Confirm auto-merge?", "check"),
            _ if armed => ("Confirm merge?", "check"),
            Primary::Resolve => ("Resolve conflicts", "wand-sparkles"),
            Primary::Ready => ("Ready for review", "git-pull-request"),
            Primary::Auto => ("Auto-merge", "git-merge"),
            _ => (method, "git-merge"),
        };
        let held = what == Primary::Merge && shown.blocked.is_some();
        let button = Button::new("primary")
            .variant(if what == Primary::Ready || what == Primary::Resolve { Variant::Secondary } else { Variant::Primary })
            .size_of(Size::Sm)
            .icon(glyph, 14.)
            .label(tr(label, cx))
            .disabled(busy || held)
            .h(px(24.))
            .min_h(px(24.))
            .px(px(8.))
            .gap(px(4.))
            .text_size(px(12.))
            .line_height(px(16.))
            .rounded(radius::MD)
            .on_click(cx.listener(move |detail, _, window, cx| detail.press_primary(what, window, cx)));
        let release = cx.listener(|detail, _, _, cx| {
            if detail.armed.take().is_some() {
                cx.notify();
            }
        });
        // A disabled button hears no pointer, and why it is so shows under it.
        let around = div().id("why").flex_none().on_mouse_down_out(release).child(button);
        Some(if shown.blocked.is_some() { tip(around, line).into_any_element() } else { around.into_any_element() })
    }

    fn press_primary(&mut self, what: Primary, window: &mut Window, cx: &mut Context<Detail>) {
        let Some(shown) = self.shown.clone() else { return };
        match what {
            Primary::Resolve => self.insert(resolve_prompt(&as_link(&shown, self.number)), window, cx),
            Primary::Ready => self.act(ForgeAction::Ready, window, cx),
            _ if self.armed.take().is_some() => {
                let Some((method, _)) = self.method(&shown) else { return };
                self.merging = true;
                self.act_sure(ForgeAction::Merge { method: method.into(), auto: what == Primary::Auto, head: shown.head.clone() }, window, cx);
            }
            _ => {
                let release = |detail: &mut Detail, cx: &mut Context<Detail>| {
                    detail.armed = None;
                    cx.notify();
                };
                let expires = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(ARMED).await;
                    let _ = this.update(cx, release);
                });
                self.armed = Some(Armed { _expires: expires, _escape: on_escape(window, cx, move |detail, _, cx| release(detail, cx)) });
            }
        }
        cx.notify();
    }

    /// Puts words in the session's composer, to be read over before they are sent.
    fn insert(&self, words: String, window: &mut Window, cx: &mut App) {
        nav::go(Go::Insert { session: self.session.clone(), insert: Insert::Text(words) }, window, cx);
        toast_stack::show(Toast::success(tr("Added to the composer", cx)).description(tr("Read the task over, then send.", cx)), window, cx);
    }

    fn menu_button(&self, shown: &Rc<ForgeItem>, stale: bool, cx: &mut Context<Detail>) -> AnyElement {
        let (this, shown) = (cx.weak_entity(), shown.clone());
        dropdown_menu("more")
            .trigger(|trigger| {
                Button::new("open")
                    .variant(Variant::Ghost)
                    .size_of(Size::Sm)
                    .icon("ellipsis", 16.)
                    .name("More")
                    .track_focus(&trigger.focus)
                    .expanded(trigger.open)
                    .w(px(24.))
                    .h(px(24.))
                    .min_h(px(24.))
                    .px(px(0.))
            })
            .content(move |items, _, cx| match this.upgrade() {
                Some(detail) => detail.update(cx, |detail, cx| detail.menu(items, &shown, stale, cx)),
                None => items,
            })
            .into_any_element()
    }

    fn menu(&self, mut items: Items, shown: &Rc<ForgeItem>, stale: bool, cx: &mut Context<Detail>) -> Items {
        type Run = Box<dyn Fn(&mut Detail, &mut Window, &mut Context<Detail>)>;
        let this = cx.weak_entity();
        let does = |item: Item, run: Run| {
            let this = this.clone();
            item.on_select(move |window, cx| {
                let _ = this.update(cx, |detail, cx| run(detail, window, cx));
            })
        };
        let act = |name: &'static str, glyph: &'static str, action: ForgeAction, cx: &App| {
            does(Item::new(tr(name, cx)).icon(glyph), Box::new(move |detail, window, cx| detail.act(action.clone(), window, cx)))
        };
        let (item, number, url) = (&shown.item, self.number, text(&shown.item, "url").to_string());
        let (closed, busy) = (is_closed(shown), self.busy(cx));

        let (name, glyph) = if shown.linked { ("Unlink from this session", "link-2-off") } else { ("Link to this session", "link-2") };
        items = items.item(does(Item::new(tr(name, cx)).icon(glyph), Box::new(|detail, _, cx| detail.link(cx))));
        if !closed {
            let (name, glyph) = if shown.watching { ("Stop watching", "eye-off") } else { ("Watch", "eye") };
            items = items.item(does(Item::new(tr(name, cx)).icon(glyph).disabled(busy), Box::new(|detail, window, cx| detail.watch(window, cx))));
        }
        items = items.item(does(Item::new(tr("Refresh", cx)).icon("refresh-cw"), Box::new(|detail, _, cx| detail.refresh(cx)))).separator();

        let question = format!("PR #{number}: {}\n{url}\n\n", quoted(text(item, "title")));
        items = items.item(does(
            told("Ask a question", "circle-question-mark", "Adds the pull request to this session's composer.", cx),
            Box::new(move |detail, window, cx| nav::go(Go::Insert { session: detail.session.clone(), insert: Insert::Text(question.clone()) }, window, cx)),
        ));
        let starts = self.page.read_with(cx, |page, _| !page.starting()).unwrap_or_default();
        let start = |work: bool| -> Run {
            let pull = self.pull(shown);
            Box::new(move |detail, window, cx| {
                let pull = pull.clone();
                detail.ask_page(move |page, window, cx| page.start(pull, work, window, cx), window, cx);
            })
        };
        items = items.item(does(told("Explain this PR", "book-open", "A walk through the diff and what to read closely.", cx).disabled(!starts), start(false)));
        if let Some(findings) = findings_prompt(shown, number).filter(|_| !closed) {
            items = items.item(does(Item::new(tr("Fix findings in this session", cx)).icon("wand-sparkles"), Box::new(move |detail, window, cx| detail.insert(findings.clone(), window, cx))));
        }
        items = items.item(does(Item::new(tr("Work on PR", cx)).icon("git-branch").disabled(!starts || stale), start(true)));

        let steps: Vec<Item> = self.steps(shown).into_iter().map(|(name, glyph, action)| act(name, glyph, action, cx).disabled(busy)).collect();
        if !steps.is_empty() {
            items = items.separator().items(steps);
        }
        let ways = if closed { Vec::new() } else { methods(shown) };
        if !ways.is_empty() {
            let chosen = self.method(shown).map(|(method, _)| method);
            items = items.separator().items(ways.into_iter().map(|(method, label)| {
                let pick: Run = Box::new(move |detail, _, cx| {
                    detail.method = Some(method);
                    cx.notify();
                });
                does(Item::new(tr(label, cx)).icon("git-merge").chosen(chosen == Some(method)), pick)
            }));
        }
        items = items.separator();
        if is_web(&url) {
            let (session, link, opened) = (self.session.clone(), url.clone(), url);
            items = items
                .item(
                    Item::new(tr(if shown.provider == "github" { "Open on GitHub" } else { "Open on host" }, cx))
                        .icon("arrow-up-right")
                        .on_select(move |window, cx| data::open_link(&session, &opened, window, cx)),
                )
                .item(Item::new(tr("Copy link", cx)).icon("link").on_select(move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(link.clone()))));
        }
        let keys = if cfg!(target_os = "macos") { "⇧⌘K" } else { "Ctrl+Shift+K" };
        items = items.item(Item::new(tr("Copy PR number", cx)).icon("copy").shortcut(keys).on_select(move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(format!("#{number}")))));

        let ends: Vec<Item> = self.ends(shown).into_iter().map(|(name, glyph, action)| act(name, glyph, action, cx).disabled(busy)).collect();
        if !ends.is_empty() {
            items = items.separator().items(ends);
        }
        if !closed && can(shown, "close") {
            items = items.separator().item(act("Close pull request", "git-pull-request", ForgeAction::Close { reason: String::new() }, cx).danger().disabled(busy));
        }
        items
    }

    /// What moves an open pull request on besides its button.
    fn steps(&self, shown: &ForgeItem) -> Vec<(&'static str, &'static str, ForgeAction)> {
        let flag = |name: &str| shown.item[name] == true;
        let (closed, draft, offered) = (is_closed(shown), flag("isDraft"), primary(shown));
        let mut steps = Vec::new();
        if !closed && can(shown, "draft") {
            steps.push(if draft { ("Ready for review", "git-pull-request", ForgeAction::Ready) } else { ("Convert to draft", "git-pull-request-draft", ForgeAction::Draft) });
        }
        if !closed && can(shown, "auto_merge") {
            if shown.auto_merge {
                steps.push(("Remove from queue", "git-merge", ForgeAction::DisableAutoMerge));
            } else if let Some((method, _)) = self.method(shown).filter(|_| shown.blocked.is_some() && offered != Some(Primary::Auto)) {
                steps.push(("Merge when ready (auto-merge)", "git-merge", ForgeAction::Merge { method: method.into(), auto: true, head: shown.head.clone() }));
            }
        }
        if !closed && can(shown, "update_branch") {
            steps.push(("Update branch", "git-branch", ForgeAction::UpdateBranch));
        }
        if flag("isCrossRepository") && can(shown, "maintainer_edits") {
            let allowed = flag("maintainerCanModify");
            steps.push((if allowed { "Disallow edits from maintainers" } else { "Allow edits from maintainers" }, "users", ForgeAction::MaintainerEdits { allow: !allowed }));
        }
        if flag("isCrossRepository") && can(shown, "approve_workflows") {
            steps.push(("Approve workflows to run", "play", ForgeAction::ApproveWorkflows));
        }
        steps
    }

    /// What is left to do with one that merged or closed.
    fn ends(&self, shown: &ForgeItem) -> Vec<(&'static str, &'static str, ForgeAction)> {
        let mut ends = Vec::new();
        if shown.state == "CLOSED" && can(shown, "reopen") {
            ends.push(("Reopen", "git-pull-request", ForgeAction::Reopen));
        }
        if is_closed(shown) && shown.item["isCrossRepository"] != true && can(shown, "delete_branch") {
            ends.push(("Delete branch", "delete", ForgeAction::DeleteBranch));
        }
        if shown.state == "MERGED" && can(shown, "revert") {
            ends.push(("Revert PR", "rotate-ccw", ForgeAction::Revert));
        }
        ends
    }

    /// The tabs, with what the one that shows says at their end.
    pub fn tabs(&mut self, shown: &ForgeItem, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let guides = self.guides(cx);
        let tabs = [
            ("summary", "Summary", View::Summary),
            ("timeline", "Timeline", View::Timeline),
            ("code", "Code", View::Code),
            ("artifacts", "Artifacts", View::Artifacts),
            ("guide", "Guide", View::Guide),
        ];
        let segments: Vec<AnyElement> = tabs.into_iter().filter(|(.., view)| guides || *view != View::Guide).map(|(id, label, view)| self.segment(id, label, view, window, cx)).collect();
        let end = match self.view {
            View::Summary => self.checks_line(shown, window, cx),
            View::Timeline => Some(self.timeline_line(shown, cx)),
            _ => None,
        };
        let line = fade(look(cx).border, 0.6);
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .border_t_1()
            .border_color(line)
            .px(px(16.))
            .py(px(8.))
            .child(div().id("views").role(Role::TabList).aria_label(tr("View", cx)).flex().gap(px(2.)).ml(px(-2.)).children(segments))
            .children(end)
            .into_any_element()
    }

    fn segment(&self, id: &'static str, label: &'static str, view: View, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let label = tr(label, cx);
        let focus = window.use_keyed_state((id, 0usize), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let selected = self.view == view;
        let look = look(cx);
        let over = look.foreground;
        sized(div(), 500, 12., 16.)
            .id(id)
            .role(Role::Tab)
            .aria_selected(selected)
            .aria_label(label.clone())
            .track_focus(&focus.clone().tab_stop(true))
            .relative()
            .flex()
            .h(px(24.))
            .items_center()
            .rounded(radius::MD)
            .px(px(9.))
            .cursor_pointer()
            .text_color(if selected { over } else { look.text_muted })
            .when(selected, |tab| tab.bg(look.surface_muted))
            .hover(move |tab| tab.text_color(over))
            .transition_colors(duration::FAST)
            .on_click(cx.listener(move |detail, _, _, cx| {
                detail.view = view;
                cx.notify();
            }))
            .when(focus_visible(&focus, window), |tab| tab.child(focus_ring(radius::MD, 0., -2., cx)))
            .child(label)
            .into_any_element()
    }

    pub fn is_pull(&self) -> bool {
        self.kind == Forge::PullRequests
    }
}

/// The small button that opens an editor in place of what it stands beside.
pub fn pencil(id: &'static str, name: SharedString) -> Button {
    Button::new(id).variant(Variant::Ghost).size_of(Size::Sm).icon("pencil", 14.).name(name.clone()).tooltip(name).w(px(24.)).h(px(24.)).min_h(px(24.)).px(px(0.))
}
