//! Where each item of a thread's row stands: a dialog of Settings, Appearance (`sidebar-layout-editor.tsx`, and
//! `SidebarRowLayoutRow.tsx` of T3 Code).

use ade_host::sidebar::views::ViewsState;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, Entity, Render, Role, SharedString, Subscription, Window, div, px};

use super::layout::{self, LINES, Layout, item, known};
use super::prefs::{Prefs, StoredLayout, key, set_all};
use crate::i18n::tr;
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Header, body};
use crate::ui::kit::native_check::NativeCheck;
use crate::ui::kit::select::{Choice, Select};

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

pub struct LayoutEditor {
    busy: bool,
    error: Option<SharedString>,
    views: Held<ViewsState>,
    _watch: Subscription,
}

impl LayoutEditor {
    pub fn new(cx: &mut Context<Self>) -> LayoutEditor {
        let views = data::views(cx);
        let watch = query::watch(&views, cx);
        LayoutEditor { busy: false, error: None, views, _watch: watch }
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
        let keep = NativeCheck::new("keep-empty-lines", tr("Keep empty lines", cx), keeps, move |keep, _, cx| {
            let mut next = kept.clone();
            next.extra.insert("keep".into(), if keep { serde_json::json!(["middle", "bottom"]) } else { serde_json::json!([]) });
            let _ = editor.update(cx, |editor, cx| editor.save(next.stored(), cx));
        });
        let keep = keep.disabled(self.busy).inline().label(tr("Keep empty lines", cx));
        let add = self.button("add-spacer", layout.with_spacer(), cx).label(tr("Add spacer", cx));
        let reset = Button::new("reset-row-layout")
            .size_of(Size::Sm)
            .variant(Variant::Secondary)
            .disabled(self.busy)
            .label(tr("Reset row layout", cx))
            .on_click(cx.listener(|editor, _, _, cx| editor.reset(cx)));
        div().id("fields").data("tag", "fieldset").aria_disabled(self.busy).flex().flex_col().gap(px(8.)).py(px(8.)).children(lines).child(keep).child(add).child(reset)
    }
}

impl LayoutEditor {
    /// Whether nothing of its own is stored.
    pub fn is_default(&self, cx: &App) -> bool {
        self.stored(cx).is_empty()
    }

    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.save(serde_json::json!({}), cx);
    }

    fn stored(&self, cx: &App) -> StoredLayout {
        self.views.data(cx).map_or_else(Prefs::default, |views| Prefs::read(&views.prefs)).row_layout
    }

    pub fn open(this: &Entity<LayoutEditor>, window: &mut Window, cx: &mut App) {
        let editor = this.clone();
        Dialog::new(move |dialog, _, cx| {
            let done = dialog.clone();
            let done = Button::new("done").label(tr("Done", cx)).on_click(move |_, window, cx| done.close(window, cx));
            let words = tr("Choose what sidebar thread rows show, and where.", cx);
            div().child(Header::new(dialog).title(tr("Sidebar thread rows", cx)).description(words)).child(body().child(editor.clone()).child(div().flex().justify_end().pt(px(8.)).child(done)))
        })
        .w(px(640.))
        .open(window, cx);
    }
}

impl Render for LayoutEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = layout::resolve(&self.stored(cx));
        let error = self.error.clone().map(|error| div().id("row-layout-error").role(Role::Alert).child(error));
        text(div(), 400, 14., 20.).id("sidebar-row-layout").text_color(look(cx).foreground).child(self.fields(&layout, cx)).children(error)
    }
}
