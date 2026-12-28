//! Where each item of a thread's row stands, in Settings, Appearance (`sidebar-layout-editor.tsx`).

use ade_host::sidebar::views::ViewsState;
use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Context, Div, PathBuilder, Pixels, Render, Role, SharedString, Subscription, Window, base, canvas, div, point, px};

use super::layout::{self, LINES, Layout, item, known};
use super::prefs::{Prefs, key, set_all};
use crate::i18n::tr;
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::checkbox::Checkbox;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::{focus_ring, focus_visible};

const LABELS: [&str; 4] = ["Top", "Middle", "Bottom", "Hidden"];

fn name(id: &str) -> &'static str {
    match id {
        "title" => "Title",
        "projectIcon" => "Project icon",
        "projectName" => "Project name",
        "agents" => "Provider",
        "environment" => "Environment",
        "branch" => "Branch",
        "time" => "Time",
        "pullRequest" => "Pull request",
        "issues" => "Issues",
        "terminals" => "Terminals",
        "subagents" => "Subagents",
        _ => "Spacer",
    }
}

/// The ways an item can be written, the default one first.
fn forms(id: &str) -> &'static [(&'static str, &'static str)] {
    match id {
        "title" => &[("truncate", "Truncate"), ("wrap", "Wrap")],
        "branch" | "environment" => &[("wide", "Wide"), ("compact", "Compact")],
        _ => &[],
    }
}

/// The triangle a page's `<summary>` has before its words, in the first line of 24 px.
fn marker(open: bool, cx: &App) -> impl IntoElement + use<> {
    let color = look(cx).foreground;
    let corners = if open { [(0., 8.), (10.5, 8.), (5.25, 17.25)] } else { [(0., 7.25), (9.25, 12.5), (0., 17.75)] };
    let draw = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let [first, second, third] = corners.map(|(x, y)| bounds.origin + point(px(x), px(y)));
        let mut path = PathBuilder::fill();
        path.move_to(first);
        path.line_to(second);
        path.line_to(third);
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    canvas(|_, _, _| (), draw).flex_none().w(px(14.)).h(px(24.))
}

pub struct LayoutEditor {
    open: bool,
    busy: bool,
    error: Option<SharedString>,
    views: Held<ViewsState>,
    _watch: Subscription,
}

impl LayoutEditor {
    pub fn new(cx: &mut Context<Self>) -> LayoutEditor {
        let views = data::views(cx);
        let watch = query::watch(&views, cx);
        LayoutEditor { open: false, busy: false, error: None, views, _watch: watch }
    }

    fn save(&mut self, layout: serde_json::Value, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        (self.busy, self.error) = (true, None);
        cx.notify();
        let saved = set_all([(key::ROW_LAYOUT, layout)], cx);
        cx.spawn(async move |editor, cx| {
            let saved = saved.await;
            let _ = editor.update(cx, |editor, cx| {
                (editor.busy, editor.error) = (false, saved.err().map(Into::into));
                cx.notify();
            });
        })
        .detach();
    }

    /// A button that stores the layout `change` makes; it is off where that is none.
    fn button(&self, id: impl Into<gpui_kit::ElementId>, next: Option<Layout>, cx: &Context<Self>) -> Button {
        Button::new(id).size_of(Size::Sm).variant(Variant::Secondary).disabled(self.busy || next.is_none()).on_click(cx.listener(move |editor, _, _, cx| {
            if let Some(next) = &next {
                editor.save(next.stored(), cx);
            }
        }))
    }

    fn select(&self, id: String, name: SharedString, value: &str, options: Vec<Choice>, make: impl Fn(&str) -> Layout + 'static, cx: &Context<Self>) -> Select {
        let editor = cx.weak_entity();
        Select::new(SharedString::from(id), name, value.to_string()).options(options).disabled(self.busy).native().on_change(move |value, _, cx| {
            let next = make(value).stored();
            let _ = editor.update(cx, |editor, cx| editor.save(next, cx));
        })
    }

