//! What moves in a review: a file or a change that folds, lines that come out of a gap, a thread or a file that is new,
//! and the way to a change or a file. With reduced motion all of it is where it belongs at once.

use std::cell::Cell;
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, ListOffset, Pixels, SharedString, Window, canvas, div, px};

use super::draw::{LINE, gutter_of};
use super::{Block, CHUNK, DiffReview, Item};
use crate::look::{duration, look};
use crate::ui::kit::motion::{self, Glide};

/// `--duration-spring`.
pub(super) const CONTENT: Duration = Duration::from_millis(180);

/// A height on its way from nothing to that of its content, or back.
pub struct Sway {
    since: Instant,
    opens: bool,
    /// The content of a fold also comes down a little, in a time of its own.
    folds: bool,
    /// What does not show yet is cut off. A new file is there whole, over what is below it.
    pub(super) clips: bool,
    lasts: Duration,
    /// How much of it showed when it began.
    from: f32,
    height: Rc<Cell<Pixels>>,
}

impl Sway {
    /// `about` is the content's height until it was laid out.
    pub fn new(opens: bool, folds: bool, about: Pixels, now: Instant) -> Sway {
        Sway { since: now, opens, folds, clips: true, lasts: if opens { duration::LAYOUT } else { duration::STANDARD }, from: if opens { 0. } else { 1. }, height: Rc::new(Cell::new(about)) }
    }

    pub fn lasting(self, lasts: Duration) -> Sway {
        Sway { lasts, ..self }
    }

    fn over(&self, lasts: Duration, now: Instant) -> f32 {
        let share = motion::along(now.saturating_duration_since(self.since), lasts, motion::ENTER);
        self.from + (if self.opens { 1. } else { 0. } - self.from) * share
    }

    /// How much of the height shows.
    fn share(&self, now: Instant) -> f32 {
        self.over(self.lasts, now)
    }

    pub fn opens(&self) -> bool {
        self.opens
    }

    pub fn runs(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.since) < self.lasts
    }

    /// `rows` as far as they show now; `whole` when they are all of the content, whose height is then theirs.
    pub fn frame(&self, rows: Vec<AnyElement>, whole: bool, now: Instant) -> Div {
        let share = self.share(now);
        let shown = if self.folds && self.opens { self.over(CONTENT, now) } else { share };
        let height = self.height.clone();
        let measure = canvas(move |bounds, _, _| height.set(bounds.size.height), |_, (), _, _| {}).absolute().top_0().left_0().size_full();
        let content =
            div().relative().flex().flex_col().w_full().opacity(shown).when(self.folds, |content| content.top(px(4. * (shown - 1.)))).children(rows).when(whole, |content| content.child(measure));
        div().w_full().h(self.height.get() * share).when(self.clips, |frame| frame.overflow_hidden()).child(content)
    }
}

/// Entries of the list that come or go together, and are one entry meanwhile.
pub struct Turn {
    pub items: Vec<Item>,
    pub sway: Sway,
    /// The entry that those which go stood after.
    after: Option<SharedString>,
}

/// The runs of places from 0 to `count` that are `chosen`, cut where `cut` says that another begins.
fn runs(count: usize, chosen: impl Fn(usize) -> bool, cut: impl Fn(usize) -> bool) -> Vec<Range<usize>> {
    let mut runs: Vec<Range<usize>> = Vec::new();
    for at in (0..count).filter(|at| chosen(*at)) {
        match runs.last_mut() {
            Some(run) if run.end == at && !cut(at) => run.end += 1,
            _ => runs.push(at..at + 1),
        }
    }
    runs
}

impl DiffReview {
    /// What an entry is called as long as it stands for the same thing, whatever else changes.
    pub(super) fn name_of(&self, item: &Item) -> SharedString {
        let id = |file: &usize| &self.files[*file].id;
        match item {
            Item::Strip(file, hunk) => format!("{}:strip-{hunk:?}", id(file)).into(),
            Item::Header(file) => id(file).clone(),
            Item::Stale(file) => format!("{}:stale", id(file)).into(),
            Item::Note(file) => format!("{}:note", id(file)).into(),
            Item::Instead(file) => format!("{}:instead", id(file)).into(),
            Item::Gap(file, gap) => format!("{}:gap-{gap}", id(file)).into(),
            Item::Hunk(file, hunk) => format!("{}:hunk-{hunk}", id(file)).into(),
            Item::Lines(block, _) => block.id.clone(),
            Item::Thread(block, row) => format!("{}:thread-{row}", block.id).into(),
            Item::Turn(_) | Item::End => "end".into(),
        }
    }

