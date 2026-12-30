//! The pull requests and issues linked to a session, as rows of the thread details card: the first of each, the rest
//! behind "Show more", the checks, the watch and the one step that moves a pull request on. Ported from T3 Code
//! (ThreadDetailsPrRow.tsx, ThreadDetailsPrRows.tsx and ThreadDetailsIssueRows.tsx at 146d4b69). Copyright (c) 2026 T3
//! Tools Inc. MIT license in web/public/licenses/t3-code-MIT.txt.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use ade_host::forge::{self, ForgeAction, ForgeCheck, ForgeKind, ForgeLink, ForgeLinkPull, ForgeOutcome, ForgePart, ForgeSettings};
use gpui_kit::base::{Placement, ScrollbarAxis};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, Context, Div, Entity, FocusHandle, Hsla, Role, SharedString, Stateful, Subscription, Window, div, px, transparent_black};

use super::data;
use super::links::{Open, kind_of};
use super::links_model::{Checks, LinkAction, checks_count, checks_state, checks_text, fix_prompt, link_action, link_state, resolve_prompt};
use super::model::{is_web, opens_in_app};
use super::parts::{Confirmed, plain, pressable, xs};
use crate::host;
use crate::i18n::tr;
use crate::look::{Look, fade, look, radius, text};
use crate::query::{self, Held};
use crate::storage;
use crate::ui::icons::{brand, icon};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Header, body};
use crate::ui::kit::popover::Popover;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::spinner::spinner;
use crate::ui::kit::tabular;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::nav::Forge;
use crate::ui::repeat::{self, Repeat};

/// Puts a task for the agent in the composer.
pub type HandOff = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// Whether a session's list is open is kept for the next time its card shows.
fn expanded_key(session: &str, list: &str) -> String {
    format!("ade:thread-details:expanded:{session}:{list}")
}

pub struct ThreadLinks {
    session: String,
    links: Held<Vec<ForgeLink>>,
    settings: Held<ForgeSettings>,
    open: Open,
    hand_off: Option<HandOff>,
    /// The action of each pull request, by number.
    states: BTreeMap<u64, Entity<Confirmed>>,
    _repeat: Repeat,
    _seen: Vec<Subscription>,
}

fn hover(look: &Look) -> Hsla {
    if look.dark { fade(gpui_kit::white(), 0.08) } else { fade(gpui_kit::black(), 0.035) }
}

fn tip(label: impl Into<SharedString>, focus: &FocusHandle) -> Tooltip {
    Tooltip::text(label).side(Placement::Left).focus(focus).max_w(px(320.)).px(px(8.)).py(px(4.))
}

/// A round action of the card, named by its tooltip.
#[allow(clippy::too_many_arguments)]
fn icon_action(
    id: impl Into<SharedString>,
    label: &'static str,
    color: Hsla,
    build: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
    press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let over = hover(look(cx));
    let (button, focus) = pressable(id.into(), label, (radius::MD, -2.), false, press, window, cx);
    let button = build(button.flex().flex_none().size(px(24.)).items_center().justify_center().rounded(radius::MD).text_color(color).hover(move |button| button.bg(over)));
    tip(label, &focus).on(button)
}

/// "Show 4 more" and "Show less".
fn more_row(id: &'static str, hidden: usize, press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> AnyElement {
    let (muted, over) = (look(cx).text_muted, hover(look(cx)));
    let label = if hidden > 0 { format!("Show {hidden} more") } else { "Show less".into() };
    let (row, _) = pressable(id, label.clone(), (radius::LG, -2.), false, press, window, cx);
    crate::look::page::text(row, 500, 13., 18.)
        .aria_expanded(hidden == 0)
        .flex()
        .h(px(32.))
        .w_full()
        .min_w_0()
        .items_center()
        .gap(px(10.))
        .rounded(radius::LG)
        .px(px(10.))
        .text_color(muted)
        .hover(move |row| row.bg(over))
        .child(icon(if hidden > 0 { "chevron-down" } else { "chevron-up" }, 16.))
        .child(label)
        .into_any_element()
}

