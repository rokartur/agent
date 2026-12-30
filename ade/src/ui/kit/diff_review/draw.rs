//! How a review is drawn: the toolbar, the files at its side, the list's entries and what stays at the list's top while
//! its lines go by.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::{self, ScrollbarAxis, Transition, transition};
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt, AnyElement, App, AvailableSpace, Bounds, ContentMask, Context, Div, ElementId, Hsla, ImageSource, ImgResourceLoader, InspectedPart, KeyDownEvent, MouseButton,
    MouseUpEvent, ObjectFit, Pixels, Role, SharedString, Stateful, Toggled, Window, canvas, div, img, list, percentage, point, px, size,
};

use super::block::{Block, gutter};
use super::model::{Node, tree};
use super::moves::CONTENT;
use super::*;
use crate::look::page::length;
use crate::look::{fade, floating, look, mix, radius, text};
use crate::ui::composer::limits::grouped;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::code_lines::{Metrics, code_lines, width};
use crate::ui::kit::dropdown_menu::dropdown_menu;
use crate::ui::kit::input::{Field, inner_style};
use crate::ui::kit::markdown::image_source;
use crate::ui::kit::menu;
use crate::ui::kit::motion::Wheels;
use crate::ui::kit::popover::{Initial, Popover};
use crate::ui::kit::scroll_area::{Kind, ScrollArea, Scrollbars};
use crate::ui::kit::selectable::selectable;
use crate::ui::kit::spinner::ticks;
use crate::ui::kit::text_shimmer::TextShimmer;
use crate::ui::kit::tooltip::{Tooltip, tip};
use crate::ui::kit::{focus_ring, focus_visible, motion, sideways, tabular};

pub const LINE: Pixels = px(24.);
/// How far beyond the view the list draws its entries.
pub const OVERDRAW: Pixels = px(400.);
/// What is left of `radius::PANEL` inside of a 6 px padding.
const ROW: Pixels = px(9.84);

fn glyph(id: impl Into<gpui_kit::ElementId>, name: impl Into<SharedString>, icon: &str) -> Button {
    Button::new(id).variant(Variant::Ghost).size_of(Size::Sm).w(px(28.)).px_0().name(name).icon(icon, length(16.))
}

/// A chevron that turns by `to` of a circle while what it stands for is open.
fn chevron(id: impl Into<ElementId>, name: &str, size: f32, open: bool, to: f32, window: &mut Window, cx: &mut App) -> crate::ui::icons::Icon {
    let policy = Transition::new(duration::STANDARD).easing(motion::easing(motion::ENTER));
    let turn = transition(id.into(), if open { to } else { 0. }, policy, window, cx);
    icon(name, size).rotate(percentage(turn))
}

/// The button before what folds.
fn fold(id: ElementId, name: String, open: bool, window: &mut Window, cx: &mut App) -> Button {
    let sign = chevron(id, "chevron-right", 16., open, 0.25, window, cx);
    Button::new("fold").variant(Variant::Ghost).size_of(Size::Sm).w(px(28.)).px_0().name(name).child(sign)
}

/// The face of who wrote a comment: their picture, or their initials until there is one that can be shown.
fn portrait(author: &Author, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let (border, muted) = (look(cx).border, look(cx).surface_muted);
    let initials: String = author.name.split_whitespace().take(2).filter_map(|part| part.chars().next()).flat_map(char::to_uppercase).collect();
    let source = author.image.as_deref().and_then(image_source);
    // One that is there already shows at once, and one that was waited for fades in.
    let loaded = match &source {
        Some(ImageSource::Resource(resource)) => window.use_asset::<ImgResourceLoader>(resource, cx).map(|picture| picture.is_ok()),
        source => Some(source.is_some()),
    };
    let frame = text(div(), 500, 10., 14.)
        .id("author")
        .role(Role::Image)
        .aria_label(author.name.clone())
        .relative()
        .flex()
        .flex_none()
        .size(px(28.))
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(border)
        .bg(muted);
    match source.filter(|_| loaded != Some(false)) {
        Some(source) => {
            let picture = img(source).size_full().rounded_full().object_fit(ObjectFit::Cover);
            frame.child(div().id("picture").absolute().inset_0().opacity(if loaded.is_some() { 1. } else { 0. }).transition_colors(duration::STANDARD).child(picture))
        }
        None => frame.child(initials),
    }
}

/// How wide the gutter of a block's rows is.
pub fn gutter_of(review: &DiffReview, block: &Block) -> Pixels {
    gutter(review.digits.get() * block.file.digits() as f32, block.split(), review.commentable(block))
}

/// An entry of the list, where the state is not being changed: what the caller draws may read it.
fn entry(review: &Entity<DiffReview>, item: Item, window: &mut Window, cx: &mut App) -> AnyElement {
    let own = review.read(cx);
    let theirs = match &item {
        Item::Strip(at, hunk) => own.slots.strip.clone().map(|draw| (draw, *at, *hunk)),
        Item::Instead(at) => own.slots.instead.clone().map(|(_, draw)| (draw, *at, None)),
        Item::Turn(turn) => {
            // The list is being laid out, so it cannot be asked how high it is; no more than the window shows of it.
            let (turn, room) = (turn.clone(), window.viewport_size().height);
            let (mut rows, mut high) = (Vec::new(), px(0.));
            for item in turn.items.iter() {
                if high > room {
                    break;
                }
                high += review.read(cx).about(item, cx);
                rows.push(entry(review, item.clone(), window, cx));
            }
            let whole = rows.len() == turn.items.len();
            return turn.sway.frame(rows, whole, cx.background_executor().now()).into_any_element();
        }
        _ => None,
    };
    match theirs {
        Some((draw, at, hunk)) => {
            let file = own.files[at].clone();
            let open = own.is_open(&file);
            div().id(SharedString::from(format!("{}:strip-{hunk:?}", file.id))).w_full().child(draw(&file, hunk, open, window, cx)).into_any_element()
        }
        None => review.update(cx, |review, cx| review.item(item, window, cx)),
    }
}

/// A button among words.
fn word(id: &'static str, label: &'static str, cx: &App) -> Button {
    text(Button::new(id).variant(Variant::Ghost).size_of(Size::Sm), 500, 12., 16.).min_h(px(24.)).px(px(6.)).text_color(look(cx).foreground).label(label)
}

/// A button with its name and its key over it.
fn keyed(id: &'static str, label: &'static str, keys: Option<&'static str>, button: Button) -> AnyElement {
    let tooltip = Tooltip::rich(move |_, _| div().flex().items_center().gap(px(8.)).child(label).children(keys.map(Caps)));
    tooltip.on(div().id(id).child(button.name(label))).into_any_element()
}

/// The keys of a shortcut, as this control draws them: tinted with the text's own color.
#[derive(IntoElement)]
struct Caps(&'static str);

impl RenderOnce for Caps {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = window.text_style().color;
        let caps = self.0.split('+').map(|key| {
            let (sign, name) = match (key, cfg!(target_os = "macos")) {
                ("mod", true) => ("⌘".into(), "Command"),
                ("mod", false) => ("Ctrl".into(), "Control"),
                ("enter", true) => ("↵".into(), "Enter"),
                ("enter", false) => ("Enter".into(), "Enter"),
                ("escape", _) => ("esc".into(), "Escape"),
                _ => (key.to_uppercase(), key),
            };
            text(div(), 500, 12., 16.)
                .id(key)
                .role(Role::Label)
                .aria_label(name)
                .font_family(look(cx).popup.family.clone())
                .flex()
                .flex_none()
                .h(px(18.))
                .min_w(px(18.))
                .items_center()
                .justify_center()
                .px(px(3.))
                .rounded(px(4.))
                .border_1()
                .border_color(fade(color, 0.2))
                .bg(fade(color, 0.1))
                .child(sign)
        });
        div().flex().flex_none().items_center().gap(px(2.)).children(caps)
    }
}

