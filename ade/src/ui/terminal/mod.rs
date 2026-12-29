//! The terminal (`terminal-*.ts*`, `paired-terminals.tsx`). Its program outlives the view: a terminal that moves to
//! another window keeps running.

mod appearance;
mod bar;
pub mod context;
pub mod find;
mod glyphs;
mod grid;
mod keys;
mod links;
mod mouse;
pub mod paired;
mod program;
mod search;
mod settle;
mod sign_in;

use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::input as kit;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Context, CursorStyle, ElementInputHandler, Entity, EntityInputHandler, FocusHandle, Focusable, KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, Role, ScrollDelta, ScrollEvent, SharedString, Task, UTF16Selection, Window, canvas, div, point, px,
};
use libghostty_vt::Terminal as Vt;
use libghostty_vt::fmt::{Format, Formatter};
use libghostty_vt::mode::Mode;
use libghostty_vt::mouse::{Action, Button as Wheel};
use libghostty_vt::point::{Coordinate, Point as Cell};
use libghostty_vt::screen::Screen;
use libghostty_vt::terminal::ScrollViewport;

pub use program::{Prepared, Program, Start, Started, prepare, prepare_own};
pub use settle::settle;
pub use sign_in::sign_in;

use self::context::Selected;
use self::find::{Find, FindBar};
use self::grid::{Grid, Marks, Picture};
use self::keys::{Keys, Own, Typed};
use self::mouse::Mouse;
use self::search::Matches;
use super::kit::button::{Button, Size, Variant};
use super::kit::context_menu;
use super::kit::dialog;
use super::kit::menu::{Item, Items};
use super::kit::toast_stack::{Toast, show};
use super::nav::{Go, Insert, go};
use super::tabs::{Ask, Status, TabContent};
use crate::i18n::tr;
use crate::look::{look, text};
use crate::{clipboard, host, ui};

fn copy(text: String, window: &mut Window, cx: &mut App) {
    if !clipboard::copy(text, cx) {
        show(Toast::warning(tr("Could not copy the terminal selection.", cx)), window, cx);
    }
}

/// A cursor that blinks is there and gone for this long.
const BLINK: Duration = Duration::from_millis(600);
/// New output is searched this long after it came.
const SEARCH_AGAIN: Duration = Duration::from_millis(200);
/// A program that draws a frame in one go (mode 2026) and never ends it is shown after this long.
const FRAME: Duration = Duration::from_secs(1);

/// Ends the programs of every terminal but these, whose tabs are the ones still open.
pub fn keep(open: &std::collections::HashSet<String>, cx: &mut App) {
    program::keep(open, cx);
}

/// The place of an agent's own interface in its conversation.
pub struct AgentView {
    /// The session whose agent shows itself here.
    pub session: String,
    pub cwd: Option<String>,
    /// Goes back to the conversation once the agent's interface has ended, where the agent can.
    pub resume: Option<Act>,
    pub restart: Act,
}

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// A link under the pointer: where it is on screen and what it opens.
#[derive(Clone, Debug, PartialEq)]
struct Hovered {
    row: u16,
    start: u16,
    end: u16,
    url: String,
}

struct Finding {
    bar: FindBar,
    matches: Matches,
    again: Option<Task<()>>,
}

/// The size of a terminal in cells, and of a cell in pixels of the display.
#[derive(Clone, Copy, PartialEq)]
struct Fit {
    cols: u16,
    rows: u16,
    cell: (u32, u32),
}

/// The terminal `id`, in the folder of the session it was opened for.
pub struct Terminal {
    program: Entity<Program>,
    session: Option<String>,
    agent: Option<AgentView>,
    /// No line above it says how its program ended.
    bare: bool,
    /// The conversation is starting or ending its agent.
    busy: bool,
    focus: FocusHandle,
    status: Entity<Status>,
    grid: Grid,
    keys: Keys,
    mouse: Mouse,
    bar: bar::Bar,
    find: Option<Finding>,
    /// What an input method composes.
    composed: Option<String>,
    link: Option<Hovered>,
    shown: bool,
    /// It takes the keyboard with its first frame.
    takes_focus: bool,
    focused: bool,
    /// A cursor that blinks is out now.
    blinked: bool,
    _blinking: Option<Task<()>>,
    _drag: Option<Task<()>>,
    fitted: Option<Fit>,
    /// The size it has now, for the program once it stays.
    settling: Option<(Fit, Task<()>)>,
    /// Since when the program has been drawing one frame.
    drawing: Option<(Instant, Task<()>)>,
}

impl Terminal {
    pub fn new(id: String, session: Option<String>, window: &mut Window, cx: &mut Context<Terminal>) -> Terminal {
        let info = session.as_deref().and_then(|session| ui::data::session(session, cx));
        // The output of a private session, a side conversation or another computer never lands on this one's disk.
        let keeps = info.as_ref().is_some_and(|session| session.private != Some(true) && session.side_parent.is_none() && session.remote_host.is_none());
        let start = Start { cwd: info.map(|session| session.cwd), agent: None, keeps };
        Terminal::of(id, start, session, None, window, cx)
    }

