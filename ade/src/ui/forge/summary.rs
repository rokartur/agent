//! The Summary tab: reviewers, labels, the description, the checks with their logs and what was said, in sections that
//! fold; and the stack a pull request is a layer of. Ported from T3 Code (PullRequestSummaryTab.tsx at 60c5cdd4).
//! Copyright (c) 2026 T3 Tools Inc. MIT license in web/public/licenses/t3-code-MIT.txt.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;

use ade_host::forge::{self, ForgeAction, ForgeCiAction, ForgeItem, ForgeOutcome, ForgeScope, ForgeStackAction};
use gpui_kit::base::{ElementExt as _, ScrollbarAxis, Transition, transition};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Role, SharedString, Window, div, px};

use super::data::{self, list, text};
use super::detail::{Detail, can};
use super::head::{face, pencil};
use super::model::checks_summary;
use super::panel_model::{Outcome, outcome, passing};
use super::parts::{confirm_bar, plain, pressable, sm, xs};
use crate::host;
use crate::i18n::tr;
use crate::look::color::{hsla, parse};
use crate::look::{Look, duration, fade, look, mix, mono_family, radius, text as sized};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::popover::{Popover, Trigger};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::spinner::spinner;
use crate::ui::kit::tooltip::{Tooltip, tip};
use crate::ui::kit::{motion, part, tabular};

const HEADING: f32 = 40.;

fn outcome_icon(outcome: Outcome, size: f32, look: &Look) -> AnyElement {
    match outcome {
        Outcome::Passed => icon("circle-check", size).text_color(look.success).into_any_element(),
        Outcome::Skipped => icon("circle-check", size).text_color(look.text_muted).into_any_element(),
        Outcome::Failed => icon("circle-x", size).text_color(look.danger).into_any_element(),
        Outcome::Running => spinner(px(size), look.warning).into_any_element(),
    }
}

/// A part of the summary under a heading that folds it.
pub struct Section {
    pub id: &'static str,
    pub title: SharedString,
    /// Whether it is open before anyone folded it.
    pub open: bool,
    /// What stands at the end of its heading.
    pub end: Option<AnyElement>,
}

/// Where a section stands in the tab, for the heading that stays in view while it scrolls: its top and its height.
type Placed = Rc<Cell<(f32, f32)>>;

impl Detail {
    pub fn summary(&mut self, shown: &Rc<ForgeItem>, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let scroll = self.scrolls.entry(self.view).or_default().0.clone();
        let mut rows = vec![self.meta(shown, window, cx)];
        rows.extend(self.description_section(shown, window, cx));
        if !shown.checks.is_empty() {
            let section = Section { id: "checks", title: tr("Checks", cx), open: false, end: None };
            rows.push(self.section(section, |detail, window, cx| detail.checks(shown, window, cx), window, cx));
        }
        rows.push(self.comments_section(shown, window, cx));
        ScrollArea::plain("summary-rows", ScrollbarAxis::Vertical).track_scroll(&scroll).flex_1().child(div().flex().flex_col().pb(px(48.)).children(rows)).into_any_element()
    }

