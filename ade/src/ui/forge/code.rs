//! The Code tab, the diff with line comments drafted on it, files marked viewed and the guide's stops one at a time;
//! and the Guide tab, which lists the stops.

use std::rc::Rc;

use ade_core::forge::Stop;
use ade_host::forge::{self, ForgeAction, ForgeItem};
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, FontWeight, Role, SharedString, Window, div, px};

use super::data::{list, text};
use super::detail::{Detail, View, can, is_closed};
use super::parts::{alert, plain, sm, xs};
use crate::host;
use crate::i18n::tr;
use crate::look::look;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::diff_review::{Author, DiffComment, DiffReview, Event, Lines, Options, Side, Slots, Target, parse_patch};
use crate::ui::kit::native_check::NativeCheck;
use crate::ui::kit::scroll_area::ScrollArea;

const GUIDE: &str = "guide-";

/// The stop's note as a comment on its line, which nobody edits or sends.
fn guide_comment(at: usize, stop: &Stop) -> DiffComment {
    DiffComment {
        id: format!("{GUIDE}{at}"),
        target: Target { path: stop.path.clone(), side: Side::New, start_side: Side::New, lines: Lines { start: stop.line, end: stop.line }, excerpt: String::new() },
        text: stop.note.clone(),
        created_at: 0,
        author: Author { name: "Guide".into(), image: None },
        read_only: true,
    }
}

/// A note that starts with "Look closely:" and what follows it.
fn look_closely(note: &str) -> Option<&str> {
    let lead = "look closely:";
    let (start, rest) = note.split_at_checked(lead.len())?;
    start.eq_ignore_ascii_case(lead).then(|| rest.trim())
}

impl Detail {
    /// The stops of the commit that shows.
    pub fn stops(&self, shown: &ForgeItem) -> &[Stop] {
        self.tour.as_ref().filter(|(head, _)| *head == shown.head).map_or(&[], |(_, stops)| stops)
    }