    /// The agent's own interface, `id` being `agent-<instance>-<generation>`: a new generation is a new terminal.
    pub fn agent(id: String, agent: AgentView, window: &mut Window, cx: &mut Context<Terminal>) -> Terminal {
        let start = Start { cwd: agent.cwd.clone(), agent: Some(agent.session.clone()), keeps: false };
        let session = Some(agent.session.clone());
        Terminal::of(id, start, session, Some(agent), window, cx)
    }

    /// A program of the app itself, made ready with `prepare_own`. What shows it says how it ended.
    fn command(id: String, window: &mut Window, cx: &mut Context<Terminal>) -> Terminal {
        let mut terminal = Terminal::of(id, Start::default(), None, None, window, cx);
        terminal.bare = true;
        terminal
    }

    fn of(id: String, start: Start, session: Option<String>, agent: Option<AgentView>, window: &mut Window, cx: &mut Context<Terminal>) -> Terminal {
        keys::bind(cx);
        let program = program::open(&id, start, cx);
        program.update(cx, |program, _| program.views += 1);
        cx.observe_in(&program, window, |this, _, window, cx| this.changed(window, cx)).detach();
        cx.on_release(|this, cx| {
            let ends = this.agent.is_some();
            this.program.update(cx, |program, _| program.views -= 1);
            // An agent's view ends with the conversation that shows it, unless that moves elsewhere right now.
            let program = this.program.clone();
            cx.defer(move |cx| {
                if ends && program.read(cx).views == 0 {
                    program::close(&program.read(cx).id.clone(), cx);
                }
            });
        })
        .detach();
        let focus = cx.focus_handle();
        cx.on_focus(&focus, window, |this, window, cx| this.focus_moved(window, cx)).detach();
        cx.on_blur(&focus, window, |this, window, cx| this.focus_moved(window, cx)).detach();
        cx.observe_window_activation(window, |this, window, cx| this.focus_moved(window, cx)).detach();
        let mut terminal = Terminal {
            program,
            session,
            agent,
            bare: false,
            busy: false,
            focus,
            status: cx.new(|_| Status::default()),
            grid: Grid::new(),
            keys: Keys::new(),
            mouse: Mouse::new(),
            bar: bar::Bar::default(),
            find: None,
            composed: None,
            link: None,
            shown: false,
            takes_focus: false,
            focused: false,
            blinked: false,
            _blinking: None,
            _drag: None,
            fitted: None,
            settling: None,
            drawing: None,
        };
        terminal.tell_status(cx);
        terminal
    }

    pub fn program(&self) -> &Entity<Program> {
        &self.program
    }

    /// The conversation is starting or ending its agent: its buttons wait.
    pub fn set_busy(&mut self, busy: bool, cx: &mut Context<Terminal>) {
        self.busy = busy;
        cx.notify();
    }

    /// How its program ended, None while it runs.
    pub fn exited(&self, cx: &App) -> Option<SharedString> {
        self.program.read(cx).exited.clone()
    }