    fn item(&self, layout: &Layout, line: usize, at: usize, cx: &Context<Self>) -> Div {
        let token = &layout.lines[line][at];
        let id = item(token);
        let label = tr(name(id), cx);
        let named = |what: &str, cx: &App| SharedString::from(format!("{label} · {}", tr(what, cx)));
        let step = |to: Option<usize>| to.filter(|to| *to < layout.lines[line].len()).map(|to| layout.moved((line, at), line, Some(to)));
        let forms = forms(id);
        let style = (!forms.is_empty()).then(|| {
            let form = token.split_once(':').map_or(forms[0].0, |(_, form)| form);
            let options = forms.iter().map(|(form, label)| Choice::new(*form, tr(label, cx))).collect();
            let (layout, id) = (layout.clone(), id.to_string());
            let with = move |form: &str| {
                let mut next = layout.clone();
                next.lines[line][at] = format!("{id}:{form}");
                next
            };
            self.select(format!("style-{line}-{at}"), named("Style", cx), form, options, with, cx)
        });
        let lines = LINES.iter().zip(LABELS).filter(|(line, _)| **line != "hidden" || !["title", "spacer"].contains(&id));
        let lines = lines.map(|(line, label)| Choice::new(*line, tr(label, cx))).collect();
        let place = {
            let layout = layout.clone();
            let to = move |to: &str| layout.moved((line, at), LINES.iter().position(|line| *line == to).unwrap_or(line), None);
            self.select(format!("line-{line}-{at}"), named("Line", cx), LINES[line], lines, to, cx)
        };
        let moves = |what: &str, cx: &App| SharedString::from(format!("{} · {label}", tr(what, cx)));
        let up = self.button(SharedString::from(format!("up-{line}-{at}")), step(at.checked_sub(1)), cx).name(moves("Move up", cx)).child("↑");
        let down = self.button(SharedString::from(format!("down-{line}-{at}")), step(Some(at + 1)), cx).name(moves("Move down", cx)).child("↓");
        let remove = (id == "spacer").then(|| {
            let mut next = layout.clone();
            next.lines[line].remove(at);
            self.button(SharedString::from(format!("remove-{line}-{at}")), Some(next), cx).name(tr("Remove spacer", cx)).child("×")
        });
        div().flex().items_center().gap(px(4.)).py(px(4.)).child(div().flex_1().child(label.clone())).children(style).child(place).child(up).child(down).children(remove)
    }

    fn fields(&self, layout: &Layout, cx: &Context<Self>) -> impl IntoElement + use<> {
        let muted = look(cx).text_secondary;
        let lines = (0..LINES.len()).map(|line| {
            let items = (0..layout.lines[line].len()).filter(|at| known(&layout.lines[line][*at])).map(|at| self.item(layout, line, at, cx));
            div().child(text(div(), 400, 12., 16.).text_color(muted).child(tr(LABELS[line], cx))).children(items)
        });
        let keeps = layout.keeps(1) || layout.keeps(2);
        let (editor, kept) = (cx.weak_entity(), layout.clone());
        let keep = Checkbox::new("keep-empty-lines", keeps).label(tr("Keep empty lines", cx)).disabled(self.busy).on_change(move |keep, _, cx| {
            let mut next = kept.clone();
            next.extra.insert("keep".into(), if keep { serde_json::json!(["middle", "bottom"]) } else { serde_json::json!([]) });
            let _ = editor.update(cx, |editor, cx| editor.save(next.stored(), cx));
        });
        let add = self.button("add-spacer", layout.with_spacer(), cx).label(tr("Add spacer", cx));
        let reset = Button::new("reset-row-layout")
            .size_of(Size::Sm)
            .variant(Variant::Secondary)
            .disabled(self.busy)
            .label(tr("Reset row layout", cx))
            .on_click(cx.listener(|editor, _, _, cx| editor.save(serde_json::json!({}), cx)));
        div().id("fields").data("tag", "fieldset").aria_disabled(self.busy).flex().flex_col().gap(px(8.)).py(px(8.)).children(lines).child(keep).child(add).child(reset)
    }
}

impl Render for LayoutEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let raw = self.views.data(cx).map_or_else(Prefs::default, |views| Prefs::read(&views.prefs)).row_layout;
        let layout = layout::resolve(&raw);
        let focus = window.use_keyed_state("row-layout", cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::SM, 0., -2., cx));
        let summary = base::Button::new("row-layout")
            .data("tag", "summary")
            .track_focus(&focus)
            .accessibility_label(tr("Thread row layout", cx))
            .aria_expanded(self.open)
            .relative()
            .flex()
            .items_center()
            .justify_start()
            .w_full()
            .on_click(cx.listener(|editor, _, _, cx| {
                editor.open = !editor.open;
                cx.notify();
            }))
            .child(marker(self.open, cx))
            .child(tr("Thread row layout", cx))
            .children(ring);
        let error = self.error.clone().map(|error| div().id("row-layout-error").role(Role::Alert).child(error));
        text(div(), 400, 16., 24.)
            .id("sidebar-row-layout")
            .data("tag", "details")
            .text_color(look(cx).foreground)
            .child(summary)
            .when(self.open, |editor| editor.child(self.fields(&layout, cx)))
            .children(error)
    }
}
