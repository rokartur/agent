//! Finding and replacing in the editor, and going to a line: CodeMirror's panels under the text with their keys
//! (`@codemirror/search`), and the marks it leaves on the places that read as the selection.

use std::ops::Range;

use gpui_kit::base::input::{Rope, RopeExt as _};
use gpui_kit::base::{self, CheckboxState};
use gpui_kit::component::input::{self as kit, EditorState, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FocusHandle, Focusable as _, Hsla, Keystroke, Role, SharedString, Subscription, Window, div, linear_color_stop, linear_gradient, px, rgb, rgba,
    transparent_black,
};
use regress::{Flags, Regex};

use super::grounds::Mark;
use super::{editor, editor_keys};
use crate::look::{fade, look, text};
use crate::ui::kit::line_icon::drawing;
use crate::ui::kit::placeholder::tinted;
use crate::ui::kit::{focus_ring, focus_visible};

/// CodeMirror takes no longer selection for what to look for.
const TAKEN: usize = 100;
/// A selection of more letters marks nothing.
const LONG: usize = 200;
/// With more places in sight that read as the selection, none is marked.
const MANY: usize = 100;
/// "all" selects no more places.
const ALL: usize = 1000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub search: String,
    pub replace: String,
    pub case: bool,
    pub regexp: bool,
    pub word: bool,
}

/// A place that fits a query, with the groups of a regular expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub range: Range<usize>,
    groups: Vec<String>,
}

/// `\n`, `\t`, `\r` and `\\` as the letters they stand for.
fn unquote(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        let meant = (letter == '\\').then(|| letters.peek().copied()).flatten().and_then(|next| match next {
            'n' => Some('\n'),
            'r' => Some('\r'),
            't' => Some('\t'),
            '\\' => Some('\\'),
            _ => None,
        });
        if meant.is_some() {
            letters.next();
        }
        out.push(meant.unwrap_or(letter));
    }
    out
}

fn in_word(letter: Option<char>) -> bool {
    letter.is_some_and(|letter| letter.is_alphanumeric() || letter == '_')
}

/// Neither end of `range` is inside a word.
fn whole(text: &str, range: &Range<usize>) -> bool {
    let inside = |at: usize| in_word(text[..at].chars().next_back()) && in_word(text[at..].chars().next());
    !inside(range.start) && !inside(range.end)
}

impl Query {
    /// None for an empty query and a broken expression.
    fn pattern(&self) -> Option<Regex> {
        if self.search.is_empty() {
            return None;
        }
        let source = if self.regexp { self.search.clone() } else { regress::escape(&unquote(&self.search)) };
        Regex::with_flags(&source, Flags { icase: !self.case, multiline: true, unicode: true, ..Flags::default() }).ok()
    }

    pub fn matches(&self, text: &str) -> Vec<Match> {
        let Some(pattern) = self.pattern() else { return Vec::new() };
        let mut found = Vec::new();
        let mut from = 0;
        while let Some(fits) = pattern.find_from(text, from).next() {
            let range = fits.range();
            let next = |at: usize| at + text[at..].chars().next().map_or(1, char::len_utf8);
            let refused = self.word && !whole(text, &range);
            // CodeMirror looks for an expression behind the place it refused, and for a text from its second letter.
            from = if range.is_empty() || refused && !self.regexp { next(range.start) } else { range.end };
            if !range.is_empty() && !refused {
                let groups = if self.regexp { fits.groups().map(|group| group.map_or(String::new(), |group| text[group].into())).collect() } else { Vec::new() };
                found.push(Match { range, groups });
            }
            if from > text.len() {
                break;
            }
        }
        found
    }