    /// Lets all files come in once the review shows after it did not: the page made it anew then.
    pub(super) fn mount(&mut self, window: &mut Window, cx: &mut App) {
        let mut made = false;
        window.use_keyed_state("shows", cx, |_, _| made = true);
        // One that is scrolled stays where it is.
        let top = self.list.logical_scroll_top();
        if made && top.item_ix == 0 && top.offset_in_item == px(0.) {
            (self.keys, self.settled) = Default::default();
            (self.changed, self.moves) = (true, true);
        }
    }

    /// Lets the entries that are new come, and those that are gone go. `keys` are those of `items`.
    pub(super) fn turn(&mut self, items: &[Item], keys: &[SharedString], cx: &App) {
        let now = cx.background_executor().now();
        let (old, new): (HashSet<_>, HashSet<_>) = (self.keys.iter().cloned().collect(), keys.iter().cloned().collect());
        let mut turns = Vec::new();
        // What the review goes to must be in its place already.
        if self.goal.is_none() {
            let file = |at: usize| items[at].place().map(|(file, _)| file);
            for run in runs(items.len(), |at| !old.contains(&keys[at]), |at| file(at) != file(at - 1)) {
                // Its strip is there at once, outside of what comes in.
                let strips = items[run.clone()].iter().take_while(|item| matches!(item, Item::Strip(..))).count();
                let own = items[run.start + strips..run.end].to_vec();
                if own.is_empty() {
                    continue;
                }
                // Of what the caller brings only a whole file comes in; the changes of one that is being written are there.
                if self.settled.is_empty() && !matches!(own[0], Item::Header(_)) {
                    continue;
                }
                let folds = match &own[0] {
                    Item::End => continue,
                    Item::Header(_) | Item::Thread(..) => false,
                    Item::Lines(block, _) => block.hunk.is_some(),
                    _ => true,
                };
                turns.push((own, true, folds, None));
            }
        }
        // The files were others when these were made: they cannot be drawn anymore.
        if self.settled.len() == self.keys.len() {
            for run in runs(self.settled.len(), |at| !new.contains(&self.keys[at]), |_| false) {
                let own = self.settled[run.clone()].to_vec();
                // The bar of a gap that is all shown makes room at once.
                if !matches!(own[..], [Item::Gap(..)]) {
                    turns.push((own, false, true, run.start.checked_sub(1).map(|at| self.keys[at].clone())));
                }
            }
        }
        for (own, opens, folds, after) in turns {
            let about = own.iter().fold(px(0.), |sum, item| sum + self.about(item, cx));
            let mut sway = Sway::new(opens, folds, about, now);
            sway.clips = !opens || !matches!(own[0], Item::Header(_));
            // One that turns back begins where it is.
            if let Some(at) = self.turns.iter().position(|turn| turn.items[0] == own[0]) {
                sway.from = self.turns.remove(at).sway.share(now);
            }
            self.turns.push(Rc::new(Turn { items: own, sway, after }));
        }
    }

    /// The entries as they show now: those that turn are one.
    pub(super) fn turning(&mut self, items: &[Item], keys: &[SharedString]) -> Vec<Item> {
        let mut shown = items.to_vec();
        let mut kept = Vec::new();
        for turn in std::mem::take(&mut self.turns) {
            let count = turn.items.len();
            let place = if turn.sway.opens {
                shown.iter().position(|item| *item == turn.items[0]).filter(|at| shown.get(*at..at + count) == Some(&turn.items)).map(|at| at..at + count)
            } else {
                // Found by its key among those that do not turn, then in what shows.
                let before = turn.after.as_ref().map(|after| keys.iter().rposition(|key| key == after).map(|at| &items[at]));
                match before {
                    None => Some(0..0),
                    Some(before) => before.and_then(|before| shown.iter().position(|item| item == before)).map(|at| at + 1..at + 1),
                }
            };
            if let Some(place) = place {
                shown.splice(place, [Item::Turn(turn.clone())]);
                kept.push(turn);
            }
        }
        self.turns = kept;
        shown
    }

    /// Goes on with what moves. True when an entry came to its end, so the list is to be made anew.
    pub(super) fn tick(&mut self, window: &Window, cx: &Context<DiffReview>) -> bool {
        let now = cx.background_executor().now();
        if let Some((to, top, glide)) = &self.glide {
            let (at, arrived) = glide.at(now);
            self.list.scroll_to(*to);
            self.list.scroll_by(px(at) - *top);
            if arrived {
                self.glide = None;
            }
        }
        let count = self.turns.len();
        self.turns.retain(|turn| turn.sway.runs(now));
        let rows = self.deleted.iter().any(|deleted| deleted.sway.as_ref().is_some_and(|sway| sway.runs(now)));
        let thread = self.folding.is_some() || rows;
        for (at, item) in self.items.iter().enumerate() {
            if matches!(item, Item::Turn(_)) || thread && matches!(item, Item::Thread(..)) {
                self.list.remeasure_items(at..at + 1);
            }
        }
        self.folding.take_if(|(_, sway)| !sway.runs(now));
        if self.glide.is_some() || thread || !self.turns.is_empty() {
            window.request_animation_frame();
        }
        self.turns.len() < count
    }

