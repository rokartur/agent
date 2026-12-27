//! The pieces the tools page, the secrets page and the doctor are laid out with: a section over a rounded group, a row
//! with its title and description beside its control, a note in a group and the question before a change that is hard
//! to take back. The geometry is the one of `settings::layout`; the ground, the hairlines and the words are a shade
//! stronger, as in the web's `tool-settings.css`.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, ElementId, Entity, Role, SharedString, Task, Window, div, px};

use crate::i18n::tr;
use crate::look::{fade, look, mono_family, radius, text};
use crate::ui::kit::badge::{Badge, Tone};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{self, Dialog, Header};
use crate::ui::settings::layout::{Frame, Section};

/// A titled section over `group(…)`.
pub fn section(id: &'static str, title: &str, cx: &App) -> Section {
    Section::new(tr(title, cx)).id(id)
}

/// The line under a section's title.
pub fn about(words: impl Into<SharedString>, cx: &App) -> Div {
    div().text_color(look(cx).text_secondary).child(words.into())
}

/// Rows in one frame, a hairline between them.
pub fn group(children: Vec<AnyElement>, cx: &App) -> Div {
    let look = look(cx);
    let line = fade(look.border, 0.7);
    let row = move |(at, child): (usize, AnyElement)| div().when(at > 0, |row| row.border_t_1().border_color(line)).child(child);
    div().flex().flex_col().rounded(radius::XL).border_1().border_color(look.border).bg(look.surface_raised).children(children.into_iter().enumerate().map(row))
}

#[derive(IntoElement)]
pub struct Row {
    id: ElementId,
    title: SharedString,
    badges: Vec<AnyElement>,
    description: Option<AnyElement>,
    status: Option<AnyElement>,
    control: Option<AnyElement>,
    children: Vec<AnyElement>,
}

impl Row {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Row {
        Row { id: id.into(), title: title.into(), badges: Vec::new(), description: None, status: None, control: None, children: Vec::new() }
    }

    /// What stands after the title.
    pub fn badge(mut self, badge: Option<impl IntoElement>) -> Row {
        self.badges.extend(badge.map(IntoElement::into_any_element));
        self
    }

    pub fn description(mut self, description: impl IntoElement) -> Row {
        self.description = Some(description.into_any_element());
        self
    }

    pub fn status(mut self, status: Option<impl IntoElement>) -> Row {
        self.status = status.map(IntoElement::into_any_element);
        self
    }

    pub fn control(mut self, control: impl IntoElement) -> Row {
        self.control = Some(control.into_any_element());
        self
    }
}

impl ParentElement for Row {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Row {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let frame = Frame::of(window, cx);
        let focus = window.use_keyed_state(crate::ui::kit::part(&self.id, "row"), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let look = look(cx);
        let (secondary, lit) = (look.text_secondary, fade(look.foreground, 0.02));
        let title = text(div(), 500, 14., 20.).flex().flex_wrap().min_h(px(20.)).min_w_0().items_center().gap(px(6.)).child(self.title.clone()).children(self.badges);
        let words = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(4.))
            .child(title)
            .children(self.description.map(|line| text(div(), 400, 12., 18.).max_w(px(672.)).text_color(secondary).child(line)))
            .children(self.status.map(|line| text(div(), 400, 12., 16.).pt(px(2.)).text_color(secondary).child(line)));
        let control = self.control.map(|control| div().flex().flex_wrap().min_w_0().items_center().gap(px(8.)).map(|slot| if frame.beside { slot.flex_none().justify_end() } else { slot.w_full() }).child(control));
        let main = div().flex().map(|main| if frame.beside { main.items_center().gap(px(32.)) } else { main.flex_col().gap(px(12.)) }).child(words).children(control);
        div()
            .id(self.id)
            .role(Role::Group)
            .aria_label(self.title)
            .track_focus(&focus)
            .px(px(frame.inset))
            .py(px(12.))
            .when(focus.contains_focused(window, cx), |row| row.bg(lit))
            .child(main)
            .children(self.children)
    }
}