    /// What stands in the place of `found`: an expression's `$1`, `$&` and `$$` are its groups, all of it and a dollar.
    fn replacement(&self, found: &Match) -> String {
        let with = unquote(&self.replace);
        if !self.regexp {
            return with;
        }
        let mut out = String::with_capacity(with.len());
        let mut rest = with.as_str();
        while let Some(at) = rest.find('$') {
            out.push_str(&rest[..at]);
            rest = &rest[at + 1..];
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            // The longest number that a group has; what is left of it is text.
            let group = (1..=digits).rev().find_map(|long| rest[..long].parse::<usize>().ok().filter(|group| *group > 0).and_then(|group| Some((long, found.groups.get(group)?))));
            if let Some((long, group)) = group {
                out.push_str(group);
                rest = &rest[long..];
            } else if let Some(after) = rest.strip_prefix('&') {
                out.push_str(&found.groups[0]);
                rest = after;
            } else {
                out.push('$');
                rest = rest.strip_prefix('$').unwrap_or(rest);
            }
        }
        out + rest
    }
}

/// The place after the selection, or before it, from the other end once there is none; not the selection itself.
fn step<'a>(matches: &'a [Match], selected: &Range<usize>, forward: bool) -> Option<&'a Match> {
    let found = if forward {
        matches.iter().find(|found| found.range.start >= selected.end).or_else(|| matches.first())
    } else {
        matches.iter().rev().find(|found| found.range.end <= selected.start).or_else(|| matches.last())
    };
    found.filter(|found| found.range != *selected)
}

/// The line and column that `typed` asks for, from line `here` of `lines`: `12`, `+3`, `-3`, `50%`, each with a `:column`.
fn asked(typed: &str, here: usize, lines: usize) -> Option<(usize, usize)> {
    let (sign, rest) = match typed.chars().next() {
        Some('+') => (1., &typed[1..]),
        Some('-') => (-1., &typed[1..]),
        _ => (0., typed),
    };
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let (number, rest) = rest.split_at(digits);
    let (rest, percent) = rest.strip_suffix('%').map_or((rest, false), |rest| (rest, true));
    let column = match rest.strip_prefix(':') {
        Some(column) if !column.is_empty() && column.bytes().all(|digit| digit.is_ascii_digit()) => column.parse().ok()?,
        None if rest.is_empty() => 0,
        _ => return None,
    };
    let line = match number.parse::<f64>() {
        Ok(number) if percent => {
            let part = if sign == 0. { number / 100. } else { number / 100. * sign + here as f64 / lines as f64 };
            (lines as f64 * part).round()
        }
        Ok(number) if sign != 0. => number * sign + here as f64,
        Ok(number) => number,
        Err(_) => here as f64,
    };
    Some((line.clamp(1., lines as f64) as usize, column))
}

/// What the marks were made from.
#[derive(Clone, PartialEq)]
struct Seen {
    text: Rope,
    selections: Vec<(Range<usize>, bool)>,
    rows: Option<Range<usize>>,
    query: Query,
    shown: bool,
    dark: bool,
}

/// The panels of one editor. It draws itself under the text while one is open.
pub struct Finder {
    editor: Entity<EditorState>,
    search: Entity<InputState>,
    replace: Entity<InputState>,
    line: Entity<InputState>,
    query: Query,
    /// Whether the search panel shows, and the one for a line.
    shown: bool,
    asking: bool,
    matches: Vec<Match>,
    marks: Vec<Mark>,
    seen: Option<Seen>,
    /// The place just gone to, for a screen reader.
    said: SharedString,
    panel: FocusHandle,
    toggles: [FocusHandle; 3],
    _hears: [Subscription; 3],
}

impl Finder {
    pub fn new(editor: &Entity<EditorState>, window: &mut Window, cx: &mut Context<Finder>) -> Finder {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Find"));
        let replace = cx.new(|cx| InputState::new(window, cx).placeholder("Replace"));
        let line = cx.new(|cx| InputState::new(window, cx));
        let typed = |finder: &mut Finder, _: Entity<InputState>, event: &kit::InputEvent, cx: &mut Context<Finder>| {
            if matches!(event, kit::InputEvent::Change) {
                finder.query.search = finder.search.read(cx).value().to_string();
                finder.query.replace = finder.replace.read(cx).value().to_string();
                finder.mark(cx);
            }
        };
        let hears = [cx.subscribe(&search, typed), cx.subscribe(&replace, typed), cx.observe(editor, |finder, _, cx| finder.mark(cx))];
        Finder {
            editor: editor.clone(),
            search,
            replace,
            line,
            query: Query::default(),
            shown: false,
            asking: false,
            matches: Vec::new(),
            marks: Vec::new(),
            seen: None,
            said: SharedString::default(),
            panel: cx.focus_handle(),
            toggles: std::array::from_fn(|_| cx.focus_handle()),
            _hears: hears,
        }
    }