    /// Scrolls to an entry as `behavior: "smooth"` does.
    pub(super) fn glide(&mut self, to: ListOffset, cx: &App) {
        let from = self.list.logical_scroll_top();
        let top = |this: &DiffReview| -this.list.scroll_px_offset_for_scrollbar().y;
        let was = top(self);
        self.list.scroll_to(to);
        let end = top(self);
        // The last entries cannot come to the top.
        let reached = end.min(self.list.max_offset_for_scrollbar().y);
        if !look(cx).reduced_motion && self.list.viewport_bounds().size.height > px(0.) && reached != was {
            self.list.scroll_to(from);
            self.glide = Some((to, end, Glide::new(was.into(), reached.into(), cx.background_executor().now())));
        }
    }

    /// About how high an entry is, for the list until it draws it: exactly, but for what the caller draws and for where
    /// words wrap.
    pub(super) fn about(&self, item: &Item, cx: &App) -> Pixels {
        match item {
            Item::Strip(_, Some(_)) if self.options.alone => px(0.),
            Item::Header(_) | Item::Strip(..) => self.header_height(),
            Item::Stale(_) => px(33.),
            Item::Note(_) => px(48.),
            Item::Instead(_) => px(400.),
            Item::Gap(..) => self.gap_height(),
            Item::Hunk(..) => self.hunk_height(),
            Item::End => px(64.),
            Item::Lines(block, range) => {
                let pads = usize::from(self.edge(block, range.start)) + usize::from(self.edge(block, range.end));
                px(4.) * pads as f32 + LINE * self.wrapped(block, range, cx) as f32
            }
            Item::Thread(block, row) => {
                let letters = ((self.pane - gutter_of(self, block) - px(100.)) / px(7.)).max(1.);
                let lines = |text: &str| text.lines().map(|line| (line.chars().count() as f32 / letters).ceil().max(1.)).sum::<f32>();
                let comments = self.thread(block, *row).iter().fold(px(0.), |sum, (comment, deleted)| sum + if *deleted { px(28.) } else { px(39. + 20. * lines(&comment.text)) });
                px(51.) + comments
            }
            Item::Turn(turn) => turn.items.iter().fold(px(0.), |sum, item| sum + self.about(item, cx)),
        }
    }

    /// How many lines rows take on the screen.
    fn wrapped(&self, block: &Block, range: &Range<usize>, cx: &App) -> usize {
        let metrics = self.metrics(block, range, cx);
        let room = self.pane / metrics.sides as f32 - metrics.gutter - metrics.after;
        let letters = (room / self.digits.get()).floor();
        if !metrics.wrap || letters.is_nan() || letters < 1. {
            return range.len();
        }
        let lines = |text: &str| (text.chars().count() as f32 / letters).ceil().max(1.) as usize;
        range.clone().map(|row| block.columns().filter_map(|column| block.row(row, column)).map(|row| lines(&row.text)).max().unwrap_or(1)).sum()
    }

    /// Whether a part of a block begins or ends here, with 4 px of its own. The long list on the web is made of blocks
    /// of so many lines, each with its own pads and its own scroll.
    pub(super) fn edge(&self, block: &Block, row: usize) -> bool {
        row == 0 || row == block.len() || self.options.bare && row.is_multiple_of(CHUNK)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_are_cut_where_another_file_begins() {
        let chosen = [true, true, false, true, true, true];
        assert_eq!(runs(6, |at| chosen[at], |_| false), [0..2, 3..6]);
        assert_eq!(runs(6, |at| chosen[at], |at| at == 5), [0..2, 3..5, 5..6]);
    }

    #[test]
    fn a_height_comes_and_goes_and_turns_back_where_it_is() {
        let now = Instant::now();
        let later = |ms: u64| now + Duration::from_millis(ms);
        let opens = Sway::new(true, true, px(100.), now);
        assert_eq!((opens.share(now), opens.share(later(200)), opens.runs(later(199)), opens.runs(later(200))), (0., 1., true, false));
        let closes = Sway { from: opens.share(later(50)), ..Sway::new(false, true, px(100.), later(50)) };
        assert_eq!(closes.share(later(50)), opens.share(later(50)));
        assert_eq!(closes.share(later(50 + 145)), 0.);
    }
}
