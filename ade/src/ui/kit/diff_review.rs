//! `@rokartur/ui/diff-review`.
// shortcut: a stand-in with the names of the control that k3 writes, so that its callers build; on a merge theirs stays.

mod model;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, EventEmitter, FocusHandle, Focusable, SharedString, Window, div};

pub use model::*;

pub struct Options {
    pub read_only: bool,
    pub comments: bool,
    pub author: Author,
    pub large: usize,
    pub bare: bool,
    pub title: SharedString,
    pub empty: (SharedString, SharedString),
    pub blue_orange: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            read_only: false,
            comments: true,
            author: Author { name: "You".into(), image: None },
            large: 400,
            bare: false,
            title: "Changes".into(),
            empty: ("No changes yet".into(), "Files the agent edits show up here for review.".into()),
            blue_orange: false,
        }
    }
}

type Slot = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;
type Strip = Rc<dyn Fn(&Rc<File>, Option<usize>, bool, &mut Window, &mut App) -> AnyElement>;

#[derive(Clone, Default)]
pub struct Slots {
    pub tools: Option<Slot>,
    pub sidebar: Option<Slot>,
    pub above: Option<Slot>,
    pub strip: Option<Strip>,
}

#[derive(Clone, Default, PartialEq)]
pub struct Marks {
    pub needle: SharedString,
    pub current: Option<Match>,
    pub whitespace: bool,
    pub written: HashMap<SharedString, HashSet<usize>>,
}

#[derive(Clone, Debug)]
pub enum Event {
    Comments(Vec<DiffComment>),
    View(View),
    File(SharedString),
}

pub struct DiffReview {
    options: Options,
    slots: Slots,
    files: Vec<Rc<File>>,
    focus: FocusHandle,
}

impl EventEmitter<Event> for DiffReview {}

impl Focusable for DiffReview {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DiffReview {
    pub fn new(options: Options, cx: &mut Context<DiffReview>) -> DiffReview {
        DiffReview { options, slots: Slots::default(), files: Vec::new(), focus: cx.focus_handle() }
    }

    pub fn files(&self) -> &[Rc<File>] {
        &self.files
    }

    pub fn set_options(&mut self, change: impl FnOnce(&mut Options), cx: &mut Context<DiffReview>) {
        change(&mut self.options);
        cx.notify();
    }

    pub fn set_slots(&mut self, slots: Slots, cx: &mut Context<DiffReview>) {
        self.slots = slots;
        cx.notify();
    }

    pub fn set_marks(&mut self, _: Marks, _: &mut Context<DiffReview>) {}

    pub fn set_view(&mut self, _: Option<View>, _: &mut Context<DiffReview>) {}

    pub fn set_files(&mut self, given: Vec<DiffFile>, cx: &mut Context<DiffReview>) {
        self.files = files(&given);
        cx.notify();
    }

    pub fn set_comments(&mut self, _: Vec<DiffComment>, _: &mut Context<DiffReview>) {}

    pub fn select_file(&mut self, _: &SharedString, _: &mut Context<DiffReview>) {}
}

impl Render for DiffReview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<DiffReview>) -> impl IntoElement {
        let mut rows = Vec::new();
        for slot in [&self.slots.tools, &self.slots.sidebar, &self.slots.above].into_iter().flatten() {
            rows.push(slot(window, cx));
        }
        for file in &self.files {
            if let Some(strip) = &self.slots.strip {
                rows.push(strip(file, None, true, window, cx));
            }
            rows.push(div().child(file.path.clone()).into_any_element());
        }
        div().track_focus(&self.focus).children(rows)
    }
}