pub(super) fn check_icon(state: Checks, size: f32, look: &Look) -> AnyElement {
    match state {
        Checks::Failing => icon("circle-x", size).text_color(look.danger).into_any_element(),
        Checks::Passing => icon("circle-check", size).text_color(look.success).into_any_element(),
        Checks::Pending | Checks::None => spinner(px(size), look.warning).into_any_element(),
    }
}

/// The first line of a row that has a second one under it.
fn title_row(id: impl Into<SharedString>, name: String, press: impl Fn(&ClickEvent, &mut Window, &mut App) + Clone + 'static, window: &mut Window, cx: &mut App) -> (Stateful<Div>, FocusHandle) {
    let (color, over) = (fade(look(cx).foreground, 0.8), hover(look(cx)));
    let middle = press.clone();
    let (row, focus) = pressable(id.into(), name, (radius::LG, -2.), false, press, window, cx);
    let row = crate::look::page::text(row, 500, 13., 18.)
        .flex()
        .min_h(px(32.))
        .w_full()
        .min_w_0()
        .items_start()
        .gap(px(10.))
        .rounded(radius::LG)
        .px(px(10.))
        .pt(px(6.))
        .text_color(color)
        .hover(move |row| row.bg(over))
        .on_aux_click(move |event, window, cx| {
            if event.is_middle_click() {
                middle(event, window, cx);
            }
        });
    (row, focus)
}

/// The line under a row's title.
fn meta_line(cx: &App) -> Div {
    text(div(), 500, 12., 16.).flex().h(px(20.)).min_w_0().items_center().pl(px(36.)).pr(px(10.)).text_color(look(cx).text_muted)
}

fn under(id: impl Into<SharedString>, line: impl Into<SharedString>, color: Hsla) -> Stateful<Div> {
    xs(div()).id(id.into()).pl(px(36.)).pr(px(10.)).text_color(color).child(line.into())
}

impl ThreadLinks {
    /// `open` shows an item in the app; without `hand_off` no step that needs the agent is offered.
    pub fn new(session: String, open: Open, hand_off: Option<HandOff>, cx: &mut Context<ThreadLinks>) -> ThreadLinks {
        let (links, settings, watching) = (data::links(&session, cx), data::settings(cx), data::watching(cx));
        let seen = vec![query::watch(&links, cx), query::watch(&settings, cx), cx.observe(&watching, |_, _, cx| cx.notify())];
        let repeat = repeat::every(Duration::from_secs(120), cx, |this: &mut ThreadLinks, cx| this.links.update(cx, |links, cx| links.refetch(cx)));
        ThreadLinks { session, links, settings, open, hand_off, states: BTreeMap::new(), _repeat: repeat, _seen: seen }
    }

    fn expanded(&self, list: &str, cx: &App) -> bool {
        storage::get(&expanded_key(&self.session, list), cx).as_deref() == Some("1")
    }

    fn toggle(&mut self, list: &str, cx: &mut Context<ThreadLinks>) {
        let key = expanded_key(&self.session, list);
        if self.expanded(list, cx) {
            storage::remove(&key, cx)
        } else {
            storage::set(&key, "1".to_string(), cx)
        }
        cx.notify();
    }