    /// The places to mark under the text, the later over the earlier.
    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    pub fn is_open(&self) -> bool {
        self.shown || self.asking
    }

    /// How many places fit, and the one that is selected.
    pub fn found(&self, cx: &App) -> (usize, Option<SharedString>) {
        if !self.shown {
            return (0, None);
        }
        let editor = self.editor.read(cx);
        let selected = editor.selected_range();
        let on = self.matches.iter().any(|found| found.range == selected);
        (self.matches.len(), on.then(|| editor.selected_value()))
    }

    /// Finds the places again when the text or the query changed, and marks them, the selected ones in a color of their own.
    fn mark(&mut self, cx: &mut Context<Finder>) {
        let dark = look(cx).dark;
        let editor = self.editor.read(cx);
        let seen = Seen { text: editor.text().clone(), selections: editor.selections(), rows: editor.visible_row_range(), query: self.query.clone(), shown: self.shown, dark };
        if self.seen.as_ref() == Some(&seen) {
            return;
        }
        let same = self.seen.as_ref().is_some_and(|last| last.shown && last.query == seen.query && last.text == seen.text);
        let mut marks = Vec::new();
        let mut mark = |range: Range<usize>, color: u32| marks.push((range, rgba(color).into()));
        let value = editor.value();
        if self.shown && !same {
            self.matches = self.query.matches(&value);
        } else if !self.shown {
            self.matches.clear();
        }
        for found in &self.matches {
            let selected = seen.selections.iter().any(|(range, _)| *range == found.range);
            mark(
                found.range.clone(),
                match (selected, dark) {
                    (false, false) => 0xffff0054,
                    (false, true) => 0x00ffff8a,
                    (true, false) => 0xff6a0054,
                    (true, true) => 0xff00ff8a,
                },
            );
        }
        if let [(own, _)] = seen.selections.as_slice()
            && !own.is_empty()
            && value[own.clone()].chars().count() <= LONG
        {
            let rows = seen.rows.clone().unwrap_or(0..0);
            let lines = seen.text.lines_len();
            let sight = seen.text.line_start_offset(rows.start.min(lines))..seen.text.line_start_offset(rows.end.min(lines)).max(own.end).min(value.len());
            let part = value.get(sight.clone()).unwrap_or_default();
            let same = part.match_indices(&value[own.clone()]).map(|(at, found)| sight.start + at..sight.start + at + found.len());
            let same: Vec<_> = same.filter(|range| range.start >= own.end || range.end <= own.start).take(MANY + 1).collect();
            if same.len() <= MANY {
                // Inside a place that was looked for, that one's color stays.
                let inside = |range: &Range<usize>| self.matches.iter().any(|found| found.range.start <= range.start && range.end <= found.range.end);
                same.into_iter().filter(|range| !inside(range)).for_each(|range| mark(range, 0x99ff7780));
            }
        }
        self.seen = Some(seen);
        if self.marks != marks {
            self.marks = marks;
            // The editor's view paints them, and hears the editor alone.
            self.editor.update(cx, |_, cx| cx.notify());
        }
        cx.notify();
    }