/// What a block's rows stand on: a gap's have a ground of their own, but for its gutter.
fn ground(block: &Block, cx: &App) -> Hsla {
    let look = look(cx);
    if block.hunk.is_none() { mix(look.surface_muted, 0.3, look.background) } else { look.background }
}

fn small(cx: &App) -> Div {
    text(div(), 400, 12., 16.).text_color(look(cx).text_muted)
}

fn mono(cx: &App) -> Div {
    text(div(), 400, 12., 16.).font(look(cx).mono.clone())
}

/// "just now", "5m ago", "3h ago" or the day.
fn ago(created: i64, now: jiff::Timestamp) -> Option<String> {
    let created = jiff::Timestamp::from_millisecond(created).ok().filter(|created| created.as_millisecond() != 0)?;
    let seconds = (now.as_millisecond() - created.as_millisecond()).max(0) as f64 / 1000.;
    let (minutes, hours) = ((seconds.round() / 60.).round(), ((seconds.round() / 60.).round() / 60.).round());
    Some(match () {
        () if seconds.round() < 60. => "just now".into(),
        () if minutes < 60. => format!("{minutes}m ago"),
        () if hours < 24. => format!("{hours}h ago"),
        () => created.to_zoned(jiff::tz::TimeZone::system()).strftime("%b %-d").to_string(),
    })
}

struct Labels {
    accept: &'static str,
    reject: &'static str,
}

fn labels(file: &File) -> Labels {
    match file.status {
        Status::Added if file.units().len() == 1 => Labels { accept: "Accept", reject: "Delete file" },
        Status::Deleted if file.units().len() == 1 => Labels { accept: "Delete file", reject: "Keep file" },
        _ => Labels { accept: "Accept", reject: "Reject" },
    }
}

impl DiffReview {
    pub(super) fn header_height(&self) -> Pixels {
        if self.options.alone { px(32.) } else { px(40.) }
    }

    pub(super) fn hunk_height(&self) -> Pixels {
        if self.options.alone { px(0.) } else { px(36.) }
    }

    pub(super) fn gap_height(&self) -> Pixels {
        if self.options.alone { px(24.) } else { px(32.) }
    }

