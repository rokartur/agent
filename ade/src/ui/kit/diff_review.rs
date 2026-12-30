//! `@rokartur/ui/diff-review`: the changes of many files in one list, to read, comment on line by line and accept or
//! reject. Only what is in view is laid out, so a diff of a hundred thousand lines scrolls as a small one does.
//!
//! ```ignore
//! let review = cx.new(|cx| DiffReview::new(Options { read_only: true, ..Options::default() }, cx));
//! review.update(cx, |review, cx| review.set_files(parse_git_patch(&patch), cx));
//! cx.subscribe(&review, |this, _, event: &Event, cx| …);
//! ```

mod block;
mod draw;
mod model;
mod moves;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::input::{self, InputEvent, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding, KeyDownEvent, ListAlignment, ListOffset, ListState, Pixels, ScrollHandle, SharedString,
    Subscription, Task, WeakEntity, Window, px,
};

use super::code_lines::{Press, Spot};
use super::motion::Glide;
use crate::highlight::Highlighted;
use crate::look::{duration, look};
use block::Block;
pub use model::{Author, Column, DiffComment, DiffFile, File, Hunk, Lines, Match, Row, Side, Status, Target, View, find, is_test_file, parse_git_patch, parse_patch, plural, relocate};
use model::{Edge, Gap, files, gaps, positions, target};
use moves::{Sway, Turn};

/// Files with more changed lines than this wait for "Load diff".
const LARGE: usize = 400;
/// So many lines more with each press on a gap's arrow.
const STEP: usize = 20;
/// The long list is cut into parts of so many lines.
const CHUNK: usize = 80;
/// How long a deleted comment can be brought back.
const UNDO: Duration = Duration::from_secs(6);

pub type Picks = fn(&File) -> bool;

const CONTEXT: &str = "DiffReview";

/// The window's own copy cuts the blanks at the ends, which are part of a line of source: here the key is the review's.
pub fn install(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(if cfg!(target_os = "macos") { "cmd-c" } else { "ctrl-c" }, input::Copy, Some(CONTEXT))]);
}

pub struct Options {
    /// Comments only: nothing is accepted or rejected.
    pub read_only: bool,
    /// Whether lines can be commented on.
    pub comments: bool,
    pub author: Author,
    pub large: usize,
    /// The caller's own strip says what a file is: neither its header nor the gaps show.
    pub bare: bool,
    /// Files start closed.
    pub folded: bool,
    /// The toolbar has the title alone.
    pub plain: bool,
    /// As the diff of the right panel, after T3 Code: the caller draws the toolbar and the file tree itself, the layout
    /// is as it was chosen in any room, the strip of a file goes into its header, and a change has no header.
    pub alone: bool,
    pub title: SharedString,
    pub empty: (SharedString, SharedString),
    /// Added lines blue and removed ones orange, for whom green and red are one color.
    pub blue_orange: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            read_only: false,
            comments: true,
            author: Author { name: "You".into(), image: None },
            large: LARGE,
            bare: false,
            folded: false,
            plain: false,
            alone: false,
            title: "Changes".into(),
            empty: ("No changes yet".into(), "Files the agent edits show up here for review.".into()),
            blue_orange: false,
        }
    }
}

/// Draws over a file, or over one of its changes; `bool` is whether the file is open.
type Strip = Rc<dyn Fn(&Rc<File>, Option<usize>, bool, &mut Window, &mut App) -> AnyElement>;

/// Draws beside the field of a comment, as a microphone.
type Beside = Rc<dyn Fn(&Entity<TextareaState>, &mut Window, &mut App) -> Option<AnyElement>>;

/// What the caller draws in the review's places.
#[derive(Clone, Default)]
pub struct Slots {
    pub strip: Option<Strip>,
    /// Which files show something else than their changes, as a picture's two versions, and what.
    pub instead: Option<(Picks, Strip)>,
    pub microphone: Option<Beside>,
}

/// What is shown over the lines from outside.
#[derive(Clone, Default, PartialEq)]
pub struct Marks {
    /// What "Find in diff" looks for, and which one it stands at.
    pub needle: SharedString,
    pub current: Option<Match>,
    /// Shows tabs and the blanks at a line's end.
    pub whitespace: bool,
    /// The lines the agent wrote, by file.
    pub written: HashMap<SharedString, HashSet<usize>>,
}

#[derive(Clone, Debug)]
pub enum Event {
    Comments(Vec<DiffComment>),
    View(View),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Decision {
    Accepted,
    Rejected,
}

/// How far a file is decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Progress {
    Pending,
    Partial,
    Done(Decision),
}

/// What the changes one press decided were before it.
type Undo = Vec<(SharedString, Option<Decision>)>;

/// Lines chosen in a block to comment on, from the one where that began to the one it reached.
#[derive(Clone, Debug, PartialEq)]
struct Draft {
    block: SharedString,
    column: Column,
    anchor: usize,
    focus: usize,
    /// The comment that is edited.
    edits: Option<String>,
}

type DraftKey = (SharedString, Column, usize, usize);

impl Draft {
    fn range(&self) -> Range<usize> {
        self.anchor.min(self.focus)..self.anchor.max(self.focus) + 1
    }

    fn key(&self) -> DraftKey {
        let range = self.range();
        (self.block.clone(), self.column, range.start, range.end - 1)
    }
}

struct Composer {
    text: Entity<TextareaState>,
    target: Target,
    _heard: Subscription,
}

struct Deleted {
    comment: DiffComment,
    at: usize,
    /// How the row that offers to undo it comes and goes. None with reduced motion.
    sway: Option<Sway>,
    _gone: Task<()>,
}

/// One entry of the list.
#[derive(Clone)]
enum Item {
    Strip(usize, Option<usize>),
    Header(usize),
    Stale(usize),
    Note(usize),
    /// What the caller shows of a file.
    Instead(usize),
    /// The bar over change `1`, or after the last one, that stands for lines which are not shown.
    Gap(usize, usize),
    Hunk(usize, usize),
    Lines(Rc<Block>, Range<usize>),
    /// The comments on a row.
    Thread(Rc<Block>, usize),
    /// Entries that are coming or going.
    Turn(Rc<Turn>),
    End,
}

impl PartialEq for Item {
    fn eq(&self, other: &Item) -> bool {
        match (self, other) {
            (Item::Strip(a, b), Item::Strip(c, d)) => (a, b) == (c, d),
            (Item::Header(a), Item::Header(b)) | (Item::Stale(a), Item::Stale(b)) | (Item::Note(a), Item::Note(b)) | (Item::Instead(a), Item::Instead(b)) => a == b,
            (Item::Gap(a, b), Item::Gap(c, d)) | (Item::Hunk(a, b), Item::Hunk(c, d)) => (a, b) == (c, d),
            (Item::Lines(a, b), Item::Lines(c, d)) => Rc::ptr_eq(a, c) && b == d,
            (Item::Thread(a, b), Item::Thread(c, d)) => Rc::ptr_eq(a, c) && b == d,
            (Item::Turn(a), Item::Turn(b)) => Rc::ptr_eq(a, b),
            (Item::End, Item::End) => true,
            _ => false,
        }
    }
}

