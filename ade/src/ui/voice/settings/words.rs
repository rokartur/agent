//! The words dictation should spell the user's way (`settings-speech-dictionary.tsx`): the user's own on the Voice page,
//! and a project's.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Role, SharedString, Subscription, Window, div, px};

use super::parts::{alert, line, small};
use crate::i18n::{tr, tr_with};
use crate::look::{look, text};
use crate::storage;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::Input;
use crate::ui::voice::dictionary::{Term, checked, dictionary, dictionary_key};

const MOST: usize = 100;

pub struct Words {
    project: Option<String>,
    words: Vec<Term>,
    term: Entity<InputState>,
    aliases: Entity<InputState>,
    /// The entry the fields change; None while they make a new one.
    edit: Option<Term>,
    pub(super) problem: SharedString,
    _typed: [Subscription; 2],
}

pub fn speech_dictionary(project: Option<String>, window: &mut Window, cx: &mut App) -> AnyElement {
    let key = SharedString::from(format!("dictionary {}", project.as_deref().unwrap_or_default()));
    window.use_keyed_state(key, cx, |window, cx| Words::new(project, window, cx)).into_any_element()
}

impl Words {
    pub fn new(project: Option<String>, window: &mut Window, cx: &mut Context<Words>) -> Words {
        let [term, aliases] = [(); 2].map(|()| cx.new(|cx| InputState::new(window, cx)));
        let typed = [&term, &aliases].map(|field| {
            cx.subscribe_in(field, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            })
        });
        Words { words: dictionary(project.as_deref(), cx), project, term, aliases, edit: None, problem: SharedString::default(), _typed: typed }
    }

    fn fill(&mut self, entry: Option<Term>, window: &mut Window, cx: &mut Context<Words>) {
        let (term, aliases) = entry.as_ref().map(|entry| (entry.term.as_str(), entry.aliases.join(", "))).unwrap_or_default();
        self.write(term, &aliases, window, cx);
        (self.edit, self.problem) = (entry, SharedString::default());
        cx.notify();
    }

    pub fn write(&mut self, term: &str, aliases: &str, window: &mut Window, cx: &mut Context<Words>) {
        self.term.update(cx, |field, cx| field.set_value(term.to_string(), window, cx));
        self.aliases.update(cx, |field, cx| field.set_value(aliases.to_string(), window, cx));
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Words>) {
        let term = self.term.read(cx).value().to_string();
        if term.trim().is_empty() {
            return;
        }
        let aliases = self.aliases.read(cx).value();
        let aliases = if aliases.trim().is_empty() { Vec::new() } else { aliases.split(',').map(str::to_string).collect() };
        let entry = Term { term, aliases };
        let mut next = self.words.clone();
        match self.edit.as_ref().and_then(|edit| next.iter().position(|word| word == edit)) {
            Some(at) => next[at] = entry,
            None => next.push(entry),
        }
        self.save(next, window, cx);
    }

    fn save(&mut self, next: Vec<Term>, window: &mut Window, cx: &mut Context<Words>) {
        cx.notify();
        if next.len() > MOST {
            self.problem = tr("A dictionary holds at most 100 entries.", cx);
            return;
        }
        let Some(next) = checked(next) else {
            self.problem = tr("Use unique spellings up to 50 characters each and at most 8 aliases per term.", cx);
            return;
        };
        let project = self.project.as_deref();
        let current = dictionary(project, cx);
        if current != self.words {
            (self.words, self.edit) = (current, None);
            self.problem = tr("The dictionary changed in another window. Check the entries and try again.", cx);
            return;
        }
        storage::save(&dictionary_key(project), &next, cx);
        self.words = next;
        self.fill(None, window, cx);
    }

    fn entry(&self, word: &Term, cx: &mut Context<Words>) -> impl IntoElement {
        let (edited, removed) = (word.clone(), word.clone());
        let secondary = look(cx).text_secondary;
        let name = gpui_kit::base::Button::new("edit")
            .accessibility_label(tr_with("Edit spelling {term}", &[("term", &word.term)], cx))
            .flex()
            .flex_wrap()
            .min_w_0()
            .flex_1()
            .gap_x(px(4.))
            .hover(|name| name.underline())
            .child(word.term.clone())
            .children((!word.aliases.is_empty()).then(|| div().text_color(secondary).child(word.aliases.join(", "))))
            .on_click(cx.listener(move |this, _, window, cx| this.fill(Some(edited.clone()), window, cx)));
        let remove = Button::new("remove").size_of(Size::Sm).variant(Variant::Ghost).label(tr("Remove", cx)).name(tr_with("Remove spelling {term}", &[("term", &word.term)], cx)).on_click(
            cx.listener(move |this, _, window, cx| {
                let next = this.words.iter().filter(|word| **word != removed).cloned().collect();
                this.save(next, window, cx);
            }),
        );
        text(div(), 400, 14., 20.).id(SharedString::from(word.term.clone())).role(Role::ListItem).flex().items_center().gap(px(8.)).child(name).child(remove)
    }
}

impl Render for Words {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Words>) -> impl IntoElement {
        let title = tr(if self.project.is_some() { "Project dictionary" } else { "Your dictionary" }, cx);
        let empty = self.term.read(cx).value().trim().is_empty();
        let editing = self.edit.is_some();
        let form = div()
            .flex()
            .flex_wrap()
            .items_end()
            .gap(px(8.))
            // A browser's field is twenty letters wide, or as wide as its label.
            .child(div().min_w(px(182.)).child(Input::new(&self.term, tr("Preferred spelling", cx)).labelled()))
            .child(div().min_w(px(182.)).child(Input::new(&self.aliases, tr("Aliases, separated by commas", cx)).labelled()))
            .child(Button::new("save").label(tr(if editing { "Save" } else { "Add" }, cx)).disabled(empty).on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))))
            .children(editing.then(|| Button::new("cancel").variant(Variant::Ghost).label(tr("Cancel", cx)).on_click(cx.listener(|this, _, window, cx| this.fill(None, window, cx)))));
        let entries: Vec<_> = self.words.clone().iter().map(|word| self.entry(word, cx).into_any_element()).collect();
        div()
            .id("dictionary")
            .role(Role::Region)
            .aria_label(title.clone())
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(line(format!("{title} · {}/{MOST}", self.words.len())).font_weight(gpui_kit::FontWeight::MEDIUM).id("title").role(Role::Heading).aria_level(3))
            .children(self.project.clone().map(|project| small(project, cx)))
            .child(small(tr("Dictation uses up to 100 terms on this device, with project spellings first.", cx), cx))
            .child(form)
            .children((!self.problem.is_empty()).then(|| alert("problem", self.problem.clone(), cx)))
            .child(div().id("words").role(Role::List).max_h(px(256.)).overflow_y_scroll().children(entries))
    }
}