    /// The lines that came and went. Those of a file and of all files roll to a new number, as `rolls` calls them.
    fn counts(&self, rolls: Option<SharedString>, added: usize, removed: usize, faint: f32, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let [more, less] = self.change_colors(cx);
        let alone = self.options.alone;
        let (size, line) = if alone { (11., 11.) } else { (12., 16.) };
        let mut count = |sign: &'static str, value: usize| match &rolls {
            Some(id) => div().flex().child(sign).child(motion::wheels(ElementId::from((ElementId::from(id.clone()), sign)), value as f64, &grouped(value), size, line, 1., Wheels::Eased, window, cx)),
            None => div().child(format!("{sign}{value}")),
        };
        let (added, removed) = (count("+", added), count("−", removed));
        text(mono(cx), 400, size, line)
            .id("counts")
            .font_features(tabular())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .opacity(faint)
            .transition_colors(duration::STANDARD)
            .child(added.text_color(more))
            .when(!alone, |counts| counts.child(div().text_color(fade(look(cx).text_muted, 0.4)).child("/")))
            .child(removed.text_color(less))
    }

    fn file_counts(&self, file: &File, window: &mut Window, cx: &mut App) -> AnyElement {
        let faint = if self.progress(file) == Progress::Done(Decision::Rejected) { 0.5 } else { 1. };
        match file.binary {
            true => small(cx).flex_none().opacity(faint).child("Binary").into_any_element(),
            false => self.counts(Some(file.id.clone()), file.added, file.removed, faint, window, cx).into_any_element(),
        }
    }

    fn file_icon(&self, file: &File, cx: &App) -> impl IntoElement + use<> {
        let look = look(cx);
        let [added, removed] = self.change_colors(cx);
        let (name, color) = match file.status {
            Status::Added => ("file-plus", added),
            Status::Deleted => ("file-minus", removed),
            Status::Renamed => ("file-symlink", look.accent),
            Status::Modified => ("diff", look.text_muted),
        };
        icon(name, length(16.)).flex_none().text_color(color)
    }

    /// The sign of how far `of`, a file or a change, is decided. It grows in when that has just changed.
    fn progress_icon(&self, of: &SharedString, progress: Progress, window: &mut Window, cx: &mut App) -> Option<impl IntoElement + use<>> {
        let [accepted, rejected] = self.change_colors(cx);
        let (name, color) = match progress {
            Progress::Pending => return None,
            Progress::Partial => ("contrast", look(cx).text_muted),
            Progress::Done(Decision::Accepted) => ("check", accepted),
            Progress::Done(Decision::Rejected) => ("close", rejected),
        };
        let now = cx.background_executor().now();
        let still = look(cx).reduced_motion || self.decided.is_none_or(|decided| now.saturating_duration_since(decided) > CONTENT);
        let elapsed = motion::entering(ElementId::from((ElementId::from(of.clone()), name)), false, CONTENT, window, cx);
        let come = if still { 1. } else { motion::along(elapsed, CONTENT, motion::ENTER) };
        let glyph = div().scale(0.5 + 0.5 * come).fade(come).child(icon(name, length(14.)).flex_none().text_color(color));
        Some(div().flex().flex_none().size(px(14.)).items_center().justify_center().child(glyph))
    }

    // The list's entries.

    fn header(&self, at: usize, window: &mut Window, cx: &mut Context<DiffReview>) -> AnyElement {
        let file = self.files[at].clone();
        let (open, progress, width) = (self.is_open(&file), self.progress(&file), self.room.get());
        let alone = self.options.alone;
        let decided = progress != Progress::Pending && !file.streaming;
        let name = format!("{} {}", if open { "Collapse" } else { "Expand" }, file.path);
        let (sign, counts) = (fold((ElementId::from(file.id.clone()), "fold").into(), name, open, window, cx), self.file_counts(&file, window, cx));
        let look = look(cx).clone();
        let (folder, name) = file.path.rsplit_once('/').map_or(("", &*file.path), |(folder, name)| (&file.path[..folder.len() + 1], name));
        let title = if alone { text(div(), 400, 12., 16.) } else { mono(cx) };
        let title = title
            .flex()
            .min_w_0()
            .when(!folder.is_empty(), |title| title.child(div().min_w_0().truncate().when(!alone, |folder| folder.text_color(look.text_muted)).child(folder.to_owned())))
            .child(div().min_w_0().max_w_full().flex_shrink_0().truncate().child(name.to_owned()))
            .children(file.old_path.as_ref().filter(|_| width >= px(448.)).map(|old| div().ml(px(8.)).min_w_0().truncate().text_color(look.text_muted).child(format!("from {old}"))));
        let status = if file.streaming {
            Some(text(div(), 400, 12., 16.).flex_none().child(TextShimmer::new("editing", "Editing")).into_any_element())
        } else {
            self.progress_text(&file)
                .filter(|_| width >= px(384.))
                .map(|label| small(cx).flex().flex_none().items_center().gap(px(4.)).children(self.progress_icon(&file.id, progress, window, cx)).child(label).into_any_element())
        };
        let toggle = {
            let file = file.clone();
            Self::click(cx, move |this, _, cx| this.set_open(&file.id, !open, cx))
        };
        let named = div().flex().min_w_0().items_center().gap(px(8.)).child(self.file_icon(&file, cx)).child(title);
        let header = div().id("file-header").data("slot", "diff-review-file-header").flex().h(self.header_height()).w_full().items_center().bg(look.background);
        if alone {
            let strip = self.slots.strip.clone().map(|draw| draw(&file, None, open, window, cx));
            return header
                .gap(px(6.))
                .pl(px(8.))
                .pr(px(12.))
                .child(sign.size(px(20.)).min_h_0().text_color(look.text_muted).expanded(open).data("aria-controls", &file.id).on_click(toggle))
                .child(named)
                .child(div().flex().flex_1().flex_shrink_0().items_center().children(strip))
                .child(counts)
                .into_any_element();
        }
        header
            .gap(px(8.))
            .px(px(6.))
            .border_b_1()
            .border_color(look.border)
            .child(sign.expanded(open).data("aria-controls", &file.id).on_click(toggle))
            .child(named.flex_1())
            .children(status)
            .child(counts)
            .children((!self.options.read_only).then(|| self.file_actions(&file, decided, cx)))
            .into_any_element()
    }

    fn file_actions(&self, file: &Rc<File>, decided: bool, cx: &mut Context<DiffReview>) -> AnyElement {
        let act = |decision| {
            let file = file.clone();
            Self::click(cx, move |this, _, cx| this.decide_file(&file, decision, cx))
        };
        if decided {
            return Button::new("undo").variant(Variant::Ghost).size_of(Size::Sm).icon("undo-2", length(16.)).label("Undo").on_click(act(None)).into_any_element();
        }
        let labels = labels(file);
        let reject = if labels.reject == "Reject" { "Reject file" } else { labels.reject };
        let accept = match labels.accept {
            _ if file.stale => "Changed on disk, review it first",
            "Accept" => "Accept file",
            other => other,
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .child(keyed("reject", reject, Some("shift+x"), glyph("reject-file", reject, "close").disabled(file.streaming).on_click(act(Some(Decision::Rejected)))))
            .child(keyed("accept", accept, (!file.stale).then_some("shift+y"), glyph("accept-file", accept, "check").disabled(file.streaming || file.stale).on_click(act(Some(Decision::Accepted)))))
            .into_any_element()
    }

    fn stale(&self, cx: &App) -> AnyElement {
        let look = look(cx);
        small(cx)
            .flex()
            .items_start()
            .gap(px(8.))
            .border_b_1()
            .border_color(look.border)
            .px(px(12.))
            .py(px(8.))
            .child(icon("triangle-alert", length(14.)).mt(px(1.)).flex_none().text_color(look.warning))
            .child("Changed on disk after this edit. Accepting is off until the diff is refreshed.")
            .into_any_element()
    }

    fn said(&self, at: usize, cx: &mut Context<DiffReview>) -> AnyElement {
        let file = &self.files[at];
        let id = file.id.clone();
        let load = self.is_large(file).then(|| {
            Button::new("load").variant(Variant::Secondary).size_of(Size::Sm).label("Load diff").on_click(Self::click(cx, move |this, _, cx| {
                this.loaded.insert(id.clone());
                this.redraw(cx);
            }))
        });
        text(div(), 400, 14., 20.)
            .flex()
            .min_h(px(48.))
            .items_center()
            .justify_between()
            .gap(px(12.))
            .px(px(12.))
            .py(px(8.))
            .text_color(look(cx).text_muted)
            .children(self.note(file))
            .children(load)
            .into_any_element()
    }

    fn gap_bar(&self, at: usize, index: usize, cx: &mut Context<DiffReview>) -> AnyElement {
        let file = &self.files[at];
        let (mut over, last) = gaps(file);
        let gap = if index < over.len() { over.swap_remove(index) } else { last.expect("a file with this bar has it") };
        let hidden = gap.count.map(|count| count - self.shown_lines(&file.id, index));
        let label = hidden.map_or("Unchanged lines below".to_owned(), |hidden| plural(hidden, if self.options.alone { "unmodified line" } else { "unchanged line" }));
        let expandable = file.texts.iter().any(Option::is_some);
        let button = |id: &'static str, label: String, icon: &str, top: Option<usize>, bottom: Option<usize>| {
            let file = file.id.clone();
            glyph(id, label.clone(), icon).tooltip(label).on_click(Self::click(cx, move |this, _, cx| this.expand(file.clone(), index, top, bottom, cx)))
        };
        let buttons = match hidden.filter(|_| expandable) {
            Some(hidden) if hidden <= STEP => vec![button("all", format!("Show {label}"), "move-vertical", Some(hidden), None)],
            Some(_) => {
                let up = (gap.edge != Edge::End).then(|| button("up", "Show 20 more lines above the next change".into(), "arrow-up", None, Some(STEP)));
                let down = (gap.edge != Edge::Start).then(|| button("down", "Show 20 more lines below the previous change".into(), "arrow-down", Some(STEP), None));
                up.into_iter().chain(down).collect()
            }
            None => Vec::new(),
        };
        let look = look(cx);
        if self.options.alone {
            let faint = mix(look.foreground, 0.5, look.background);
            return text(div(), 400, 11., 16.)
                .flex()
                .h(self.gap_height())
                .items_center()
                .gap(px(4.))
                .px(px(8.))
                .text_color(faint)
                .bg(mix(look.foreground, 0.03, look.background))
                .children(buttons.into_iter().map(|button| button.h(px(24.)).min_h_0().text_color(faint)))
                .child(div().min_w_0().truncate().when(!expandable, |label| label.pl(px(4.))).child(label))
                .into_any_element();
        }
        small(cx)
            .flex()
            .h(self.gap_height())
            .items_center()
            .gap(px(4.))
            .border_y_1()
            .border_dashed()
            .border_color(look.border)
            .bg(fade(look.surface_muted, 0.4))
            .pl(px(8.))
            .pr(px(12.))
            .children(buttons)
            .child(div().min_w_0().truncate().when(!expandable, |label| label.pl(px(4.))).child(label))
            .into_any_element()
    }

    fn hunk_header(&mut self, at: usize, index: usize, window: &mut Window, cx: &mut Context<DiffReview>) -> AnyElement {
        if self.options.alone {
            return div().into_any_element();
        }
        let file = self.files[at].clone();
        let hunk = &file.hunks[index];
        let decision = self.decisions.get(&hunk.id).copied();
        let blank = self.hide_whitespace && decision.is_none() && !self.block(at, index).changes;
        let counts = self.counts(None, hunk.added, hunk.removed, if decision.is_some() { 0.6 } else { 1. }, window, cx);
        let actions = (!self.options.read_only).then(|| self.hunk_actions(&file, hunk, decision, window, cx));
        let look = look(cx).clone();
        let said = decision.map(|decision| {
            let progress = self.progress_icon(&hunk.id, Progress::Done(decision), window, cx);
            let word = if decision == Decision::Accepted { "Accepted" } else { "Rejected" };
            div().flex().flex_none().items_center().gap(px(8.)).children(progress).child(div().font_weight(gpui_kit::FontWeight::MEDIUM).child(word))
        });
        let place = div()
            .flex()
            .flex_1()
            .min_w_0()
            .gap(px(8.))
            .text_color(look.text_muted)
            .child(div().flex_none().child(hunk.range()))
            .children(hunk.heading.clone().map(|heading| div().relative().top(px(0.5)).min_w_0().truncate().font(look.mono.clone()).child(heading)));
        let current = self.current.as_ref() == Some(&hunk.id);
        let id = hunk.id.clone();
        text(div(), 400, 12., 16.)
            .id("hunk-header")
            .data("slot", "diff-review-hunk-header")
            .relative()
            .flex()
            .h(self.hunk_height())
            .w_full()
            .items_center()
            .gap(px(8.))
            .border_y_1()
            .border_color(look.border)
            .bg(mix(look.foreground, 0.07, look.surface))
            .pl(px(12.))
            .pr(px(6.))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| this.choose(&id, cx)))
            .child(div().id("current").absolute().left_0().top_0().bottom_0().w(px(2.)).bg(look.foreground).opacity(if current { 1. } else { 0. }).transition_colors(duration::STANDARD))
            .children(said)
            .child(place)
            .when(blank, |header| header.child(div().flex_none().text_color(look.text_muted).child("Whitespace only")))
            .child(counts)
            .children(actions)
            .into_any_element()
    }

    fn hunk_actions(&self, file: &Rc<File>, hunk: &Hunk, decision: Option<Decision>, window: &mut Window, cx: &mut Context<DiffReview>) -> AnyElement {
        let id = hunk.id.clone();
        let act = move |decision, cx: &Context<DiffReview>| {
            let id = id.clone();
            Self::click(cx, move |this, _, cx| this.decide_hunk(&id, decision, cx))
        };
        let actions = div().flex().flex_none().items_center().gap(px(4.));
        if decision.is_some() {
            let shown = self.open.get(&hunk.id) == Some(&true);
            let (id, word) = (hunk.id.clone(), if shown { "Hide" } else { "Show" });
            let show = Self::click(cx, move |this, _, cx| this.set_open(&id, !shown, cx));
            let sign = chevron((ElementId::from(hunk.id.clone()), "fold"), "chevron-down", 16., shown, 0.5, window, cx);
            return actions
                .child(Button::new("show").variant(Variant::Ghost).size_of(Size::Sm).label(word).name(format!("{word} {}", hunk.range().to_lowercase())).child(sign).on_click(show))
                .child(Button::new("undo").variant(Variant::Ghost).size_of(Size::Sm).icon("undo-2", length(16.)).label("Undo").on_click(act(None, cx)))
                .into_any_element();
        }
        let labels = labels(file);
        let accept = if file.stale { "Changed on disk, review it first" } else { labels.accept };
        let button = |id: &'static str, variant, glyph, label: &'static str| Button::new(id).variant(variant).size_of(Size::Sm).icon(glyph, length(16.)).label(label);
        actions
            .child(keyed("reject", labels.reject, Some("x"), button("reject-hunk", Variant::Ghost, "close", labels.reject).disabled(file.streaming).on_click(act(Some(Decision::Rejected), cx))))
            .child(keyed(
                "accept",
                accept,
                (!file.stale).then_some("y"),
                button("accept-hunk", Variant::Secondary, "check", labels.accept).disabled(file.streaming || file.stale).on_click(act(Some(Decision::Accepted), cx)),
            ))
            .into_any_element()
    }

    pub(super) fn metrics(&self, block: &Block, range: &Range<usize>, cx: &App) -> Metrics {
        let look = look(cx);
        Metrics {
            font: look.mono.clone(),
            size: px(14.),
            line: LINE,
            wrap: self.wrap || block.split(),
            sides: if block.split() { 2 } else { 1 },
            gutter: gutter_of(self, block),
            before: px(0.),
            after: px(16.),
            pad: (if self.edge(block, range.start) { px(4.) } else { px(0.) }, if self.edge(block, range.end) { px(4.) } else { px(0.) }),
            back: look.background,
            rule: look.border,
        }
    }

    fn lines(&mut self, block: Rc<Block>, range: Range<usize>, window: &mut Window, cx: &mut Context<DiffReview>) -> AnyElement {
        let metrics = self.metrics(&block, &range, cx);
        let last = range.end == block.len();
        let caret = block.file.streaming && last && block.hunk == Some(block.file.hunks.len() - 1);
        let mut lines = code_lines("lines", block.clone(), metrics.clone()).range(range.clone()).caret(caret.then(|| fade(look(cx).foreground, 0.6)));
        if let Some(draft) = self.composer.as_ref().and(self.draft.as_ref()).filter(|draft| draft.block == block.id) {
            lines = lines.spot(draft.range().end - 1, usize::from(draft.column == Column::Of(Side::New)), self.spot.clone());
        }
        let commentable = self.commentable(&block);
        if commentable {
            let (this, block) = (cx.weak_entity(), block.clone());
            lines = lines.on_press(move |press, row, side, window, cx| drop(this.update(cx, |this, cx| this.press(&block, press, row, side, window, cx))));
        }
        let look = look(cx).clone();
        let (decided, ground) = (self.decided(&block).is_some(), ground(&block, cx));
        let place: SharedString = format!("{}:{}", block.id, range.start).into();
        let inside = if metrics.wrap {
            self.sideways.take_if(|(id, ..)| *id == block.id);
            lines.into_any_element()
        } else {
            let edge = self.edge(&block, range.end);
            let scroll = self.scrolls.entry((block.id.clone(), if self.options.bare { range.start / CHUNK } else { 0 })).or_default();
            if let Some((row, found)) = self.sideways.as_ref().filter(|(id, row, _)| *id == block.id && range.contains(row)).map(|(_, row, found)| (*row, found.clone())) {
                let room = scroll.bounds().size.width;
                if room > px(0.) {
                    if let Some(text) = block.columns().find_map(|column| block.row(row, column)).map(|row| row.text.clone()) {
                        let [from, to] = [found.start, found.end].map(|at| width(text.get(..at).unwrap_or(&text), &metrics, window));
                        let gone = -scroll.offset().x;
                        if from < gone || metrics.gutter + to - gone > room {
                            scroll.set_offset(point(-from, scroll.offset().y));
                        }
                    }
                    self.sideways = None;
                } else {
                    window.request_animation_frame();
                }
            }
            let row = div().flex().flex_none().min_w_full().child(lines);
            // What stands between two edges scrolls as one; the last part of it has the bar.
            if edge {
                ScrollArea::plain("scroll", ScrollbarAxis::Horizontal).wide().track_scroll(scroll).child(row).into_any_element()
            } else {
                let mut area = sideways::keeps(div().id("scroll"), scroll).flex().overflow_x_scroll().child(row);
                area.style().restrict_scroll_to_axis = Some(true);
                area.into_any_element()
            }
        };
        let mut whole = div()
            .id(place)
            .when(block.hunk.is_some(), |whole| whole.data("slot", "diff-review-hunk"))
            .w_full()
            .bg(ground)
            .text_color(look.foreground)
            .opacity(if decided { 0.6 } else { 1. })
            .transition_colors(duration::FAST)
            .child(inside);
        if let Some(hunk) = block.hunk.map(|hunk| block.file.hunks[hunk].id.clone()) {
            whole = whole.on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| this.choose(&hunk, cx)));
        }
        if !commentable {
            let review = self.focus.clone();
            whole = whole.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                let review = review.clone();
                window.defer(cx, move |window, cx| review.focus(window, cx));
            });
        }
        if commentable && range.contains(&self.line_at(&block).1) {
            let handle = self.line_handle(&block.id, cx).tab_stop(true);
            whole = whole.track_focus(&handle).on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| this.line_key(&block, event, window, cx)));
        }
        whole.into_any_element()
    }

    fn thread_card(&mut self, block: Rc<Block>, row: usize, window: &mut Window, cx: &mut Context<DiffReview>) -> AnyElement {
        let items = self.thread(&block, row);
        let Some((first, _)) = items.iter().find(|(_, deleted)| !deleted).or(items.first()).cloned() else { return div().into_any_element() };
        let left: Vec<_> = items.iter().filter(|(_, deleted)| !deleted).collect();
        let range = first.target.range();
        let title = if left.len() > 1 { format!("{} comments on {range}", left.len()) } else { format!("Comment on {range}") };
        let open = !self.folded.contains(&first.id);
        let (key, name) = (first.id.clone(), format!("{} {}", if open { "Collapse" } else { "Expand" }, title.to_lowercase()));
        let high: Rc<Cell<Pixels>> = window.use_keyed_state((ElementId::from(SharedString::from(first.id.clone())), "height"), cx, |_, _| Rc::<Cell<Pixels>>::default()).read(cx).clone();
        let last = high.clone();
        let toggle = Self::click(cx, move |this, _, cx| {
            let opens = this.folded.remove(&key);
            if !opens {
                this.folded.insert(key.clone());
            }
            if !look(cx).reduced_motion {
                this.folding = Some((key.clone(), Sway::new(opens, true, last.get(), cx.background_executor().now())));
            }
            this.list.remeasure();
            cx.notify();
        });
        let sign = fold((ElementId::from(SharedString::from(first.id.clone())), "fold").into(), name, open, window, cx);
        let look = look(cx).clone();
        let metrics = self.metrics(&block, &(0..0), cx);
        let head = text(div(), 400, 12., 16.)
            .flex()
            .h(px(36.))
            .min_w_0()
            .items_center()
            .gap(px(6.))
            .pl(px(6.))
            .pr(px(12.))
            .child(sign.expanded(open).on_click(toggle))
            .child(div().min_w_0().truncate().font_weight(gpui_kit::FontWeight::MEDIUM).child(title))
            .children(first.target.change().map(|change| div().flex_none().text_color(look.text_muted).child(change)))
            .children(left.first().filter(|_| !open).map(|(comment, _)| div().min_w_0().flex_1().truncate().text_color(look.text_muted).child(format!("· {}", comment.text.replace('\n', " ")))));
        let (border, subtle, back, family) = (look.border, look.border_subtle, look.surface, look.popup.family.clone());
        let folding = self.folding.as_ref().is_some_and(|(id, _)| *id == first.id);
        let body = (open || folding).then(|| {
            let rows: Vec<_> = items.iter().enumerate().map(|(index, (comment, deleted))| self.comment(&block, comment, *deleted, index == 0, window, cx)).collect();
            let measure = canvas(move |bounds, _, _| high.set(bounds.size.height), |_, (), _, _| {}).absolute().top(px(-1.)).left_0().size_full();
            let body = div().relative().flex().flex_col().border_t_1().border_color(subtle).children(rows).child(measure);
            match self.folding.as_ref().filter(|_| folding) {
                Some((_, sway)) => sway.frame(vec![body.into_any_element()], true, cx.background_executor().now()),
                None => body,
            }
        });
        let ground = ground(&block, cx);
        div()
            .id(SharedString::from(format!("{}:thread-{row}", block.id)))
            .bg(ground)
            .py(px(6.))
            .pl(metrics.gutter)
            .pr(px(12.))
            .child(text(div(), 400, 14., 20.).font_family(family).flex().flex_col().overflow_hidden().rounded(radius::PANEL).border_1().border_color(border).bg(back).child(head).children(body))
            .into_any_element()
    }

    fn comment(&self, block: &Rc<Block>, comment: &DiffComment, deleted: bool, first: bool, window: &mut Window, cx: &mut Context<DiffReview>) -> Stateful<Div> {
        let id = SharedString::from(comment.id.clone());
        let row = div().id(id.clone()).data("slot", "diff-review-comment").flex().when(!first, |row| row.border_t_1().border_color(look(cx).border));
        if deleted {
            let id = comment.id.clone();
            let undo = word("undo", "Undo", cx).on_click(Self::click(cx, move |this, _, cx| this.restore(&id, cx)));
            let said = small(cx).flex().items_center().gap(px(4.)).px(px(12.)).py(px(6.)).child("Comment deleted ·").child(div().my(px(-4.)).child(undo));
            let now = cx.background_executor().now();
            let sway = self.deleted.iter().find(|deleted| deleted.comment.id == comment.id).and_then(|deleted| deleted.sway.as_ref());
            // One that has folded is taken out a moment later.
            return match sway.filter(|sway| sway.runs(now) || !sway.opens()) {
                Some(sway) => row.child(sway.frame(vec![said.into_any_element()], true, now)),
                None => row.child(said),
            };
        }
        let avatar = portrait(&comment.author, window, cx);
        let look = look(cx).clone();
        let when = ago(comment.created_at, jiff::Timestamp::now());
        let said = div()
            .min_w_0()
            .flex_1()
            .child(
                text(div(), 400, 12., 16.)
                    .flex()
                    .gap(px(6.))
                    .child(div().font_weight(gpui_kit::FontWeight::MEDIUM).child(comment.author.name.clone()))
                    .children(when.map(|when| div().text_color(look.text_muted).child(when))),
            )
            .child(div().mt(px(2.)).child(comment.text.clone()));
        let actions = (!comment.read_only).then(|| {
            let start: String = comment.text.chars().take(40).collect();
            let (own, block, gone) = (comment.clone(), block.clone(), comment.id.clone());
            let focus = window.use_keyed_state((ElementId::from(id.clone()), "actions"), cx, |_, cx| cx.focus_handle()).read(cx).clone();
            let shown = focus.contains_focused(window, cx);
            div()
                .id("actions")
                .flex()
                .flex_none()
                .items_start()
                .my(px(-4.))
                .track_focus(&focus)
                .opacity(if shown { 1. } else { 0. })
                .group_hover(id.clone(), |actions| actions.opacity(1.))
                .transition_colors(duration::FAST)
                .child(glyph("edit", format!("Edit comment: {start}"), "pencil").tooltip("Edit").on_click(Self::click(cx, move |this, window, cx| this.edit(&block, &own, window, cx))))
                .child(glyph("delete", format!("Delete comment: {start}"), "delete").tooltip("Delete").on_click(Self::click(cx, move |this, _, cx| this.delete(&gone, cx))))
        });
        row.group(id).gap(px(10.)).px(px(12.)).py(px(10.)).child(avatar).child(said).children(actions)
    }

    fn item(&mut self, item: Item, window: &mut Window, cx: &mut Context<DiffReview>) -> AnyElement {
        let (place, header) = (item.place(), matches!(item, Item::Header(_) | Item::End));
        let inside = match item {
            Item::Strip(..) | Item::Instead(_) | Item::Turn(_) => unreachable!("the caller draws them"),
            Item::Header(at) => {
                self.color(&self.files[at].clone(), true, cx);
                self.header(at, window, cx)
            }
            Item::Stale(_) => self.stale(cx),
            Item::Note(at) => self.said(at, cx),
            Item::Gap(at, gap) => self.gap_bar(at, gap, cx),
            Item::Hunk(at, hunk) => {
                self.color(&self.files[at].clone(), true, cx);
                self.hunk_header(at, hunk, window, cx)
            }
            Item::Lines(block, range) => {
                self.color(&block.file.clone(), true, cx);
                self.lines(block, range, window, cx)
            }
            Item::Thread(block, row) => self.thread_card(block, row, window, cx),
            Item::End => div().h(px(64.)).into_any_element(),
        };
        let place = place.map_or("end".to_owned(), |(at, hunk)| format!("{}:{hunk:?}", self.files[at].id));
        div().id(SharedString::from(place)).when(!header, |body| body.data("slot", "diff-review-file-body")).w_full().child(inside).into_any_element()
    }

    /// The headers that stay at the top while what is under them goes by: each with its place under the list's top.
    fn stuck(&mut self, window: &mut Window, cx: &mut Context<DiffReview>) -> Vec<(AnyElement, Pixels)> {
        let offset = self.list.logical_scroll_top();
        let (top, view) = (offset.item_ix, self.list.viewport_bounds());
        let list = self.list.clone();
        let y = |at: usize| list.bounds_for_item(at).map(|bounds| bounds.top() - view.top());
        let mut stuck = Vec::new();
        let under = if self.headless() { px(0.) } else { self.header_height() };
        // The change that is under the file's header, when its own header went past that.
        let at = (top..self.items.len()).find(|at| self.list.bounds_for_item(*at).is_none_or(|bounds| bounds.bottom() - view.top() > under));
        if let Some((file, Some(hunk))) = at.and_then(|at| self.items[at].place()).filter(|_| !self.options.alone) {
            let head = (0..=at.unwrap_or(top)).rev().find(|at| self.items[*at] == Item::Hunk(file, hunk));
            if let Some(head) = head.filter(|head| y(*head).is_none_or(|y| y < under)) {
                // In the long list it is part of the first lines, and leaves with them.
                let leaves = |item: &Item| item.place() != Some((file, Some(hunk))) || self.options.bare && matches!(item, Item::Lines(_, range) if range.start >= CHUNK);
                let end = (head..self.items.len()).find(|at| leaves(&self.items[*at]));
                if end.is_none_or(|end| end >= top) {
                    let end = end.and_then(y);
                    stuck.push((
                        div().id("stuck-hunk").occlude().w_full().child(self.hunk_header(file, hunk, window, cx)).into_any_element(),
                        end.map_or(under, |end| under.min(end - self.hunk_height())),
                    ));
                }
            }
        }
        if let Some((file, _)) = self.items.get(top).and_then(Item::place).filter(|_| !self.headless()) {
            let head = (0..=top).rev().find(|at| self.items[*at] == Item::Header(file));
            if let Some(head) = head.filter(|head| *head < top || offset.offset_in_item > px(0.)) {
                let end = (head..self.items.len()).find(|at| self.items[*at].place().is_none_or(|(of, _)| of != file)).and_then(y);
                stuck.push((div().id("stuck-file").occlude().w_full().child(self.header(file, window, cx)).into_any_element(), end.map_or(px(0.), |end| px(0.).min(end - self.header_height()))));
            }
        }
        stuck
    }

    /// Tells the end to end tests the next files below the view, whose headers a page keeps in its document.
    fn tell_below(&self, view: Bounds<Pixels>, window: &mut Window) {
        const NEXT: usize = 6;
        let drawn = |at: usize| self.list.bounds_for_item(at).is_some_and(|bounds| bounds.top() < view.bottom() + OVERDRAW);
        let top = self.list.logical_scroll_top().item_ix;
        let headers = self.items.iter().enumerate().skip(top).filter_map(|(at, item)| if let Item::Header(file) = item { Some((at, *file)) } else { None });
        for (below, (_, file)) in headers.filter(|(at, _)| !drawn(*at)).take(NEXT).enumerate() {
            let bounds = Bounds::new(point(view.left(), view.bottom() + OVERDRAW + self.header_height() * below as f32), size(view.size.width, self.header_height()));
            let words = InspectedPart { text: Some(self.files[file].path.to_string()), bounds, ..Default::default() };
            let header = InspectedPart { data: vec![("slot", "diff-review-file-header".into())], bounds, ..Default::default() };
            window.inspects_part(header, |window| window.inspects_part(words, |_| {}));
        }
    }

    // Around the list.

    pub fn tree(&self, window: &mut Window, cx: &mut Context<DiffReview>) -> impl IntoElement + use<> {
        let mut rows = Vec::new();
        self.nodes(&tree(&self.files), 0, &mut rows, window, cx);
        div().id("tree").role(Role::Tree).aria_label("Changed files").track_focus(&self.tree_focus).flex().flex_col().children(rows)
    }

    fn nodes(&self, nodes: &[Node], depth: usize, rows: &mut Vec<AnyElement>, window: &mut Window, cx: &mut Context<DiffReview>) {
        let active = self.top_file.as_ref().or_else(|| self.files.first().map(|file| &file.id));
        for node in nodes {
            let look = look(cx).clone();
            let (hover, press) = (look.surface_muted, look.surface_pressed);
            let row = |id: SharedString, name: SharedString, left: f32, back: Option<Hsla>| {
                base::Button::new(id)
                    .accessibility_label(name)
                    .flex()
                    .h(px(28.))
                    .w_full()
                    .items_center()
                    .justify_start()
                    .gap(px(6.))
                    .rounded(ROW)
                    .pl(px(depth as f32 * 20. + left))
                    .pr(px(8.))
                    .cursor_pointer()
                    .when_some(back, |row, back| row.bg(back))
                    .hover(move |row| row.bg(hover))
                    .active(move |row| row.bg(press))
                    .transition_colors(crate::look::duration::FAST)
            };
            match node {
                Node::Folder { path, name, children } => {
                    let open = !self.closed_folders.contains(path);
                    let folder = path.clone();
                    let toggle = Self::click(cx, move |this, _, cx| {
                        if !this.closed_folders.remove(&folder) {
                            this.closed_folders.insert(folder.clone());
                        }
                        cx.notify();
                    });
                    let muted = look.text_muted;
                    let sign = chevron((ElementId::from(SharedString::from(path.clone())), "fold"), "chevron-down", 14., !open, -0.25, window, cx);
                    let row = row(format!("folder:{path}").into(), name.clone().into(), 6., None)
                        .child(sign.flex_none().text_color(muted))
                        .child(icon(if open { "folder-open" } else { "folder" }, length(16.)).flex_none().text_color(muted))
                        .child(mono(cx).whitespace_nowrap().child(name.clone()))
                        .on_click(toggle);
                    rows.push(row.into_any_element());
                    if open {
                        self.nodes(children, depth + 1, rows, window, cx);
                    }
                }
                Node::File(at) => {
                    let file = &self.files[*at];
                    let progress = self.progress(file);
                    let done = matches!(progress, Progress::Done(_));
                    let id = file.id.clone();
                    let name = file.path.rsplit('/').next().unwrap_or(&file.path).to_owned();
                    let state =
                        if file.streaming { Some(ticks(px(14.), look.foreground).into_any_element()) } else { self.progress_icon(&file.id, progress, window, cx).map(IntoElement::into_any_element) };
                    let counts = self.file_counts(file, window, cx);
                    let title = mono(cx)
                        .id("name")
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .when(done, |title| title.text_color(look.text_muted))
                        .transition_colors(duration::FAST)
                        .when(progress == Progress::Done(Decision::Rejected), |title| title.line_through())
                        .child(name);
                    let row = row(format!("file:{id}").into(), file.path.clone(), 26., (active == Some(&id)).then_some(hover))
                        .child(self.file_icon(file, cx))
                        .child(title)
                        .child(counts)
                        .child(div().flex().flex_none().size(px(14.)).items_center().justify_center().children(state))
                        .on_click(Self::click(cx, move |this, _, cx| this.select_file(&id, cx)));
                    rows.push(row.into_any_element());
                }
            }
        }
    }

    fn files_button(&self, cx: &mut Context<DiffReview>) -> impl IntoElement + use<> {
        let (none, label, this) = (self.files.is_empty(), plural(self.files.len(), "file"), cx.weak_entity());
        let button = move |trigger: crate::ui::kit::popover::Trigger| {
            Button::new("file-list").variant(Variant::Ghost).size_of(Size::Sm).ml(px(-6.)).disabled(none).track_focus(&trigger.focus).icon("list-tree", length(16.)).label(label)
        };
        Popover::new("files-popover").trigger(button).w(px(288.)).p(px(4.)).name("Changed files").content(move |_, window, cx| {
            let tree = this.update(cx, |this, cx| this.tree(window, cx)).ok();
            div().id("files-list").max_h(px(320.)).overflow_y_scroll().children(tree)
        })
    }

    fn layout_toggle(&self, fits: bool, window: &mut Window, cx: &mut Context<DiffReview>) -> impl IntoElement + use<> {
        let split = self.layout == View::Split;
        let x = motion::spring("layout-fill", if split { 34. } else { 0. }, motion::MORPH, window, cx);
        let options = [(View::Unified, "Unified", "rows-2", true), (View::Split, "Split", "columns-2", fits)];
        let items = options.map(|(view, name, glyph, enabled)| {
            let on = view == self.layout;
            let look = crate::look::look(cx);
            let (over, back, resting) = (look.foreground, look.surface_muted, look.text_secondary);
            let focus = window.use_keyed_state(name, cx, |_, cx| cx.focus_handle()).read(cx).clone();
            let ring = focus_visible(&focus, window).then(|| focus_ring(px(9.96), 0., 1., cx));
            let item = base::Button::new(name)
                .track_focus(&focus)
                .tab_stop(on)
                .disabled(!enabled)
                .accessibility_label(name)
                .role(Role::RadioButton)
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .relative()
                .flex()
                .flex_none()
                .h(px(28.))
                .min_w(px(28.))
                .px(px(8.))
                .items_center()
                .justify_center()
                .rounded(px(9.96))
                .text_color(if on { over } else { resting })
                .when(!enabled, |item| item.opacity(0.45))
                .when(enabled, |item| item.cursor_pointer().hover(move |item| if on { item } else { item.bg(back).text_color(over) }))
                .child(icon(glyph, 14.))
                .children(ring)
                .on_click(Self::click(cx, move |this, _, cx| this.choose_view(view, cx)));
            tip(item, if enabled { name.into() } else { "Split needs more room".into() })
        });
        let look = look(cx);
        div()
            .id("layout")
            .role(Role::RadioGroup)
            .aria_label("Diff layout")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .p(px(length(3.)))
            .rounded(radius::PANEL)
            .bg(look.surface_muted)
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "left" | "right" | "up" | "down") && !event.keystroke.modifiers.modified() && fits {
                    cx.stop_propagation();
                    this.choose_view(if split { View::Unified } else { View::Split }, cx);
                    if split { window.focus_prev(cx) } else { window.focus_next(cx) }
                }
            }))
            .child(div().absolute().top(px(length(3.))).left(px(length(3.) + x)).w(px(30.)).h(px(28.)).rounded(px(7.)).bg(look.surface_thumb))
            .children(items)
    }

    fn view_options(&self, cx: &mut Context<DiffReview>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let muted = look(cx).surface_muted;
        let over = look(cx).foreground;
        // Its rows have their mark in a column of its own, as those of the dropdown menu.
        let row = |name: &'static str, on: bool, cx: &App| {
            let mark = div().size(px(16.)).when(on, |mark| mark.child(icon("check", length(16.)).text_color(look(cx).text_secondary)));
            menu::Item::new(name).checked(on).leading(mark).stays_open().gap(px(10.)).rounded(ROW)
        };
        dropdown_menu("view-options")
            .springs()
            .trigger(move |trigger| glyph("options", "View options", "settings-2").tooltip("View options").track_focus(&trigger.focus).when(trigger.open, |button| button.bg(muted).text_color(over)))
            .content(move |items, _, cx| {
                let Some(review) = this.upgrade() else { return items };
                let (hide, wrap, split) = {
                    let review = review.read(cx);
                    (review.hide_whitespace, review.wrap, review.layout == View::Split)
                };
                let (blanks, lines) = (review.clone(), review);
                items
                    .w(px(208.))
                    .item(row("Hide whitespace", hide, cx).on_select(move |_, cx| {
                        blanks.update(cx, |this, cx| {
                            this.keep_in_place();
                            this.hide_whitespace = !hide;
                            this.blocks.clear();
                            this.switched += 1;
                            this.redraw(cx);
                        })
                    }))
                    .item(row("Wrap lines", wrap || split, cx).disabled(split).on_select(move |_, cx| {
                        lines.update(cx, |this, cx| {
                            this.wrap(!wrap, cx);
                        })
                    }))
            })
    }

    fn composer(&self, anchor: Option<Bounds<Pixels>>, window: &Window, cx: &mut Context<DiffReview>) -> Option<impl IntoElement + use<>> {
        let (composer, draft) = self.composer.as_ref().zip(self.draft.as_ref())?;
        let anchor = anchor?;
        let edits = draft.edits.is_some();
        let label = format!("{} {}", if edits { "Edit comment on" } else { "Comment on" }, composer.target.describe().to_lowercase());
        let (path, state) = (composer.target.path.clone(), composer.text.clone());
        let focus = state.focus_handle(cx);
        let (focused, empty) = (focus.is_focused(window), state.read(cx).value().trim().is_empty());
        // The field grows by whole lines, and on the web by its text up to 256 px, in which the twelfth line is cut.
        let full = state.read(cx).content_height_f64() > 220.;
        let send = Self::click(cx, |this, window, cx| this.send(window, cx));
        let (this, microphone, owner) = (cx.weak_entity(), self.slots.microphone.clone(), cx.entity_id());
        let popover = Popover::new("composer")
            .springs()
            .anchor(anchor)
            .open(true)
            .on_change(move |open, _, cx| {
                if !open {
                    let _ = this.update(cx, |this, cx| this.close_composer(cx));
                }
            })
            .initial_focus(Initial::This(focus))
            .w(px(352.))
            .p(px(8.))
            .shadow(floating())
            .name(label.clone())
            .content(move |_, window, cx| {
                let microphone = microphone.as_ref().and_then(|draw| draw(&state, window, cx));
                let field = Field { label: format!("{label} in {path}").into(), ..Field::default() };
                // The engine keeps 10 px beside the text and 8 over it.
                let edges = gpui_kit::Edges { left: px(2.), right: px(2.), top: px(2.), bottom: px(2.) };
                let mut inside = gpui_kit::component::input::Textarea::new(&state).appearance(false).bordered(false).aria_label(field.label.clone());
                gpui_kit::Styled::style(&mut inside).refine(&inner_style(&field, edges, cx));
                let look = look(cx);
                let button =
                    Button::new("send").size_of(Size::Sm).w(px(28.)).px_0().name(if edits { "Save comment" } else { "Send comment" }).disabled(empty).icon("arrow-up", length(16.)).on_click(send);
                div()
                    .id("inside")
                    .data("slot", "diff-review-composer")
                    .data("owner", owner)
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(small(cx).px(px(4.)).flex().min_w_0().child(div().flex_none().child(format!("{label} ·\u{a0}"))).child(div().min_w_0().truncate().font(look.mono.clone()).child(path)))
                    .child(
                        div()
                            .flex()
                            .w_full()
                            .min_w_0()
                            .rounded(radius::CONTROL)
                            .border_1()
                            .border_color(if focused { look.foreground } else { look.border_strong })
                            .bg(look.surface_muted)
                            .child(
                                div().relative().flex_1().min_w_0().min_h(px(if full { 256. } else { 40. })).flex().flex_col().child(inside).children(focused.then(|| focus_ring(px(6.), 0., 1., cx))),
                            )
                            .child(div().flex().flex_none().items_center().pr(px(6.)).children(microphone).child(button)),
                    )
                    .child(small(cx).flex().items_center().gap(px(4.)).px(px(4.)).child(Caps("mod+enter")).child("to send ·").child(Caps("escape")).child("to close"))
            });
        let returns = self.line_focus.get(&draft.block);
        Some(match returns {
            Some(focus) => popover.return_focus(focus),
            None => popover,
        })
    }
}