    fn changed(&mut self, _: &mut Window, cx: &mut Context<Terminal>) {
        self.tell_status(cx);
        if let Some(finding) = self.find.as_mut().filter(|finding| finding.again.is_none()) {
            finding.again = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SEARCH_AGAIN).await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(finding) = &mut this.find {
                        finding.again = None;
                        this.program.update(cx, |program, _| finding.matches.refresh(&program.vt));
                        this.count(cx);
                    }
                    cx.notify();
                });
            }));
        }
        if self.shown {
            cx.notify();
        }
    }

    fn tell_status(&mut self, cx: &mut Context<Terminal>) {
        let program = self.program.read(cx);
        let status = Status {
            title: (!program.title.is_empty()).then(|| program.title.clone().into()),
            tip: program.directory.clone().or_else(|| program.cwd.clone()).map(Into::into),
            working: program.working,
            running: program.exited.is_none(),
            ..Status::default()
        };
        self.status.update(cx, |shown, cx| {
            if *shown != status {
                *shown = status;
                cx.notify();
            }
        });
    }

    /// Types into the program: what is on screen is the newest line again, with nothing selected.
    fn send(&mut self, typed: &str, cx: &mut Context<Terminal>) {
        self.blinked = false;
        self.program.update(cx, |program, cx| {
            if !program.silent {
                let _ = program.vt.set_selection(None);
                let _ = program.vt.scroll_viewport(ScrollViewport::Bottom);
            }
            program.write(typed, cx);
        });
        cx.notify();
    }

    /// Reports of the terminal itself: the mouse, the focus.
    fn report(&mut self, bytes: &[u8], cx: &mut Context<Terminal>) {
        if !bytes.is_empty() {
            let text = String::from_utf8_lossy(bytes).into_owned();
            self.program.update(cx, |program, cx| program.write(&text, cx));
        }
    }

    fn focus_moved(&mut self, window: &mut Window, cx: &mut Context<Terminal>) {
        let focused = self.focus.is_focused(window) && window.is_window_active();
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        if self.program.read(cx).vt.mode(Mode::FOCUS_EVENT).unwrap_or(false) {
            self.report(if focused { b"\x1b[I" } else { b"\x1b[O" }, cx);
        }
        self.blinked = false;
        self._blinking = focused.then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(BLINK).await;
                    let kept = this.update(cx, |this, cx| {
                        let blinks = this.grid.cursor.is_some_and(|cursor| cursor.blinking);
                        if blinks || this.blinked {
                            this.blinked = blinks && !this.blinked;
                            cx.notify();
                        }
                    });
                    if kept.is_err() {
                        return;
                    }
                }
            })
        });
        cx.notify();
    }

    fn scroll_to(&mut self, scroll: ScrollViewport, cx: &mut Context<Terminal>) {
        self.program.update(cx, |program, _| {
            let _ = program.vt.scroll_viewport(scroll);
        });
        self.bar.scrolled();
        cx.notify();
    }

    fn act(&mut self, own: Own, window: &mut Window, cx: &mut Context<Terminal>) {
        let page = isize::try_from(self.grid.place.get().rows).unwrap_or(1) - 1;
        match own {
            Own::Copy => self.copy(window, cx),
            Own::Paste => self.paste(window, cx),
            Own::SelectAll => self.select_all(cx),
            Own::Find => self.open_find(window, cx),
            Own::Top => self.scroll_to(ScrollViewport::Top, cx),
            Own::Bottom => self.scroll_to(ScrollViewport::Bottom, cx),
            Own::PageUp => self.scroll_to(ScrollViewport::Delta(-page), cx),
            Own::PageDown => self.scroll_to(ScrollViewport::Delta(page), cx),
            Own::Other => {}
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Terminal>) {
        if context_menu::asked_by(event) {
            let cursor = self.grid.cursor.map_or((0, 0), |cursor| (cursor.column, cursor.row));
            let under = self.grid.place.get().cells(cursor.1, cursor.0, 1);
            self.open_menu(point(under.left(), under.bottom()), window, cx);
            return cx.stop_propagation();
        }
        match keys::own(&event.keystroke.key, event.keystroke.modifiers, cfg!(target_os = "macos")) {
            Some(Own::Other) => return,
            Some(own) => {
                self.act(own, window, cx);
                return cx.stop_propagation();
            }
            None => {}
        }
        match self.keys.press(event, &self.program.read(cx).vt) {
            Typed::Send(bytes) => {
                self.send(&String::from_utf8_lossy(&bytes), cx);
                cx.stop_propagation();
            }
            Typed::Compose | Typed::Nothing => {}
        }
    }

    fn key_up(&mut self, event: &KeyUpEvent, _: &mut Window, cx: &mut Context<Terminal>) {
        if self.composed.is_some() || keys::own(&event.keystroke.key, event.keystroke.modifiers, cfg!(target_os = "macos")).is_some() {
            return;
        }
        let bytes = self.keys.release(event, &self.program.read(cx).vt);
        self.report(&bytes, cx);
    }

    fn copy(&mut self, window: &mut Window, cx: &mut Context<Terminal>) {
        if let Some(selected) = selected(&self.program.read(cx).vt) {
            copy(selected.text, window, cx);
        }
    }

    fn paste(&mut self, window: &mut Window, cx: &mut Context<Terminal>) {
        match cx.read_from_clipboard() {
            Some(item) => self.paste_text(item.text(), cx),
            None => {
                show(Toast::warning(tr("Could not paste into the terminal.", cx)), window, cx);
            }
        }
    }

    fn paste_text(&mut self, text: Option<String>, cx: &mut Context<Terminal>) {
        let Some(text) = text.filter(|text| !text.is_empty()) else { return };
        let bracketed = self.program.read(cx).vt.mode(Mode::BRACKETED_PASTE).unwrap_or(false);
        self.send(&pasted(&text, bracketed), cx);
    }

    fn select_all(&mut self, cx: &mut Context<Terminal>) {
        let vt = &self.program.read(cx).vt;
        if let Ok(all) = vt.select_all() {
            let _ = vt.set_selection(all);
        }
        cx.notify();
    }

    fn open_find(&mut self, window: &mut Window, cx: &mut Context<Terminal>) {
        if let Some(finding) = &self.find {
            return finding.bar.focus(window, cx);
        }
        let Some(matches) = Matches::new(&self.program.read(cx).vt) else { return };
        let bar = FindBar::new("Find in terminal", window, cx, |this: &mut Terminal, find, window, cx| this.found(find, window, cx));
        self.find = Some(Finding { bar, matches, again: None });
        cx.notify();
    }

    fn found(&mut self, find: Find, window: &mut Window, cx: &mut Context<Terminal>) {
        let Some(finding) = &mut self.find else { return };
        let query = finding.bar.query(cx);
        let by = match find {
            Find::Close => {
                self.find = None;
                self.focus.focus(window, cx);
                return cx.notify();
            }
            Find::Query => {
                self.program.update(cx, |program, _| finding.matches.look_for(&query, &mut program.vt));
                0
            }
            Find::Next => 1,
            Find::Previous => -1,
        };
        if !query.is_empty() {
            self.program.update(cx, |program, _| finding.matches.step(by, &mut program.vt));
            self.bar.scrolled();
        }
        self.count(cx);
        cx.notify();
    }

    fn count(&mut self, cx: &mut Context<Terminal>) {
        let Some(finding) = &mut self.find else { return };
        let count = finding.matches.list.len();
        let at = finding.matches.active.map_or(0, |at| at + 1);
        finding.bar.count = if count == 0 { tr("No matches", cx) } else { crate::i18n::tr_with("{at} of {count}", &[("at", &at), ("count", &count)], cx) };
    }

    fn open_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Terminal>) {
        // Taken once as the menu opens: a program can draw over its selection before the user chooses.
        let picked = selected(&self.program.read(cx).vt).filter(|selected| !selected.text.trim().is_empty());
        let silent = self.program.read(cx).silent;
        let owner = self.session.clone().filter(|_| self.agent.is_none());
        let this = cx.weak_entity();
        let content = move |items: Items, _: &mut Window, cx: &mut App| {
            let (quoted, copied) = (picked.clone(), picked.clone());
            let owner = owner.clone();
            let on = |act: fn(&mut Terminal, &mut Window, &mut Context<Terminal>)| {
                let this = this.clone();
                move |window: &mut Window, cx: &mut App| {
                    let _ = this.update(cx, |this, cx| act(this, window, cx));
                }
            };
            items
                .item(Item::new(tr("Add to chat", cx)).disabled(picked.is_none() || owner.is_none()).on_select(move |window, cx| {
                    if let (Some(selected), Some(session)) = (&quoted, &owner) {
                        go(Go::Insert { session: session.clone(), insert: Insert::Text(context::quote(selected)) }, window, cx);
                    }
                }))
                .item(Item::new(tr("Copy", cx)).disabled(picked.is_none()).on_select(move |window, cx| {
                    if let Some(selected) = &copied {
                        copy(selected.text.clone(), window, cx);
                    }
                }))
                .item(Item::new(tr("Paste", cx)).disabled(silent).on_select(on(Terminal::paste)))
                .item(Item::new(tr("Select all", cx)).on_select(on(|this, _, cx| this.select_all(cx))))
                .item(Item::new(tr("Scroll to bottom", cx)).on_select(on(|this, _, cx| this.scroll_to(ScrollViewport::Bottom, cx))))
        };
        window.takes_focus_from_field();
        context_menu::open(at, content, window, cx);
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Terminal>) {
        self.focus.focus(window, cx);
        // Its own paste, below, is the only one here.
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        if event.button == MouseButton::Middle {
            cx.stop_propagation();
        }
        let place = self.grid.place.get();
        if event.button == MouseButton::Left {
            let took = self.program.update(cx, |program, _| self.bar.press(event.position, &mut program.vt));
            if took {
                return cx.notify();
            }
            if event.modifiers.secondary(cx)
                && let Some(link) = self.link_at(event.position, cx)
            {
                return program::follow(&self.program.clone(), link.url, cx);
            }
        }
        if mouse::programs(&self.program.read(cx).vt, event.modifiers) {
            let bytes = self.mouse.report_press(event.button, event.position, event.modifiers, place, &self.program.read(cx).vt);
            self.report(&bytes, cx);
        } else if event.button == MouseButton::Left {
            self.mouse.select_from(event.position, place, &self.program.read(cx).vt);
        } else if event.button == MouseButton::Middle {
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            if crate::ui::primary::pastes(cx) {
                let text = cx.read_from_primary().and_then(|item| item.text());
                self.paste_text(text, cx);
            }
        }
        if event.button == MouseButton::Right {
            if cfg!(target_os = "macos") {
                self.select_word(event.position, cx);
            }
            self.open_menu(event.position, window, cx);
        }
        cx.notify();
    }

    /// A right click beside the selection selects the word it is on, as a Mac does.
    fn select_word(&mut self, at: Point<Pixels>, cx: &mut Context<Terminal>) {
        let vt = &self.program.read(cx).vt;
        let (x, y) = self.grid.place.get().cell_at(at);
        let cell = Cell::Viewport(Coordinate { x, y: y.into() });
        if let Some(selection) = vt.selection().ok().flatten() {
            // Everything selected is everywhere, the empty rows under the output too.
            let everything = || vt.select_all().ok().flatten().and_then(|all| search::ends(vt, &all)) == search::ends(vt, &selection);
            if selection.contains(cell).unwrap_or(false) || everything() {
                return;
            }
        }
        if let Ok(word) = vt.grid_ref(cell)
            && let Ok(word) = vt.select_word(word).with_boundary_codepoints(&mouse::WORD_ENDS).finish()
        {
            let _ = vt.set_selection(word);
        }
    }

    /// The pointer moved anywhere in the window while this terminal has a button of it.
    fn dragged(&mut self, event: &MouseMoveEvent, cx: &mut Context<Terminal>) {
        let place = self.grid.place.get();
        if self.bar.held.is_some() {
            self.program.update(cx, |program, _| self.bar.drag(event.position, &mut program.vt));
            return cx.notify();
        }
        if self.mouse.held.is_some() {
            let bytes = self.mouse.report_move(event.position, event.modifiers, place, &self.program.read(cx).vt);
            return self.report(&bytes, cx);
        }
        self.mouse.select_to(event.position, event.modifiers.alt && !self.tracks(cx), place, &self.program.read(cx).vt);
        cx.notify();
        if self._drag.is_none() && self.mouse.scrolls(&self.program.read(cx).vt) {
            self._drag = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(mouse::DRAG_SCROLL).await;
                    let goes_on = this.update_in_window(cx);
                    if !goes_on {
                        return;
                    }
                }
            }));
        }
    }

    fn tracks(&self, cx: &App) -> bool {
        self.program.read(cx).vt.is_mouse_tracking().unwrap_or(false)
    }

    fn released(&mut self, event: &MouseUpEvent, cx: &mut Context<Terminal>) {
        let place = self.grid.place.get();
        self._drag = None;
        if self.bar.held.take().is_some() {
            self.bar.scrolled();
        } else if self.mouse.held.is_some() {
            let bytes = self.mouse.report_release(event.button, event.position, event.modifiers, place, &self.program.read(cx).vt);
            self.report(&bytes, cx);
        } else if self.mouse.selecting {
            self.mouse.select_end(event.position, place, &self.program.read(cx).vt);
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            if let Some(selected) = selected(&self.program.read(cx).vt) {
                cx.write_to_primary(gpui_kit::ClipboardItem::new_string(selected.text));
            }
        }
        cx.notify();
    }

    fn holds(&self) -> bool {
        self.bar.held.is_some() || self.mouse.held.is_some() || self.mouse.selecting
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Terminal>) {
        if self.holds() {
            return;
        }
        let link = self.link_at(event.position, cx);
        if link != self.link {
            self.link = link;
            cx.notify();
        }
        if self.bar.contains(event.position) {
            cx.notify();
        }
        if mouse::programs(&self.program.read(cx).vt, event.modifiers) {
            let bytes = self.mouse.report_move(event.position, event.modifiers, self.grid.place.get(), &self.program.read(cx).vt);
            self.report(&bytes, cx);
        }
    }

    fn hovered(&mut self, hovered: &bool, _: &mut Window, cx: &mut Context<Terminal>) {
        self.bar.hovered = *hovered;
        if !hovered {
            self.link = None;
        }
        cx.notify();
    }

    fn scrolled(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Terminal>) {
        // Fingers over a terminal are its own, sideways too: they do not go back through the threads.
        cx.stop_propagation();
        let place = self.grid.place.get();
        let (turn, fine) = match event.delta {
            ScrollDelta::Lines(lines) => (lines.y, false),
            // One line stays in view, as with a page key.
            ScrollDelta::Pages(pages) => (pages.y * f32::from(place.rows.saturating_sub(1)), false),
            ScrollDelta::Pixels(pixels) => (pixels.y / place.cell.height.max(px(1.)), true),
        };
        let vt = &self.program.read(cx).vt;
        let programs = vt.is_mouse_tracking().unwrap_or(false) && !event.modifiers.shift;
        let whole = vt.active_screen().is_ok_and(|screen| screen == Screen::Alternate);
        let lines = self.mouse.turn(turn, fine && (programs || whole));
        if lines == 0. {
            return;
        }
        if programs {
            let wheel = if lines > 0. { Wheel::Four } else { Wheel::Five };
            let bytes = self.mouse.report(Action::Press, Some(wheel), event.position, event.modifiers, place, vt);
            self.report(&bytes, cx);
        } else if whole {
            // vim or less without the mouse: the wheel is the arrows.
            let prefix = if vt.mode(Mode::DECCKM).unwrap_or(false) { "\x1bO" } else { "\x1b[" };
            let arrow = format!("{prefix}{}", if lines > 0. { "A" } else { "B" });
            self.program.update(cx, |program, cx| program.write(&arrow, cx));
        } else {
            self.scroll_to(ScrollViewport::Delta(-lines as isize), cx);
        }
    }

    fn link_at(&self, at: Point<Pixels>, cx: &App) -> Option<Hovered> {
        let place = self.grid.place.get();
        if self.bar.contains(at) && self.program.read(cx).vt.scrollbar().is_ok_and(|bar| bar.total > bar.len) {
            return None;
        }
        let (column, row) = place.cell_at(at);
        let line = self.grid.rows.get(usize::from(row))?;
        if let Some(url) = self.hyperlink(column, row, cx) {
            // The cells around it that a program wrote as one link.
            let same = |column: &u16| self.hyperlink(*column, row, cx).as_ref() == Some(&url);
            let start = (0..column).rev().take_while(same).last().unwrap_or(column);
            let end = (column + 1..place.cols).take_while(same).last().unwrap_or(column) + 1;
            return Some(Hovered { row, start, end, url });
        }
        links::links_in(&line.text).into_iter().find_map(|link| {
            let (start, end) = line.columns(link.start, link.end);
            (start..end).contains(&column).then_some(Hovered { row, start, end, url: link.url })
        })
    }

    /// The address a program gave a cell itself (OSC 8).
    fn hyperlink(&self, x: u16, y: u16, cx: &App) -> Option<String> {
        let vt = &self.program.read(cx).vt;
        let cell = vt.grid_ref(Cell::Viewport(Coordinate { x, y: y.into() })).ok()?;
        if !cell.cell().ok()?.has_hyperlink().unwrap_or(false) {
            return None;
        }
        let mut buffer = vec![0; 2048];
        let written = cell.hyperlink_uri(&mut buffer).ok()?;
        String::from_utf8(buffer[..written].to_vec()).ok().filter(|url| !url.is_empty())
    }

    /// Takes the program's changes into the picture, unless it is in the middle of one.
    fn sync(&mut self, look: &appearance::Appearance, cx: &mut Context<Terminal>) {
        let halfway = self.program.read(cx).vt.mode(Mode::SYNC_OUTPUT).unwrap_or(false);
        if !halfway {
            self.drawing = None;
        } else if self.drawing.is_none() {
            let late = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(FRAME).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            });
            self.drawing = Some((Instant::now(), late));
        }
        if self.drawing.as_ref().is_some_and(|(since, _)| since.elapsed() < FRAME) && !self.grid.rows.is_empty() {
            return;
        }
        self.program.update(cx, |program, _| {
            program.paint(&look.colors);
            self.grid.sync(&program.vt, look, program.generation);
        });
    }

    /// Gives the program its size, a changed one once a panel stops sliding: a shell draws its prompt again for each
    /// size it is told of.
    fn fit(&mut self, fit: Fit, cx: &mut Context<Terminal>) {
        if self.fitted.is_none_or(|fitted| fitted.cell != fit.cell) {
            return self.resize(fit, cx);
        }
        if self.fitted == Some(fit) {
            self.settling = None;
        } else if self.settling.as_ref().is_none_or(|(size, _)| *size != fit) {
            let settled = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(50)).await;
                let _ = this.update(cx, |this, cx| this.resize(fit, cx));
            });
            self.settling = Some((fit, settled));
        }
    }

    fn resize(&mut self, fit: Fit, cx: &mut Context<Terminal>) {
        self.fitted = Some(fit);
        self.settling = None;
        self.program.update(cx, |program, cx| program.resize(fit.cols, fit.rows, fit.cell, cx));
    }

    fn picture(&self, look: appearance::Appearance, cx: &App) -> Picture {
        let program = self.program.read(cx);
        let place = self.grid.place.get();
        let offset = program.vt.scrollbar().map_or(0, |bar| bar.offset) as u32;
        let found = self.find.as_ref().map(|finding| finding.matches.on_screen(offset, place.rows, place.cols)).unwrap_or_default();
        Picture {
            rows: self.grid.rows.clone(),
            cursor: self.grid.cursor.filter(|cursor| !program.silent && !(cursor.blinking && self.blinked)),
            focused: self.focused,
            marks: Marks { found, link: self.link.as_ref().map(|link| (link.row, link.start, link.end)), composing: self.composed.clone().map(Into::into) },
            look,
        }
    }

    fn screen(&mut self, window: &mut Window, cx: &mut Context<Terminal>) -> impl IntoElement + use<> {
        let look = appearance::appearance(cx);
        self.sync(&look, cx);
        let picture = self.picture(look.clone(), cx);
        let (place, focus, view) = (self.grid.place.clone(), self.focus.clone(), cx.entity());
        let measured = view.clone();
        let ground = appearance::hsla(look.colors.background);
        let font = look.clone();
        let grid = canvas(
            move |bounds, window, cx| {
                let now = grid::Place::of(bounds, &font, window);
                place.set(now);
                let scale = window.scale_factor();
                let cell = ((f32::from(now.cell.width) * scale) as u32, (f32::from(now.cell.height) * scale) as u32);
                measured.update(cx, |this, cx| {
                    if bounds.size.width > px(0.) && bounds.size.height > px(0.) {
                        this.fit(Fit { cols: now.cols, rows: now.rows, cell }, cx);
                    }
                });
                now
            },
            move |bounds, place, window, cx| {
                picture.paint(place, window, cx);
                let color = appearance::hsla(picture.look.colors.foreground);
                view.update(cx, |this, cx| {
                    let vt = &this.program.read(cx).vt;
                    this.bar.paint(bounds, color, vt, window);
                });
                window.handle_input(&focus, ElementInputHandler::new(bounds, view.clone()), cx);
                let (moved, released) = (view.clone(), view.clone());
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() && moved.read(cx).holds() {
                        moved.update(cx, |this, cx| this.dragged(event, cx));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() && released.read(cx).holds() {
                        released.update(cx, |this, cx| this.released(event, cx));
                    }
                });
            },
        );
        let on = |own: Own| cx.listener(move |this: &mut Terminal, _: &(), window, cx| this.act(own, window, cx));
        let (copy, paste, all) = (on(Own::Copy), on(Own::Paste), on(Own::SelectAll));
        // The end to end tests know a terminal's parts by xterm's names for them.
        let class = format!("xterm xterm-screen xterm-rows xterm-helper-textarea xterm-scrollable-element{}", if self.tracks(cx) { " enable-mouse-events" } else { "" });
        let lines = (window.is_a11y_active() || cfg!(feature = "driver")).then(|| self.grid.rows.iter().map(|row| row.text.trim_end()).collect::<Vec<_>>().join("\n"));
        div()
            .id("screen")
            .data("class", class)
            .data("background", format!("#{:02x}{:02x}{:02x}", look.colors.background.r, look.colors.background.g, look.colors.background.b))
            .data("scroll-top", self.program.read(cx).vt.scrollbar().map_or(0, |bar| bar.offset))
            .role(Role::Terminal)
            .aria_label(tr("Terminal", cx))
            .when_some(lines, |screen, lines| screen.aria_value(lines))
            .key_context(keys::CONTEXT)
            .track_focus(&self.focus)
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .p_1()
            .bg(ground)
            .cursor(if self.link.is_some() {
                CursorStyle::PointingHand
            } else if self.tracks(cx) {
                CursorStyle::Arrow
            } else {
                CursorStyle::IBeam
            })
            .on_action(move |_: &kit::Copy, window, cx| copy(&(), window, cx))
            .on_action(move |_: &kit::Paste, window, cx| paste(&(), window, cx))
            .on_action(move |_: &kit::SelectAll, window, cx| all(&(), window, cx))
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(Self::key_up))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_hover(cx.listener(Self::hovered))
            .on_scroll(cx.listener(Self::scrolled))
            .child(grid.size_full())
    }

    /// How the program ended, with a way on.
    fn ended(&self, how: SharedString, cx: &mut Context<Terminal>) -> impl IntoElement + use<> {
        let look = look(cx);
        let row = text(div(), 400, 12., 16.).id("ended").role(Role::Status).flex().flex_none().items_center().gap_2().bg(look.surface_raised).px_3().py_1().text_color(look.text_secondary);
        let button = |id: &'static str, label| Button::new(id).variant(Variant::Secondary).size_of(Size::Sm).label(label);
        let row = row.child(div().flex_1().child(how));
        match &self.agent {
            Some(agent) => {
                let (resume, restart) = (agent.resume.clone(), agent.restart.clone());
                row.children(resume.map(|resume| button("resume", tr("Resume in chat", cx)).disabled(self.busy).on_click(move |_, window, cx| resume(window, cx))))
                    .child(button("restart", tr("Restart", cx)).disabled(self.busy).on_click(move |_, window, cx| restart(window, cx)))
            }
            None => row.when(self.program.read(cx).restarts(), |row| {
                row.child(button("restart", tr("Restart", cx)).on_click(cx.listener(|this, _, window, cx| {
                    this.program.update(cx, Program::restart);
                    this.focus.focus(window, cx);
                })))
            }),
        }
    }
}