    /// Reviewers and labels, each with its editor behind a button.
    fn meta(&mut self, shown: &Rc<ForgeItem>, _: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let look = look(cx).clone();
        let asked = Detail::names(&shown.item, "reviewRequests", "login").into_iter();
        let people: BTreeSet<String> = asked.chain(list(&shown.item, "reviews").iter().map(|review| text(&review["author"], "login").to_string())).filter(|login| !login.is_empty()).collect();
        let faces: Vec<_> = people.into_iter().map(|login| tip(face(&login, 18., cx).id(SharedString::from(login.clone())).role(Role::Image).aria_label(login.clone()), login.into())).collect();
        let labels: Vec<_> = list(&shown.item, "labels").iter().map(|label| chip(text(label, "name"), text(label, "color"), &look)).collect();
        let row = |glyph: &'static str, word: &'static str, end: Vec<AnyElement>, none: bool, editor: Option<AnyElement>, cx: &App| {
            let name = div().flex().flex_none().w(px(96.)).items_center().gap(px(6.)).child(icon(glyph, 14.)).child(tr(word, cx));
            let content = div()
                .id(word)
                .role(Role::Group)
                .aria_label(tr(word, cx))
                .flex()
                .flex_wrap()
                .min_w_0()
                .items_center()
                .gap(px(6.))
                .children(end)
                .when(none && editor.is_none(), |row| row.child(tr("None", cx)));
            xs(div()).flex().min_h(px(24.)).items_center().gap(px(8.)).text_color(look.text_muted).child(name).child(content.children(editor))
        };
        let any = |rows: usize| rows == 0;
        let reviewers = can(shown, "reviewers").then(|| self.editor("reviewers", "user-plus", "Edit reviewers", shown, cx));
        let tags = can(shown, "labels").then(|| self.editor("labels", "tag", "Edit labels", shown, cx));
        let (no_faces, no_labels) = (any(faces.len()), any(labels.len()));
        let people = row("users", "Reviewers", faces.into_iter().map(IntoElement::into_any_element).collect(), no_faces, reviewers, cx);
        let labels = row("tag", "Labels", labels.into_iter().map(IntoElement::into_any_element).collect(), no_labels, tags, cx);
        div().px(px(16.)).pt(px(8.)).pb(px(4.)).flex().flex_col().gap(px(4.)).child(people).child(labels).into_any_element()
    }

    /// The button that opens what changes the reviewers or the labels.
    fn editor(&self, id: &'static str, glyph: &'static str, name: &'static str, shown: &Rc<ForgeItem>, cx: &mut Context<Detail>) -> AnyElement {
        let (this, shown, name) = (cx.weak_entity(), shown.clone(), tr(name, cx));
        let content = move |window: &mut Window, cx: &mut App| {
            let rows = this.update(cx, |detail, cx| if id == "labels" { detail.labels(&shown, window, cx) } else { detail.reviewers(&shown, window, cx) });
            div().flex().flex_col().gap(px(8.)).children(rows.unwrap_or_default())
        };
        Popover::new(id)
            .trigger(move |trigger| {
                let button = Button::new("open").track_focus(&trigger.focus).expanded(trigger.open).variant(Variant::Ghost).size_of(Size::Sm).icon(glyph, 14.).name(name.clone()).tooltip(name);
                button.w(px(24.)).h(px(24.)).min_h(px(24.)).px(px(0.))
            })
            .content(move |_, window, cx| content(window, cx))
            .w(px(280.))
            .p(px(12.))
            .into_any_element()
    }

    fn reviewers(&self, shown: &ForgeItem, window: &mut Window, cx: &mut Context<Detail>) -> Vec<AnyElement> {
        let asked = Detail::names(&shown.item, "reviewRequests", "login");
        vec![
            self.removable("Reviewers", "none requested", asked, Some(|login| ForgeAction::RemoveReviewer { login }), window, cx),
            self.field("reviewer", tr("Reviewer", cx), "", "Add", |login| ForgeAction::AddReviewer { login }, window, cx),
        ]
    }