impl Render for DiffReview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<DiffReview>) -> impl IntoElement {
        let system = window.text_system();
        self.digits.set(system.advance(system.resolve_font(&look(cx).mono), px(14.), '0').map_or(px(8.4), |advance| advance.width));
        let width = self.room.get();
        let wide = width >= px(768.);
        let side = match () {
            () if !wide || self.options.alone || self.files.is_empty() => px(0.),
            () if width >= px(1024.) => px(288.),
            () => px(240.),
        };
        let pane = width - side;
        let fits = self.options.alone || width == px(0.) || pane >= px(600.);
        let layout = match self.chosen {
            Some(View::Split) if fits => View::Split,
            None if pane >= px(900.) => View::Split,
            _ => View::Unified,
        };
        self.mount(window, cx);
        self.follow(layout, pane, window, cx);
        // The rows say anew where the composer's line is; one that went out of view closes it.
        let anchor = self.spot.take();

        let this = cx.entity();
        let entries = if self.files.is_empty() {
            let streaming = self.given.iter().any(|file| file.streaming);
            let look = look(cx);
            let (title, description) = self.options.empty.clone();
            // Words of the caller's own stand without the picture.
            let own = self.options.empty != Options::default().empty;
            let mark = div().flex().size(px(40.)).items_center().justify_center().rounded(radius::PANEL).bg(look.surface_muted).text_color(look.text_muted).child(icon("diff", length(16.)));
            let empty = div().flex().flex_col().size_full().items_center().justify_center().gap(px(8.)).p(px(24.)).text_center();
            empty
                .children((!own).then_some(mark))
                .child(div().font_weight(gpui_kit::FontWeight::MEDIUM).child(if streaming { "Waiting for edits".into() } else { title }))
                .child(div().text_color(look.text_muted).child(description))
                .into_any_element()
        } else {
            let (drawn, after, room, scrolled) = (this.clone(), this.clone(), self.list.clone(), self.list.clone());
            let entries = list(self.list.clone(), move |index, window, cx| {
                // The list may ask for one more than the state has while it changes.
                match drawn.read(cx).items.get(index).cloned() {
                    Some(item) => entry(&drawn, item, window, cx),
                    None => div().into_any_element(),
                }
            });
            let over = canvas(
                move |bounds, window, cx| {
                    if window.is_inspected() {
                        window.inspects_scroll(scrolled.scroll_px_offset_for_scrollbar(), scrolled.max_offset_for_scrollbar());
                        after.read(cx).tell_below(bounds, window);
                    }
                    let heads = after.update(cx, |this, cx| {
                        let now = this.spot.get();
                        if this.composer.is_some() && now != anchor {
                            let this = cx.weak_entity();
                            cx.defer(move |cx| drop(this.update(cx, |this, cx| if now.is_none() { this.close_composer(cx) } else { cx.notify() })));
                        }
                        this.stuck(window, cx)
                    });
                    window.with_content_mask(Some(ContentMask { bounds }), |window| {
                        heads
                            .into_iter()
                            .map(|(mut head, y)| {
                                head.prepaint_as_root(point(bounds.left(), bounds.top() + y), size(AvailableSpace::Definite(bounds.size.width), AvailableSpace::MinContent), window, cx);
                                head
                            })
                            .collect::<Vec<_>>()
                    })
                },
                |bounds, heads, window, cx| {
                    window.with_content_mask(Some(ContentMask { bounds }), |window| {
                        for mut head in heads {
                            head.paint(window, cx);
                        }
                    });
                },
            );
            let inside = div()
                .id("review-files")
                .data("slot", "diff-review-files")
                .relative()
                .size_full()
                .child(selectable("code", entries.size_full()))
                .child(over.absolute().top_0().left_0().size_full())
                .child(Scrollbars::new("list-bars", &room, ScrollbarAxis::Vertical, Kind::System));
            // The page brings what it has just made, and another layout, in from a third of its strength.
            if !self.options.bare && !look(cx).reduced_motion {
                let fade = Animation::new(Duration::from_millis(150)).with_easing(|at| motion::along(Duration::from_secs_f32(at), Duration::from_secs(1), motion::ENTER));
                inside.with_animation(("switched", self.switched), fade, |inside, at| inside.opacity(0.35 + 0.65 * at)).into_any_element()
            } else {
                inside.into_any_element()
            }
        };