    fn opens(&self, link: &ForgeLink) -> impl Fn(&ClickEvent, &mut Window, &mut App) + Clone + 'static {
        let (session, settings, open, url, kind, number) = (self.session.clone(), self.settings.clone(), self.open.clone(), link.url.clone(), kind_of(link), link.number);
        move |event, window, cx| {
            let settings = settings.data(cx).map(|settings| (**settings).clone()).unwrap_or_default();
            let in_app = !event.is_middle_click() && opens_in_app(&event.modifiers(), &settings);
            if !in_app && is_web(&url) { data::open_link(&session, &url, window, cx) } else { open(kind, number, window, cx) }
        }
    }

    fn state(&mut self, number: u64, window: &mut Window, cx: &mut Context<ThreadLinks>) -> Entity<Confirmed> {
        if let Some(state) = self.states.get(&number) {
            return state.clone();
        }
        let state = cx.new(|_| Confirmed::default());
        let asks = cx.observe_in(&state, window, |_, state, window, cx| {
            if state.read(cx).ask.is_some() && !state.read(cx).busy {
                window.defer(cx, move |window, cx| ask(&state, window, cx));
            }
            cx.notify();
        });
        self._seen.push(asks);
        self.states.insert(number, state.clone());
        state
    }

    /// Takes the step; one the agent does goes to the composer to be read over first.
    fn step(&mut self, link: &ForgeLink, action: LinkAction, window: &mut Window, cx: &mut Context<ThreadLinks>) {
        let number = link.number;
        let act = match (action, &link.pull) {
            (LinkAction::Ready, _) => ForgeAction::Ready,
            (LinkAction::Merge, Some(pull)) => ForgeAction::Merge { method: pull.method.clone(), auto: false, head: pull.head.clone() },
            _ => {
                if let Some(hand_off) = &self.hand_off {
                    hand_off(if action == LinkAction::Fix { fix_prompt(link) } else { resolve_prompt(link) }, window, cx);
                    toast_stack::show(Toast::success(tr("Added to the composer", cx)).description(tr("Read the task over, then send.", cx)), window, cx);
                }
                return;
            }
        };
        let session = self.session.clone();
        let call = move |token: Option<String>, cx: &mut App| {
            let (session, act) = (session.clone(), act.clone());
            host::call(move |app| async move { forge::forge_act(app.state(), session, ForgeKind::PullRequests, number, act, token).await }, cx)
        };
        let session = self.session.clone();
        let after = move |_: &ForgeOutcome, _: &mut Window, cx: &mut App| {
            query::invalidate(&data::links_key(&session), cx);
            query::invalidate(&format!("forge-item/{session}/"), cx);
        };
        self.state(number, window, cx).update(cx, |state, cx| state.run(call, after, window, cx));
    }

    fn watch(&mut self, number: u64, on: bool, window: &mut Window, cx: &mut Context<ThreadLinks>) {
        let asked = data::toggle_watch(&self.session, number, on, cx);
        cx.spawn_in(window, async move |this, cx| {
            let said = asked.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let toast = match said {
                    Ok(why) if why.is_empty() => None,
                    Ok(why) => Some(Toast::warning(format!("Could not watch #{number}")).description(why)),
                    Err(error) => Some(Toast::error(format!("Could not change the watch of #{number}")).description(error)),
                };
                if let Some(toast) = toast {
                    toast_stack::show(toast, window, cx);
                }
                query::invalidate(&data::links_key(&this.session), cx);
            });
        })
        .detach();
    }

    fn checks(&self, number: u64, checks: &[ForgeCheck], cx: &App) -> AnyElement {
        let (state, count, all) = (checks_state(checks), checks_count(checks), SharedString::from(checks_text(checks)));
        let (session, checks, line) = (self.session.clone(), checks.to_vec(), all.clone());
        let shown = look(cx).clone();
        let name = format!("Open checks: {all}");
        let trigger = move |trigger: crate::ui::kit::popover::Trigger| {
            let over = hover(&shown);
            xs(div())
                .id("open")
                .role(Role::Button)
                .aria_label(name)
                .track_focus(&trigger.focus.clone().tab_stop(true))
                .flex()
                .h(px(24.))
                .min_w_0()
                .items_center()
                .gap(px(4.))
                .rounded(radius::MD)
                .px(px(6.))
                .cursor_pointer()
                .text_color(if state == Checks::Failing { shown.danger } else { shown.text_muted })
                .hover(move |button| button.bg(over))
                .child(check_icon(state, 14., &shown))
                .when(!count.is_empty(), |button| button.child(div().truncate().font_features(tabular()).child(count)))
        };
        let content = move |window: &mut Window, cx: &mut App| {
            let look = look(cx).clone();
            let mut rows = Vec::new();
            for (at, check) in checks.into_iter().enumerate() {
                let state = match check.outcome.as_str() {
                    "failed" => Checks::Failing,
                    "passed" => Checks::Passing,
                    _ => Checks::Pending,
                };
                let name = if is_web(&check.url) {
                    let (session, url) = (session.clone(), check.url.clone());
                    plain(("check", at), check.name.clone(), move |_, window, cx| data::open_link(&session, &url, window, cx), window, cx)
                        .min_w_0()
                        .truncate()
                        .hover(|name| name.underline())
                        .child(check.name)
                        .into_any_element()
                } else {
                    div().min_w_0().truncate().child(check.name).into_any_element()
                };
                rows.push(div().id(("row", at)).role(Role::ListItem).flex().min_h(px(24.)).items_center().gap(px(8.)).px(px(4.)).child(check_icon(state, 14., &look)).child(name));
            }
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(text(div(), 500, 14., 20.).px(px(4.)).child(line))
                .child(ScrollArea::plain("checks", ScrollbarAxis::Vertical).max_h(px(256.)).child(xs(div()).id("rows").role(Role::List).aria_label("Checks").flex().flex_col().children(rows)))
        };
        Popover::new(("checks", number)).trigger(trigger).content(move |_, window, cx| content(window, cx)).w(px(288.)).p(px(8.)).into_any_element()
    }

    fn pull(&mut self, link: &ForgeLink, window: &mut Window, cx: &mut Context<ThreadLinks>) -> AnyElement {
        let number = link.number;
        let state = self.state(number, window, cx);
        let (busy, error) = (state.read(cx).busy, state.read(cx).error.clone());
        let look = look(cx).clone();
        let shown = link_state(&link.state, link.pull.as_ref());
        let (mark, tone) = (shown.icon, (shown.color)(&look));
        let state_word = if shown.label.is_empty() { String::new() } else { format!(", {}", shown.label.to_lowercase()) };
        let checks = link.pull.as_ref().filter(|pull| link.state == "OPEN" && !pull.conflicting && !pull.draft).map(|pull| pull.checks.clone()).unwrap_or_default();
        let action = link_action(link).filter(|action| self.hand_off.is_some() || !matches!(action, LinkAction::Fix | LinkAction::Resolve));
        let group = SharedString::from(format!("pull-{number}"));
        let (title, focus) = title_row(format!("title-{number}"), format!("Pull request #{number}{state_word}: {}", link.title), self.opens(link), window, cx);
        let name = if link.title.is_empty() { format!("#{number}") } else { link.title.clone() };
        let title = title.child(icon(mark, 16.).mt(px(1.)).text_color(tone)).child(div().min_w_0().flex_1().line_clamp(2).child(name));
        let summary = link.clone();
        let title = Tooltip::rich(move |_, cx| summary_of(&summary, cx)).side(Placement::Left).focus(&focus).max_w(px(320.)).px(px(8.)).py(px(4.)).on(title);
        let watch = (link.state == "OPEN" || link.watching).then(|| {
            let on = !link.watching;
            let label = if link.watching {
                "Watching: the agent wakes when checks finish, someone comments, or the branch conflicts. Click to stop."
            } else {
                "Watch: wake the agent when checks finish, someone comments, or the branch conflicts."
            };
            let (row, eye) = (group.clone(), SharedString::from(format!("watch-{number}")));
            let build = move |button: Stateful<Div>| {
                if on {
                    // The offer to watch waits for the pointer; a watch that runs always shows.
                    return button.aria_toggled(gpui_kit::Toggled::False).opacity(0.).group_hover(row, |button| button.opacity(1.)).focus_visible(|button| button.opacity(1.)).child(icon("eye", 14.));
                }
                button
                    .group(eye.clone())
                    .aria_toggled(gpui_kit::Toggled::True)
                    .child(div().group_hover(eye.clone(), |eye| eye.invisible()).child(icon("eye", 14.)))
                    .child(div().absolute().invisible().group_hover(eye, |eye| eye.visible()).child(icon("eye-off", 14.)))
            };
            icon_action(format!("watch-{number}"), label, look.text_muted, build, cx.listener(move |this, _: &ClickEvent, window, cx| this.watch(number, on, window, cx)), window, cx)
        });
        let step = action.map(|action| self.pill(link, action, busy, window, cx));
        let meta = meta_line(cx)
            .gap(px(2.))
            .child(div().mr(px(4.)).flex_none().font_features(tabular()).child(format!("#{number}")))
            .when(!checks.is_empty(), |meta| meta.child(self.checks(number, &checks, cx)))
            .children(watch)
            .child(div().flex_1())
            .children(step);
        div()
            .id(("pull", number))
            .data("pull", number)
            .group(group)
            .pb(px(6.))
            .child(title)
            .child(meta)
            .when(!link.error.is_empty(), |row| row.child(under(format!("link-error-{number}"), link.error.clone(), look.warning)))
            .when(!error.is_empty(), |row| row.child(under(format!("error-{number}"), error.clone(), look.danger).role(Role::Alert).aria_label(error)))
            .into_any_element()
    }

    /// The one step that moves a pull request on, at the end of its second line.
    fn pill(&self, link: &ForgeLink, action: LinkAction, busy: bool, window: &mut Window, cx: &mut Context<ThreadLinks>) -> AnyElement {
        let look = look(cx).clone();
        let method = link.pull.as_ref().map(|pull| pull.method.clone()).unwrap_or_default();
        let (word, told) = match action {
            LinkAction::Resolve => ("Resolve", "Resolve the conflicts in this thread".to_string()),
            LinkAction::Ready => ("Ready", "Mark this pull request as ready for review".into()),
            LinkAction::Fix => ("Fix", "Fix the failing checks in this thread".into()),
            LinkAction::Merge => ("Merge", format!("Merge this pull request ({method})")),
        };
        let urgent = matches!(action, LinkAction::Fix | LinkAction::Resolve);
        let shown = match (busy, action) {
            (true, LinkAction::Merge) => "Merging...",
            (true, _) => "Marking...",
            _ => word,
        };
        let of = link.clone();
        let press = cx.listener(move |this, _: &ClickEvent, window, cx| this.step(&of, action, window, cx));
        let (pill, focus) = pressable(SharedString::from(format!("step-{}", link.number)), format!("{word} #{}", link.number), (radius::MD, -2.), busy, press, window, cx);
        let (rest, over, color) = if urgent { (fade(look.danger, 0.1), fade(look.danger, 0.15), look.danger) } else { (hover(&look), hover(&look), fade(look.foreground, 0.8)) };
        let bright = if urgent { look.danger } else { look.foreground };
        let pill = text(pill, 500, 12., 16.)
            .flex()
            .h(px(20.))
            .flex_none()
            .items_center()
            .rounded(radius::MD)
            .px(px(6.))
            .bg(rest)
            .text_color(color)
            .hover(move |pill| pill.bg(over).text_color(bright))
            .when(busy, |pill| pill.opacity(0.6))
            .child(tr(shown, cx));
        tip(told, &focus).on(pill).into_any_element()
    }

    fn issue(&self, link: &ForgeLink, window: &mut Window, cx: &mut Context<ThreadLinks>) -> AnyElement {
        let look = look(cx).clone();
        let (number, closed) = (link.number, link.state == "CLOSED");
        let (title, focus) = title_row(format!("title-{number}"), format!("Issue #{number}: {}", link.title), self.opens(link), window, cx);
        let name = if link.title.is_empty() { format!("#{number}") } else { link.title.clone() };
        let tone = if closed { gpui_kit::rgb(if look.dark { 0xa371f7 } else { 0x8250df }).into() } else { look.text_muted };
        let title = title.child(icon(if closed { "check" } else { "circle-dot" }, 16.).mt(px(1.)).text_color(tone)).child(div().min_w_0().flex_1().line_clamp(2).child(name));
        let title = tip(link.title.clone(), &focus).max_w(px(304.)).on(title);
        let people = link.assignees.join(", ");
        let faces = (!people.is_empty()).then(|| {
            let label = SharedString::from(format!("Assignees: {people}"));
            let mut row = div().id(("people", number)).role(Role::Image).aria_label(label.clone()).flex().flex_none().items_center();
            for (at, login) in link.assignees.iter().take(3).enumerate() {
                let letter: String = login.chars().take(1).flat_map(char::to_uppercase).collect();
                // The ring is of the card's color, over the face before it.
                let face = crate::look::page::text(div(), 500, 9., 13.5)
                    .flex()
                    .size(px(16.))
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(look.surface_muted)
                    .text_color(look.text_secondary)
                    .child(letter);
                row = row.child(div().relative().when(at > 0, |face| face.ml(px(-4.))).child(div().absolute().inset(px(-1.)).rounded_full().bg(look.details_surface)).child(face.relative()));
            }
            let rest = link.assignees.len().saturating_sub(3);
            let row = row.when(rest > 0, |row| row.child(div().pl(px(4.)).child(format!("+{rest}"))));
            Tooltip::text(label).side(Placement::Left).max_w(px(320.)).px(px(8.)).py(px(4.)).on(row)
        });
        let comments = (link.comments > 0).then(|| {
            let label = format!("{} comment{}", link.comments, if link.comments == 1 { "" } else { "s" });
            div()
                .id(("comments", number))
                .role(Role::Image)
                .aria_label(label)
                .flex()
                .flex_none()
                .items_center()
                .gap(px(2.))
                .font_features(tabular())
                .child(icon("message-circle", 12.))
                .child(link.comments.to_string())
        });
        let meta = meta_line(cx)
            .gap(px(6.))
            .child(div().flex_none().font_features(tabular()).child(format!("#{number}")))
            .when(link.provider == "github", |meta| meta.child(brand("github", 12.)))
            .children(faces)
            .children(comments);
        div()
            .id(("issue", number))
            .data("issue", number)
            .pb(px(6.))
            .child(title)
            .child(meta)
            .when(!link.error.is_empty(), |row| row.child(under(format!("issue-error-{number}"), link.error.clone(), look.warning)))
            .into_any_element()
    }
}