impl Item {
    /// The file and the change it belongs to.
    fn place(&self) -> Option<(usize, Option<usize>)> {
        match self {
            Item::Strip(file, hunk) => Some((*file, *hunk)),
            Item::Header(file) | Item::Stale(file) | Item::Note(file) | Item::Instead(file) | Item::Gap(file, _) => Some((*file, None)),
            Item::Hunk(file, hunk) => Some((*file, Some(*hunk))),
            Item::Lines(block, _) | Item::Thread(block, _) => Some((block.at, block.hunk)),
            Item::Turn(turn) => turn.items[0].place(),
            Item::End => None,
        }
    }
}

/// What the keyboard goes to with a file or a change.
type Ids = HashMap<SharedString, FocusHandle>;

pub struct DiffReview {
    this: WeakEntity<DiffReview>,
    options: Options,
    slots: Slots,
    marks: Marks,
    given: Vec<DiffFile>,
    files: Vec<Rc<File>>,
    decisions: HashMap<SharedString, Decision>,
    /// When the last of them was made or taken back.
    decided: Option<std::time::Instant>,
    history: Vec<Undo>,
    comments: Vec<DiffComment>,
    deleted: Vec<Deleted>,
    /// Folded threads, by their first comment.
    folded: HashSet<String>,
    draft: Option<Draft>,
    /// What was written and not sent.
    texts: HashMap<DraftKey, String>,
    composer: Option<Composer>,
    /// Where the line is that the composer stands at.
    spot: Spot,
    /// The person's choice: None fits the layout to the room.
    chosen: Option<View>,
    wrap: bool,
    hide_whitespace: bool,
    /// The change at which the keys act.
    current: Option<SharedString>,
    top_file: Option<SharedString>,
    /// Files and decided changes a person opened or closed.
    open: HashMap<SharedString, bool>,
    loaded: HashSet<SharedString>,
    /// Lines shown under the upper edge of a gap, and over its lower one: so many with each press.
    shown: HashMap<(SharedString, usize), [Vec<usize>; 2]>,
    closed_folders: HashSet<String>,
    list: ListState,
    items: Rc<Vec<Item>>,
    layout: View,
    changed: bool,
    blocks: HashMap<SharedString, Rc<Block>>,
    colors: HashMap<SharedString, [Option<Entity<Highlighted>>; 2]>,
    /// How far each part of a block is scrolled sideways.
    scrolls: HashMap<(SharedString, usize), ScrollHandle>,
    /// A found place, by its block, row and bytes, that is still to be brought into view along its line.
    sideways: Option<(SharedString, usize, Range<usize>)>,
    focus: FocusHandle,
    tree_focus: FocusHandle,
    line_focus: Ids,
    /// The line of each block that has the keyboard.
    lines: HashMap<SharedString, (Column, usize)>,
    dragging: bool,
    /// The entries that nothing turns, and what they are called.
    settled: Vec<Item>,
    keys: Vec<SharedString>,
    /// Whether the next change of the entries is one that a person sees move.
    moves: bool,
    turns: Vec<Rc<Turn>>,
    /// The thread that folds, by its first comment.
    folding: Option<(String, Sway)>,
    /// The entry it scrolls to, how far down that is, and the way there.
    glide: Option<(ListOffset, Pixels, Glide)>,
    /// The width of the list, and whether its lines wrap: the heights of its entries are guessed for these.
    pane: Pixels,
    wraps: bool,
    /// How wide it was drawn.
    room: Rc<Cell<Pixels>>,
    /// The width of a digit.
    digits: Cell<Pixels>,
    /// Counts the times the lines were laid out another way.
    switched: usize,
    _clock: Task<()>,
    /// To be scrolled to once the list has its item.
    goal: Option<Goal>,
}

#[derive(Clone, Debug, PartialEq)]
enum Goal {
    File(SharedString),
    Hunk(SharedString),
    Line {
        block: SharedString,
        row: usize,
        center: bool,
    },
    /// The change stays this far under the list's top.
    Keep(SharedString, Pixels),
    /// So does the line of a file, on either of its sides.
    KeepLine {
        file: SharedString,
        side: Side,
        line: usize,
        under: Pixels,
    },
}

impl EventEmitter<Event> for DiffReview {}