    /// Does what a key asks for in the editor, for `typing`, or in one of the panels; false when it asks for nothing here.
    pub fn press(&mut self, stroke: &Keystroke, typing: bool, window: &mut Window, cx: &mut Context<Finder>) -> bool {
        let has = |field: &Entity<InputState>| field.focus_handle(cx).is_focused(window);
        let (search, replace, line) = (has(&self.search), has(&self.replace), has(&self.line));
        let searching = self.shown && self.panel.contains_focused(window, cx);
        let held = &stroke.modifiers;
        let main = held.secondary(cx);
        let bare = !main && !held.alt && !held.control && !held.platform;
        if [&self.search, &self.replace, &self.line].iter().any(|field| field.read(cx).is_composing()) {
            return false;
        }
        match stroke.key.as_str() {
            "f" if (typing || searching) && main && !held.shift && !held.alt => self.open(window, cx),
            "f3" if (typing || searching) && bare => self.go(!held.shift, window, cx),
            "g" if (typing || searching) && main && !held.alt => self.go(!held.shift, window, cx),
            "g" | "©" if typing && main && held.alt => self.ask(window, cx),
            "escape" if (typing || searching) && self.shown && bare => self.close(window, cx),
            "escape" if line && bare => self.answered(false, window, cx),
            "enter" if search && !main => self.go(!held.shift, window, cx),
            "enter" if replace && !main => self.replace_next(window, cx),
            "enter" if line && !main => self.answered(true, window, cx),
            _ => return false,
        }
        true
    }

    fn open(&mut self, window: &mut Window, cx: &mut Context<Finder>) {
        if self.shown && self.search.focus_handle(cx).is_focused(window) {
            return;
        }
        let selected = self.editor.read(cx).selected_value();
        if !selected.is_empty() && selected.encode_utf16().count() <= TAKEN {
            let query = selected.replace('\n', "\\n");
            self.query.search = query.clone();
            self.search.update(cx, |field, cx| field.set_value(query, window, cx));
        }
        self.shown = true;
        // The selection of the text shows on while the panel has the keyboard.
        self.editor.update(cx, |editor, cx| editor.set_selection_focus(Some(self.panel.clone()), cx));
        self.search.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
        self.mark(cx);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Finder>) {
        self.shown = false;
        self.said = SharedString::default();
        self.editor.update(cx, |editor, cx| editor.focus(window, cx));
        self.mark(cx);
        cx.notify();
    }

    /// Selects a place, tells where it is and takes the query for the next key.
    fn select(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Finder>) {
        self.editor.update(cx, |editor, cx| editor.set_selected_range(range.clone(), cx));
        let value = self.editor.read(cx).value();
        let line = editor_keys::line(&value, range.start);
        self.said = format!("current match. {} on line {}.", value[line.clone()].trim(), value[..line.start].matches('\n').count() + 1).into();
        if self.search.focus_handle(cx).is_focused(window) {
            self.search.update(cx, |field, cx| field.select_all(window, cx));
        }
        self.mark(cx);
        cx.notify();
    }

    /// The places that fit now, also while the panel is closed. None opens it: there is nothing to look for.
    fn places(&mut self, window: &mut Window, cx: &mut Context<Finder>) -> Option<Vec<Match>> {
        if self.query.pattern().is_none() {
            self.open(window, cx);
            return None;
        }
        self.mark(cx);
        Some(if self.shown { self.matches.clone() } else { self.query.matches(&self.editor.read(cx).value()) })
    }

    fn go(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Finder>) {
        let Some(places) = self.places(window, cx) else { return };
        let selected = self.editor.read(cx).selected_range();
        if let Some(found) = step(&places, &selected, forward) {
            self.select(found.range.clone(), window, cx);
        }
    }

    fn select_all(&mut self, window: &mut Window, cx: &mut Context<Finder>) {
        let Some(places) = self.places(window, cx) else { return };
        if places.is_empty() || places.len() > ALL {
            return;
        }
        self.editor.update(cx, |editor, cx| {
            editor.set_selections(places.into_iter().map(|found| (found.range, false)).collect(), cx);
            cx.notify();
        });
    }

