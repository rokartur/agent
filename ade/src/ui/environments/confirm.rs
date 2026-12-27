//! A change that ends something is asked about first: what it does, and the two buttons that answer it (`Confirm` of
//! `client-access-views.tsx`). The dialog stays, with what went wrong, until the change is made or given up.

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Role, SharedString, Task, Window, div, px};

use super::parts::{footer, problem, sm, wide};
use crate::look::text;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::checkbox::Checkbox;
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};

pub struct Question {
    pub title: SharedString,
    pub note: SharedString,
    /// What the button says, and what it says while the change is made.
    pub action: SharedString,
    pub doing: SharedString,
    pub danger: bool,
    /// In rem.
    pub width: f32,
}

/// What the owner picks some of before they answer, at least one.
pub struct Choices {
    pub legend: SharedString,
    /// Empty when there is nothing to choose between: what is chosen is then all there is.
    pub offered: Vec<Offered>,
    /// The ids picked as the question opens, and later as the owner changes them.
    pub chosen: Vec<String>,
    /// The question's note for what is picked.
    pub note: Box<dyn Fn(&[String]) -> String>,
}

pub struct Offered {
    pub id: String,
    pub label: SharedString,
    pub about: SharedString,
}

type Run = Rc<dyn Fn(&[String], &mut Window, &mut App) -> Task<Result<(), String>>>;

pub fn confirm(question: Question, run: impl Fn(&mut Window, &mut App) -> Task<Result<(), String>> + 'static, window: &mut Window, cx: &mut App) {
    open(question, None, Rc::new(move |_, window, cx| run(window, cx)), window, cx);
}

/// `confirm` with something to pick first; `run` gets the ids picked.
pub fn choose(question: Question, choices: Choices, run: impl Fn(&[String], &mut Window, &mut App) -> Task<Result<(), String>> + 'static, window: &mut Window, cx: &mut App) {
    open(question, Some(choices), Rc::new(run), window, cx);
}

fn open(question: Question, choices: Option<Choices>, run: Run, window: &mut Window, cx: &mut App) {
    let (title, width) = (question.title.clone(), question.width);
    let view = cx.new(|_| Confirm { dialog: None, question, choices, run, busy: false, error: SharedString::default() });
    let (inside, asked, named) = (view.clone(), view.clone(), title.clone());
    let content = move |dialog: &Handle, _: &mut Window, _: &mut App| div().child(Header::new(dialog).title(title.clone())).child(body().child(inside.clone()));
    let dialog = wide(Dialog::new(content), width, window).name(named).on_ask(move |_, _, cx| !asked.read(cx).busy).open(window, cx);
    view.update(cx, |view, _| view.dialog = Some(dialog));
}

struct Confirm {
    dialog: Option<Handle>,
    question: Question,
    choices: Option<Choices>,
    run: Run,
    busy: bool,
    error: SharedString,
}

impl Confirm {
    fn run(&mut self, window: &mut Window, cx: &mut Context<Confirm>) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        cx.notify();
        let chosen = self.choices.as_ref().map(|choices| choices.chosen.clone()).unwrap_or_default();
        let done = (self.run.clone())(&chosen, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match done {
                    Ok(()) => this.close(window, cx),
                    Err(error) => this.error = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        if let Some(dialog) = &self.dialog {
            dialog.close(window, cx);
        }
    }
}

impl Confirm {
    fn pick(&self, choices: &Choices, cx: &Context<Confirm>) -> impl IntoElement + use<> {
        let offered = choices.offered.iter().enumerate().map(|(index, offered)| {
            let (this, id) = (cx.weak_entity(), offered.id.clone());
            Checkbox::new(("choice", index), choices.chosen.contains(&offered.id)).label(offered.label.clone()).description(offered.about.clone()).disabled(self.busy).on_change(
                move |picked, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if let Some(choices) = &mut this.choices {
                            choices.chosen.retain(|chosen| *chosen != id);
                            choices.chosen.extend(picked.then(|| id.clone()));
                        }
                        cx.notify();
                    });
                },
            )
        });
        let legend = text(div(), 500, 14., 20.).child(choices.legend.clone());
        div().id("choices").role(Role::Group).aria_label(choices.legend.clone()).flex().flex_col().child(legend).child(div().flex().flex_col().gap(px(8.)).children(offered.collect::<Vec<_>>()))
    }
}

impl Render for Confirm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Confirm>) -> impl IntoElement {
        let question = &self.question;
        let action = Button::new("confirm")
            .variant(if question.danger { Variant::Danger } else { Variant::Primary })
            .label(if self.busy { question.doing.clone() } else { question.action.clone() })
            .disabled(self.busy || self.choices.as_ref().is_some_and(|choices| choices.chosen.is_empty()))
            .on_click(cx.listener(|this, _, window, cx| this.run(window, cx)));
        let note = self.choices.as_ref().map_or(question.note.clone(), |choices| (choices.note)(&choices.chosen).into());
        let choices = self.choices.as_ref().filter(|choices| !choices.offered.is_empty()).map(|choices| self.pick(choices, cx));
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .children(choices)
            .child(sm().child(note))
            .children((!self.error.is_empty()).then(|| problem("problem", self.error.clone(), cx)))
            .child(footer().child(Button::new("cancel").variant(Variant::Ghost).label("Cancel").disabled(self.busy).on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))).child(action))
    }
}