impl Focusable for DiffReview {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DiffReview {
    pub fn new(options: Options, cx: &mut Context<DiffReview>) -> DiffReview {
        let list = ListState::new(0, ListAlignment::Top, draw::OVERDRAW);
        let this = cx.weak_entity();
        list.set_scroll_handler(move |_, _, cx| {
            let this = this.clone();
            cx.defer(move |cx| drop(this.update(cx, |this, cx| this.scrolled(cx))));
        });
        // "5m ago" goes on.
        let clock = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(30)).await;
                let told = this.update(cx, |this: &mut DiffReview, cx| {
                    if !this.comments.is_empty() {
                        cx.notify();
                    }
                });
                if told.is_err() {
                    return;
                }
            }
        });
        DiffReview {
            this: cx.weak_entity(),
            options,
            slots: Slots::default(),
            marks: Marks::default(),
            given: Vec::new(),
            files: Vec::new(),
            decisions: HashMap::new(),
            decided: None,
            history: Vec::new(),
            comments: Vec::new(),
            deleted: Vec::new(),
            folded: HashSet::new(),
            draft: None,
            texts: HashMap::new(),
            composer: None,
            spot: Rc::default(),
            chosen: None,
            wrap: false,
            hide_whitespace: false,
            current: None,
            top_file: None,
            open: HashMap::new(),
            loaded: HashSet::new(),
            shown: HashMap::new(),
            closed_folders: HashSet::new(),
            list,
            items: Rc::default(),
            layout: View::Unified,
            changed: true,
            blocks: HashMap::new(),
            colors: HashMap::new(),
            scrolls: HashMap::new(),
            sideways: None,
            focus: cx.focus_handle(),
            tree_focus: cx.focus_handle(),
            line_focus: HashMap::new(),
            lines: HashMap::new(),
            dragging: false,
            settled: Vec::new(),
            keys: Vec::new(),
            moves: false,
            turns: Vec::new(),
            folding: None,
            glide: None,
            pane: px(0.),
            wraps: false,
            room: Rc::default(),
            digits: Cell::default(),
            switched: 0,
            _clock: clock,
            goal: None,
        }
    }

    pub fn files(&self) -> &[Rc<File>] {
        &self.files
    }

    pub fn set_options(&mut self, change: impl FnOnce(&mut Options), cx: &mut Context<DiffReview>) {
        change(&mut self.options);
        self.redraw(cx);
    }

    pub fn set_slots(&mut self, slots: Slots, cx: &mut Context<DiffReview>) {
        self.slots = slots;
        self.redraw(cx);
    }

    pub fn set_marks(&mut self, marks: Marks, cx: &mut Context<DiffReview>) {
        if self.marks == marks {
            return;
        }
        let moved = marks.current.clone().filter(|_| self.marks.current != marks.current);
        self.marks = marks;
        if let Some(found) = moved {
            self.show(&found);
        }
        cx.notify();
    }

    /// The layout a person chose; None fits it to the room.
    pub fn set_view(&mut self, view: Option<View>, cx: &mut Context<DiffReview>) {
        if self.chosen != view {
            self.keep_in_place();
            self.chosen = view;
            cx.notify();
        }
    }

    pub fn set_files(&mut self, given: Vec<DiffFile>, cx: &mut Context<DiffReview>) {
        if given == self.given {
            return;
        }
        let grows = given.iter().any(|file| file.streaming) && self.list.max_offset_for_scrollbar().y + self.list.scroll_px_offset_for_scrollbar().y < px(48.);
        // A file that is the same keeps its rows, and with them what was laid out of it.
        let mut kept: HashMap<SharedString, (DiffFile, Rc<File>)> = self.files.iter().zip(std::mem::take(&mut self.given)).map(|(file, given)| (file.id.clone(), (given, file.clone()))).collect();
        let old: HashMap<_, _> = kept.iter().map(|(id, (_, file))| (id.clone(), file.clone())).collect();
        // What comes in is seen to come; what is gone cannot be drawn anymore.
        self.moves = true;
        self.settled.clear();
        self.turns.clear();
        self.files = files(&given, |id, file| kept.remove(id).filter(|(given, _)| given == file).map(|(_, file)| file));
        self.given = given;
        for file in &self.files.clone() {
            if old.get(&file.id).is_some_and(|old| !Rc::ptr_eq(old, file)) {
                self.color(file, false, cx);
            }
        }
        let ids: HashSet<_> = self.files.iter().map(|file| file.id.clone()).collect();
        self.colors.retain(|id, _| ids.contains(id));
        self.blocks.retain(|_, block| self.files.get(block.at).is_some_and(|file| Rc::ptr_eq(file, &block.file)));
        if self.current.as_ref().is_some_and(|current| self.unit(current).is_none()) {
            self.current = None;
        }
        self.redraw(cx);
        if grows {
            self.list.scroll_to_end();
        }
    }

    pub fn set_comments(&mut self, comments: Vec<DiffComment>, cx: &mut Context<DiffReview>) {
        if self.comments != comments {
            self.moves = true;
            self.comments = comments;
            self.redraw(cx);
        }
    }

    /// Brings a file to the top of the list.
    pub fn select_file(&mut self, id: &SharedString, cx: &mut Context<DiffReview>) {
        let Some(file) = self.files.iter().find(|file| file.id == *id).cloned() else { return };
        let units = file.units();
        self.current = units.iter().find(|unit| !self.decisions.contains_key(*unit)).or(units.first()).cloned();
        self.goal = Some(Goal::File(id.clone()));
        cx.notify();
    }

    /// Opens a file and brings one of its lines to the middle of the list.
    fn show(&mut self, found: &Match) {
        let Some((at, file)) = self.files.iter().enumerate().find(|(_, file)| file.id == found.file) else { return };
        self.open.insert(file.id.clone(), true);
        self.loaded.insert(file.id.clone());
        let hunk = file.hunks[found.hunk].id.clone();
        if self.decisions.contains_key(&hunk) {
            self.open.insert(hunk, true);
        }
        let block = self.block(at, found.hunk);
        let row = block.shown_at(found.row);
        self.goal = Some(Goal::Line { block: block.id.clone(), row, center: true });
        self.sideways = Some((block.id.clone(), row, found.range.clone()));
        self.changed = true;
    }

    /// Opens or closes a file, or a change that was decided.
    pub fn set_open(&mut self, id: &SharedString, open: bool, cx: &mut Context<DiffReview>) {
        self.moves = true;
        self.open.insert(id.clone(), open);
        self.redraw(cx);
    }

    /// The layout that was chosen, which the list follows once it is drawn again.
    pub fn layout(&self) -> View {
        self.chosen.unwrap_or(self.layout)
    }

    pub fn is_wrapped(&self) -> bool {
        self.wrap
    }

    pub fn wrap(&mut self, wrap: bool, cx: &mut Context<DiffReview>) {
        self.keep_in_place();
        self.wrap = wrap;
        self.switched += 1;
        self.redraw(cx);
    }

    /// Whether no file shows its changes.
    pub fn all_closed(&self) -> bool {
        !self.files.iter().any(|file| self.is_open(file))
    }

    pub fn open_all(&mut self, open: bool, cx: &mut Context<DiffReview>) {
        self.open.extend(self.files.iter().map(|file| (file.id.clone(), open)));
        self.redraw(cx);
    }

    /// Added and removed lines of all files.
    pub fn totals(&self) -> (usize, usize) {
        self.files.iter().fold((0, 0), |(added, removed), file| (added + file.added, removed + file.removed))
    }

    /// A person chose a layout in the toolbar.
    pub fn choose_view(&mut self, view: View, cx: &mut Context<DiffReview>) {
        if self.layout != view {
            self.set_view(Some(view), cx);
            self.switched += 1;
            cx.emit(Event::View(view));
        }
    }

    /// The keys act at this change from now on.
    fn choose(&mut self, hunk: &SharedString, cx: &mut Context<DiffReview>) {
        if self.current.as_ref() != Some(hunk) {
            self.current = Some(hunk.clone());
            cx.notify();
        }
    }

    fn redraw(&mut self, cx: &mut Context<DiffReview>) {
        self.changed = true;
        cx.notify();
    }

    // The list.

    fn is_open(&self, file: &File) -> bool {
        self.open.get(&file.id).copied().unwrap_or(!self.options.folded && file.status != Status::Deleted && (file.streaming || self.progress(file) == Progress::Pending))
    }

    /// What is said instead of its lines.
    fn note(&self, file: &File) -> Option<String> {
        let changed = file.added + file.removed;
        Some(match file.status {
            _ if file.binary => "Binary file not shown".into(),
            Status::Renamed if file.hunks.is_empty() => "Renamed without changes".into(),
            _ if file.hunks.is_empty() && file.streaming => return None,
            Status::Added if file.hunks.is_empty() => "Empty file".into(),
            _ if file.hunks.is_empty() => "No changes to show".into(),
            _ if self.is_large(file) => format!("Large diff · {}", plural(changed, "changed line")),
            _ => return None,
        })
    }

    fn is_large(&self, file: &File) -> bool {
        file.added + file.removed > self.options.large && !self.loaded.contains(&file.id)
    }

    fn block(&mut self, at: usize, hunk: usize) -> Rc<Block> {
        let file = self.files[at].clone();
        let id: SharedString = format!("{}:h{hunk}", file.id).into();
        let (split, hide, this) = (self.layout == View::Split, self.hide_whitespace, self.this.clone());
        self.blocks.entry(id.clone()).or_insert_with(|| Rc::new(Block::of_hunk(this, id, file, at, hunk, split, hide))).clone()
    }

    fn block_of_gap(&mut self, at: usize, name: String, gap: &Gap, from: usize, count: usize) -> Rc<Block> {
        let file = self.files[at].clone();
        let id: SharedString = format!("{}:{name}", file.id).into();
        let (split, this) = (self.layout == View::Split, self.this.clone());
        self.blocks
            .entry(id.clone())
            .or_insert_with(|| {
                let rows = file.unchanged(gap, from, count);
                Rc::new(Block::of_gap(this, id, file, at, rows, split))
            })
            .clone()
    }

    /// The caller's strip is all a file has for a header.
    fn headless(&self) -> bool {
        self.options.bare && !self.options.alone
    }

    fn build(&mut self) -> Vec<Item> {
        let mut items = Vec::new();
        for at in 0..self.files.len() {
            let file = self.files[at].clone();
            let (alone, headless, open) = (self.options.alone, self.headless(), self.is_open(&file));
            let strip = self.slots.strip.is_some();
            if strip && !alone && (!headless || !open || file.hunks.is_empty()) {
                items.push(Item::Strip(at, None));
            }
            if !headless {
                items.push(Item::Header(at));
            }
            if !open {
                continue;
            }
            if self.slots.instead.as_ref().is_some_and(|(of, _)| of(&file)) {
                items.push(Item::Instead(at));
                continue;
            }
            if file.stale {
                items.push(Item::Stale(at));
            }
            if self.note(&file).is_some() {
                items.push(Item::Note(at));
                continue;
            }
            let (over, last) = gaps(&file);
            for (hunk, gap) in over.iter().enumerate() {
                if !headless {
                    self.gap(at, hunk, gap, &mut items);
                }
                items.extend((strip && (headless || alone)).then_some(Item::Strip(at, Some(hunk))));
                items.push(Item::Hunk(at, hunk));
                let id = &file.hunks[hunk].id;
                if !self.decisions.contains_key(id) || self.open.get(id) == Some(&true) {
                    let block = self.block(at, hunk);
                    self.lines_of(&block, &mut items);
                }
            }
            if let Some(gap) = last.filter(|_| !headless) {
                self.gap(at, over.len(), &gap, &mut items);
            }
        }
        items.push(Item::End);
        items
    }

    fn gap(&mut self, at: usize, index: usize, gap: &Gap, items: &mut Vec<Item>) {
        if gap.count == Some(0) || gap.count.is_none() && self.options.alone {
            return;
        }
        let shown = self.shown.get(&(self.files[at].id.clone(), index)).cloned().unwrap_or_default();
        let mut from = 0;
        for (step, count) in shown[0].iter().enumerate() {
            let block = self.block_of_gap(at, format!("gap-{index}:t{step}"), gap, from, *count);
            self.lines_of(&block, items);
            from += count;
        }
        let bottom: usize = shown[1].iter().sum();
        if gap.count.is_none_or(|count| count > from + bottom) {
            items.push(Item::Gap(at, index));
        }
        let mut from = gap.count.unwrap_or(0) - bottom;
        for (step, count) in shown[1].iter().enumerate().rev() {
            let block = self.block_of_gap(at, format!("gap-{index}:b{step}"), gap, from, *count);
            self.lines_of(&block, items);
            from += count;
        }
    }

    /// How many lines of a gap show.
    fn shown_lines(&self, file: &SharedString, gap: usize) -> usize {
        self.shown.get(&(file.clone(), gap)).map_or(0, |shown| shown.iter().flatten().sum())
    }

    fn lines_of(&self, block: &Rc<Block>, items: &mut Vec<Item>) {
        let mut from = 0;
        let threads = self.threads(block);
        for row in 0..block.len() {
            let thread = threads.binary_search(&row).is_ok();
            if thread || self.edge(block, row + 1) {
                items.push(Item::Lines(block.clone(), from..row + 1));
                from = row + 1;
            }
            items.extend(thread.then(|| Item::Thread(block.clone(), row)));
        }
    }

    fn commentable(&self, block: &Block) -> bool {
        self.options.comments && !block.file.streaming
    }

    /// The rows with comments under them.
    fn threads(&self, block: &Block) -> Vec<usize> {
        let mut rows: Vec<usize> = Vec::new();
        if self.commentable(block) {
            let all = self.comments.iter().chain(self.deleted.iter().map(|deleted| &deleted.comment));
            rows.extend(all.filter(|comment| comment.target.path == *block.file.path).filter_map(|comment| block.find(comment.target.side, comment.target.lines.end)).map(|(_, row)| row));
            rows.sort_unstable();
            rows.dedup();
        }
        rows
    }

    /// The comments whose last line is on a row, the oldest first; those that can be brought back are among them.
    fn thread(&self, block: &Block, row: usize) -> Vec<(DiffComment, bool)> {
        let here = |comment: &&DiffComment| comment.target.path == *block.file.path && block.holds(row, comment.target.side, comment.target.lines.end).is_some();
        let mut thread: Vec<_> = self.comments.iter().filter(here).map(|comment| (comment.clone(), false)).collect();
        thread.extend(self.deleted.iter().map(|deleted| &deleted.comment).filter(here).map(|comment| (comment.clone(), true)));
        thread.sort_by_key(|(comment, _)| comment.created_at);
        thread
    }

    /// Brings the list to what the state now says, and to where it should stand.
    fn follow(&mut self, layout: View, pane: Pixels, window: &Window, cx: &mut Context<DiffReview>) {
        if self.layout != layout {
            self.layout = layout;
            self.blocks.clear();
            // Its rows are counted in the other layout.
            self.close_composer(cx);
            self.draft = None;
            self.lines.clear();
            self.changed = true;
        }
        // Until they are drawn, the entries stand for as much as they will about take, so the bar is right from the start
        // and so is a jump over them.
        let other = (std::mem::replace(&mut self.pane, pane), std::mem::replace(&mut self.wraps, self.wrap)) != (pane, self.wrap);
        let turned = self.tick(window, cx);
        if std::mem::take(&mut self.changed) || turned {
            let settled = self.build();
            let keys: Vec<_> = settled.iter().map(|item| self.name_of(item)).collect();
            if std::mem::take(&mut self.moves) && !self.options.bare && !look(cx).reduced_motion {
                self.turn(&settled, &keys, cx);
            }
            let items = self.turning(&settled, &keys);
            (self.settled, self.keys) = (settled, keys);
            if !self.turns.is_empty() {
                window.request_animation_frame();
            }
            let same = self.items.iter().zip(&items).take_while(|(a, b)| a == b).count();
            let end = self.items[same..].iter().rev().zip(items[same..].iter().rev()).take_while(|(a, b)| a == b).count();
            // The lines with the keyboard stay drawn when they are scrolled away, or their keys would go nowhere.
            let fresh = &items[same..items.len() - end];
            let handles: Vec<_> = fresh.iter().map(|item| if let Item::Lines(block, _) = item { self.commentable(block).then(|| self.line_handle(&block.id, cx)) } else { None }).collect();
            let heights: Vec<_> = fresh.iter().map(|item| self.about(item, cx)).collect();
            self.list.splice_focusable(same..self.items.len() - end, handles);
            self.items = Rc::new(items);
            self.list.remeasure();
            self.list.set_item_heights(same, heights);
        }
        if other {
            self.list.remeasure();
            self.list.set_item_heights(0, self.items.iter().map(|item| self.about(item, cx)).collect::<Vec<_>>());
        }
        // The place depends on the room there is, which the first layout finds.
        if self.list.viewport_bounds().size.height > px(0.) {
            if let Some(goal) = self.goal.take() {
                self.reach(goal, cx);
            }
        } else if self.goal.is_some() && !self.files.is_empty() {
            window.request_animation_frame();
        }
    }

    /// The place `room` above a place in an entry. The list itself takes entries that were not drawn yet for as high as
    /// the average one, which the lines of a long file make far higher than a header.
    fn above(&self, mut item_ix: usize, into: Pixels, room: Pixels, cx: &App) -> ListOffset {
        let mut offset_in_item = into - room;
        while offset_in_item < px(0.) && item_ix > 0 {
            item_ix -= 1;
            offset_in_item += self.list.bounds_for_item(item_ix).map_or_else(|| self.about(&self.items[item_ix], cx), |bounds| bounds.size.height);
        }
        ListOffset { item_ix, offset_in_item: offset_in_item.max(px(0.)) }
    }

    fn reach(&mut self, goal: Goal, cx: &App) {
        self.glide = None;
        let find = |of: &dyn Fn(&Item) -> bool| self.items.iter().position(of);
        let hunk = |id: &SharedString| {
            find(&|item| match item {
                Item::Hunk(file, hunk) => self.files[*file].hunks[*hunk].id == *id,
                Item::Note(file) => self.files[*file].units().first() == Some(id),
                _ => false,
            })
        };
        let view = self.list.viewport_bounds();
        match goal {
            Goal::File(id) => {
                if let Some(item_ix) = find(&|item| item.place().is_some_and(|(file, _)| self.files[file].id == id)) {
                    self.glide(ListOffset { item_ix, offset_in_item: px(0.) }, cx);
                }
            }
            Goal::Hunk(id) => {
                let Some(item_ix) = hunk(&id) else { return };
                let top = self.list.bounds_for_item(item_ix).map(|bounds| bounds.top());
                if top.is_none_or(|top| top < view.top() + px(40.) || top > view.bottom() - px(80.)) {
                    let under = if self.options.alone { self.header_height() } else { px(0.) };
                    self.glide(self.above(item_ix, px(0.), under, cx), cx);
                }
            }
            Goal::Keep(id, under) => {
                if let Some(item_ix) = hunk(&id) {
                    self.list.scroll_to(self.above(item_ix, px(0.), under, cx));
                }
            }
            Goal::KeepLine { file, side, line, under } => {
                let place = self.items.iter().enumerate().find_map(|(at, item)| {
                    let Item::Lines(block, range) = item else { return None };
                    let row = (block.file.id == file).then(|| block.find(side, line)).flatten()?.1;
                    range.contains(&row).then(|| (at, self.down_lines(block, range, row)))
                });
                if let Some((item_ix, into)) = place {
                    self.list.scroll_to(self.above(item_ix, into, under, cx));
                }
            }
            Goal::Line { block, row, center } => {
                let at = find(&|item| matches!(item, Item::Lines(own, range) if own.id == block && range.contains(&row)));
                let Some((item_ix, Item::Lines(block, range))) = at.map(|at| (at, &self.items[at])) else { return };
                // Lines that wrap are not counted here: the row is then a little under the place it is brought to.
                let into = self.down_lines(block, range, row);
                let place = self.list.bounds_for_item(item_ix).map(|bounds| bounds.top() + into);
                let seen = place.is_some_and(|place| place >= view.top() + px(80.) && place + draw::LINE <= view.bottom());
                if !seen {
                    let below = place.is_some_and(|place| place > view.top());
                    let room = if center {
                        (view.size.height - draw::LINE) / 2.
                    } else if below {
                        view.size.height - draw::LINE
                    } else {
                        px(80.)
                    };
                    self.list.scroll_to(self.above(item_ix, into, room, cx));
                }
            }
        }
    }

    /// How far down an entry one of its rows is, while none of them wraps.
    fn down_lines(&self, block: &Block, range: &Range<usize>, row: usize) -> Pixels {
        let pad = if self.edge(block, range.start) { px(4.) } else { px(0.) };
        pad + draw::LINE * (row - range.start) as f32
    }

    /// A switch of the layout leaves the current change where it is, or the line in the middle while that is out of view.
    fn keep_in_place(&mut self) {
        let view = self.list.viewport_bounds();
        let current = self.current.clone().and_then(|current| {
            let at = self.items.iter().position(|item| matches!(item, Item::Hunk(file, hunk) if self.files[*file].hunks[*hunk].id == current))?;
            let bounds = self.list.bounds_for_item(at).filter(|bounds| bounds.bottom() > view.top() && bounds.top() < view.bottom())?;
            Some(Goal::Keep(current, bounds.top() - view.top()))
        });
        if let Some(goal) = current.or_else(|| self.middle()) {
            self.goal = Some(goal);
        }
    }

    /// The line in the middle of the list, or the last one over it.
    fn middle(&self) -> Option<Goal> {
        let view = self.list.viewport_bounds();
        let top = self.list.logical_scroll_top().item_ix;
        let over = |at: &usize| self.list.bounds_for_item(*at).is_some_and(|bounds| bounds.top() <= view.center().y);
        let (at, block, range) = (top..self.items.len()).take_while(over).filter_map(|at| if let Item::Lines(block, range) = &self.items[at] { Some((at, block, range)) } else { None }).last()?;
        let start = self.list.bounds_for_item(at)?.top();
        let down = (view.center().y - start - self.down_lines(block, range, range.start)) / draw::LINE;
        let row = (range.start + down.max(0.) as usize).min(range.end.checked_sub(1)?);
        let (side, line) = block.columns().find_map(|column| positions(block.row(row, column)?, column).last())?;
        Some(Goal::KeepLine { file: block.file.id.clone(), side, line, under: start + self.down_lines(block, range, row) - view.top() })
    }

    /// How far the list is scrolled down.
    pub fn scroll_top(&self) -> Pixels {
        -self.list.scroll_px_offset_for_scrollbar().y
    }

    fn scrolled(&mut self, cx: &mut Context<DiffReview>) {
        // The person's own scroll ends the one under way.
        self.glide = None;
        let top = self.list.logical_scroll_top().item_ix;
        let view = self.list.viewport_bounds().top();
        let near = |at: &usize| self.list.bounds_for_item(*at).is_some_and(|bounds| bounds.top() - view <= px(8.));
        let last = (top..self.items.len()).take_while(|at| *at == top || near(at)).last();
        if let Some((file, _)) = last.and_then(|at| self.items[at].place()) {
            self.top_file = Some(self.files[file].id.clone());
        }
        cx.notify();
    }

    /// The colors of a file's lines, asked for once it is in view.
    fn color(&mut self, file: &Rc<File>, make: bool, cx: &mut Context<DiffReview>) {
        if !make && !self.colors.contains_key(&file.id) {
            return;
        }
        let join = |lines: &[SharedString]| lines.iter().map(|line| &**line).collect::<Vec<_>>().join("\n").into();
        let codes: [Option<SharedString>; 2] = if file.texts.iter().all(Option::is_none) {
            [Some(file.hunks.iter().flat_map(|hunk| hunk.rows.iter()).map(|row| &*row.text).collect::<Vec<_>>().join("\n").into()), None]
        } else {
            [0, 1].map(|side| file.texts[side].as_deref().map(join))
        };
        let kept = self.colors.entry(file.id.clone()).or_default();
        for (kept, code) in kept.iter_mut().zip(codes) {
            match (&kept, code) {
                (_, None) => *kept = None,
                (Some(colors), Some(code)) => colors.update(cx, |colors, cx| colors.set(code, file.streaming, cx)),
                (None, Some(code)) => {
                    let colors = cx.new(|cx| Highlighted::new(file.language.clone(), code, file.streaming, cx));
                    cx.observe(&colors, |_, _, cx| cx.notify()).detach();
                    *kept = Some(colors);
                }
            }
        }
    }

    // Decisions.

    fn units(&self) -> impl Iterator<Item = (&Rc<File>, SharedString)> {
        self.files.iter().flat_map(|file| file.units().into_iter().map(move |unit| (file, unit)))
    }

    fn unit(&self, id: &SharedString) -> Option<(usize, Rc<File>)> {
        self.units().enumerate().find(|(_, (_, unit))| unit == id).map(|(at, (file, _))| (at, file.clone()))
    }

    fn progress(&self, file: &File) -> Progress {
        let units = file.units();
        let count = |decision| units.iter().filter(|unit| self.decisions.get(*unit) == Some(&decision)).count();
        let (accepted, rejected) = (count(Decision::Accepted), count(Decision::Rejected));
        match units.len() {
            all if accepted == all => Progress::Done(Decision::Accepted),
            all if rejected == all => Progress::Done(Decision::Rejected),
            all if accepted + rejected == all => Progress::Partial,
            _ => Progress::Pending,
        }
    }

    fn progress_text(&self, file: &File) -> Option<String> {
        let units = file.units();
        let count = |of: &dyn Fn(&Decision) -> bool| units.iter().filter(|unit| self.decisions.get(*unit).is_some_and(of)).count();
        Some(match self.progress(file) {
            _ if file.streaming => "Editing".into(),
            Progress::Done(Decision::Accepted) => if file.status == Status::Deleted { "Deleted" } else { "Accepted" }.into(),
            Progress::Done(Decision::Rejected) => if file.status == Status::Added { "Not created" } else { "Rejected" }.into(),
            Progress::Partial => format!("{} of {} accepted", count(&|decision| *decision == Decision::Accepted), units.len()),
            Progress::Pending => match count(&|_| true) {
                0 => return None,
                reviewed => format!("{reviewed} of {} reviewed", units.len()),
            },
        })
    }

    /// Decides what of `ids` is ready for it, or with None puts it back into the review.
    fn decide(&mut self, ids: Vec<SharedString>, decision: Option<Decision>, cx: &mut Context<DiffReview>) {
        let ready: HashMap<SharedString, bool> = self.units().map(|(file, unit)| (unit, !file.streaming && !(file.stale && decision == Some(Decision::Accepted)))).collect();
        let changes: Vec<_> = ids.into_iter().filter(|id| ready.get(id) == Some(&true) && self.decisions.get(id).copied() != decision).collect();
        if changes.is_empty() {
            return;
        }
        let before = changes.iter().map(|id| (id.clone(), self.decisions.get(id).copied())).collect();
        for id in &changes {
            match decision {
                Some(decision) => self.decisions.insert(id.clone(), decision),
                None => self.decisions.remove(id),
            };
            self.open.remove(id);
        }
        self.decided = Some(cx.background_executor().now());
        self.moves = true;
        // A file whose last change was decided folds, and one that is open to review again unfolds.
        let decided: HashSet<_> = changes.iter().filter_map(|id| self.unit(id)).map(|(_, file)| file.id.clone()).collect();
        self.open.retain(|id, _| !decided.contains(id));
        if decision.is_some() {
            self.history.push(before);
            let extra = self.history.len().saturating_sub(50);
            self.history.drain(..extra);
        }
        self.redraw(cx);
    }

    fn decide_hunk(&mut self, id: &SharedString, decision: Option<Decision>, cx: &mut Context<DiffReview>) {
        self.decide(vec![id.clone()], decision, cx);
    }

    fn decide_file(&mut self, file: &Rc<File>, decision: Option<Decision>, cx: &mut Context<DiffReview>) {
        let ids = file.units().into_iter().filter(|unit| decision.is_none() || !self.decisions.contains_key(unit)).collect();
        self.decide(ids, decision, cx);
    }

    pub fn decide_all(&mut self, decision: Decision, cx: &mut Context<DiffReview>) {
        let ids = self.units().map(|(_, unit)| unit).filter(|unit| !self.decisions.contains_key(unit)).collect();
        self.decide(ids, Some(decision), cx);
    }

    pub fn undo(&mut self, cx: &mut Context<DiffReview>) {
        let Some(before) = self.history.pop() else { return };
        self.current = before.first().map(|(id, _)| id.clone());
        for (id, decision) in before {
            match decision {
                Some(decision) => self.decisions.insert(id.clone(), decision),
                None => self.decisions.remove(&id),
            };
        }
        self.decided = Some(cx.background_executor().now());
        self.moves = true;
        self.goal = self.current.clone().map(Goal::Hunk);
        self.redraw(cx);
    }

    /// The next change to decide from `from` on, around the end, or the one beside it when all are decided.
    fn next_change(&self, from: Option<&SharedString>, forward: bool) -> Option<SharedString> {
        let units: Vec<_> = self.units().map(|(file, unit)| (unit, !file.streaming)).collect();
        let count = units.len() as isize;
        let step = if forward { 1 } else { -1 };
        let origin = from.and_then(|from| units.iter().position(|(unit, _)| unit == from)).map_or(if forward { -1 } else { count }, |at| at as isize);
        let around = (1..=count).map(|offset| &units[(origin + step * offset).rem_euclid(count) as usize]);
        let pending = around.into_iter().find(|(unit, ready)| *ready && !self.decisions.contains_key(unit));
        pending.or_else(|| units.get(usize::try_from(origin + step).ok()?)).map(|(unit, _)| unit.clone())
    }

    pub fn step(&mut self, forward: bool, cx: &mut Context<DiffReview>) {
        if let Some(next) = self.next_change(self.current.as_ref(), forward) {
            self.go(next, cx);
        }
    }

    fn go(&mut self, id: SharedString, cx: &mut Context<DiffReview>) {
        if let Some((_, file)) = self.unit(&id).filter(|(_, file)| !self.is_open(file)) {
            self.open.insert(file.id.clone(), true);
            self.changed = true;
        }
        self.current = Some(id.clone());
        self.goal = Some(Goal::Hunk(id));
        cx.notify();
    }

    fn step_file(&mut self, from: Option<&SharedString>, forward: bool, cx: &mut Context<DiffReview>) {
        let last = self.files.len().saturating_sub(1);
        let at = from.and_then(|unit| self.unit(unit)).and_then(|(_, file)| self.files.iter().position(|own| own.id == file.id));
        let at = match at {
            Some(at) if forward => (at + 1).min(last),
            Some(at) => at.saturating_sub(1),
            None if forward => 0,
            None => last,
        };
        if let Some(id) = self.files.get(at).map(|file| file.id.clone()) {
            self.select_file(&id, cx);
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<DiffReview>) {
        // A letter typed into a field is a letter.
        if window.context_stack().iter().any(|context| context.contains("Input")) {
            return;
        }
        let keys = &event.keystroke;
        let modifiers = keys.modifiers;
        if modifiers.alt || if cfg!(target_os = "macos") { modifiers.control } else { modifiers.platform } {
            return;
        }
        let in_tree = self.tree_focus.contains_focused(window, cx);
        let decides = !self.options.read_only;
        let current = self.current.clone().or_else(|| self.next_change(None, true));
        let file = current.as_ref().and_then(|current| self.unit(current)).map(|(_, file)| file);
        let one = |this: &mut DiffReview, decision, cx: &mut Context<DiffReview>| {
            let Some(id) = current.clone().filter(|id| decides && !this.decisions.contains_key(id)) else { return };
            this.decide_hunk(&id, Some(decision), cx);
            // Then on to the next one that waits.
            let next = this.next_change(Some(&id), true).filter(|next| !this.decisions.contains_key(next));
            this.go(next.unwrap_or(id), cx);
        };
        match (keys.key.as_str(), modifiers.secondary(cx), modifiers.shift) {
            ("j", false, false) if !in_tree => self.step(true, cx),
            ("k", false, false) if !in_tree => self.step(false, cx),
            ("n", false, false) if !in_tree => self.step_file(current.as_ref(), true, cx),
            ("p", false, false) if !in_tree => self.step_file(current.as_ref(), false, cx),
            ("y", false, false) if !in_tree => one(self, Decision::Accepted, cx),
            ("x", false, false) if !in_tree => one(self, Decision::Rejected, cx),
            ("enter", true, false) => one(self, Decision::Accepted, cx),
            ("backspace", true, false) => one(self, Decision::Rejected, cx),
            (key @ ("y" | "x"), false, true) if !in_tree && decides => {
                if let Some(file) = file {
                    self.decide_file(&file, Some(if key == "y" { Decision::Accepted } else { Decision::Rejected }), cx);
                }
            }
            ("enter", true, true) if decides => self.decide_all(Decision::Accepted, cx),
            ("backspace", true, true) if decides => self.decide_all(Decision::Rejected, cx),
            ("u", false, false) if !in_tree && !self.history.is_empty() => self.undo(cx),
            ("z", true, false) if !self.history.is_empty() => self.undo(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    // Lines and comments.

    /// The line of a block the keyboard is at: where it was last, or its first changed one.
    fn line_at(&self, block: &Block) -> (Column, usize) {
        let kept = self.lines.get(&block.id).copied().filter(|(column, row)| *row < block.len() && (*column == Column::Unified) != block.split());
        kept.unwrap_or(block.first_change)
    }

    fn line_handle(&mut self, block: &SharedString, cx: &mut Context<DiffReview>) -> FocusHandle {
        self.line_focus.entry(block.clone()).or_insert_with(|| cx.focus_handle()).clone()
    }

    fn press(&mut self, block: &Rc<Block>, press: Press, row: usize, side: usize, window: &mut Window, cx: &mut Context<DiffReview>) {
        let column = block.column(side);
        match press {
            Press::Down { shift } => {
                if let Some(hunk) = block.hunk {
                    self.choose(&block.file.hunks[hunk].id, cx);
                }
                self.line_handle(&block.id, cx).focus(window, cx);
                self.lines.insert(block.id.clone(), (column, row));
                let extends = self.draft.as_ref().filter(|draft| shift && draft.block == block.id && draft.column == column).map(|draft| draft.anchor);
                self.close_composer(cx);
                self.draft = Some(Draft { block: block.id.clone(), column, anchor: extends.unwrap_or(row), focus: row, edits: None });
                self.dragging = true;
            }
            // The text itself is being selected: the line only takes the keyboard, after whatever else the press focuses.
            Press::Text => {
                self.lines.insert(block.id.clone(), (column, row));
                let handle = self.line_handle(&block.id, cx);
                window.defer(cx, move |window, cx| handle.focus(window, cx));
            }
            Press::Over => {
                let Some(draft) = self.draft.as_mut().filter(|draft| self.dragging && draft.block == block.id && draft.column == column && draft.focus != row) else { return };
                draft.focus = row;
            }
        }
        cx.notify();
    }

    fn released(&mut self, window: &mut Window, cx: &mut Context<DiffReview>) {
        if !std::mem::take(&mut self.dragging) {
            return;
        }
        let Some(draft) = self.draft.clone() else { return };
        self.lines.insert(draft.block.clone(), (draft.column, draft.focus));
        self.compose(draft, window, cx);
    }

    /// Opens the composer on the lines of `draft`; one line that ends lines with an unsent text opens those.
    fn compose(&mut self, mut draft: Draft, window: &mut Window, cx: &mut Context<DiffReview>) {
        let Some(block) = self.blocks.get(&draft.block).cloned() else { return };
        if draft.anchor == draft.focus && draft.edits.is_none() {
            let saved = self.texts.iter().find(|((of, column, _, last), text)| *of == draft.block && *column == draft.column && *last == draft.focus && !text.trim().is_empty());
            if let Some(((_, _, first, _), _)) = saved {
                draft.anchor = *first;
            }
        }
        let rows: Vec<&Row> = draft.range().filter_map(|row| block.row(row, draft.column)).collect();
        let Some(target) = target(&block.file.path, &rows, draft.column) else { return };
        let text = match &draft.edits {
            Some(id) => self.comments.iter().find(|comment| comment.id == *id).map(|comment| comment.text.clone()),
            None => self.texts.get(&draft.key()).cloned(),
        };
        let hint = if draft.edits.is_some() { "Edit your comment" } else { "Add context for the agent…" };
        let field = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 11).placeholder(hint).default_value(text.unwrap_or_default()));
        let heard = cx.subscribe_in(&field, window, |this, field, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                if let Some(draft) = this.draft.as_ref().filter(|draft| draft.edits.is_none()) {
                    this.texts.insert(draft.key(), field.read(cx).value().to_string());
                }
                cx.notify();
            }
            InputEvent::PressEnter { secondary: true, .. } => this.send(window, cx),
            _ => {}
        });
        self.draft = Some(draft);
        self.composer = Some(Composer { text: field, target, _heard: heard });
        self.spot.set(None);
        cx.notify();
    }

    /// Closes the composer; what was written stays with its lines.
    fn close_composer(&mut self, cx: &mut Context<DiffReview>) {
        if self.composer.take().is_some() {
            self.texts.retain(|_, text| !text.trim().is_empty());
            self.draft = None;
            cx.notify();
        }
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<DiffReview>) {
        let Some((composer, draft)) = self.composer.as_ref().zip(self.draft.clone()) else { return };
        let text = composer.text.read(cx).value().trim().to_owned();
        if text.is_empty() {
            return;
        }
        if let Some(id) = &draft.edits {
            self.comments.iter_mut().filter(|comment| comment.id == *id).for_each(|comment| comment.text.clone_from(&text));
        } else {
            let now = jiff::Timestamp::now().as_millisecond();
            let id = format!("comment-{}-{}", base36(now), self.comments.len() + 1);
            self.comments.push(DiffComment { id, target: composer.target.clone(), text, created_at: now, author: self.options.author.clone(), read_only: false });
            self.texts.remove(&draft.key());
        }
        self.close_composer(cx);
        self.line_handle(&draft.block, cx).focus(window, cx);
        self.tell_comments(cx);
    }

    fn tell_comments(&mut self, cx: &mut Context<DiffReview>) {
        self.moves = true;
        cx.emit(Event::Comments(self.comments.clone()));
        self.redraw(cx);
    }

    fn edit(&mut self, block: &Rc<Block>, comment: &DiffComment, window: &mut Window, cx: &mut Context<DiffReview>) {
        let Target { side, start_side, lines, .. } = &comment.target;
        let Some((column, focus)) = block.find(*side, lines.end) else { return };
        let anchor = block.find(*start_side, lines.start).filter(|(start, _)| *start == column).map_or(focus, |(_, row)| row);
        self.close_composer(cx);
        self.compose(Draft { block: block.id.clone(), column, anchor, focus, edits: Some(comment.id.clone()) }, window, cx);
    }

    fn delete(&mut self, id: &str, cx: &mut Context<DiffReview>) {
        let Some(at) = self.comments.iter().position(|comment| comment.id == id) else { return };
        let comment = self.comments.remove(at);
        let id = id.to_owned();
        let gone = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNDO).await;
            // Between other comments its row folds; the last of a thread goes with that.
            if this.update(cx, |this: &mut DiffReview, cx| this.leave(&id, cx)).unwrap_or(false) {
                cx.background_executor().timer(duration::LAYOUT).await;
            }
            let _ = this.update(cx, |this: &mut DiffReview, cx| {
                this.deleted.retain(|deleted| deleted.comment.id != id);
                this.moves = true;
                this.redraw(cx);
            });
        });
        let sway = self.deleted_sway(true, cx);
        self.deleted.push(Deleted { comment, at, sway, _gone: gone });
        self.tell_comments(cx);
    }

    fn deleted_sway(&self, opens: bool, cx: &App) -> Option<Sway> {
        (!look(cx).reduced_motion).then(|| Sway::new(opens, false, px(28.), cx.background_executor().now()).lasting(moves::CONTENT))
    }

    /// Starts to fold the row of a deleted comment. False when nothing else is in its thread, or with reduced motion.
    fn leave(&mut self, id: &str, cx: &mut Context<DiffReview>) -> bool {
        let sway = self.deleted_sway(false, cx);
        let others = self.deleted.iter().map(|deleted| &deleted.comment).filter(|comment| comment.id != id);
        let place = |comment: &DiffComment| (comment.target.path.clone(), comment.target.side, comment.target.lines.end);
        let all: Vec<_> = self.comments.iter().chain(others).map(place).collect();
        let Some(deleted) = self.deleted.iter_mut().find(|deleted| deleted.comment.id == id) else { return false };
        if sway.is_none() || !all.contains(&place(&deleted.comment)) {
            return false;
        }
        deleted.sway = sway;
        cx.notify();
        true
    }

    fn restore(&mut self, id: &str, cx: &mut Context<DiffReview>) {
        let Some(at) = self.deleted.iter().position(|deleted| deleted.comment.id == id) else { return };
        let deleted = self.deleted.remove(at);
        self.comments.insert(deleted.at.min(self.comments.len()), deleted.comment);
        self.tell_comments(cx);
    }

    /// The keys of a line that has the keyboard.
    fn line_key(&mut self, block: &Rc<Block>, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<DiffReview>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.platform || modifiers.control || modifiers.alt || !self.line_handle(&block.id, cx).is_focused(window) {
            return;
        }
        let (column, row) = self.line_at(block);
        let has = |row: &usize, column| block.row(*row, column).is_some();
        let mut to = (column, None);
        match event.keystroke.key.as_str() {
            "down" => to.1 = (row + 1..block.len()).find(|row| has(row, column)),
            "up" => to.1 = (0..row).rev().find(|row| has(row, column)),
            "home" => to.1 = (0..block.len()).find(|row| has(row, column)),
            "end" => to.1 = (0..block.len()).rev().find(|row| has(row, column)),
            "left" | "right" if block.split() && !modifiers.shift => {
                let other = if column == Column::Of(Side::Old) { Column::Of(Side::New) } else { Column::Of(Side::Old) };
                to = (other, Some(row).filter(|row| has(row, other)));
            }
            "enter" | "c" if !modifiers.shift => {
                let draft = self.draft.clone().filter(|draft| draft.block == block.id && draft.column == column && draft.range().contains(&row));
                self.compose(draft.unwrap_or(Draft { block: block.id.clone(), column, anchor: row, focus: row, edits: None }), window, cx);
                cx.stop_propagation();
                return;
            }
            "escape" if self.draft.as_ref().is_some_and(|draft| draft.block == block.id) => {
                self.draft = None;
                cx.stop_propagation();
                cx.notify();
                return;
            }
            _ => return,
        }
        cx.stop_propagation();
        let (column, Some(next)) = to else { return };
        if modifiers.shift {
            let anchor = self.draft.as_ref().filter(|draft| draft.block == block.id && draft.column == column).map_or(row, |draft| draft.anchor);
            self.draft = Some(Draft { block: block.id.clone(), column, anchor, focus: next, edits: None });
        } else {
            self.draft = None;
        }
        self.lines.insert(block.id.clone(), (column, next));
        self.goal = Some(Goal::Line { block: block.id.clone(), row: next, center: false });
        cx.notify();
    }

    fn expand(&mut self, file: SharedString, gap: usize, top: Option<usize>, bottom: Option<usize>, cx: &mut Context<DiffReview>) {
        let shown = self.shown.entry((file, gap)).or_default();
        shown[0].extend(top);
        shown[1].extend(bottom);
        self.moves = true;
        self.redraw(cx);
    }

    /// A handler of a click that changes the review.
    fn click<F: Fn(&mut DiffReview, &mut Window, &mut Context<DiffReview>) + 'static>(cx: &Context<DiffReview>, act: F) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<F> {
        let this = cx.weak_entity();
        move |_, window, cx| drop(this.update(cx, |this, cx| act(this, window, cx)))
    }
}

fn base36(number: i64) -> String {
    let mut left = number.unsigned_abs();
    let mut digits = Vec::new();
    while left > 0 || digits.is_empty() {
        digits.push(char::from_digit((left % 36) as u32, 36).expect("it is below 36"));
        left /= 36;
    }
    digits.iter().rev().collect()
}

#[cfg(test)]
mod tests;
