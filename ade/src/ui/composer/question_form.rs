//! The agent's question over the message field (`question-form.tsx`), as T3 Code's `ComposerPendingUserInputPanel` asks
//! it: one question at a time with its options, a field for an answer of the user's own, and the buttons that move on and
//! send. Nothing is picked, focused or sent before the user does it. Copyright (c) 2026 T3 Tools Inc. MIT license in
//! ade/web/public/licenses/t3-code-MIT.txt.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::ElementExt as _;
use gpui_kit::component::input::{self, InputEvent, InputState, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ClipboardEntry, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, Keystroke, PathPromptOptions, Pixels, Point, Role, ScrollHandle, SharedString, Subscription,
    Task, Toggled, WeakEntity, Window, WindowId, div, relative,
};
use serde_json::Value;

use super::answers::{self, Answers};
use super::attachments::{Sized, Source};
use super::field::hint_in;
use super::question::{Asked, Draft, Format, Kind, Question, answer_failure, ask, cancel, decline, reply};
use super::question_files;
use super::{file_card, pill};
use crate::host;
use crate::look::page::{px, text};
use crate::look::{duration, fade, look, mix_srgb, radius};
use crate::ui::icons::icon;
use crate::ui::keys;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::date_field::{self, DateEvent, DateField, DateState};
use crate::ui::kit::input::Input;
use crate::ui::kit::markdown::Markdown;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::textarea::Textarea;
use crate::ui::kit::{dialog, focus_ring, focus_ring_from, focus_visible, label, overlay, tabular};

/// How long a single choice shows as picked before the form moves on, as in T3 Code.
const ADVANCE: Duration = Duration::from_millis(200);
const MAC: bool = cfg!(target_os = "macos");
/// The rows of the options stick out this far on their left, so that what is in them lines up with the question.
const BESIDE: f32 = 6.;

const NOT_SENT: &str = "Your answer was not sent.";
const NOT_DISMISSED: &str = "The question was not dismissed.";
const NOT_DECLINED: &str = "The question was not declined.";

/// What the form belongs to and asks.
#[derive(Clone)]
pub struct Request {
    pub session: String,
    pub request: Value,
    pub message: String,
    pub schema: Value,
}

/// Sends ACP's result for the question. A failure keeps the form open, so the answer can be sent again.
pub type Send = Rc<dyn Fn(Value, &mut App) -> Task<Result<(), String>>>;
type Draw = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

pub enum FormEvent {
    /// The message field takes the answer field's place, or gives it back.
    Following(bool),
    Stop,
}

#[derive(Clone, Copy, PartialEq)]
enum Status {
    Open,
    Sending,
    Sent,
}

enum Field {
    Text(Entity<TextareaState>),
    Line(Entity<InputState>),
    Date(Entity<DateState>),
}

impl Field {
    fn focus(&self, cx: &App) -> FocusHandle {
        match self {
            Field::Text(state) => state.focus_handle(cx),
            Field::Line(state) => state.focus_handle(cx),
            Field::Date(state) => state.focus_handle(cx),
        }
    }

    fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus(cx).contains_focused(window, cx)
    }

    fn value(&self, cx: &App) -> String {
        match self {
            Field::Text(state) => state.read(cx).value().to_string(),
            Field::Line(state) => state.read(cx).value().to_string(),
            Field::Date(state) => state.read(cx).value(),
        }
    }

    fn set(&self, value: String, window: &mut Window, cx: &mut App) {
        match self {
            Field::Text(state) => state.update(cx, |state, cx| state.set_value(value, window, cx)),
            Field::Line(state) => state.update(cx, |state, cx| state.set_value(value, window, cx)),
            Field::Date(state) => state.update(cx, |state, cx| state.set_value(&value, cx)),
        }
    }

    fn cursor(&self, cx: &App) -> usize {
        match self {
            Field::Text(state) => state.read(cx).cursor(),
            Field::Line(state) => state.read(cx).cursor(),
            Field::Date(_) => 0,
        }
    }

    fn composing(&self, cx: &App) -> bool {
        match self {
            Field::Text(state) => state.read(cx).is_composing(),
            Field::Line(state) => state.read(cx).is_composing(),
            Field::Date(_) => false,
        }
    }
}

/// Where the focus goes once the next question shows: it stays with the options or the field it was in.
#[derive(Clone, Copy, PartialEq)]
enum Next {
    Options,
    Field,
}

pub struct QuestionForm {
    asked: Asked,
    answers: Entity<Answers>,
    send: Send,
    enter_sends: bool,
    /// The thread around the form: a bare digit pressed in it, or with nothing focused, is the form's.
    scope: FocusHandle,
    /// The message field's own controls, which move here while the answer has its place.
    controls: Option<Draw>,
    stops: bool,
    following: bool,
    status: Status,
    failure: Option<SharedString>,
    errors: BTreeMap<usize, SharedString>,
    /// The drafts of secret questions; they go with the form.
    secrets: BTreeMap<String, Draft>,
    focus: FocusHandle,
    heading: FocusHandle,
    options: Vec<FocusHandle>,
    /// The option that had the focus in the last frame.
    stood: Option<usize>,
    field: Option<(usize, Field, Subscription)>,
    /// What the empty answer box says, and the width its rows were broken for.
    hint: &'static str,
    hinted: Pixels,
    /// How wide the answer box is.
    width: Pixels,
    scroll: ScrollHandle,
    next: Option<Next>,
    advancing: Option<Task<()>>,
    /// What the file button says when the agent takes none.
    explains: bool,
    attach: FocusHandle,
    /// Where the form is, for what is dropped on it.
    place: Bounds<Pixels>,
    _heard: [Subscription; 2],
}

impl EventEmitter<FormEvent> for QuestionForm {}

impl Focusable for QuestionForm {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The forms on screen, in the order they came: with nothing focused the first of a window has the digits.
#[derive(Default)]
struct Shown(Vec<(WindowId, WeakEntity<QuestionForm>)>);

impl gpui_kit::Global for Shown {}

impl QuestionForm {
    pub fn new(request: Request, scope: FocusHandle, send: Send, window: &mut Window, cx: &mut Context<QuestionForm>) -> QuestionForm {
        let asked = ask(&request.message, &request.schema);
        let answers = answers::answers(&request.session, &request.request, &request.message, &request.schema, cx);
        // What was typed into a secret field went with the form it was typed in.
        answers.update(cx, |answers, _| {
            if let Some(retype) = answers.retype.take().filter(|retype| *retype <= answers.index) {
                (answers.index, answers.collapsed) = (retype, false);
            }
        });
        let this = cx.entity().downgrade();
        let keys = this.clone();
        let id = window.window_handle();
        let intercepts = cx.intercept_keystrokes(move |event, window, cx| {
            let Some(form) = keys.upgrade().filter(|_| window.window_handle() == id && !keys::taken(cx)) else { return };
            if form.update(cx, |form, cx| form.key(&event.keystroke, window, cx)) {
                keys::take(cx);
            }
        });
        cx.default_global::<Shown>().0.retain(|(_, form)| form.upgrade().is_some());
        cx.global_mut::<Shown>().0.push((id.window_id(), this));
        let watches = cx.observe_in(&answers, window, |this: &mut QuestionForm, _, window, cx| {
            this.follow(window, cx);
            cx.notify();
        });
        let mut form = QuestionForm {
            asked,
            answers,
            send,
            enter_sends: true,
            scope,
            controls: None,
            stops: false,
            following: false,
            status: Status::Open,
            failure: None,
            errors: BTreeMap::new(),
            secrets: BTreeMap::new(),
            focus: cx.focus_handle(),
            heading: cx.focus_handle(),
            stood: None,
            options: Vec::new(),
            field: None,
            hint: "",
            hinted: px(0.),
            width: px(0.),
            scroll: ScrollHandle::new(),
            next: None,
            advancing: None,
            explains: false,
            attach: cx.focus_handle(),
            place: Bounds::default(),
            _heard: [intercepts, watches],
        };
        form.follow(window, cx);
        form
    }