    /// Replaces the selected place and goes to the next one, or only goes there from another selection.
    fn replace_next(&mut self, window: &mut Window, cx: &mut Context<Finder>) {
        let Some(places) = self.places(window, cx) else { return };
        let selected = self.editor.read(cx).selected_range();
        let Some(found) = places.iter().find(|found| found.range.start >= selected.start).or_else(|| places.first()) else { return };
        if found.range != selected {
            return self.select(found.range.clone(), window, cx);
        }
        let with = self.query.replacement(found);
        let end = found.range.start + with.len();
        self.editor.update(cx, |editor, cx| editor.replace(with, window, cx));
        let places = self.query.matches(&self.editor.read(cx).value());
        // The one after it: what was written may fit too.
        if let Some(next) = step(&places, &(end..end), true) {
            self.select(next.range.clone(), window, cx);
        }
    }

    fn replace_all(&mut self, window: &mut Window, cx: &mut Context<Finder>) {
        let Some(places) = self.places(window, cx) else { return };
        let (Some(first), Some(last)) = (places.first(), places.last()) else { return };
        let (value, selected) = (self.editor.read(cx).value(), self.editor.read(cx).selected_range());
        let around = first.range.start..last.range.end;
        let (mut written, mut at) = (String::new(), around.start);
        // Where a place of the old text is in the new one.
        let mut shifts = Vec::new();
        for found in &places {
            written += &value[at..found.range.start];
            let with = self.query.replacement(found);
            shifts.push((found.range.clone(), around.start + written.len(), with.len()));
            written += &with;
            at = found.range.end;
        }
        let moved = |place: usize| match shifts.iter().rev().find(|(range, ..)| range.start <= place) {
            Some((range, start, long)) if place >= range.end => start + long + place - range.end,
            Some((_, start, _)) => *start,
            None => place,
        };
        let kept = moved(selected.start)..moved(selected.end);
        self.said = format!("replaced {} matches.", places.len()).into();
        self.editor.update(cx, |editor, cx| {
            // One step to undo.
            editor.begin_undo_group();
            editor.set_selected_range(around, cx);
            editor.replace(written, window, cx);
            editor.set_selected_range(kept, cx);
            editor.end_undo_group();
        });
        self.mark(cx);
    }

    /// Asks for a line, from the caret's.
    fn ask(&mut self, window: &mut Window, cx: &mut Context<Finder>) {
        let here = self.editor.read(cx).cursor_position().line + 1;
        let again = self.asking;
        self.asking = true;
        self.line.update(cx, |field, cx| {
            if !again {
                field.set_value(here.to_string(), window, cx);
            }
            field.focus(window, cx);
            field.select_all(window, cx);
        });
        cx.notify();
    }

    fn answered(&mut self, go: bool, window: &mut Window, cx: &mut Context<Finder>) {
        self.asking = false;
        let typed = self.line.read(cx).value();
        self.editor.update(cx, |editor, cx| {
            editor.focus(window, cx);
            let (here, lines) = (editor.cursor_position().line as usize + 1, editor.text().lines_len());
            let Some((line, column)) = go.then(|| asked(typed.trim(), here, lines)).flatten() else { return };
            let at = editor::source_position(&editor.value(), line as u32, column as u32 + 1);
            editor::show_in_middle(editor, at, cx);
        });
        cx.notify();
    }

    fn toggle(&mut self, at: usize, cx: &mut Context<Finder>) {
        let query = &mut self.query;
        let flag = [&mut query.case, &mut query.regexp, &mut query.word].into_iter().nth(at);
        if let Some(flag) = flag {
            *flag = !*flag;
        }
        self.mark(cx);
        cx.notify();
    }
}

/// The colors CodeMirror gives its panels, which no theme of the app reaches.
struct Ink {
    ground: Hsla,
    edge: Option<Hsla>,
    text: Hsla,
    field: Hsla,
    field_edge: Hsla,
    button: [Hsla; 2],
    pressed: [Hsla; 2],
}

fn ink(dark: bool) -> Ink {
    let of = |color: u32| Hsla::from(rgb(color));
    if dark {
        Ink { ground: of(0x333338), edge: None, text: of(0xffffff), field: transparent_black(), field_edge: of(0x555555), button: [of(0x393939), of(0x111111)], pressed: [of(0x111111), of(0x333333)] }
    } else {
        Ink {
            ground: of(0xf5f5f5),
            edge: Some(of(0xdddddd)),
            text: of(0x000000),
            field: of(0xffffff),
            field_edge: of(0xc0c0c0),
            button: [of(0xeff1f5), of(0xd9d9df)],
            pressed: [of(0xb4b4b4), of(0xd0d3d6)],
        }
    }
}