/// One step of a selection that scrolls on, false once it is over.
trait DragOn {
    fn update_in_window(&self, cx: &mut gpui_kit::AsyncApp) -> bool;
}

impl DragOn for gpui_kit::WeakEntity<Terminal> {
    fn update_in_window(&self, cx: &mut gpui_kit::AsyncApp) -> bool {
        let Ok(Some(label)) = self.read_with(cx, |this, cx| this.program.read(cx).window.clone()) else { return false };
        cx.update(|cx| {
            let handle = host::window(&label, cx)?;
            let (at, block) = handle.update(cx, |_, window, _| (window.mouse_position(), window.modifiers().alt)).ok()?;
            self.update(cx, |this, cx| {
                if !this.mouse.scrolls(&this.program.read(cx).vt) {
                    this._drag = None;
                    return false;
                }
                let place = this.grid.place.get();
                this.program.update(cx, |program, _| this.mouse.scroll_selection(at, block, place, &mut program.vt));
                this.bar.scrolled();
                cx.notify();
                true
            })
            .ok()
        })
        .unwrap_or(false)
    }
}

/// The selected text and the lines it is on, None without a selection.
fn selected(vt: &Vt<'static>) -> Option<Selected> {
    let selection = vt.selection().ok()??;
    let ends = search::ends(vt, &selection)?;
    let mut formatter = Formatter::new(vt).ok()?;
    formatter.set_format(Format::Plain).ok()?.set_unwrap(true).ok()?.set_trim(true).ok()?.set_selection(Some(selection)).ok()?;
    let bytes = formatter.format_alloc(None).ok()?;
    let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
    (!text.is_empty()).then(|| Selected { text, first: ends.start.0 as usize + 1, last: ends.end.0 as usize + 1 })
}