    /// Enter sends typed text, as in the message field; without it Enter breaks the line and mod+Enter sends.
    pub fn enter_sends(&mut self, enter_sends: bool) {
        self.enter_sends = enter_sends;
    }

    /// Whether a turn runs, which the form then offers to stop.
    pub fn stops(&mut self, stops: bool) {
        self.stops = stops;
    }

    pub fn controls(&mut self, controls: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) {
        self.controls = Some(Rc::new(controls));
    }

    fn question<'a>(&'a self, cx: &App) -> Option<&'a Question> {
        self.asked.questions.get(self.answers.read(cx).index)
    }

    /// The answer has the message field's place: it is plain text of the user's own.
    pub fn is_editor(&self, cx: &App) -> bool {
        self.custom(cx) && !self.following
    }

    fn custom(&self, cx: &App) -> bool {
        self.answerable() && self.question(cx).is_some_and(|question| question.typed.is_some() && !question.secret && question.format.is_none() && question.kind != Kind::Number)
    }

    /// The field dictation and pasted text go to while the answer has the message field's place.
    pub fn editor(&self, cx: &App) -> Option<Entity<TextareaState>> {
        match &self.field {
            Some((_, Field::Text(state), _)) if self.is_editor(cx) => Some(state.clone()),
            _ => None,
        }
    }

    /// The form cannot show every field: it is declined, never answered.
    fn answerable(&self) -> bool {
        self.asked.unsupported.is_empty()
    }

    /// Several questions end in a review of the answers, as in the CLI: it is sent or cancelled from there.
    fn reviewing(&self, cx: &App) -> bool {
        self.asked.questions.len() > 1 && self.answers.read(cx).index == self.asked.questions.len()
    }

    fn busy(&self) -> bool {
        self.status != Status::Open
    }

    fn draft(&self, question: &Question, cx: &App) -> Draft {
        let drafts = if question.secret { &self.secrets } else { &self.answers.read(cx).drafts };
        drafts.get(&question.id).cloned().unwrap_or_else(|| question.draft())
    }

    /// Makes the field and the focus handles of the question that shows.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.answers.read(cx).index;
        let rows = if self.reviewing(cx) { 2 } else { self.question(cx).map_or(0, |question| question.choices.len()) };
        self.options.resize_with(rows, || cx.focus_handle());
        let Some(question) = self.question(cx).filter(|question| question.typed.is_some() && self.answerable()).cloned() else { return self.field = None };
        let text = self.draft(&question, cx).text;
        if let Some((_, field, _)) = self.field.as_ref().filter(|(of, ..)| *of == index) {
            // Another view of the question wrote it.
            if field.value(cx) != text {
                field.set(text, window, cx);
            }
            return;
        }
        self.scroll = ScrollHandle::new();
        let line = question.secret || question.kind == Kind::Number || question.format.is_some();
        let day = match question.format {
            Some(Format::Date) => Some(date_field::Kind::Date),
            Some(Format::DateTime) => Some(date_field::Kind::DateTime),
            _ => None,
        };
        let (field, heard) = if let Some(kind) = day {
            let state = cx.new(|cx| DateState::new(kind, &text, cx));
            // Enter is the form's, which hears each key first.
            let heard = cx.subscribe_in(&state, window, |this, state, event, _, cx| {
                if let DateEvent::Change = event {
                    this.typed(state.read(cx).value(), cx);
                }
            });
            (Field::Date(state), heard)
        } else if line {
            let secret = question.secret;
            let state = cx.new(|cx| InputState::new(window, cx).placeholder("Type your answer").default_value(text).masked(secret));
            let heard = cx.subscribe_in(&state, window, |this, state, event, _, cx| {
                if let InputEvent::Change = event {
                    this.typed(state.read(cx).value().to_string(), cx);
                }
            });
            (Field::Line(state), heard)
        } else {
            let hint = match question.kind {
                _ if question.choices.is_empty() => "Type your answer",
                Kind::Multi => "Type your own answer to add it to the checked options",
                _ => "Type your own answer, or leave this blank to use the selected option",
            };
            (self.hint, self.hinted) = (hint, px(0.));
            let state = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 6).placeholder(hint).default_value(text));
            let heard = cx.subscribe_in(&state, window, |this, state, event, _, cx| {
                if let InputEvent::Change = event {
                    this.typed(state.read(cx).value().to_string(), cx);
                }
            });
            (Field::Text(state), heard)
        };
        self.field = Some((index, field, heard));
    }

    fn change(&mut self, question: &Question, draft: Draft, cx: &mut Context<Self>) {
        self.failure = None;
        let index = self.answers.read(cx).index;
        self.errors.remove(&index);
        if question.secret {
            self.secrets.insert(question.id.clone(), draft);
            self.answers.update(cx, |answers, _| answers.retype = Some(answers.retype.map_or(index, |first| first.min(index))));
        } else {
            self.answers.update(cx, |answers, cx| {
                answers.drafts.insert(question.id.clone(), draft);
                cx.notify();
            });
        }
        cx.notify();
    }

    fn typed(&mut self, written: String, cx: &mut Context<Self>) {
        let Some(question) = self.question(cx).cloned() else { return };
        let mut draft = self.draft(&question, cx);
        if draft.text == written {
            return;
        }
        self.advancing = None;
        question.write(&mut draft, written);
        self.change(&question, draft, cx);
    }

    fn choose(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        if self.reviewing(cx) {
            return self.decide(at, window, cx);
        }
        let Some(question) = self.question(cx).cloned() else { return };
        let Some(choice) = question.choices.get(at) else { return };
        let before = self.draft(&question, cx);
        let mut draft = before.clone();
        question.pick(&mut draft, &choice.value);
        // A pick replaces typed text. A secret is dropped; any other text can be taken back.
        let replaced = !before.text.trim().is_empty() && draft.text.is_empty();
        if replaced && question.secret {
            draft.aside.clear();
        }
        self.change(&question, draft, cx);
        self.follow(window, cx);
        self.advancing = None;
        if question.kind == Kind::Multi || (replaced && !question.secret) || !self.answers.read(cx).files.is_empty() {
            return;
        }
        // The pick shows before the form moves on.
        self.advancing = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(ADVANCE).await;
            let _ = this.update_in(cx, |this, window, cx| this.advance(false, window, cx));
        }));
    }

    /// What the review offers, in the CLI's order and words.
    fn decide(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        if row == 0 { self.advance(true, window, cx) } else { self.finish(cancel(), NOT_DISMISSED, cx) }
    }

    fn finish(&mut self, value: Value, failed: &'static str, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        (self.advancing, self.status, self.failure) = (None, Status::Sending, None);
        cx.notify();
        let answers = self.answers.read(cx);
        let sending = if value["action"] == "accept" && !answers.files.is_empty() { answers.submit(value, cx) } else { (self.send.clone())(value, cx) };
        cx.spawn(async move |this, cx| {
            let sent = sending.await;
            let _ = this.update(cx, |this, cx| {
                match sent {
                    Ok(()) => {
                        this.secrets.clear();
                        this.answers.update(cx, |answers, cx| answers.forget(cx));
                        this.status = Status::Sent;
                    }
                    Err(reason) => {
                        this.status = Status::Open;
                        this.failure = Some(answer_failure(failed, &reason, !this.secrets.is_empty()).into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn show(&mut self, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        (self.advancing, self.following) = (None, false);
        let on_option = self.options.iter().any(|option| option.is_focused(window));
        let on_field = self.field.as_ref().is_some_and(|(_, field, _)| field.is_focused(window, cx));
        self.next = if on_option { Some(Next::Options) } else { on_field.then_some(Next::Field) };
        // The review takes Enter wherever the last answer was given from, short of a field outside the form.
        if to == self.asked.questions.len() && (!window.has_focus() || self.focus.contains_focused(window, cx)) {
            self.next = Some(Next::Options);
        }
        self.go(to, window, cx);
    }

    fn go(&mut self, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.answers.update(cx, |answers, cx| {
            (answers.index, answers.collapsed) = (to, false);
            cx.notify();
        });
        self.follow(window, cx);
        cx.notify();
    }

    /// Moves to the next question, or from the last of several to the review; `submit`, and a single question, send the
    /// form. A problem stays on its question.
    fn advance(&mut self, submit: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (index, count, unfinished) = (self.answers.read(cx).index, self.asked.questions.len(), self.answers.read(cx).unfinished());
        if self.busy() || unfinished == Some(index) {
            return;
        }
        self.advancing = None;
        if !submit && count > 1 && index < count {
            if !self.stuck(index, window, cx) {
                self.show(index + 1, window, cx);
            }
            return;
        }
        if let Some(question) = unfinished {
            return self.show(question, window, cx);
        }
        if (0..count).any(|at| self.stuck(at, window, cx)) {
            return;
        }
        let drafts: Vec<Draft> = self.asked.questions.iter().map(|question| self.draft(question, cx)).collect();
        self.finish(reply(&self.asked.questions, &drafts), NOT_SENT, cx);
    }

    /// Whether the answer to question `at` cannot be sent; it says why there.
    fn stuck(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let question = &self.asked.questions[at];
        let Some(problem) = question.problem(&self.draft(question, cx)) else { return false };
        self.errors.insert(at, problem.into());
        self.next = Some(Next::Field);
        self.go(at, window, cx);
        true
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        self.answers.update(cx, |answers, cx| {
            answers.collapsed = !answers.collapsed;
            cx.notify();
        });
    }

    fn switch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.advancing = None;
        self.following = !self.following;
        if !self.following
            && let Some((_, field, _)) = &self.field
        {
            field.focus(cx).focus(window, cx);
        }
        cx.emit(FormEvent::Following(self.following));
        cx.notify();
    }

    /// How many digits pick something; the one after the last option is the answer of the user's own, as in the CLI.
    fn digits(&self, cx: &App) -> usize {
        if !self.answerable() || self.busy() || self.answers.read(cx).collapsed || self.options.is_empty() {
            return 0;
        }
        let shortcuts = self.options.len().min(9);
        if self.question(cx).is_some_and(|question| question.typed.is_some()) { (shortcuts + 1).min(9) } else { shortcuts }
    }

    /// The keyboard is in a text field of the form or of the message field it stands over.
    fn in_text(&self, window: &Window, cx: &App) -> bool {
        self.scope.contains_focused(window, cx) && window.context_stack().iter().any(|context| context.contains("Input"))
    }

    fn step(&self, from: usize, by: isize, window: &mut Window, cx: &mut App) {
        match from.checked_add_signed(by).and_then(|to| self.options.get(to)) {
            Some(option) => option.focus(window, cx),
            None => {
                if let Some((_, field, _)) = &self.field {
                    field.focus(cx).focus(window, cx);
                }
            }
        }
    }

    /// Whether the press was the form's.
    fn key(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if overlay::any_open(window, cx) || dialog::any_open(window, cx) || self.field.as_ref().is_some_and(|(_, field, _)| field.composing(cx)) {
            return false;
        }
        let here = window.window_handle().window_id();
        let first = cx.global::<Shown>().0.iter().find(|(window, form)| *window == here && form.upgrade().is_some()).is_some_and(|(_, form)| form.entity_id() == cx.entity_id());
        let nowhere = !window.has_focus();
        let ours = if nowhere { first } else { self.scope.contains_focused(window, cx) || self.focus.contains_focused(window, cx) };
        if !ours {
            return false;
        }
        let inside = self.focus.contains_focused(window, cx);
        (inside && !self.busy() && !self.following && self.inner_key(stroke, window, cx)) || self.page_key(stroke, inside || nowhere) || self.digit_key(stroke, window, cx)
    }

    /// A question taller than its box is read with the page keys from anywhere in the form, and with nothing focused.
    fn page_key(&self, stroke: &Keystroke, here: bool) -> bool {
        let by = match stroke.key.as_str() {
            "pagedown" => 1.,
            "pageup" => -1.,
            _ => return false,
        };
        let most = self.scroll.max_offset().y;
        if !here || stroke.modifiers.modified() || most <= px(0.) {
            return false;
        }
        let mut offset = self.scroll.offset();
        offset.y = (offset.y - self.scroll.bounds().size.height * 0.875 * by).clamp(-most, px(0.));
        self.scroll.set_offset(offset);
        true
    }

    fn digit_key(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // A bare digit types in a field, so there it takes a modifier.
        let digit = if self.in_text(window, cx) {
            modified_digit(stroke)
        } else if stroke.modifiers.platform || stroke.modifiers.control || stroke.modifiers.alt {
            None
        } else {
            // An input method that composes has the key.
            stroke.key.parse::<usize>().ok().filter(|_| !keys::composing(stroke))
        };
        let Some(digit) = digit.filter(|digit| (1..=self.digits(cx)).contains(digit)) else { return false };
        // A held key picks once.
        if !keys::held(cx) {
            match (self.options.get(digit - 1), &self.field) {
                (Some(_), _) => self.choose(digit - 1, window, cx),
                (None, Some((_, field, _))) => field.focus(cx).focus(window, cx),
                (None, None) => {}
            }
        }
        true
    }

    /// The keys of the options and of the answer field.
    fn inner_key(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (key, modifiers) = (stroke.key.as_str(), stroke.modifiers);
        let backs_out = MAC && key == "c" && modifiers.control && !modifiers.platform && !modifiers.alt && !modifiers.shift;
        if key == "escape" || backs_out {
            if !keys::held(cx) {
                self.finish(cancel(), NOT_DISMISSED, cx);
            }
            return true;
        }
        if MAC && self.custom(cx) && key == "v" && modifiers.control && !modifiers.platform && !modifiers.alt {
            if !keys::held(cx) && !self.paste(cx) {
                self.failure = Some("Could not paste the image. Check clipboard access and try again.".into());
                cx.notify();
            }
            return true;
        }
        let option = self.options.iter().position(|option| option.is_focused(window));
        let field = self.field.as_ref().filter(|(_, field, _)| field.is_focused(window, cx)).map(|(_, field, _)| (field.value(cx), field.cursor(cx), matches!(field, Field::Text(_))));
        match (option, &field) {
            (Some(at), _) => self.option_key(at, stroke, window, cx),
            (None, Some((value, cursor, text))) => self.field_key(stroke, value, *cursor, *text, window, cx),
            (None, None) => false,
        }
    }

    /// The questions reached with the arrows and Tab: none past either end.
    fn jump(&mut self, from: isize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let most = if self.asked.questions.len() > 1 { self.asked.questions.len() } else { 0 };
        let to = usize::try_from(from).ok().filter(|to| *to <= most);
        if let Some(to) = to {
            self.show(to, window, cx);
        }
        to.is_some()
    }

    fn option_key(&mut self, at: usize, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let modifiers = stroke.modifiers;
        if modifiers.platform || modifiers.alt {
            return false;
        }
        let index = self.answers.read(cx).index;
        let here = index as isize;
        match stroke.key.as_str() {
            // The CLI's Ctrl+N and Ctrl+P. Elsewhere than on macOS they are the window's own shortcuts.
            "n" if modifiers.control && MAC => self.step(at, 1, window, cx),
            "p" if modifiers.control && MAC => self.step(at, -1, window, cx),
            _ if modifiers.control => return false,
            // A held Enter or Space would answer the next question with the option that lands under the focus.
            "enter" | "space" => {
                if keys::held(cx) {
                    return true;
                }
                // Shows an option that was scrolled away first, so nobody picks one they do not see.
                if self.option_shows(at) { self.choose(at, window, cx) } else { self.scroll.scroll_to_item(self.option_child(at)) }
            }
            "down" => self.step(at, 1, window, cx),
            "up" => self.step(at, -1, window, cx),
            "left" | "right" => {
                self.jump(if stroke.key == "left" { here - 1 } else { here + 1 }, window, cx);
            }
            // Tab goes through the questions from their options; the review leaves it to the window, so the buttons stay in
            // reach. Before the first question Shift+Tab leaves the form.
            "tab" if modifiers.shift && index > 0 => {
                self.jump(here - 1, window, cx);
            }
            "tab" if !modifiers.shift && index < self.asked.questions.len() && self.asked.questions.len() > 1 => {
                self.jump(here + 1, window, cx);
            }
            _ => {
                // A character typed on an option starts the answer of the user's own: the focus moves before it lands.
                let digit = stroke.key.parse::<usize>().is_ok_and(|digit| (1..=self.digits(cx)).contains(&digit));
                if let Some((_, field, _)) = self.field.as_ref().filter(|_| !digit && stroke.key_char.as_ref().is_some_and(|letter| letter.chars().count() == 1)) {
                    let letter = stroke.key_char.clone().unwrap_or_default();
                    field.focus(cx).focus(window, cx);
                    match field {
                        Field::Text(state) => state.update(cx, |state, cx| {
                            let end = state.value().len();
                            state.set_selected_range(end..end, cx);
                            state.insert(letter, window, cx);
                        }),
                        Field::Line(state) => state.update(cx, |state, cx| state.insert(letter, window, cx)),
                        Field::Date(state) => state.update(cx, |state, cx| state.start(&letter, window, cx)),
                    }
                    return true;
                }
                return false;
            }
        }
        true
    }

    fn field_key(&mut self, stroke: &Keystroke, value: &str, cursor: usize, lines: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (key, modifiers) = (stroke.key.as_str(), stroke.modifiers);
        let breaks = !modifiers.platform && !modifiers.shift && ((key == "enter" && modifiers.alt) || (key == "j" && modifiers.control));
        if breaks {
            if let Some((_, Field::Text(state), _)) = &self.field {
                state.update(cx, |state, cx| state.insert("\n", window, cx));
            }
            return true;
        }
        if key == "enter" {
            let sends = !modifiers.shift && !modifiers.alt && (!lines || self.enter_sends || modifiers.platform || modifiers.control);
            if sends && !keys::held(cx) {
                let missing = self.question(cx).is_none_or(|question| question.missing(&self.draft(question, cx)));
                if !missing {
                    self.advance(false, window, cx);
                }
            }
            return sends;
        }
        let letter = modifiers.control && MAC && !modifiers.shift && key == "p";
        if modifiers.platform || modifiers.alt || modifiers.shift || (modifiers.control && !letter) {
            return false;
        }
        let here = self.answers.read(cx).index as isize;
        match key {
            // Inside typed text the arrow moves by lines, and leaves the field from its first one.
            "up" | "p" if key == "up" || letter => {
                let first = !value[..cursor.min(value.len())].contains('\n') && self.on_first_row(cx);
                match self.options.last().filter(|_| first) {
                    Some(last) => last.focus(window, cx),
                    None => return false,
                }
            }
            // With no question that way the arrow is the field's, whose segments it goes through in a date.
            "left" if value.is_empty() => return self.jump(here - 1, window, cx),
            "right" if value.is_empty() => return self.jump(here + 1, window, cx),
            _ => return false,
        }
        true
    }

    fn on_first_row(&self, cx: &App) -> bool {
        let Some((_, Field::Text(state), _)) = &self.field else { return true };
        let state = state.read(cx);
        let row = |at: usize| state.range_to_bounds(&(at..at)).map(|bounds| bounds.top());
        row(0).zip(row(state.cursor())).is_none_or(|(first, caret)| caret <= first)
    }

    /// The options are the scrolled box's last children.
    fn option_child(&self, at: usize) -> usize {
        self.scroll.children_count().saturating_sub(self.options.len()) + at
    }

    fn option_shows(&self, at: usize) -> bool {
        let view = self.scroll.bounds();
        self.scroll.bounds_for_item(self.option_child(at)).is_none_or(|row| {
            // The handle tells where a row was laid out, before the box was scrolled.
            let line = row.top() + self.scroll.offset().y + row.size.height.min(px(32.)) / 2.;
            view.size.height <= px(0.) || (line >= view.top() && line <= view.bottom())
        })
    }

    fn add(&mut self, files: Vec<(Sized, Source)>, cx: &mut Context<Self>) {
        if !files.is_empty() && !self.busy() {
            self.advancing = None;
            self.answers.update(cx, |answers, cx| answers.add(answers.index, files, cx));
        }
    }

    /// Takes the pictures and files of the clipboard; false when there are none.
    pub fn paste(&mut self, cx: &mut Context<Self>) -> bool {
        let files = clipboard_files(cx);
        let any = !files.is_empty();
        self.add(files, cx);
        any
    }

    fn pick_files(&mut self, cx: &mut Context<Self>) {
        self.advancing = None;
        let picked = host::choose(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None }, cx);
        cx.spawn(async move |this, cx| {
            let Ok(paths) = picked.await else { return };
            let files = cx.background_spawn(async move { files_at(paths) }).await;
            let _ = this.update(cx, |this, cx| this.add(files, cx));
        })
        .detach();
    }

    /// Whether files dropped at `at` are the answer's, which then takes them.
    pub fn drop_files(&mut self, dropped: &[PathBuf], at: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let ours = self.custom(cx) && self.place.contains(&at);
        if ours {
            self.add(files_at(dropped.to_vec()), cx);
        }
        ours
    }
}

/// The files at `paths` as attachments; folders and what cannot be read are left out.
pub fn files_at(paths: Vec<PathBuf>) -> Vec<(Sized, Source)> {
    let file = |path: PathBuf| {
        let size = std::fs::metadata(&path).ok().filter(|file| file.is_file())?.len();
        Some((Sized { name: path.file_name()?.to_string_lossy().into_owned(), size, kind: String::new() }, Source::Disk(path)))
    };
    paths.into_iter().filter_map(file).collect()
}

/// The files and pictures the clipboard holds.
pub fn clipboard_files(cx: &App) -> Vec<(Sized, Source)> {
    cx.read_from_clipboard().map_or(Vec::new(), |item| files_in(&item))
}

/// The files and pictures of what is pasted.
pub fn files_in(item: &gpui_kit::ClipboardItem) -> Vec<(Sized, Source)> {
    let mut files = files_at(crate::clipboard::files());
    for entry in item.entries() {
        match entry {
            ClipboardEntry::Image(image) => {
                let kind = image.format.mime_type();
                let name = format!("clipboard.{}", kind.rsplit('/').next().unwrap_or("png"));
                files.push((Sized { name, size: image.bytes.len() as u64, kind: kind.into() }, Source::Bytes(image.bytes.clone().into())));
            }
            ClipboardEntry::ExternalPaths(paths) => files.extend(files_at(paths.paths().to_vec())),
            _ => {}
        }
    }
    files
}

/// Option+digit, and Control+digit on macOS. An Option+digit that types printable ASCII keeps typing. As T3 Code.
fn modified_digit(stroke: &Keystroke) -> Option<usize> {
    let modifiers = stroke.modifiers;
    let (option, control) = (modifiers.alt && !modifiers.control, modifiers.control && !modifiers.alt && MAC);
    if modifiers.platform || modifiers.shift || !(option || control) {
        return None;
    }
    let types = stroke.key_char.as_ref().is_some_and(|letter| letter.chars().all(|letter| matches!(letter, '!'..='-' | '/' | ':'..='~')));
    if option && MAC && types {
        return None;
    }
    stroke.key.parse::<usize>().ok().filter(|digit| (1..=9).contains(digit))
}

// --- The view ----------------------------------------------------------------------------------------------------

impl QuestionForm {
    /// `text-danger` with a little of the foreground, for a contrast of 4.5:1 on the card in both modes.
    fn danger(cx: &App) -> gpui_kit::Hsla {
        let look = look(cx);
        mix_srgb(look.danger, 0.85, look.foreground)
    }

    fn option(&self, at: usize, name: SharedString, checked: Option<(bool, bool)>, content: impl IntoElement, in_text: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (tokens, focus, busy) = (look(cx).tokens.clone(), self.options[at].clone(), self.busy());
        let (selected, over) = (checked.is_some_and(|(_, checked)| checked), fade(tokens.surface_muted, 0.6));
        let from = if selected { tokens.foreground } else { fade(tokens.foreground, 0.7) };
        let ring = focus_ring_from(("option-ring", at), from, duration::FAST, focus_visible(&focus, window), radius::MD, 0., -2., window, cx);
        let shortcuts = self.digits(cx) > 0;
        div()
            .id(("option", at))
            .relative()
            .role(Role::Button)
            .aria_label(name)
            .when_some(checked, |row, (_, checked)| row.aria_toggled(if checked { Toggled::True } else { Toggled::False }))
            .track_focus(&focus.tab_stop(true))
            .flex()
            .w_full()
            .items_start()
            .gap(px(10.))
            .rounded(radius::MD)
            .py(px(6.))
            .pl(px(6.))
            .text_color(if selected { tokens.foreground } else { fade(tokens.foreground, 0.7) })
            .transition_colors(duration::FAST)
            .when(!selected && !busy, |row| row.hover(move |style| style.bg(over)))
            .map(|row| if busy { row.opacity(0.5).cursor_not_allowed() } else { row.cursor_pointer() })
            .on_click(cx.listener(move |this, _, window, cx| this.choose(at, window, cx)))
            // The 20 px slots match the label's line, so the mark and the key stay on its first one.
            .children(checked.map(|(square, checked)| div().flex().flex_none().h(px(20.)).items_center().child(mark(square, checked, cx))))
            .child(div().flex().flex_col().flex_1().min_w_0().gap(px(2.)).child(content))
            // Fits "Alt 9": a slot that grew with the focus would wrap the options anew and move the one being pressed.
            .when(at < 9, |row| row.child(div().flex().flex_none().h(px(20.)).min_w(px(40.)).items_center().justify_end().child(shortcut(at + 1, in_text && shortcuts, cx))))
            .children(ring)
            .into_any_element()
    }

    fn panel(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let index = self.answers.read(cx).index;
        let (reviewing, in_text) = (self.reviewing(cx), self.in_text(window, cx));
        let question = self.question(cx).cloned();
        let tokens = look(cx).tokens.clone();
        let (body, secondary) = (fade(tokens.foreground, 0.85), tokens.text_secondary);
        let mut rows: Vec<AnyElement> = Vec::new();
        let context = &self.asked.context;
        if !context.is_empty() && !reviewing && question.as_ref().is_none_or(|question| question.text != *context) {
            let color = if question.is_some() { secondary } else { body };
            rows.push(div().pt(px(2.)).text_color(color).child(Markdown::new("context", context.clone())).into_any_element());
        }
        if let Some(question) = &question {
            let heading = text(div(), 400, 14., 22.75).id("heading").track_focus(&self.heading).pt(px(2.)).pl(px(BESIDE)).text_color(body);
            rows.push(heading.child(Markdown::new(("question", index), question.text.clone())).into_any_element());
        }
        if reviewing {
            rows.push(text(div(), 400, 14., 20.).id("heading").track_focus(&self.heading).pt(px(2.)).pl(px(BESIDE)).text_color(body).child("Review your answers").into_any_element());
            let list = self.asked.questions.iter().enumerate().map(|(at, question)| {
                let summary = question.summary(&self.draft(question, cx));
                let said: Vec<String> = Some(summary).filter(|summary| !summary.is_empty()).into_iter().chain(self.answers.read(cx).files_of(at).map(|file| file.sized.name.clone())).collect();
                let said = if said.is_empty() { "Not answered".to_string() } else { said.join(", ") };
                div().child(text(div(), 400, 12., 16.).text_color(secondary).child(question.header.clone())).child(text(div(), 400, 14., 20.).data("tag", "dd").text_color(body).child(said))
            });
            let list: Vec<_> = list.collect();
            rows.push(div().flex().flex_col().gap(px(6.)).mt(px(6.)).mb(px(6.)).pl(px(BESIDE)).children(list).into_any_element());
            for (at, label) in ["Submit answers", "Cancel"].into_iter().enumerate() {
                rows.push(self.option(at, label.into(), None, text(div(), 500, 14., 20.).child(label), in_text, window, cx));
            }
        }
        if !self.answerable() {
            let words = format!("This question has fields Agent cannot show: {}. Decline it, or answer it where the agent runs.", self.asked.unsupported.join(", "));
            rows.push(text(div(), 400, 14., 20.).id("unsupported").role(Role::Alert).pt(px(6.)).pl(px(BESIDE)).text_color(body).child(words).into_any_element());
        }
        if let Some(question) = question.as_ref().filter(|question| self.answerable() && !question.choices.is_empty()) {
            let draft = self.draft(question, cx);
            let (muted, mono) = (tokens.surface_muted, look(cx).mono.clone());
            rows.push(div().h(px(6.)).into_any_element());
            for (at, choice) in question.choices.iter().enumerate() {
                let content = div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(text(div(), 500, 14., 20.).child(choice.label.clone()))
                    .when(!choice.description.is_empty(), |content| content.child(text(div(), 400, 11., 16.).text_color(secondary).child(choice.description.clone())))
                    .when(!choice.preview.is_empty(), |content| {
                        let preview = text(div(), 400, 12., 16.).id("preview").max_h(px(128.)).overflow_scroll().rounded(radius::SM).bg(muted).p(px(8.));
                        content.child(preview.font(mono.clone()).child(choice.preview.clone()))
                    });
                let checked = Some((question.kind == Kind::Multi, draft.picked.contains(&choice.value)));
                rows.push(self.option(at, choice.label.clone().into(), checked, content, in_text, window, cx));
            }
            if let Some(error) = self.errors.get(&index).filter(|_| question.typed.is_none()) {
                rows.push(text(div(), 400, 12., 16.).id("error").role(Role::Alert).pt(px(4.)).pl(px(BESIDE)).text_color(Self::danger(cx)).child(error.clone()).into_any_element());
            }
        }
        let tall = px(384.).min(window.viewport_size().height * 0.4);
        let area = ScrollArea::new(("options", index), gpui_kit::base::ScrollbarAxis::Vertical, pill::ground(cx))
            .name("Question and its options")
            .track_scroll(&self.scroll)
            .max_h(tall)
            .pl(px(4.))
            .pr(px(6.))
            .children(rows);
        // The options are a group named by their question; the rows themselves stay the area's own, which scrolls to them.
        let named = if reviewing { Some("Review your answers".into()) } else { question.as_ref().map(|question| SharedString::from(question.text.clone())) };
        div().id("choices").flex().flex_col().min_h_0().when_some(named, |group, name| group.role(Role::Group).aria_label(name)).child(area).into_any_element()
    }

    /// The field for typed text: the answer box, or a line for a value with a format.
    fn answer_field(&mut self, question: &Question, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (index, field, _) = self.field.as_ref()?;
        if let Field::Text(state) = field
            && self.width != self.hinted
        {
            let style = label::styled(window, look(cx).composer.clone(), 400, 14., look(cx).foreground);
            // The web's padding on both sides of the words.
            let hint = hint_in(self.hint, self.width - px(24.), &style, window);
            state.update(cx, |state, cx| state.set_placeholder(hint, window, cx));
            self.hinted = self.width;
        }
        let error = self.errors.get(index).cloned();
        let label: SharedString = if question.typed.as_ref() == Some(&question.id) { question.header.clone().into() } else { "Your own answer".into() };
        let clear = gpui_kit::transparent_black();
        let line = |input: Input| text(input.border_0().bg(clear).rounded(px(0.)), 400, 15., 22.).min_h(px(46.)).disabled(self.busy()).error(error.clone());
        let area = match field {
            Field::Text(state) => {
                let size = 14.;
                // With the engine's own 10 px beside the text and 8 over it, the web's 12 on every side. It breaks its lines
                // 10 px before the end of its room.
                let area = text(Textarea::new(state, label).fixed().border_0().bg(clear).rounded(px(0.)), 400, size, 22.75).px(px(2.)).py(px(0.));
                let area = area.min_h(px(62.)).max_h(px(168.)).disabled(self.busy()).error(error);
                let this = cx.entity().downgrade();
                let pastes = cx.listener(|this, _: &input::Paste, _, cx| {
                    if this.paste(cx) {
                        cx.stop_propagation();
                    }
                });
                div().capture_action(pastes).py(px(4.)).overflow_hidden().child(div().mr(px(-10.)).child(area)).on_prepaint(move |bounds, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if this.width != bounds.size.width {
                            this.width = bounds.size.width;
                            window.draw_again();
                            cx.defer_in(window, |_, _, cx| cx.notify());
                        }
                    });
                })
            }
            Field::Line(state) if question.secret => div().pb(px(4.)).child(line(Input::new(state, label)).description("Hidden as you type and never saved in the conversation.")),
            Field::Line(state) => div().pb(px(4.)).child(line(Input::new(state, label))),
            Field::Date(state) => {
                let field = text(DateField::new(state, label).border_0().bg(clear).rounded(px(0.)), 400, 15., 22.).min_h(px(46.)).disabled(self.busy()).error(error);
                div().pb(px(4.)).child(field)
            }
        };
        Some(area.into_any_element())
    }

    fn actions(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let answers = self.answers.read(cx);
        let (index, count, takes_files) = (answers.index, self.asked.questions.len(), answers.takes_files());
        let incomplete = answers.unfinished() == Some(index);
        let (busy, custom, editor, reviewing) = (self.busy(), self.custom(cx), self.is_editor(cx), self.reviewing(cx));
        let question = self.question(cx);
        let last = index + 1 >= count;
        let blocked = question.is_some_and(|question| question.missing(&self.draft(question, cx)));
        let primary = match (self.status, question) {
            (Status::Sent, _) => "Sent",
            (Status::Sending, _) => "Submitting...",
            (Status::Open, None) => "Accept",
            (Status::Open, Some(_)) if !last => "Next question",
            (Status::Open, Some(_)) if index > 0 => "Submit answers",
            (Status::Open, Some(_)) => "Submit answer",
        };
        let look = look(cx);
        let (front, back, danger) = (look.foreground, look.background, fade(look.danger, 0.9));
        let small = |id: &'static str, name: &'static str, glyph: &'static str, size: f32| {
            Button::new(id).size_of(Size::Sm).variant(Variant::Ghost).size(px(28.)).p(px(0.)).name(name).tooltip(name).icon(glyph, size).disabled(busy)
        };
        let left = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            .mr_auto()
            .when(custom, |row| {
                let name = "Attach files to answer";
                let button = small("attach", name, "paperclip", 16.).track_focus(&self.attach).tooltip(if takes_files { name } else { question_files::UNAVAILABLE });
                // It keeps the focus and says why it does nothing, so it is not the kit's disabled button.
                let button = if takes_files { button.data("chooser", "") } else { button.data("aria-disabled", "true") };
                let explains = !takes_files && (self.explains || self.attach.is_focused(window));
                row.child(button.on_click(cx.listener(move |this, _, _, cx| {
                    if takes_files {
                        this.pick_files(cx)
                    } else {
                        this.explains = true
                    }
                    cx.notify();
                })))
                .when(explains, |row| row.child(text(div(), 400, 12., 16.).max_w(px(256.)).text_color(look.text_secondary).child(question_files::UNAVAILABLE)))
            })
            .child(Button::new("decline").size_of(Size::Sm).variant(Variant::Ghost).label("Decline").disabled(busy).on_click(cx.listener(|this, _, _, cx| this.finish(decline(), NOT_DECLINED, cx))))
            .child(small("dismiss", "Dismiss question without answering", "close", 14.).on_click(cx.listener(|this, _, _, cx| this.finish(cancel(), NOT_DISMISSED, cx))))
            .when(custom, |row| {
                let (name, glyph) = if self.following { ("Return to the answer", "arrow-left") } else { ("Write a follow-up", "message-square-dashed") };
                row.child(small("follow", name, glyph, 16.).on_click(cx.listener(|this, _, window, cx| this.switch(window, cx))))
            });
        let controls = self.controls.clone().filter(|_| editor).map(|controls| controls(window, cx));
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(6.))
            .px(px(4.))
            .pt(px(4.))
            .child(left)
            .children(controls.map(|controls| div().id("controls").data("question-controls", "").flex().items_center().gap(px(4.)).child(controls)))
            .when(index > 0, |row| {
                row.child(
                    Button::new("previous")
                        .size_of(Size::Sm)
                        .variant(Variant::Secondary)
                        .label("Previous")
                        .disabled(busy)
                        .on_click(cx.listener(move |this, _, window, cx| this.show(index - 1, window, cx))),
                )
            })
            .when(self.answerable() && !reviewing, |row| {
                let shown = if primary.starts_with("Submit answer") { "Submit" } else { primary };
                let button =
                    Button::new("submit").size_of(Size::Sm).name(primary).child(shown).border_0().px(px(12.)).rounded_full().bg(front).text_color(back).disabled(busy || blocked || incomplete);
                row.child(button.on_click(cx.listener(move |this, _, window, cx| this.advance(last, window, cx))))
            })
            .when(editor && self.stops, |row| {
                let square = div().size(px(10.)).rounded(px(2.)).bg(gpui_kit::white());
                let stop = Button::new("stop").size_of(Size::Sm).name("Stop").tooltip("Stop generation").size(px(28.)).p(px(0.)).rounded_full().bg(danger).child(square).disabled(busy);
                row.child(stop.on_click(cx.listener(|_, _, _, cx| cx.emit(FormEvent::Stop))))
            })
    }

    fn files(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let answers = self.answers.read(cx);
        let (files, notice): (Vec<answers::File>, _) = (answers.files_of(answers.index).cloned().collect(), answers.notice.clone());
        let cards: Vec<AnyElement> = files
            .into_iter()
            .map(|file| {
                let (id, name) = (file.id, file.sized.name.clone());
                let (state, line): (file_card::State, SharedString) = match &file.state {
                    answers::State::Done => (file_card::State::Done, "Uploaded".into()),
                    answers::State::Uploading(percent) => (file_card::State::Uploading(*percent), format!("Uploading {percent}%").into()),
                    answers::State::Failed(problem) => (file_card::State::Failed, (*problem).into()),
                };
                let again = matches!(file.state, answers::State::Failed(problem) if problem != question_files::UNSUPPORTED);
                file_card::FileCard::new(("answer-file", id), name.clone())
                    .small()
                    .state(state)
                    .description(line)
                    .picture(file_card::picture(&file.sized, &file.source, cx))
                    .when(again, |card| {
                        card.action(format!("Upload {name} again"), "Upload again", "refresh-cw", cx.listener(move |this, _: &(), _, cx| this.answers.update(cx, |answers, cx| answers.retry(id, cx))))
                    })
                    .action(format!("Remove {name}"), "Remove", "close", cx.listener(move |this, _: &(), _, cx| this.answers.update(cx, |answers, cx| answers.remove(id, cx))))
                    .disabled(self.busy())
                    .into_any_element()
            })
            .collect();
        (!cards.is_empty() || notice.is_some()).then(|| {
            let list = div().flex().flex_wrap().gap(px(4.)).children(cards);
            let notice = notice.map(|notice| {
                let dismiss = Button::new("dismiss-notice").size_of(Size::Sm).variant(Variant::Ghost).label("Dismiss");
                let row = text(div(), 400, 12., 16.).id("notice").role(Role::Alert).flex().items_center().justify_between().gap(px(8.)).child(notice);
                row.child(dismiss.on_click(cx.listener(|this, _, _, cx| {
                    this.answers.update(cx, |answers, cx| {
                        answers.notice = None;
                        cx.notify();
                    })
                })))
            });
            div().id("answer-files").max_h(px(112.)).overflow_y_scroll().px(px(8.)).py(px(4.)).child(list).children(notice).into_any_element()
        })
    }
}