/// Controls beside each other at the end of a row.
pub fn controls(children: impl IntoIterator<Item = AnyElement>) -> Div {
    div().flex().flex_wrap().items_center().gap(px(8.)).children(children)
}

pub fn state_badge(id: impl Into<ElementId>, label: impl Into<SharedString>, tone: Tone) -> Badge {
    Badge::new(id, label).tone(tone).small()
}

/// A quiet line inside a group, for an empty list or a note that belongs to the rows.
pub fn note(words: impl IntoElement, warning: bool, window: &Window, cx: &mut App) -> Div {
    let frame = Frame::of(window, cx);
    let look = look(cx);
    let color = if warning { look.tone_amber } else { look.text_secondary };
    text(div(), 400, 12., 18.).px(px(frame.inset)).py(px(10.)).text_color(color).child(words)
}

/// Code text that breaks rather than leave its row.
pub fn code(words: impl Into<SharedString>, cx: &App) -> Div {
    div().min_w_0().font_family(mono_family(cx)).text_size(px(12.)).child(words.into())
}

type Question = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// Asks before a change that is hard to take back.
pub struct Confirm {
    pub title: SharedString,
    pub description: Option<SharedString>,
    pub label: SharedString,
    pub danger: bool,
    /// What stands between the question and the buttons.
    pub more: Option<Question>,
}

impl Confirm {
    /// `act` answers false to keep the dialog open.
    pub fn open(self, act: impl Fn(&mut Window, &mut App) -> Task<bool> + 'static, window: &mut Window, cx: &mut App) {
        let working: Entity<bool> = cx.new(|_| false);
        let (asked, name, act) = (working.clone(), self.title.clone(), std::rc::Rc::new(act));
        let content = move |dialog: &dialog::Handle, window: &mut Window, cx: &mut App| {
            let busy = *working.read(cx);
            let (cancel, done, act, working) = (dialog.clone(), dialog.clone(), act.clone(), working.clone());
            let confirm = move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                set(&working, true, cx);
                let (answer, working, done) = (act(window, cx), working.clone(), done.clone());
                window
                    .spawn(cx, async move |cx| {
                        let close = answer.await;
                        let _ = cx.update(|window, cx| {
                            set(&working, false, cx);
                            if close {
                                done.close(window, cx);
                            }
                        });
                    })
                    .detach();
            };
            let buttons = div()
                .flex()
                .justify_end()
                .gap(px(8.))
                .pt(px(4.))
                .child(Button::new("cancel").variant(Variant::Ghost).label(tr("Cancel", cx)).disabled(busy).on_click(move |_, window, cx| cancel.close(window, cx)))
                .child(Button::new("confirm").variant(if self.danger { Variant::Danger } else { Variant::Primary }).label(self.label.clone()).loading(busy).on_click(confirm));
            let header = Header::new(dialog).title(self.title.clone());
            let header = match &self.description {
                Some(description) => header.description(description.clone()),
                None => header,
            };
            let more = self.more.as_ref().map(|more| more(window, cx));
            div().child(header).child(dialog::body().flex().flex_col().gap(px(12.)).children(more).child(buttons))
        };
        let wide = (f32::from(window.viewport_size().width) * 0.96).min(512.);
        Dialog::new(content).name(name).w(px(wide)).on_ask(move |_, _, cx| !*asked.read(cx)).open(window, cx);
    }
}

fn set(working: &Entity<bool>, on: bool, cx: &mut App) {
    working.update(cx, |working, cx| {
        *working = on;
        cx.notify();
    });
    // The dialog is drawn by the window's layer, which does not observe it.
    cx.refresh_windows();
}

/// A small button of a row.
pub fn small(id: impl Into<ElementId>, label: impl Into<SharedString>, variant: Variant) -> Button {
    Button::new(id).variant(variant).size_of(Size::Sm).label(label)
}
