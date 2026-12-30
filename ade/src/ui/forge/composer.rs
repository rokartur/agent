//! The bubble over the corner of a pull request: a comment of its own, or the review with its verdict and the line
//! comments drafted on the diff. Ported from T3 Code (PullRequestComposer.tsx and PullRequestReviewForm.tsx at
//! 60c5cdd4). Copyright (c) 2026 T3 Tools Inc. MIT license in web/public/licenses/t3-code-MIT.txt.

use std::rc::Rc;

use ade_host::forge::{ForgeAction, ForgeItem, ForgeOutcome};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Window, div, px};

use super::detail::{Detail, can};
use super::drafts::ReviewDraft;
use super::model::line_comments;
use super::parts::xs;
use crate::i18n::tr;
use crate::look::{glass, look, radius, text as sized};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::popover::{Align, Popover, Side};
use crate::ui::kit::segmented_control::SegmentedControl;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::textarea::Textarea;

const VERDICTS: [(&str, &str); 3] = [("comment", "Comment"), ("approve", "Approve"), ("request-changes", "Request changes")];

impl Detail {
    /// The bubble, with how many line comments wait for the review.
    pub fn composer(&self, shown: &Rc<ForgeItem>, cx: &mut Context<Detail>) -> AnyElement {
        let waits = line_comments(&self.place(cx).draft(cx).comments).len();
        let (this, shown, name) = (cx.weak_entity(), shown.clone(), tr("Comment or review", cx));
        let changed = cx.weak_entity();
        let look = look(cx).clone();
        let content = move |window: &mut Window, cx: &mut App| {
            let made = this.update(cx, |detail, cx| if can(&shown, "comment") { detail.review_form(waits, window, cx) } else { detail.on_the_host(&shown, cx) });
            div().children(made.ok())
        };
        let count = (waits > 0).then(|| {
            sized(div(), 600, 10., 16.)
                .absolute()
                .top(px(-4.))
                .right(px(-4.))
                .flex()
                .h(px(16.))
                .min_w(px(16.))
                .justify_center()
                .rounded_full()
                .px(px(4.))
                .bg(look.accent)
                .text_color(look.accent_foreground)
                .child(waits.to_string())
        });
        let trigger = move |trigger: crate::ui::kit::popover::Trigger| {
            let button = Button::new("open").track_focus(&trigger.focus).expanded(trigger.open).variant(Variant::Ghost).size_of(Size::Sm).icon("message-circle", 16.).name(name.clone()).tooltip(name);
            div().relative().child(button.w(px(32.)).h(px(32.)).px(px(0.))).children(count)
        };
        let bubble = Popover::new("composer")
            .side(Side::Top)
            .align(Align::End)
            .offset(8.)
            .open(self.composing)
            .on_change(move |open, _, cx| {
                let _ = changed.update(cx, |detail, cx| {
                    detail.composing = open;
                    cx.notify();
                });
            })
            .trigger(trigger)
            .content(move |_, window, cx| content(window, cx))
            .w(px(360.))
            .p(px(12.));
        div().absolute().right(px(12.)).bottom(px(12.)).child(glass(div(), cx).rounded(radius::LG).border_1().border_color(look.border_subtle).child(bubble)).into_any_element()
    }

    /// With line comments drafted it is a review until the plain comment is chosen.
    fn reviews(&self, waits: usize) -> bool {
        self.reviewing.unwrap_or(waits > 0)
    }

    fn review_form(&self, waits: usize, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let (reviews, busy) = (self.reviews(waits), self.busy(cx));
        let empty = self.review.read(cx).value().trim().is_empty();
        let this = cx.weak_entity();
        let words = if waits > 0 { format!("{} ({waits})", tr("Review", cx)).into() } else { tr("Review", cx) };
        let kinds = SegmentedControl::new("kinds", tr("What to send", cx), [tr("Comment", cx), words], usize::from(reviews)).on_choose(move |at, _, cx| {
            let _ = this.update(cx, |detail, cx| {
                detail.reviewing = Some(at == 1);
                cx.notify();
            });
        });
        let end = if reviews {
            let this = cx.weak_entity();
            let verdict = Select::new("verdict", tr("Verdict", cx), self.verdict).options(VERDICTS.map(|(verdict, label)| Choice::new(verdict, tr(label, cx)))).on_change(move |picked, _, cx| {
                let Some((verdict, _)) = VERDICTS.into_iter().find(|(verdict, _)| **picked == **verdict) else { return };
                let _ = this.update(cx, |detail, cx| {
                    detail.verdict = verdict;
                    cx.notify();
                });
            });
            // The host takes an approval without a word, but not an empty comment.
            let off = busy || self.verdict == "comment" && empty && waits == 0;
            let submit = Button::new("submit").label(tr("Submit review", cx)).disabled(off).on_click(cx.listener(|detail, _, window, cx| detail.send_review(true, window, cx)));
            div().flex().items_center().justify_between().gap(px(8.)).child(verdict).child(submit)
        } else {
            let send = Button::new("send-comment").label(tr("Comment", cx)).disabled(busy || empty).on_click(cx.listener(|detail, _, window, cx| detail.send_review(false, window, cx)));
            div().flex().justify_end().child(send)
        };
        let line = (reviews && waits > 0).then(|| {
            let discard = cx.listener(|detail, _, _, cx| detail.place(cx).change(cx, |draft| draft.comments.clear()));
            xs(div())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .text_color(look(cx).text_secondary)
                .child(format!("{waits} draft line comment{} will be sent with the review.", if waits == 1 { "" } else { "s" }))
                .child(Button::new("discard").variant(Variant::Ghost).size_of(Size::Sm).label(tr("Discard", cx)).disabled(busy).on_click(discard))
        });
        let label = tr(if reviews { "Review comment" } else { "Comment" }, cx);
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().flex().child(kinds))
            .child(Textarea::new(&self.review, label))
            .children(crate::ui::diff::voice::comment(&self.review, window, cx))
            .children(line)
            .child(end)
            .into_any_element()
    }

    /// Sends the review, or its text alone as a comment; what the host took leaves the draft.
    fn send_review(&mut self, reviews: bool, window: &mut Window, cx: &mut Context<Detail>) {
        let Some(shown) = self.shown.clone() else { return };
        let place = self.place(cx);
        let draft = place.draft(cx);
        let (action, sent) = if reviews {
            // Always of the commits that are shown: a push since then is refused, not approved unseen.
            (ForgeAction::Review { verdict: self.verdict.into(), body: draft.text.clone(), comments: line_comments(&draft.comments), head: shown.head.clone() }, draft)
        } else {
            (ForgeAction::Comment { body: draft.text.clone() }, ReviewDraft { comments: Vec::new(), text: draft.text })
        };
        let this = cx.weak_entity();
        let then = move |outcome: &ForgeOutcome, _: &mut Window, cx: &mut App| {
            place.sent(&sent, (!outcome.done).then_some(outcome.posted as usize), cx);
            if outcome.done {
                let _ = this.update(cx, |detail, cx| {
                    (detail.composing, detail.reviewing, detail.verdict) = (false, None, "comment");
                    cx.notify();
                });
            }
        };
        self.act_then(action, Box::new(then), window, cx);
    }
}
