//! The Summary tab: the merge menu, the checks with their logs, the stack, what changed, reviewers and labels.

use ade_host::forge::{self, ForgeAction, ForgeCiAction, ForgeItem, ForgeOutcome, ForgeScope, ForgeStackAction};
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Role, SharedString, Window, div, px};

use super::data::{self, text};
use super::detail::{Detail, can, column, is_closed};
use super::model::checks_summary;
use super::parts::{boxed, confirm_bar, plain, sm, xs};
use crate::host;
use crate::i18n::tr;
use crate::look::{look, mono_family};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dropdown_menu::{self, dropdown_menu};
use crate::ui::kit::menu::Item;
use crate::ui::kit::popover::Popover;
use crate::ui::kit::scroll_area::ScrollArea;

const METHODS: [(&str, &str, &str); 3] = [("squash", "Squash and merge", "squash"), ("merge", "Create a merge commit", "merge_commit"), ("rebase", "Rebase and merge", "rebase")];

impl Detail {
    pub fn summary(&self, shown: &ForgeItem, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let item = &shown.item;
        let look = look(cx).tokens.clone();
        let mergeable = shown.blocked.is_none() && !is_closed(shown);
        let author = data::text(&item["author"], "login");
        let mut rows = vec![xs(div()).text_color(look.text_secondary).child(format!("{author} wants to merge {} into {}", text(item, "headRefName"), text(item, "baseRefName"))).into_any_element()];
        if can(shown, "edit") {
            rows.push(self.field("title", tr("Title", cx), text(item, "title"), "Rename", |title| ForgeAction::Rename { title }, window, cx));
        }
        if can(shown, "base") {
            rows.push(self.field("base", tr("Base branch", cx), text(item, "baseRefName"), "Change base", |base| ForgeAction::SetBase { base }, window, cx));
        }
        let stack = self.rows.as_ref().and_then(|rows| rows.iter().find(|row| row.number == self.number)).map(|row| row.stack.clone()).filter(|stack| stack.len() > 1);
        let menus =
            div().flex().flex_wrap().items_center().gap(px(8.)).children(stack.map(|stack| self.stack_menu(stack, cx))).child(self.checks(shown, cx)).children(self.merge_menu(shown, mergeable, cx));
        rows.push(menus.into_any_element());
        let standing: SharedString = match shown.state.as_str() {
            "MERGED" => "Merged.".into(),
            "CLOSED" if shown.provider == "bitbucket" => "Closed without merging. Bitbucket does not reopen a declined pull request: open a new one from the same branch.".into(),
            "CLOSED" => "Closed without merging.".into(),
            _ => shown.blocked.clone().unwrap_or_else(|| "Ready to merge.".into()).into(),
        };
        rows.push(sm(div()).id("standing").role(Role::Status).aria_label(standing.clone()).text_color(if mergeable { look.success } else { look.warning }).child(standing).into_any_element());
        let parts = shown.breakdown.iter().map(|part| {
            let files = format!("{}, {} file{}", part.kind, part.files, if part.files == 1 { "" } else { "s" });
            boxed(cx)
                .min_w(px(96.))
                .child(xs(div()).text_color(look.text_secondary).child(files))
                .child(sm(div()).flex().gap(px(8.)).child(div().text_color(look.success).child(format!("+{}", part.added))).child(div().text_color(look.danger).child(format!("-{}", part.removed))))
        });
        let parts: Vec<_> = parts.collect();
        rows.push(div().id("changes").role(Role::List).aria_label(tr("Changes", cx)).flex().flex_wrap().gap(px(8.)).children(parts).into_any_element());
        let reviews = can(shown, "reviewers");
        rows.push(self.removable("Reviewers", "none requested", Detail::names(item, "reviewRequests", "login"), reviews.then_some(|login| ForgeAction::RemoveReviewer { login }), window, cx));
        if reviews {
            rows.push(self.field("reviewer", tr("Reviewer", cx), "", "Add", |login| ForgeAction::AddReviewer { login }, window, cx));
        }
        rows.extend(self.labels(shown, window, cx));
        rows.extend(self.description(shown, cx));
        column("summary-rows", rows)
    }