/// A paste as a terminal types it: each line ends as with Enter, and a program that tells pastes from typing gets it in
/// brackets, which the text itself cannot close.
fn pasted(text: &str, bracketed: bool) -> String {
    let typed = text.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed { format!("\x1b[200~{}\x1b[201~", typed.replace('\x1b', "\u{241b}")) } else { typed }
}

impl Render for Terminal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Terminal>) -> impl IntoElement {
        if self.shown && std::mem::take(&mut self.takes_focus) && !dialog::any_open(window, cx) {
            self.focus.focus(window, cx);
        }
        let screen = self.shown.then(|| self.screen(window, cx).into_any_element());
        let how = self.program.read(cx).exited.clone().filter(|_| !self.bare);
        let ended = how.map(|how| self.ended(how, cx).into_any_element());
        let find = self.find.as_ref().map(|finding| finding.bar.render(window, cx).into_any_element());
        let id = self.program.read(cx).id.clone();
        div()
            .data("testid", format!("terminal-{id}"))
            .map(|root| match &self.agent {
                Some(agent) => root.data("agent-terminal", &agent.session),
                None => root.data("terminal", id),
            })
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(look(cx).background)
            .children(ended)
            .children(screen)
            .children(find)
    }
}

impl Focusable for Terminal {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TabContent for Terminal {
    fn status(&self) -> Option<Entity<Status>> {
        Some(self.status.clone())
    }