/// The question the host asks before it merges, as a dialog.
fn ask(state: &Entity<Confirmed>, window: &mut Window, cx: &mut App) {
    let Some(question) = state.read(cx).ask.clone() else { return };
    let merges = question.title.starts_with("Merge");
    let (shown, closed, kept) = (state.clone(), state.clone(), state.clone());
    let (title, detail) = (question.title.clone(), question.detail);
    Dialog::new(move |dialog, _, cx| {
        let busy = shown.read(cx).busy;
        let (yes, no) = (shown.clone(), dialog.clone());
        let after = dialog.clone();
        let buttons = div()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(8.))
            .child(Button::new("cancel").variant(Variant::Ghost).size_of(Size::Sm).label(tr("Cancel", cx)).disabled(busy).on_click(move |_, window, cx| no.close(window, cx)))
            .child(Button::new("confirm").size_of(Size::Sm).label(tr(if merges { "Merge" } else { "Continue" }, cx)).disabled(busy).on_click(move |_, window, cx| {
                yes.update(cx, |state, cx| state.confirm(window, cx));
                after.close(window, cx);
            }));
        div().child(Header::new(dialog).title(title.clone()).description(detail.clone())).child(body().child(buttons))
    })
    .alert()
    .name(question.title)
    .w(px(448.))
    .on_ask(move |_, _, cx| !kept.read(cx).busy)
    .on_close(move |_, cx| {
        closed.update(cx, |state, cx| {
            if !state.busy {
                state.cancel(cx);
            }
        })
    })
    .open(window, cx);
}