    fn write_guide(&mut self, cx: &mut Context<Detail>) {
        let Some(head) = self.shown.as_ref().map(|shown| shown.head.clone()) else { return };
        let (session, number, of) = (self.session.clone(), self.number, head.clone());
        let written = host::call(move |app| async move { forge::forge_guide(app.state(), session, number, Some(of)).await }, cx);
        self.writing = Some(cx.spawn(async move |this, cx| {
            let written = written.await;
            let _ = this.update(cx, |detail, cx| {
                detail.writing = None;
                match written {
                    Ok(stops) => {
                        (detail.tour, detail.stop, detail.guide_error) = (Some((head, stops)), 0, SharedString::default());
                        detail.follow_code(cx);
                    }
                    Err(error) => detail.guide_error = error.into(),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn step(&mut self, to: usize, cx: &mut Context<Detail>) {
        self.stop = to;
        self.follow_code(cx);
        cx.notify();
    }

    /// The diff, made the first time the tab shows.
    fn diff(&mut self, cx: &mut Context<Detail>) -> gpui_kit::Entity<DiffReview> {
        if let Some((diff, _)) = &self.diff {
            return diff.clone();
        }
        let diff = cx.new(|cx| DiffReview::new(Options { read_only: true, ..Options::default() }, cx));
        let slots = Slots { microphone: Some(Rc::new(crate::ui::diff::voice::comment)), ..Slots::default() };
        diff.update(cx, |diff, cx| diff.set_slots(slots, cx));
        let heard = cx.subscribe(&diff, |detail, _, event: &Event, cx| {
            if let Event::Comments(comments) = event {
                let kept = comments.iter().filter(|comment| !comment.id.starts_with(GUIDE)).cloned().collect();
                detail.place(cx).change(cx, |draft| draft.comments = kept);
            }
        });
        // The head folds and unfolds by how far the diff is scrolled.
        let scrolled = cx.observe(&diff, |_, _, cx| cx.notify());
        self.diff = Some((diff.clone(), [heard, scrolled]));
        self.follow_code(cx);
        diff
    }

    /// Gives the diff the patch, the drafted comments and the guide's stop as they are now.
    pub fn follow_code(&mut self, cx: &mut Context<Detail>) {
        let (Some(shown), Some(diff)) = (self.shown.clone(), self.diff.as_ref().map(|(diff, _)| diff.clone())) else { return };
        let mut comments = self.place(cx).draft(cx).comments;
        let stop = self.stops(&shown).get(self.stop).map(|stop| (guide_comment(self.stop, stop), SharedString::from(stop.path.clone())));
        comments.extend(stop.iter().map(|(comment, _)| comment.clone()));
        let fresh = !self.patch.as_ref().is_some_and(|patch| Rc::ptr_eq(patch, &shown));
        let goes = stop.as_ref().map(|(comment, _)| comment.id.clone()) != self.at_stop;
        self.at_stop = stop.as_ref().map(|(comment, _)| comment.id.clone());
        self.patch = Some(shown.clone());
        diff.update(cx, |diff, cx| {
            diff.set_options(|options| options.comments = can(&shown, "line_comments") && !is_closed(&shown), cx);
            if fresh {
                diff.set_files(parse_patch(&shown.patch), cx);
            }
            diff.set_comments(comments, cx);
            if let Some((_, path)) = stop.filter(|_| goes)
                && let Some(id) = diff.files().iter().find(|file| file.path == path).map(|file| file.id.clone())
            {
                diff.select_file(&id, cx);
            }
        });
    }

    pub fn code(&mut self, shown: &ForgeItem, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let diff = self.diff(cx);
        let danger = look(cx).danger;
        let (stops, at) = (self.stops(shown), self.stop);
        let top = if let Some(stop) = stops.get(at) {
            let line = SharedString::from(format!("Stop {}/{}: {}:{}", at + 1, stops.len(), stop.path, stop.line));
            let last = at + 1 == stops.len();
            sm(div())
                .flex()
                .items_center()
                .gap(px(8.))
                .child(Button::new("previous").variant(Variant::Ghost).label(tr("Previous", cx)).disabled(at == 0).on_click(cx.listener(move |detail, _, _, cx| detail.step(at - 1, cx))))
                .child(div().id("stop").role(Role::Status).aria_label(line.clone()).flex_1().min_w_0().truncate().child(line))
                .child(Button::new("next").variant(Variant::Ghost).label(tr("Next", cx)).disabled(last).on_click(cx.listener(move |detail, _, _, cx| detail.step(at + 1, cx))))
        } else {
            let word = if self.writing.is_some() { "Writing the guide..." } else { "Guide me through it" };
            let start = Button::new("guide").variant(Variant::Secondary).label(tr(word, cx)).disabled(self.writing.is_some()).on_click(cx.listener(|detail, _, _, cx| detail.write_guide(cx)));
            div().flex().items_center().gap(px(8.)).child(start).when(!self.guide_error.is_empty(), |row| row.child(sm(div()).text_color(danger).child(self.guide_error.clone())))
        };
        let broken = text(&shown.item, "patchError").to_string();
        div()
            .flex()
            .min_h_0()
            .flex_1()
            .flex_col()
            .gap(px(8.))
            .child(top)
            .children(self.files_viewed(shown, window, cx))
            .when(!broken.is_empty(), |code| code.child(alert("patch-error", broken, cx)))
            .child(div().flex().flex_col().flex_1().min_h_0().child(diff))
            .into_any_element()
    }

    fn files_viewed(&self, shown: &ForgeItem, window: &mut Window, cx: &mut Context<Detail>) -> Option<AnyElement> {
        let paths = Detail::names(&shown.item, "files", "path");
        if !can(shown, "viewed") || paths.is_empty() {
            return None;
        }
        let secondary = look(cx).text_secondary;
        let line = SharedString::from(format!("Viewed {}/{} files", shown.viewed.len(), paths.len()));
        let open = self.viewed_open;
        let toggle = cx.listener(|detail, _: &gpui_kit::ClickEvent, _, cx| {
            detail.viewed_open = !detail.viewed_open;
            cx.notify();
        });
        let summary = xs(plain("viewed", line.clone(), toggle, window, cx))
            .aria_expanded(open)
            .flex()
            .items_center()
            .gap(px(4.))
            .text_color(secondary)
            .child(icon(if open { "chevron-down" } else { "chevron-right" }, 12.))
            .child(line);
        let changed = list(&shown.item, "changedSinceViewed");
        let rows: Vec<AnyElement> = if open {
            let row = |path: &String| {
                let (this, of) = (cx.weak_entity(), path.clone());
                let mark = move |viewed: bool, window: &mut Window, cx: &mut App| {
                    let action = ForgeAction::Viewed { path: of.clone(), viewed };
                    let _ = this.update(cx, |detail, cx| detail.act(action, window, cx));
                };
                let label = div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(8.))
                    .child(div().min_w_0().truncate().child(path.clone()))
                    .when(changed.iter().any(|each| each == path), |label| label.child(xs(div()).text_color(secondary).child("Changed")));
                (path.clone(), shown.viewed.contains(path), label, mark)
            };
            let rows: Vec<_> = paths.iter().map(row).collect();
            rows.into_iter().map(|(path, viewed, label, mark)| NativeCheck::new(SharedString::from(path.clone()), path, viewed, mark).label(label).into_any_element()).collect()
        } else {
            Vec::new()
        };
        let files = open.then(|| ScrollArea::plain("files-viewed", ScrollbarAxis::Vertical).name(tr("Files viewed", cx)).max_h(px(160.)).child(sm(div()).flex().flex_col().children(rows)));
        Some(div().flex().flex_none().flex_col().child(div().flex().child(summary)).children(files).into_any_element())
    }

    /// The tour's stops as a list; a stop opens on its line in the Code tab.
    pub fn guide(&self, shown: &ForgeItem, pending: bool, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let look = look(cx).tokens.clone();
        let stops: Vec<Stop> = self.tour.iter().flat_map(|(_, stops)| stops.iter().cloned()).collect();
        let stale = pending || self.tour.as_ref().is_none_or(|(head, _)| *head != shown.head);
        let word = match (&self.writing, stops.is_empty()) {
            (Some(_), _) => "Writing the guide...",
            (None, false) => "Rewrite guide",
            (None, true) => "Write guide",
        };
        let write = Button::new("write").variant(Variant::Secondary).label(tr(word, cx)).disabled(self.writing.is_some() || pending).on_click(cx.listener(|detail, _, _, cx| detail.write_guide(cx)));
        let top = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(write)
            .when(stale && !stops.is_empty(), |row| row.child(xs(div()).text_color(look.warning).child(tr("New commits were pushed since this guide was written.", cx))))
            .when(!self.guide_error.is_empty(), |row| row.child(sm(div()).text_color(look.danger).child(self.guide_error.clone())));
        let mut rows = Vec::new();
        for (at, stop) in stops.iter().enumerate() {
            let place = format!("{}:{}", stop.path, stop.line);
            let name = format!("{place} {}", stop.note);
            let note = match look_closely(&stop.note) {
                Some(rest) => div().flex().flex_wrap().gap(px(4.)).child(div().font_weight(FontWeight::BOLD).text_color(look.warning).child("Look closely")).child(rest.to_string()),
                None => div().child(stop.note.clone()),
            };
            let words = |row: gpui_kit::Stateful<gpui_kit::Div>| row.flex().flex_col().child(xs(div()).text_color(look.text_secondary).child(place.clone())).child(note);
            rows.push(if stale {
                words(div().id(("stop", at)).role(Role::Button).aria_label(name).aria_disabled(true))
            } else {
                let go = cx.listener(move |detail, _: &gpui_kit::ClickEvent, _, cx| {
                    detail.view = View::Code;
                    detail.step(at, cx);
                });
                words(plain(("stop", at), name, go, window, cx))
            });
        }
        let list = sm(div()).id("stops").role(Role::List).aria_label(tr("Guide", cx)).flex().flex_col().items_start().gap(px(4.)).children(rows);
        ScrollArea::plain("guide", ScrollbarAxis::Vertical).flex_1().child(div().flex().flex_col().gap(px(8.)).child(top).child(list)).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_to_look_closely_at_loses_its_lead() {
        assert_eq!(look_closely("Look closely: the lock is taken twice"), Some("the lock is taken twice"));
        assert_eq!(look_closely("look CLOSELY:x"), Some("x"));
        assert_eq!(look_closely("Looks fine"), None);
        assert_eq!(look_closely("zażółć gęślą jaźń"), None);
    }
}