/// The font of a panel is the editor's 13 px; its parts have a share of it and their margins one of their own.
const LETTER: f32 = 9.1;
const LABEL: f32 = 10.4;

fn button(id: &'static str, label: &'static str, ink: &Ink) -> base::Button {
    let down = |[from, to]: [Hsla; 2]| linear_gradient(180., linear_color_stop(from, 0.), linear_color_stop(to, 1.));
    let pressed = down(ink.pressed);
    let edge = Hsla::from(rgb(0x888888));
    text(base::Button::new(id), 400, LETTER, 13.65)
        .accessibility_label(label)
        .relative()
        .flex_none()
        .h(px(19.27))
        .px(px(LETTER))
        .py(px(1.82))
        .border_1()
        .border_color(edge)
        .rounded(px(1.))
        .bg(down(ink.button))
        .active(move |style| style.bg(pressed))
        .child(label)
}

fn field(id: &'static str, state: &Entity<InputState>, label: &'static str, size: f32, wide: f32, high: f32, ink: &Ink, window: &Window, cx: &App) -> Div {
    let focused = state.focus_handle(cx).is_focused(window);
    let inside = kit::Input::new(state)
        .appearance(false)
        .bordered(false)
        .focus_bordered(false)
        .aria_label(label)
        // The kit gives a height of ours only to fields of many lines.
        .h_auto()
        .py_0()
        .px(px(size / 2.))
        .text_size(px(size))
        .line_height(px(size * 1.5))
        .text_color(ink.text);
    let inside = tinted(inside, state, Some(fade(ink.text, 0.5)));
    // The app gives round corners to whatever shows the keyboard's ring.
    let corner = if focused { 6. } else { 0. };
    let frame = div().id(id).size_full().flex().items_center().border_1().border_color(ink.field_edge).rounded(px(corner)).bg(ink.field).child(inside);
    div().relative().flex_none().w(px(wide)).h(px(high)).child(frame).when(focused, |frame| frame.child(focus_ring(px(corner), 0., 1., cx)))
}

fn close(size: f32) -> base::Button {
    text(base::Button::new("close"), 400, size, size * 1.5).accessibility_label("close").absolute().right(px(4.)).child("×")
}

impl Finder {
    fn tick(&self, at: usize, name: &'static str, on: bool, dark: bool, window: &Window, cx: &mut Context<Finder>) -> AnyElement {
        let of = |color: u32| Hsla::from(rgb(color));
        let (edge, ground, mark) = match (on, dark) {
            (false, false) => (of(0x767676), of(0xffffff), None),
            (false, true) => (of(0x858585), of(0x3b3b3b), None),
            (true, false) => (of(0x0075ff), of(0x0075ff), Some(of(0xffffff))),
            (true, true) => (of(0x99c8ff), of(0x99c8ff), Some(of(0x3b3b3b))),
        };
        let (focus, finder) = (&self.toggles[at], cx.weak_entity());
        let ring = focus_visible(focus, window).then(|| focus_ring(px(6.), 1., 1., cx));
        let square = base::Checkbox::new(name)
            .state(if on { CheckboxState::Checked } else { CheckboxState::Unchecked })
            .accessibility_label(name)
            .track_focus(focus)
            .relative()
            .flex_none()
            .mt(px(LABEL * 0.2))
            .mr(px(LABEL * 0.2))
            .size(px(13.))
            .rounded(px(2.5))
            .border_1()
            .border_color(edge)
            .bg(ground)
            .on_change(move |_, _, _, cx| drop(finder.update(cx, |this, cx| this.toggle(at, cx))))
            .children(mark.map(|mark| div().absolute().inset(px(-1.)).text_color(mark).child(drawing("M3 6.7L5.4 9.2L10 3.7", 13., 13., 2.))))
            .children(ring);
        let words = text(div(), 400, LABEL, 15.6).id(gpui_kit::ElementId::named_usize("label", at)).mt(px(3.28)).child(name).on_click(cx.listener(move |this, _, _, cx| this.toggle(at, cx)));
        div().flex().flex_none().items_start().h(px(20.07)).mr(px(LABEL * 0.6)).child(square).child(words).into_any_element()
    }