    /// The method last used here, or the one the settings name, leads the menu.
    fn merge_menu(&self, shown: &ForgeItem, mergeable: bool, cx: &mut Context<Detail>) -> Option<AnyElement> {
        let mut methods: Vec<_> = METHODS.into_iter().filter(|(.., needs)| can(shown, needs)).collect();
        methods.sort_by_key(|(method, ..)| *method != shown.method);
        let first = methods.first()?.0;
        let (busy, closed, this) = (self.busy(cx), is_closed(shown), cx.weak_entity());
        let merge = |method: &str, auto| ForgeAction::Merge { method: method.into(), auto, head: shown.head.clone() };
        let mut offers: Vec<(&str, bool, ForgeAction)> = methods.iter().map(|(method, label, _)| (*label, busy || !mergeable, merge(method, false))).collect();
        let apart = offers.len();
        if can(shown, "update_branch") {
            offers.push(("Update branch", busy || closed, ForgeAction::UpdateBranch));
        }
        let splits = offers.len() > apart;
        if can(shown, "auto_merge") {
            offers.push(("Merge when ready (auto-merge)", busy || mergeable || closed || shown.auto_merge, merge(first, true)));
        }
        let menu = dropdown_menu("merge").trigger(|trigger| dropdown_menu::Button::new("open", "Merge", trigger)).content(move |mut items, _, _| {
            for (at, (label, disabled, action)) in offers.iter().enumerate() {
                if splits && at == apart {
                    items = items.separator();
                }
                let (this, action) = (this.clone(), action.clone());
                items = items.item(Item::new(*label).disabled(*disabled).on_select(move |window, cx| {
                    let _ = this.update(cx, |detail, cx| detail.act(action.clone(), window, cx));
                }));
            }
            items
        });
        Some(menu.into_any_element())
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

    /// The checks; one that ran on GitHub Actions shows its failed log and runs again from here.
    fn checks(&self, shown: &ForgeItem, cx: &mut Context<Detail>) -> AnyElement {
        let summary = checks_summary(&shown.checks);
        let (checks, log, busy, session, this) = (shown.checks.clone(), self.log.clone(), self.reading_log.is_some(), self.session.clone(), cx.weak_entity());
        let content = move |window: &mut Window, cx: &mut App| {
            let look = look(cx).tokens.clone();
            let rows: Vec<AnyElement> = checks
                .into_iter()
                .enumerate()
                .map(|(at, check)| {
                    let color = match check.outcome.as_str() {
                        "failed" => look.danger,
                        "passed" => look.success,
                        _ => look.warning,
                    };
                    let name = if check.url.is_empty() {
                        div().flex_1().min_w_0().truncate().child(check.name.clone()).into_any_element()
                    } else {
                        let (session, url) = (session.clone(), check.url.clone());
                        plain(("check", at), check.name.clone(), move |_, window, cx| data::open_link(&session, &url, window, cx), window, cx)
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(check.name.clone())
                            .into_any_element()
                    };
                    let button = |id: &'static str, label: &'static str, action: ForgeCiAction| {
                        let (this, name) = (this.clone(), check.name.clone());
                        Button::new((id, at)).variant(Variant::Ghost).size_of(Size::Sm).label(label).disabled(busy).on_click(move |_, _, cx| {
                            let _ = this.update(cx, |detail, cx| detail.ci(name.clone(), action.clone(), cx));
                        })
                    };
                    div()
                        .id(("row", at))
                        .role(Role::ListItem)
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().w(px(56.)).flex_none().text_color(color).child(check.outcome.clone()))
                        .child(name)
                        .when(check.actions && check.outcome == "failed", |row| {
                            row.child(button("logs", "Logs", ForgeCiAction::Logs { url: check.url.clone() })).child(button(
                                "rerun",
                                "Rerun failed",
                                ForgeCiAction::Rerun { url: check.url.clone(), failed_only: true },
                            ))
                        })
                        .into_any_element()
                })
                .collect();
            let log = log.map(|(name, text)| {
                ScrollArea::plain("log", ScrollbarAxis::Vertical)
                    .name(format!("Log of {name}"))
                    .focusable()
                    .mt(px(8.))
                    .max_h(px(320.))
                    .w(px(360.))
                    .child(xs(div()).font_family(mono_family(cx)).child(text))
            });
            div().child(sm(div()).id("checks").role(Role::List).aria_label("Checks").w(px(360.)).flex().flex_col().gap(px(4.)).children(rows)).children(log)
        };
        Popover::new("checks-popover")
            .trigger(move |trigger| Button::new("open").track_focus(&trigger.focus).variant(Variant::Secondary).label(summary))
            .content(move |_, window, cx| content(window, cx))
            .into_any_element()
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
    fn stack_menu(&self, stack: Vec<u64>, cx: &mut Context<Detail>) -> AnyElement {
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
        Popover::new("stack-popover")
            .trigger(move |trigger| Button::new("open").track_focus(&trigger.focus).variant(Variant::Secondary).label(place))
            .content(move |_, window, cx| content(window, cx))
            .into_any_element()
    }
}