/// A radio or a checkbox mark. The options are buttons, not radios: an arrow key on a radio group picks, and a pick of a
/// single choice moves the form on.
fn mark(square: bool, checked: bool, cx: &App) -> Div {
    let look = look(cx);
    let box_ = div().flex().flex_none().size(px(16.)).items_center().justify_center().border_1().map(|mark| if square { mark.rounded(px(4.)) } else { mark.rounded_full() });
    if !checked {
        return box_.border_color(fade(look.foreground, 0.55)).bg(look.background);
    }
    let sign = if square { icon("check", 12.).into_any_element() } else { div().size(px(6.)).rounded_full().bg(look.control_glyph).into_any_element() };
    box_.border_color(look.control_on).bg(look.control_on).text_color(look.control_glyph).child(sign)
}

/// The key of an option: bare, or with the modifier a text field needs.
fn shortcut(digit: usize, modified: bool, cx: &App) -> Div {
    let look = look(cx);
    let keys = match (modified, MAC) {
        (false, _) => format!("{digit}"),
        (true, true) => format!("⌥{digit}"),
        (true, false) => format!("Alt {digit}"),
    };
    text(div(), 400, 12., 16.).flex().items_center().h(px(20.)).px(px(4.)).rounded(px(4.)).bg(fade(look.foreground, 0.07)).font_features(tabular()).child(keys)
}