/// What the tooltip of a pull request says: its state, branches, checks and what it changes.
fn summary_of(link: &ForgeLink, cx: &App) -> AnyElement {
    let look = look(cx);
    let quiet = fade(look.foreground, 0.75);
    let line = |mark: AnyElement, words: String| div().flex().min_w_0().items_center().gap(px(8.)).child(mark).child(div().min_w_0().truncate().text_color(quiet).child(words));
    let state = link_state(&link.state, link.pull.as_ref());
    let mut facts = div().flex().flex_col().gap(px(6.)).pl(px(2.)).text_color(look.text_muted);
    if !state.label.is_empty() {
        facts = facts.child(line(icon(state.icon, 12.).text_color((state.color)(look)).into_any_element(), state.label.into()));
    }
    if let Some(pull) = &link.pull {
        facts = facts.child(line(icon("git-branch", 12.).into_any_element(), format!("{} ← {}", pull.base, pull.branch)));
        if link.state == "OPEN" && !pull.checks.is_empty() {
            facts = facts.child(line(check_icon(checks_state(&pull.checks), 12., look), checks_text(&pull.checks)));
        }
        if pull.conflicting {
            facts = facts.child(div().flex().min_w_0().items_center().gap(px(8.)).text_color(look.danger).child(icon("triangle-alert", 12.)).child(format!("Merge conflicts with {}", pull.base)));
        }
        facts = facts.child(changes(pull, quiet, look)).children(breakdown(&pull.breakdown, quiet, look));
    }
    let head = div()
        .flex()
        .min_w_0()
        .items_baseline()
        .gap(px(6.))
        .child(text(div(), 500, 12., 16.).min_w_0().truncate().text_color(look.foreground).child(link.title.clone()))
        .child(div().flex_none().text_color(look.text_muted).child(format!("#{}", link.number)));
    xs(div()).flex().flex_col().min_w_0().max_w(px(320.)).gap(px(8.)).px(px(4.)).py(px(6.)).child(head).child(facts).into_any_element()
}