        let sidebar = (side > px(0.)).then(|| {
            let look = look(cx);
            let border = look.border;
            let inside = self.tree(window, cx);
            div().id("sidebar").role(Role::Complementary).aria_label("Files").w(side).flex_none().overflow_y_scroll().border_r_1().border_color(border).p(px(6.)).child(inside)
        });
        let toolbar = (!self.options.alone).then(|| self.toolbar(wide, fits, window, cx));
        let composer = self.composer(anchor, window, cx);
        let look = look(cx);
        text(div(), 400, 14., 20.)
            .id("diff-review")
            .role(Role::Region)
            .aria_label("Review changes")
            .data("owns", cx.entity_id())
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .bg(look.background)
            .text_color(look.foreground)
            .on_key_down(cx.listener(DiffReview::key))
            .on_action(|_: &input::Copy, window, cx| {
                let text = base::TextSelection::selected_text(window, cx);
                if text.is_empty() {
                    cx.propagate();
                } else {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
                }
            })
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, window, cx| this.released(window, cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, window, cx| this.released(window, cx)))
            .child(self.measure(cx))
            .children(toolbar)
            .child(div().flex().flex_1().min_h_0().children(sidebar).child(div().flex_1().min_w_0().min_h_0().child(entries)))
            .children(composer)
    }
}