impl Render for QuestionForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // An option that takes the focus comes into sight, as in a browser.
        let stands = self.options.iter().position(|option| option.is_focused(window));
        if stands != self.stood {
            self.stood = stands;
            if let Some(at) = stands.filter(|at| !self.option_shows(*at)) {
                self.scroll.scroll_to_item(self.option_child(at));
            }
        }
        let answers = self.answers.read(cx);
        let (index, collapsed, count) = (answers.index, answers.collapsed, self.asked.questions.len());
        if let Some(next) = self.next.take() {
            // The next question's field or options take the focus the last one's had; a field never hands it to an option,
            // where a second Enter would pick one.
            let picked = self.question(cx).and_then(|question| {
                let draft = self.draft(question, cx);
                question.choices.iter().position(|choice| draft.picked.contains(&choice.value))
            });
            let option = (next == Next::Options || self.reviewing(cx)).then(|| self.options.get(picked.unwrap_or(0))).flatten().cloned();
            let field = self.field.as_ref().map(|(_, field, _)| field.focus(cx));
            let to = option.or(field).unwrap_or_else(|| self.heading.clone());
            window.defer(cx, move |window, cx| to.focus(window, cx));
        }
        let question = self.question(cx).cloned();
        let reviewing = self.reviewing(cx);
        let header: SharedString = match &question {
            Some(question) => question.header.clone().into(),
            None if reviewing => "Review".into(),
            None if self.answerable() => "Confirm".into(),
            None => "Question".into(),
        };
        let typed = question.as_ref().filter(|question| question.typed.is_some() && self.answerable());
        let custom = self.custom(cx);
        let mut answer: Vec<AnyElement> = Vec::new();
        if custom {
            answer.extend(self.files(cx));
        }
        if let Some(question) = typed {
            answer.extend(self.answer_field(question, window, cx));
        }
        if let Some(question) = question.as_ref().filter(|question| !self.draft(question, cx).aside.is_empty()) {
            let (restored, busy, tokens) = (question.clone(), self.busy(), look(cx));
            let link = div()
                .id("restore")
                .role(Role::Button)
                .aria_label("Use it instead")
                .cursor_pointer()
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .text_color(tokens.foreground)
                .underline()
                .child("Use it instead");
            let row = text(div(), 400, 12., 16.).flex().gap(px(4.)).px(px(12.)).pb(px(4.)).text_color(tokens.text_secondary).child("Your typed text was set aside.");
            answer.push(
                row.child(link.on_click(cx.listener(move |this, _, window, cx| {
                    if busy {
                        return;
                    }
                    let mut draft = this.draft(&restored, cx);
                    draft.restore();
                    this.change(&restored, draft, cx);
                    this.follow(window, cx);
                })))
                .into_any_element(),
            );
        }
        if let Some(failure) = &self.failure {
            answer.push(text(div(), 400, 12., 16.).id("failure").role(Role::Alert).px(px(12.)).pb(px(8.)).text_color(Self::danger(cx)).child(failure.clone()).into_any_element());
        }
        answer.push(self.actions(window, cx).into_any_element());

        let boxed = typed.is_some();
        let toggle = if collapsed { "Show the question and its options" } else { "Hide the question and its options" };
        let view = cx.entity();
        let mut card = pill::Pill::new("question", header)
            .icon("message-circle")
            .wide()
            .open(!collapsed)
            .tooltip(toggle)
            .detail(question.as_ref().filter(|_| collapsed).map(|question| question.text.clone()))
            .count((count > 1 && !reviewing).then(|| format!("{}/{count}", index + 1)))
            .on_toggle(move |_, cx| view.update(cx, |form, cx| form.toggle(cx)))
            .child(self.panel(window, cx));
        let mut entry = None;
        if boxed {
            let look = look(cx);
            let focused = self.focus.contains_focused(window, cx);
            let border = if focused { fade(look.foreground, 0.25) } else { look.composer_outline };
            let surface = crate::look::glass(div(), cx).relative().rounded(radius::XL2).border_1().border_color(border).px(px(4.)).pt(px(4.)).pb(px(8.));
            entry = Some(surface.when(focused && look.choice.high_contrast, |surface| surface.child(focus_ring(radius::XL2, 1., 0., cx).border_color(look.system_accent))).children(answer));
        } else {
            card = card.children(answer);
        }
        let (reviewing, many) = (self.reviewing(cx), self.asked.questions.len() > 1);
        let shown = if reviewing { "review".to_string() } else { self.question(cx).map(|question| question.id.clone()).unwrap_or_default() };
        let place = many.then(|| {
            let words = if reviewing { "Review your answers".into() } else { format!("Question {} of {}", self.answers.read(cx).index + 1, self.asked.questions.len()) };
            div().id("place").role(Role::Status).data("aria-live", "polite").absolute().size(px(1.)).overflow_hidden().opacity(0.).child(words)
        });
        let this = cx.weak_entity();
        div()
            .id("question-form")
            .data("question-form", "")
            .data("question", shown)
            .track_focus(&self.focus)
            .role(Role::Region)
            .aria_label("Question from the agent")
            .flex()
            .flex_col()
            .flex_none()
            .w(relative(1.))
            .text_color(look(cx).foreground)
            .relative()
            .on_prepaint(move |bounds, _, cx| drop(this.update(cx, |this, _| this.place = bounds)))
            .children(place)
            .child(div().flex().flex_col().when(boxed, |card| card.mb(px(8.))).child(card))
            .children(entry)
    }
}

/// How the form's answers go to an agent that asked over the host.
pub fn to_host(session: String, request: Value) -> Send {
    Rc::new(move |value, cx| {
        let (session, request) = (session.clone(), request.clone());
        host::call(move |app| async move { ade_host::ipc::answer(app.state(), session, request, value).await }, cx)
    })
}
