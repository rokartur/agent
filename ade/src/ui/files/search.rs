//! Finding and replacing in the editor, and going to a line: CodeMirror's panels under the text with their keys
//! (`@codemirror/search`), and the marks it leaves on the places that read as the selection.

use std::ops::Range;

use gpui_kit::base::input::{Rope, RopeExt as _};
use gpui_kit::component::input::{self as kit, EditorState, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, FocusHandle, Focusable as _, Keystroke, Role, SharedString, Subscription, Window, div, px, rgba};
use regress::{Flags, Regex};

use super::document_view::tool;
use super::grounds::Mark;
use super::{editor, editor_keys};
use crate::look::{look, text};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::Input;
use crate::ui::kit::native_check::NativeCheck;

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

fn button(id: &'static str, label: &'static str) -> Button {
    Button::new(id).size_of(Size::Sm).variant(Variant::Secondary).label(label)
}

/// A field as high as the buttons beside it.
fn field(state: &Entity<InputState>, label: &'static str) -> Div {
    div().flex_1().min_w(px(72.)).max_w(px(320.)).child(Input::new(state, label).h(px(28.)).min_h(px(28.)))
}

fn line() -> Div {
    div().flex().flex_wrap().items_center().gap(px(8.))
}

impl Finder {
    fn tick(&self, at: usize, name: &'static str, on: bool, cx: &mut Context<Finder>) -> AnyElement {
        let finder = cx.weak_entity();
        NativeCheck::new(name, name, on, move |_, _, cx| drop(finder.update(cx, |this, cx| this.toggle(at, cx)))).focus(&self.toggles[at]).flex_none().label(name).into_any_element()
    }

    fn searching(&self, cx: &mut Context<Finder>) -> AnyElement {
        let change = self.editor.read(cx).is_editable().then(|| {
            line()
                .child(field(&self.replace, "Replace"))
                .child(button("replace", "Replace").on_click(cx.listener(|this, _, window, cx| this.replace_next(window, cx))))
                .child(button("replace-all", "Replace all").on_click(cx.listener(|this, _, window, cx| this.replace_all(window, cx))))
        });
        let find = line()
            .child(field(&self.search, "Find"))
            .child(tool("previous", "chevron-up", "Previous match".into(), false).on_click(cx.listener(|this, _, window, cx| this.go(false, window, cx))))
            .child(tool("next", "chevron-down", "Next match".into(), false).on_click(cx.listener(|this, _, window, cx| this.go(true, window, cx))));
        let how = line()
            .child(self.tick(0, "Match case", self.query.case, cx))
            .child(self.tick(1, "Regex", self.query.regexp, cx))
            .child(self.tick(2, "Whole word", self.query.word, cx))
            .child(button("all", "Select all").on_click(cx.listener(|this, _, window, cx| this.select_all(window, cx))));
        div()
            .id("search-panel")
            .track_focus(&self.panel)
            .flex()
            .items_start()
            .gap(px(8.))
            .p(px(8.))
            .child(div().flex().flex_col().flex_1().min_w_0().gap(px(8.)).child(find).child(how).children(change))
            .child(tool("close-search", "close", "Close find".into(), false).on_click(cx.listener(|this, _, window, cx| this.close(window, cx))))
            .into_any_element()
    }

    fn asking(&self, cx: &mut Context<Finder>) -> AnyElement {
        let ask = line().flex_1().child("Go to line").child(field(&self.line, "Go to line")).child(button("go", "Go").on_click(cx.listener(|this, _, window, cx| this.answered(true, window, cx))));
        div()
            .id("line-panel")
            .flex()
            .gap(px(8.))
            .p(px(8.))
            .child(ask)
            .child(tool("close-line", "close", "Close go to line".into(), false).on_click(cx.listener(|this, _, window, cx| this.answered(false, window, cx))))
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
        let said = (!self.said.is_empty()).then(|| div().id("said").role(Role::Status).aria_label(self.said.clone()).absolute().size_0());
        let asking = self.asking.then(|| self.asking(cx));
        let searching = self.shown.then(|| self.searching(cx));
        let look = look(cx);
        text(div(), 400, 12., 16.)
            .relative()
            .w_full()
            .bg(look.surface)
            .text_color(look.foreground)
            .when(self.is_open(), |panels| panels.border_t_1().border_color(look.border))
            .children(asking)
            .children(searching)
            .children(said)
    }
}