impl DiffReview {
    /// Follows its own width, which the layout and the sidebar go by.
    fn measure(&self, cx: &mut Context<DiffReview>) -> impl IntoElement + use<> {
        let (room, this) = (self.room.clone(), cx.weak_entity());
        canvas(
            move |bounds, _, cx| {
                if room.replace(bounds.size.width) != bounds.size.width {
                    cx.defer(move |cx| drop(this.update(cx, |_, cx| cx.notify())));
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
    }

    fn toolbar(&self, wide: bool, fits: bool, window: &mut Window, cx: &mut Context<DiffReview>) -> impl IntoElement + use<> {
        let title = if wide {
            let count = div().flex_none().text_color(look(cx).text_muted).child(plural(self.files.len(), "file"));
            div().flex().flex_none().gap(px(8.)).child(div().font_weight(gpui_kit::FontWeight::MEDIUM).child(self.options.title.clone())).child(count).into_any_element()
        } else {
            self.files_button(cx).into_any_element()
        };
        let bar = div().id("review-toolbar").data("slot", "diff-review-toolbar").flex().flex_none().items_center().border_b_1().border_color(look(cx).border).pl(px(12.)).pr(px(6.));
        if self.options.plain {
            return bar.h(px(44.)).gap(px(8.)).child(title);
        }
        let sum = |of: fn(&File) -> usize| self.files.iter().map(|file| of(file)).sum();
        let counts = self.counts(Some("all".into()), sum(|file| file.added), sum(|file| file.removed), 1., window, cx);
        let (toggle, options) = (self.layout_toggle(fits, window, cx), self.view_options(cx));
        bar.h(px(44.)).gap(px(8.)).child(title).child(counts).child(div().flex_1()).child(toggle).child(options)
    }
}