fn changes(pull: &ForgeLinkPull, quiet: Hsla, look: &Look) -> Div {
    let files = format!("{} {}", pull.changed_files, if pull.changed_files == 1 { "file" } else { "files" });
    let counts = div()
        .flex()
        .gap(px(4.))
        .text_color(quiet)
        .font_features(tabular())
        .child(files)
        .child(div().text_color(look.success).child(format!("+{}", pull.additions)))
        .child(div().text_color(look.danger).child(format!("-{}", pull.deletions)));
    div().flex().min_w_0().items_center().gap(px(8.)).child(icon("file-text", 12.)).child(counts)
}

pub fn breakdown(parts: &[ForgePart], quiet: Hsla, look: &Look) -> Option<Div> {
    let parts: Vec<_> = parts.iter().filter(|part| part.files > 0).collect();
    let cells = parts.iter().flat_map(|part| {
        let count = |sign: char, count: u64, color: Hsla| div().flex().justify_end().text_color(color).child(format!("{sign}{count}"));
        [div().text_color(quiet).child(part.kind.clone()), count('+', part.added, look.success), count('-', part.removed, look.danger)]
    });
    (!parts.is_empty()).then(|| div().grid().grid_cols_max_content(3).gap_x(px(12.)).gap_y(px(4.)).pl(px(20.)).font_features(tabular()).children(cells))
}