    /// A section with its heading, which stays at the top of the tab while its content scrolls under it.
    pub fn section(&mut self, section: Section, content: impl FnOnce(&mut Detail, &mut Window, &mut Context<Detail>) -> AnyElement, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let Section { id, title, open, end } = section;
        let open = self.sections.get(id).copied().unwrap_or(open);
        let own = |name: &'static str| part(&id.into(), name);
        let share = transition(own("share"), if open { 1. } else { 0. }, Transition::new(duration::LAYOUT).easing(motion::easing(motion::EASE_OUT)), window, cx);
        let placed: Placed = window.use_keyed_state(own("placed"), cx, |_, _| Placed::default()).read(cx).clone();
        let full: Rc<Cell<f32>> = window.use_keyed_state(own("height"), cx, |_, _| Rc::<Cell<f32>>::default()).read(cx).clone();
        let content = (share > 0.).then(|| {
            let (high, measured) = (full.get(), full.clone());
            let inside = div().px(px(16.)).pb(px(16.)).child(content(self, window, cx)).on_prepaint(move |bounds, _, _| measured.set(bounds.size.height.into()));
            div().overflow_hidden().when(share < 1., |around| around.h(px(high * share))).child(inside)
        });
        let scroll = self.scrolls.entry(self.view).or_default().0.clone();
        let (top, high) = placed.get();
        let stuck = (-f32::from(scroll.offset().y) - top).clamp(0., (high - HEADING).max(0.));
        let toggle = cx.listener(move |detail, _: &gpui_kit::ClickEvent, _, cx| {
            detail.sections.insert(id, !open);
            cx.notify();
        });
        let look = look(cx).clone();
        let over = look.foreground;
        let turn = motion::Turning::new(own("turn"), icon("chevron-right", 14.), if open { 0.25 } else { 0. });
        let (heading, _) = pressable(id, title.clone(), (radius::SM, 2.), false, toggle, window, cx);
        let heading = heading.aria_expanded(open).flex().items_center().gap(px(4.)).hover(move |heading| heading.text_color(over)).child(title).child(turn);
        let heading = sized(div(), 500, 12., 16.)
            .absolute()
            .top(px(stuck))
            .left_0()
            .right_0()
            .h(px(HEADING))
            .px(px(16.))
            .flex()
            .items_center()
            .justify_between()
            .bg(look.background)
            .text_color(look.text_muted)
            .child(heading)
            .children(end);
        div()
            .relative()
            .pt(px(HEADING))
            .children(content)
            .child(heading)
            .on_prepaint(move |bounds, _, _| placed.set((f32::from(bounds.origin.y - scroll.bounds().origin.y - scroll.offset().y), bounds.size.height.into())))
            .into_any_element()
    }

    fn description_section(&mut self, shown: &Rc<ForgeItem>, window: &mut Window, cx: &mut Context<Detail>) -> Option<AnyElement> {
        let source = text(&shown.item, "body").to_string();
        let edits = can(shown, "edit");
        if source.is_empty() && !edits {
            return None;
        }
        let edit = cx.listener(move |detail, _, window, cx| {
            detail.description = Some(Self::edit(8, source.clone(), window, cx));
            detail.sections.insert("description", true);
            cx.notify();
        });
        let end = (edits && self.description.is_none()).then(|| pencil("edit-description", tr("Edit description", cx)).on_click(edit).into_any_element());
        let section = Section { id: "description", title: tr("Description", cx), open: true, end };
        let content = |detail: &mut Detail, _: &mut Window, cx: &mut Context<Detail>| {
            let none = sm(div()).text_color(look(cx).text_muted).child(tr("No description.", cx));
            detail.description_text(shown, cx).unwrap_or_else(|| none.into_any_element())
        };
        Some(self.section(section, content, window, cx))
    }