    fn ask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Terminal>) -> bool {
        match ask {
            Ask::Focus => {
                self.focus.focus(window, cx);
                true
            }
            _ => false,
        }
    }

    fn show(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Terminal>) {
        self.shown = shown;
        self.takes_focus = shown;
        let label = host::label(window, cx);
        self.program.update(cx, |program, cx| {
            program.rest(!shown, cx);
            if shown {
                let handle = window.window_handle();
                program.window = Some(label);
                program.open_web = Some(Rc::new(move |url, cx| {
                    let _ = handle.update(cx, |_, window, cx| go(Go::BrowserTab { url: Some(url), profile: None }, window, cx));
                }));
            }
        });
        if shown {
            self.grid.forget();
        }
        cx.notify();
    }
}

/// Text typed through the platform's input path: what an input method commits goes to the program as UTF-8, and what it
/// still composes is the only text there is to read, select or mark.
impl EntityInputHandler for Terminal {
    fn text_for_range(&mut self, range: Range<usize>, adjusted: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Terminal>) -> Option<String> {
        let composed: Vec<u16> = self.composed.as_deref()?.encode_utf16().collect();
        let range = range.start.min(composed.len())..range.end.min(composed.len());
        *adjusted = Some(range.clone());
        Some(String::from_utf16_lossy(&composed[range]))
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Terminal>) -> Option<UTF16Selection> {
        let end = self.composed.as_deref().map_or(0, |composed| composed.encode_utf16().count());
        Some(UTF16Selection { range: end..end, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Terminal>) -> Option<Range<usize>> {
        self.composed.as_deref().map(|composed| 0..composed.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Terminal>) {
        self.composed = None;
        cx.notify();
    }

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Terminal>) {
        self.composed = None;
        if text.is_empty() {
            cx.notify();
        } else {
            self.send(text, cx);
        }
    }

    fn replace_and_mark_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Terminal>) {
        self.composed = (!text.is_empty()).then(|| text.to_string());
        cx.notify();
    }

    /// The cursor's cell, where the input method shows its candidates.
    fn bounds_for_range(&mut self, _: Range<usize>, _: Bounds<Pixels>, _: &mut Window, _: &mut Context<Terminal>) -> Option<Bounds<Pixels>> {
        let (column, row) = self.grid.cursor.map_or((0, 0), |cursor| (cursor.column, cursor.row));
        Some(self.grid.place.get().cells(row, column, 1))
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Terminal>) -> Option<usize> {
        None
    }
}

#[cfg(all(test, unix))]
mod window_tests;