    fn searching(&self, ink: &Ink, dark: bool, window: &Window, cx: &mut Context<Finder>) -> AnyElement {
        let part = |element: AnyElement| div().flex_none().mt(px(LETTER * 0.2)).mb(px(LETTER * 0.2)).mr(px(LETTER * 0.6)).child(element);
        let change = self.editor.read(cx).is_editable().then(|| {
            [
                div().w_full().h_0().into_any_element(),
                part(field("replace-field", &self.replace, "Replace", LETTER, 115.09, 19.27, ink, window, cx).into_any_element()).into_any_element(),
                part(button("replace", "replace", ink).on_click(cx.listener(|this, _, window, cx| this.replace_next(window, cx))).into_any_element()).into_any_element(),
                part(button("replace-all", "replace all", ink).on_click(cx.listener(|this, _, window, cx| this.replace_all(window, cx))).into_any_element()).into_any_element(),
            ]
        });
        div()
            .id("search-panel")
            .track_focus(&self.panel)
            .relative()
            .flex()
            .flex_wrap()
            .content_start()
            .items_start()
            .pt(px(2.))
            .px(px(6.))
            .pb(px(4.))
            .child(part(field("find-field", &self.search, "Find", LETTER, 115.09, 19.27, ink, window, cx).into_any_element()))
            .child(part(button("next", "next", ink).on_click(cx.listener(|this, _, window, cx| this.go(true, window, cx))).into_any_element()))
            .child(part(button("previous", "previous", ink).on_click(cx.listener(|this, _, window, cx| this.go(false, window, cx))).into_any_element()))
            .child(part(button("all", "all", ink).on_click(cx.listener(|this, _, window, cx| this.select_all(window, cx))).into_any_element()))
            .child(self.tick(0, "match case", self.query.case, dark, window, cx))
            .child(self.tick(1, "regexp", self.query.regexp, dark, window, cx))
            .child(self.tick(2, "by word", self.query.word, dark, window, cx))
            .children(change.into_iter().flatten())
            .child(close(13.).top_0().on_click(cx.listener(|this, _, window, cx| this.close(window, cx))))
            .into_any_element()
    }

    fn asking(&self, ink: &Ink, window: &Window, cx: &mut Context<Finder>) -> AnyElement {
        div()
            .id("line-panel")
            .relative()
            .h(px(26.71))
            .child(text(div(), 400, LABEL, 15.6).absolute().left(px(6.)).top(px(4.7)).child("Go to line:"))
            .child(field("line-field", &self.line, "Go to line:", LABEL * 0.7, 92.27, 15.83, ink, window, cx).absolute().left(px(60.)).top(px(5.85)))
            .child(button("go", "go", ink).absolute().left(px(155.85)).top(px(3.44)).on_click(cx.listener(|this, _, window, cx| this.answered(true, window, cx))))
            .child(close(14.).top(px(3.)).on_click(cx.listener(|this, _, window, cx| this.answered(false, window, cx))))
            .into_any_element()
    }
}