impl Render for ThreadLinks {
    fn render(&mut self, window: &mut Window, cx: &mut Context<ThreadLinks>) -> impl IntoElement {
        let links = self.links.data(cx).cloned();
        let (pulls, issues): (Vec<ForgeLink>, Vec<ForgeLink>) = links.iter().flat_map(|links| links.iter().cloned()).partition(|link| kind_of(link) == Forge::PullRequests);
        let mut card = div().bg(transparent_black());
        for (list, name, all) in [("pullRequests", "Pull requests", pulls), ("issues", "Issues", issues)] {
            if all.is_empty() {
                continue;
            }
            let open = self.expanded(list, cx);
            let mut rows = Vec::new();
            for link in all.iter().take(if open { all.len() } else { 1 }) {
                rows.push(if list == "issues" { self.issue(link, window, cx) } else { self.pull(link, window, cx) });
            }
            if all.len() > 1 {
                let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle(list, cx));
                let more = more_row(list, if open { 0 } else { all.len() - 1 }, toggle, window, cx);
                // Pull requests have the switch under the first one, issues under the last.
                rows.insert(if list == "issues" { rows.len() } else { 1 }, more);
            }
            card = card.child(div().id(name).role(Role::Group).aria_label(tr(name, cx)).children(rows));
        }
        card
    }
}
