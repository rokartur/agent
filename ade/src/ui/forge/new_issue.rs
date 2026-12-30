//! The form that files an issue on the host, from one of the repository's templates when it has them
//! (`forge-new-issue.tsx`).

use std::rc::Rc;

use ade_host::forge::{self, ForgeIssueInput, ForgeIssueTemplate, ForgeScope};
use ade_host::shell::AppHandle;
use gpui_kit::component::input::TextareaState;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Role, SharedString, Subscription, Task, Window, div, px};

use super::data;
use super::model::is_web;
use super::parts::{alert, area, boxed, input, named, pick, plain, sm, status, xs};
use crate::host;
use crate::i18n::tr;
use crate::look::look;
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::select::Choice;
use crate::ui::kit::textarea::Textarea;

/// Tells the page the form is done with.
pub type Done = Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>;

pub struct NewIssue {
    scope: ForgeScope,
    session: String,
    templates: Held<Vec<ForgeIssueTemplate>>,
    template: SharedString,
    title: Entity<InputState>,
    body: Entity<TextareaState>,
    labels: Vec<String>,
    error: SharedString,
    made: SharedString,
    done: Done,
    filing: Option<Task<()>>,
    _seen: [Subscription; 3],
}

impl NewIssue {
    pub fn new(scope: ForgeScope, session: String, done: Done, window: &mut Window, cx: &mut Context<NewIssue>) -> NewIssue {
        let (title, typed) = input(window, cx, None, |_, _, _| {});
        let (body, written) = area(6, window, cx, None);
        let dir = match &scope {
            ForgeScope::Project(dir) => dir.clone(),
            _ => String::new(),
        };
        let of = scope.clone();
        let templates = query::query(format!("forge-issue-templates/{session}/{dir}"), move |app: AppHandle| forge::forge_issue_templates(app.state(), of.clone()), cx);
        let seen = [typed, written, query::watch(&templates, cx)];
        NewIssue {
            scope,
            session,
            templates,
            template: SharedString::default(),
            title,
            body,
            labels: Vec::new(),
            error: SharedString::default(),
            made: SharedString::default(),
            done,
            filing: None,
            _seen: seen,
        }
    }

    pub fn has_text(&self, cx: &App) -> bool {
        !self.title.read(cx).value().is_empty() || !self.body.read(cx).value().is_empty()
    }

    fn take_template(&mut self, name: &SharedString, window: &mut Window, cx: &mut Context<NewIssue>) {
        self.template = name.clone();
        let picked = self.templates.data(cx).and_then(|all| all.iter().find(|each| *each.name == **name).cloned());
        let (title, body, labels) = picked.map(|each| (each.title, each.body, each.labels)).unwrap_or_default();
        self.title.update(cx, |field, cx| field.set_value(title, window, cx));
        self.body.update(cx, |field, cx| field.set_value(body, window, cx));
        self.labels = labels;
        cx.notify();
    }

    fn file(&mut self, window: &mut Window, cx: &mut Context<NewIssue>) {
        let issue = ForgeIssueInput { title: self.title.read(cx).value().to_string(), body: self.body.read(cx).value().to_string(), labels: self.labels.clone(), ..ForgeIssueInput::default() };
        let scope = self.scope.clone();
        let filing = host::call(move |app| async move { forge::forge_issue_create(app.state(), scope, issue).await }, cx);
        self.filing = Some(cx.spawn_in(window, async move |this, cx| {
            let filed = filing.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.filing = None;
                match filed {
                    Ok(outcome) => {
                        this.error = SharedString::default();
                        this.made = if outcome.url.is_empty() { outcome.message } else { outcome.url }.into();
                        this.title.update(cx, |field, cx| field.set_value("", window, cx));
                        this.body.update(cx, |field, cx| field.set_value("", window, cx));
                    }
                    Err(error) => this.error = error.into(),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for NewIssue {
    fn render(&mut self, window: &mut Window, cx: &mut Context<NewIssue>) -> impl IntoElement {
        let templates: Vec<String> = self.templates.data(cx).map(|all| all.iter().map(|each| each.name.clone()).collect()).unwrap_or_default();
        let empty = self.title.read(cx).value().trim().is_empty();
        let secondary = look(cx).text_secondary;
        let made = (!self.made.is_empty()).then(|| {
            let line = if is_web(&self.made) { SharedString::from(format!("Filed: {}", self.made)) } else { self.made.clone() };
            let (session, url) = (self.session.clone(), self.made.clone());
            let status = status("made", line.clone(), cx);
            if is_web(&self.made) {
                sm(div())
                    .id("filed")
                    .role(Role::Status)
                    .text_color(secondary)
                    .child(plain("open", line.clone(), move |_, window, cx| data::open_link(&session, &url, window, cx), window, cx).child(line))
            } else {
                status
            }
        });
        let done = self.done.clone();
        boxed(cx)
            .id("new-issue")
            .role(Role::Group)
            .aria_label(tr("New issue", cx))
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(8.))
            .when(!templates.is_empty(), |form| {
                form.child(
                    pick("template", tr("Template", cx), self.template.clone(), [Choice::new("", "Blank issue")].into_iter().chain(named(&templates)), {
                        let form = cx.weak_entity();
                        move |name, window, cx| {
                            let _ = form.update(cx, |form, cx| form.take_template(name, window, cx));
                        }
                    })
                    .w_full(),
                )
            })
            .child(Input::new(&self.title, tr("Issue title", cx)).labelled())
            .child(Textarea::new(&self.body, tr("Issue description", cx)).labelled())
            .when(!self.labels.is_empty(), |form| form.child(xs(div()).text_color(secondary).child(format!("Labels: {}", self.labels.join(", ")))))
            .when(!self.error.is_empty(), |form| form.child(alert("error", self.error.clone(), cx)))
            .children(made)
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        Button::new("file")
                            .variant(Variant::Secondary)
                            .label(tr("File issue", cx))
                            .disabled(self.filing.is_some() || empty)
                            .on_click(cx.listener(|form, _, window, cx| form.file(window, cx))),
                    )
                    .child(Button::new("done").variant(Variant::Ghost).label(tr(if self.made.is_empty() { "Cancel" } else { "Close" }, cx)).on_click(move |_, window, cx| done(window, cx))),
            )
    }
}