    /// "9 of 10 passing" beside the tabs, which opens the checks.
    pub fn checks_line(&mut self, shown: &ForgeItem, window: &mut Window, cx: &mut Context<Detail>) -> Option<AnyElement> {
        if shown.checks.is_empty() {
            return None;
        }
        let outcomes: Vec<Outcome> = (0..shown.checks.len()).map(|at| outcome(shown, at)).collect();
        let look = look(cx).clone();
        let worst = [Outcome::Failed, Outcome::Running].into_iter().find(|worst| outcomes.contains(worst)).unwrap_or(Outcome::Passed);
        let open = cx.listener(|detail, _: &gpui_kit::ClickEvent, _, cx| {
            let open = detail.sections.get("checks").copied().unwrap_or_default();
            detail.sections.insert("checks", !open);
            cx.notify();
        });
        let over = look.foreground;
        let (button, focus) = pressable("checks-line", checks_summary(&shown.checks), (radius::SM, 2.), false, open, window, cx);
        let button = xs(button)
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(4.))
            .text_color(if worst == Outcome::Failed { look.danger } else { look.text_muted })
            .font_features(tabular())
            .hover(move |button| button.text_color(over))
            .child(outcome_icon(worst, 14., &look))
            .child(div().min_w_0().truncate().child(passing(&outcomes)));
        Some(Tooltip::text(checks_summary(&shown.checks)).focus(&focus).on(button).into_any_element())
    }

    fn ci(&mut self, name: String, action: ForgeCiAction, cx: &mut Context<Detail>) {
        let (scope, number) = (ForgeScope::Session(self.session.clone()), self.number);
        let asked = host::call(move |app| async move { forge::forge_ci(app.state(), scope, number, action).await }, cx);
        self.reading_log = Some(cx.spawn(async move |this, cx| {
            let said = asked.await.unwrap_or_else(|error| error);
            let _ = this.update(cx, |detail, cx| {
                (detail.log, detail.reading_log) = (Some((name, said)), None);
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The checks; one that ran on the host's CI shows its failed log and runs again from here.
    fn checks(&mut self, shown: &ForgeItem, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let look = look(cx).clone();
        let busy = self.reading_log.is_some();
        let over = mix(look.surface_muted, 0.6, look.background);
        let mut rows = Vec::new();
        for (at, check) in shown.checks.iter().enumerate() {
            let ended = outcome(shown, at);
            let name = if check.url.is_empty() {
                div().flex_1().min_w_0().truncate().child(check.name.clone()).into_any_element()
            } else {
                let (session, url) = (self.session.clone(), check.url.clone());
                let name = plain(("check", at), check.name.clone(), move |_, window, cx| data::open_link(&session, &url, window, cx), window, cx);
                name.flex_1().min_w_0().truncate().hover(|name| name.underline()).child(check.name.clone()).into_any_element()
            };
            let button = |id: &'static str, label: &'static str, action: ForgeCiAction, cx: &mut Context<Detail>| {
                let name = check.name.clone();
                let run = cx.listener(move |detail, _, _, cx| detail.ci(name.clone(), action.clone(), cx));
                Button::new((id, at)).variant(Variant::Ghost).size_of(Size::Sm).label(tr(label, cx)).disabled(busy).h(px(20.)).min_h(px(20.)).px(px(6.)).text_size(px(12.)).on_click(run)
            };
            rows.push(
                xs(div())
                    .id(("row", at))
                    .role(Role::ListItem)
                    .flex()
                    .min_h(px(36.))
                    .items_center()
                    .gap(px(8.))
                    .rounded(radius::MD)
                    .px(px(8.))
                    .hover(move |row| row.bg(over))
                    .child(outcome_icon(ended, 14., &look))
                    .child(name)
                    .when(check.actions && ended == Outcome::Failed, |row| {
                        row.child(button("logs", "Logs", ForgeCiAction::Logs { url: check.url.clone() }, cx)).child(button(
                            "rerun",
                            "Rerun failed",
                            ForgeCiAction::Rerun { url: check.url.clone(), failed_only: true },
                            cx,
                        ))
                    })
                    .child(div().flex_none().text_color(if ended == Outcome::Failed { look.danger } else { look.text_muted }).child(tr(ended.word(), cx))),
            );
        }
        let log = self.log.clone().map(|(name, text)| {
            ScrollArea::plain("log", ScrollbarAxis::Vertical)
                .name(format!("Log of {name}"))
                .focusable()
                .mt(px(8.))
                .max_h(px(320.))
                .w_full()
                .rounded(radius::MD)
                .bg(look.surface_muted)
                .child(xs(div()).p(px(8.)).font_family(mono_family(cx)).child(text))
        });
        div().mx(px(-8.)).child(div().id("checks").role(Role::List).aria_label(tr("Checks", cx)).flex().flex_col().children(rows)).children(log).into_any_element()
    }

    fn run_stack(&mut self, merge: bool, window: &mut Window, cx: &mut Context<Detail>) {
        let (session, number, this) = (self.session.clone(), self.number, cx.weak_entity());
        let (seen, refreshed) = (this.clone(), this);
        let call = move |token: Option<String>, cx: &mut App| {
            let (scope, seen) = (ForgeScope::Session(session.clone()), seen.clone());
            let action = if merge { ForgeStackAction::Merge } else { ForgeStackAction::Rebase };
            let asked = host::call(move |app| async move { forge::forge_stack(app.state(), scope, number, action, token).await }, cx);
            cx.spawn(async move |cx| {
                let answer = asked.await?;
                let outcome = ForgeOutcome { done: answer.done, confirm: answer.confirm.clone(), message: answer.message.clone(), ..ForgeOutcome::default() };
                if answer.confirm.is_none() {
                    let _ = seen.update(cx, |detail, cx| {
                        detail.stack_outcome = Some(answer);
                        cx.notify();
                    });
                }
                Ok(outcome)
            })
        };
        let after = move |_: &ForgeOutcome, _: &mut Window, cx: &mut App| {
            let _ = refreshed.update(cx, |detail, cx| detail.refresh(cx));
        };
        self.stack.update(cx, |state, cx| state.run(call, after, window, cx));
    }

    /// The layer's place in its stack, the way to the other layers, and Merge stack and Rebase stack.
    pub fn stack_menu(&self, cx: &mut Context<Detail>) -> Option<AnyElement> {
        let stack = self.rows.as_ref()?.iter().find(|row| row.number == self.number).map(|row| row.stack.clone()).filter(|stack| stack.len() > 1)?;
        let (number, this, state) = (self.number, cx.weak_entity(), self.stack.clone());
        let place = format!("{}/{}", stack.iter().position(|layer| *layer == number).map_or(0, |at| at + 1), stack.len());
        let layers: Vec<(u64, SharedString, String)> = stack
            .iter()
            .map(|layer| {
                let row = self.rows.as_ref().and_then(|rows| rows.iter().find(|row| row.number == *layer));
                let (title, base) = row.map(|row| (row.title.as_str(), row.base.as_str())).unwrap_or_default();
                let result = self.stack_outcome.as_ref().and_then(|outcome| outcome.layers.iter().find(|each| each.number == *layer)).filter(|result| result.result != "waiting");
                let result = result.map(|result| if result.detail.is_empty() { result.result.clone() } else { format!("{}: {}", result.result, result.detail) });
                (*layer, format!("#{layer} {title} onto {base}").into(), result.unwrap_or_default())
            })
            .collect();
        let content = move |window: &mut Window, cx: &mut App| {
            let secondary = look(cx).text_secondary;
            let rows: Vec<AnyElement> = layers
                .into_iter()
                .map(|(layer, name, result)| {
                    let this = this.clone();
                    let open = move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                        let _ = this.update(cx, |detail, cx| detail.ask_page(move |page, window, cx| page.open(layer, window, cx), window, cx));
                    };
                    let row = plain(("layer", layer), name.clone(), open, window, cx).child(name);
                    div()
                        .id(("stack", layer))
                        .role(Role::ListItem)
                        .aria_selected(layer == number)
                        .flex()
                        .flex_wrap()
                        .items_baseline()
                        .child(row)
                        .when(!result.is_empty(), |line| line.child(xs(div()).ml(px(8.)).text_color(secondary).child(result)))
                        .into_any_element()
                })
                .collect();
            let busy = state.read(cx).busy;
            let button = |id: &'static str, label: &'static str, merge: bool| {
                let this = this.clone();
                Button::new(id).variant(Variant::Secondary).label(label).disabled(busy).on_click(move |_, window, cx| {
                    let _ = this.update(cx, |detail, cx| detail.run_stack(merge, window, cx));
                })
            };
            let buttons = div().flex().gap(px(8.)).child(button("merge-stack", "Merge stack", true)).child(button("rebase-stack", "Rebase stack", false));
            sm(div())
                .w(px(360.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(div().id("layers").role(Role::List).aria_label("Stack").flex().flex_col().gap(px(4.)).children(rows))
                .child(buttons)
                .children(confirm_bar("stack-state", &state, cx))
        };
        let trigger = move |trigger: Trigger| {
            Button::new("open").track_focus(&trigger.focus).variant(Variant::Ghost).size_of(Size::Sm).icon("layers", 14.).label(place).h(px(24.)).min_h(px(24.)).px(px(6.)).text_size(px(12.))
        };
        Some(Popover::new("stack-popover").trigger(trigger).content(move |_, window, cx| content(window, cx)).into_any_element())
    }
}

/// A label in its own color, which the host keeps as six hex digits.
fn chip(name: &str, color: &str, look: &Look) -> Div {
    let own = parse(&format!("#{}", color.trim_start_matches('#')), &|_| None).map(hsla).unwrap_or(look.text_secondary);
    let ink = mix(own, 0.75, look.foreground);
    sized(div(), 400, 12., 16.).flex_none().rounded(radius::SM).px(px(5.)).py(px(1.)).bg(fade(own, 0.16)).text_color(ink).child(name.to_string())
}