impl Render for Finder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Finder>) -> impl IntoElement {
        let dark = look(cx).dark;
        if self.seen.as_ref().is_some_and(|seen| seen.dark != dark) {
            // The marks have the colors of the theme.
            cx.defer_in(window, |finder, _, cx| finder.mark(cx));
        }
        let ink = ink(dark);
        let said = (!self.said.is_empty()).then(|| div().id("said").role(Role::Status).aria_label(self.said.clone()).absolute().size_0());
        let asking = self.asking.then(|| self.asking(&ink, window, cx));
        let searching = self.shown.then(|| self.searching(&ink, dark, window, cx));
        div()
            .relative()
            .w_full()
            .bg(ink.ground)
            .text_color(ink.text)
            .when_some(ink.edge.filter(|_| self.is_open()), |panels, edge| panels.border_t_1().border_color(edge))
            .children(asking)
            .children(searching)
            .children(said)
    }
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    fn query(search: &str) -> Query {
        Query { search: search.into(), ..Query::default() }
    }

    fn places(query: &Query, text: &str) -> Vec<Range<usize>> {
        query.matches(text).into_iter().map(|found| found.range).collect()
    }

    #[test]
    fn a_text_is_found_with_its_case_as_a_word_and_over_lines() {
        let text = "Needle needles\nneedle.*";
        assert_eq!(places(&query("needle"), text), [0..6, 7..13, 15..21]);
        assert_eq!(places(&Query { case: true, ..query("needle") }, text), [7..13, 15..21]);
        assert_eq!(places(&Query { word: true, ..query("needle") }, text), [0..6, 15..21]);
        assert_eq!(places(&query("e.*"), text), [20..23]);
        assert_eq!(places(&query("s\\nn"), text), [13..16]);
        assert!(places(&query(""), text).is_empty());
        assert_eq!(places(&query("ŁÓDŹ"), "Łódź łódź"), [0..7, 8..15]);
    }

    #[test]
    fn an_expression_finds_lines_and_a_broken_one_nothing() {
        let expression = |search: &str| Query { regexp: true, ..query(search) };
        assert_eq!(places(&expression("^b.$"), "ab\nbc\nbd"), [3..5, 6..8]);
        assert_eq!(places(&expression("x*"), "axxb"), [1..3]);
        assert!(places(&expression("(a"), "(a").is_empty());
        assert!(expression("(a").pattern().is_none());
        // What JavaScript's expressions have: a look ahead and behind, and a group again.
        assert_eq!(places(&expression("a(?=b)"), "ab ac"), [0..1]);
        assert_eq!(places(&expression("(?<!ż)a(?!b)"), "ża ab ac"), [7..8]);
        assert_eq!(places(&expression(r"(\w)\1"), "abba"), [1..3]);
        assert_eq!(places(&Query { word: true, ..expression("a+b?") }, "aab a"), [0..3, 4..5]);
    }

    #[test]
    fn a_replacement_has_the_groups_of_its_place() {
        let query = Query { regexp: true, replace: "$2-$1 $& $$ $3 $12\\n".into(), ..query("(a)(b)") };
        let found = query.matches("ab").remove(0);
        assert_eq!(query.replacement(&found), "b-a ab $ $3 a2\n");
        let plain = Query { replace: "$1\\t".into(), ..self::query("a") };
        assert_eq!(plain.replacement(&plain.matches("a").remove(0)), "$1\t");
    }

    #[test]
    fn steps_go_round_and_never_stay() {
        let matches = query("a").matches("a.a.a");
        let at = |selected: Range<usize>, forward| step(&matches, &selected, forward).map(|found| found.range.start);
        assert_eq!((at(0..0, true), at(0..1, true), at(4..5, true)), (Some(0), Some(2), Some(0)));
        assert_eq!((at(0..1, false), at(3..3, false)), (Some(4), Some(2)));
        let one = query("b").matches("b");
        assert_eq!(step(&one, &(0..1), true), None);
    }

    #[test]
    fn a_line_is_asked_for_by_number_way_and_share() {
        assert_eq!(asked("12", 3, 40), Some((12, 0)));
        assert_eq!(asked("99:4", 3, 40), Some((40, 4)));
        assert_eq!((asked("+3", 3, 40), asked("-9", 3, 40)), (Some((6, 0)), Some((1, 0))));
        assert_eq!((asked("50%", 3, 40), asked("+25%", 10, 40)), (Some((20, 0)), Some((20, 0))));
        assert_eq!((asked(":7", 3, 40), asked("", 3, 40)), (Some((3, 7)), Some((3, 0))));
        assert_eq!((asked("x", 3, 40), asked("3:", 3, 40)), (None, None));
    }
}
