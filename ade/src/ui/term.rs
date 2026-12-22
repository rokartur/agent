//! The terminal pane: the grid painted from `libghostty-vt`'s render state, keys and mouse encoded by it, selection,
//! search and links; each terminal of the worktree a tab of the window's dock, with a button per project script.

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use gpui_kit::component::dock::{BasePanel, DockArea, DockAreaState, DockPlacement, Panel, PanelEvent, PanelId, PanelInfo, PanelState, TabGroup, panel_handle};
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;
use libghostty_vt::Terminal as Vt;
use libghostty_vt::color::{Palette, Rgb};
use libghostty_vt::fmt::{Format, Formatter};
use libghostty_vt::key::{self, Key};
use libghostty_vt::mouse;
use libghostty_vt::point::{Coordinate, Point as GridPoint, Space};
use libghostty_vt::render::{CellIterator, Dirty, RenderState, RowIterator};
use libghostty_vt::screen::CellWide;
use libghostty_vt::search::{MatchBuffer, Search};
use libghostty_vt::selection::gesture::{DragEvent, Geometry, Gesture, PressEvent, ReleaseEvent};
use libghostty_vt::style::Underline;
use libghostty_vt::terminal::ScrollViewport;

use crate::store::Layers;
use crate::terminal::{self, Activity, Terminal};
use crate::ui::dock;
use crate::ui::ghostty::{self, GhosttyTheme};
use crate::ui::icons::AppIcon;
use crate::ui::workspace::ask_to_run;
use crate::ui::{self, Variant};
use crate::workspace::{self, Ask, ProjectFile, QuickCommand};

/// Mechanic 12: after output repaints the terminal, the next repaint waits this long; the first after idle goes at once.
const THROTTLE: Duration = Duration::from_millis(5);
/// How long a key waits for its echo: the PTY echo came back within 0.8 ms at p95 on the Studio in M4.
const ECHO_WAIT: Duration = Duration::from_millis(2);
const DRAWER_HEIGHT: Pixels = px(280.);
const FONT_SIZE: f32 = 13.;
/// A server starts some seconds after the output or the turn that started it, so a scan looks again at these delays.
const PORT_SCANS: [Duration; 3] = [Duration::ZERO, Duration::from_secs(2), Duration::from_secs(6)];
/// Output starts another round of port scans at most this often.
const PORT_GAP: Duration = Duration::from_secs(10);

actions!(
    terminal,
    [CopySelection, PasteClipboard, SelectAll, Find, FindPrevious, CloseFind, PageUp, PageDown, ScrollTop, ScrollBottom, SendTab, SendBackTab, ToggleTerminal, FloatTerminal, NewTerminal]
);

/// Runs the project script `name` in a terminal of its own.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = terminal, no_json)]
pub struct RunScript {
    pub name: SharedString,
}

/// Starts the terminal module under `root`; its keys are in `keys::COMMANDS`.
pub fn init(root: &Path) {
    terminal::init(root);
}

/// Colors and font of every terminal: the user's Ghostty config where it sets them, the app theme elsewhere.
fn ghostty_theme() -> &'static Option<GhosttyTheme> {
    static THEME: OnceLock<Option<GhosttyTheme>> = OnceLock::new();
    THEME.get_or_init(ghostty::load)
}

/// One terminal's pane: the grid, its find bar, and the input encoders.
pub struct TerminalView {
    pub terminal: Arc<Terminal>,
    /// The tab's title, read when output arrives: a tab strip that locked the screen each frame waited on the parser.
    title: String,
    /// The activity the tab's dot last showed.
    activity: Activity,
    focus: FocusHandle,
    render_state: RenderState<'static>,
    row_iterator: RowIterator<'static>,
    cell_iterator: CellIterator<'static>,
    /// The painted rows, rebuilt only where the render state marks them dirty.
    rows: Vec<Rc<RowPaint>>,
    cursor: Option<(u16, u16)>,
    colors: Colors,
    font: Font,
    font_size: Pixels,
    /// The app theme's background the default colors were last set from; they follow light and dark.
    themed: Option<Hsla>,
    grid: Rc<Cell<Grid>>,
    key_encoder: key::Encoder<'static>,
    key_event: key::Event<'static>,
    mouse_encoder: mouse::Encoder<'static>,
    mouse_event: mouse::Event<'static>,
    gesture: Gesture<'static>,
    press: PressEvent<'static>,
    release: ReleaseEvent<'static>,
    drag: DragEvent<'static>,
    selecting: bool,
    created: Instant,
    find: Option<FindBar>,
    /// What an input method is composing (the accent of option-e), painted at the cursor and not sent until committed.
    marked: Option<String>,
    /// `Terminal::ingested` when this view last synced.
    synced: u64,
    /// `Screen::generation` this view's search, gesture and colors belong to.
    generation: u64,
    /// The output count a presented frame last showed and when it was presented; the echo bench reads it.
    pub presented: Rc<Cell<(u64, Instant)>>,
    /// The dock's tab group showing this tab, redrawn when the title or the activity dot changes.
    group: WeakEntity<TabGroup>,
    /// The shown tab of its group, in an open dock: on screen, so its scrollback stays.
    displayed: bool,
    terminals: WeakEntity<Terminals>,
    _watch: Task<()>,
}

struct FindBar {
    input: Entity<InputState>,
    search: Search<'static>,
    /// "3 of 12" once a match is selected.
    status: String,
    matches: Vec<(u16, u16, u16)>,
    _subscription: Subscription,
}

/// Where the grid sits in the window and its cell size, from the last paint, for the mouse to map positions.
#[derive(Clone, Copy, Default)]
struct Grid {
    origin: Point<Pixels>,
    cell: Size<Pixels>,
    cols: u16,
    rows: u16,
}

#[derive(Clone, Copy)]
struct Colors {
    foreground: Rgb,
    background: Rgb,
    cursor: Rgb,
    selection_background: Option<Rgb>,
    selection_foreground: Option<Rgb>,
}

/// One row: background runs, then text segments each starting at a cell, and the row's text with one char per cell.
#[derive(Default)]
struct RowPaint {
    backgrounds: Vec<(u16, u16, Hsla)>,
    segments: Vec<(u16, SharedString, Vec<TextRun>)>,
    text: Vec<char>,
}

impl TerminalView {
    pub fn new(terminal: Arc<Terminal>, window: &mut Window, cx: &mut Context<TerminalView>) -> TerminalView {
        let changed = terminal.changed();
        let watch = cx.spawn_in(window, async move |this, cx| {
            while changed.recv().await.is_ok() {
                if this.update(cx, |view, cx| view.on_output(cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(THROTTLE).await;
            }
        });
        let mut press = PressEvent::new().expect("a press event");
        let _ = press.set_repeat_interval(Duration::from_millis(500));
        let ghostty = ghostty_theme().as_ref();
        TerminalView {
            title: tab_title(&terminal),
            activity: terminal.activity(),
            terminal,
            focus: cx.focus_handle(),
            render_state: RenderState::new().expect("a render state"),
            row_iterator: RowIterator::new().expect("a row iterator"),
            cell_iterator: CellIterator::new().expect("a cell iterator"),
            rows: Vec::new(),
            cursor: None,
            colors: Colors {
                foreground: Rgb::default(),
                background: Rgb::default(),
                cursor: Rgb::default(),
                selection_background: ghostty.and_then(|theme| theme.selection_background),
                selection_foreground: ghostty.and_then(|theme| theme.selection_foreground),
            },
            font: font(""),
            font_size: px(FONT_SIZE),
            themed: None,
            grid: Rc::default(),
            key_encoder: key::Encoder::new().expect("a key encoder"),
            key_event: key::Event::new().expect("a key event"),
            mouse_encoder: mouse::Encoder::new().expect("a mouse encoder"),
            mouse_event: mouse::Event::new().expect("a mouse event"),
            gesture: Gesture::new().expect("a selection gesture"),
            press,
            release: ReleaseEvent::new().expect("a release event"),
            drag: DragEvent::new().expect("a drag event"),
            selecting: false,
            created: Instant::now(),
            find: None,
            marked: None,
            synced: 0,
            generation: 0,
            presented: Rc::new(Cell::new((0, Instant::now()))),
            group: WeakEntity::new_invalid(),
            displayed: false,
            terminals: WeakEntity::new_invalid(),
            _watch: watch,
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.focus.focus(window, cx);
        self.terminal.mark_read();
    }

    fn on_output(&mut self, cx: &mut Context<TerminalView>) {
        if let Some(text) = self.terminal.take_clipboard() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        let tab = (tab_title(&self.terminal), self.terminal.activity());
        // Only a new title or activity dot redraws the tab strip, not every output.
        if (&tab.0, tab.1) != (&self.title, self.activity) {
            (self.title, self.activity) = tab;
            let _ = self.group.update(cx, |_, cx| cx.notify());
        }
        let _ = self.terminals.update(cx, |terminals, cx| terminals.scan_ports(cx));
        cx.notify();
    }

    /// Sets the terminal's default colors from Ghostty or the app theme, again after the theme switches.
    fn apply_theme(&mut self, cx: &App) {
        let theme = cx.theme();
        if self.themed == Some(theme.background) {
            return;
        }
        self.themed = Some(theme.background);
        let ghostty = ghostty_theme().as_ref();
        let foreground = ghostty.and_then(|theme| theme.foreground).unwrap_or_else(|| rgb_of(theme.foreground));
        let background = ghostty.and_then(|theme| theme.background).unwrap_or_else(|| rgb_of(theme.background));
        self.colors.foreground = foreground;
        self.colors.background = background;
        self.colors.cursor = ghostty.and_then(|theme| theme.cursor).unwrap_or(foreground);
        self.font = font(ghostty.and_then(|theme| theme.font_family.clone()).map_or_else(|| theme.mono_font_family.clone(), SharedString::from));
        self.font_size = px(ghostty.and_then(|theme| theme.font_size).unwrap_or(FONT_SIZE));
        let mut screen = self.terminal.screen();
        let vt = &mut screen.vt;
        let _ = vt.set_default_fg_color(Some(foreground)).and_then(|vt| vt.set_default_bg_color(Some(background)));
        if let Some(theme) = ghostty.filter(|theme| !theme.palette.is_empty())
            && let Ok(Palette(mut palette)) = vt.default_color_palette()
        {
            for (index, rgb) in &theme.palette {
                palette[usize::from(*index)] = *rgb;
            }
            let _ = vt.set_default_color_palette(Some(Palette(palette)));
        }
        self.rows.clear();
    }

    /// Takes the terminal's changes since the last frame: only dirty rows are built again.
    fn sync(&mut self) {
        // Read before the snapshot, so the count never claims bytes the snapshot lacks.
        let ingested = self.terminal.ingested();
        let screen = self.terminal.screen();
        let Ok(snapshot) = self.render_state.update(&screen.vt) else { return };
        let rows = snapshot.rows().unwrap_or(0);
        let full = matches!(snapshot.dirty(), Ok(Dirty::Full)) || self.rows.len() != usize::from(rows);
        if full {
            self.rows = (0..rows).map(|_| Rc::default()).collect();
        }
        let mut colors = self.colors;
        if let Ok(current) = snapshot.colors() {
            (colors.foreground, colors.background) = (current.foreground, current.background);
        }
        self.cursor = snapshot.cursor().ok().filter(|cursor| cursor.visible).and_then(|cursor| cursor.viewport).map(|at| (at.x, at.y));
        if let Ok(mut row_iteration) = self.row_iterator.update(&snapshot) {
            let mut y = 0;
            while let Some(row) = row_iteration.next() {
                if full || row.dirty().unwrap_or(true) {
                    if let Ok(cells) = self.cell_iterator.update(row) {
                        self.rows[y] = Rc::new(build_row(cells, &colors, &self.font));
                    }
                    let _ = row.set_dirty(false);
                }
                y += 1;
            }
        }
        let _ = snapshot.clean();
        if let Some(find) = &mut self.find {
            let _ = find.search.feed(&screen.vt);
            let mut buffer = MatchBuffer::new();
            find.matches.clear();
            if let Ok(matches) = find.search.viewport_matches(&screen.vt, &mut buffer) {
                for found in matches {
                    let start = screen.vt.point_from_grid_ref(found.start(), Space::Viewport);
                    let end = screen.vt.point_from_grid_ref(found.end(), Space::Viewport);
                    if let (Ok(Some(start)), Ok(Some(end))) = (start, end)
                        && start.y == end.y
                    {
                        find.matches.push((start.y as u16, start.x, end.x));
                    }
                }
            }
        }
        self.synced = ingested;
    }

    fn write_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<TerminalView>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        // Command shortcuts the terminal does not bind belong to the window and the menu bar.
        if modifiers.platform {
            return;
        }
        let Some((key, unshifted)) = key_of(&keystroke.key) else { return };
        // Windows reports AltGr (right alt) as ctrl-alt: AltGr-a types `ą` on the Polish layout.
        let alt_gr = modifiers.control && modifiers.alt;
        let text = keystroke.key_char.clone().filter(|text| !modifiers.control || (alt_gr && *text != keystroke.key));
        let mods = if alt_gr && text.is_some() { mods_of(Modifiers { control: false, alt: false, ..modifiers }) } else { mods_of(modifiers) };
        // A dead key (option-e) types nothing yet: the input method composes it with the next key.
        if text.as_deref() == Some("") {
            return;
        }
        let mut consumed = key::Mods::empty();
        if text.is_some() && modifiers.shift {
            consumed |= key::Mods::SHIFT;
        }
        // Option composed a character (`option-s` types `ß`), so the program gets the character, not alt.
        if modifiers.alt && text.as_deref().is_some_and(|text| text != keystroke.key) {
            consumed |= key::Mods::ALT;
        }
        let action = if event.is_held { key::Action::Repeat } else { key::Action::Press };
        self.key_event.set_action(action).set_key(key).set_mods(mods).set_consumed_mods(consumed).set_unshifted_codepoint(unshifted).set_utf8(text.clone());
        let mut bytes = Vec::new();
        let _ = self.key_encoder.set_options_from_terminal(&self.terminal.screen().vt).encode_to_vec(&self.key_event, &mut bytes);
        // Plain text goes to the input handler instead: the key's text comes from its key code, while the input
        // handler gets the event's own text, so a key carrying Unicode and an input method commit arrive right.
        // A held key repeats here, since the input handler would open the accent menu.
        let plain = !event.is_held && text.is_some_and(|text| bytes == text.as_bytes());
        if bytes.is_empty() || plain {
            return;
        }
        self.send(&bytes, cx);
        cx.stop_propagation();
    }

    /// Writes keys or text to the program, scrolled to the bottom with no selection, and waits briefly for the echo.
    fn send(&mut self, bytes: &[u8], cx: &mut Context<TerminalView>) {
        {
            let mut screen = self.terminal.screen();
            let _ = screen.vt.set_selection(None);
            let _ = screen.vt.scroll_viewport(ScrollViewport::Bottom);
        }
        let seen = self.terminal.ingested();
        self.terminal.write(bytes);
        // gpui-fast draws right after a native key press; with the echo in by then, it lands in that frame, not the next.
        if self.terminal.exit_status().is_none() {
            self.terminal.wait_for_output(seen, ECHO_WAIT);
        }
        self.terminal.mark_read();
        cx.notify();
    }

    fn cell_at(&self, position: Point<Pixels>) -> (u16, u32) {
        let grid = self.grid.get();
        let x = ((position.x - grid.origin.x) / grid.cell.width).max(0.) as u16;
        let y = ((position.y - grid.origin.y) / grid.cell.height).max(0.) as u32;
        (x.min(grid.cols.saturating_sub(1)), y.min(u32::from(grid.rows.saturating_sub(1))))
    }

    /// Whether the program takes the mouse: it asked for mouse reports and Shift does not override it.
    fn program_takes_mouse(&self, modifiers: Modifiers) -> bool {
        !modifiers.shift && self.terminal.screen().vt.is_mouse_tracking().unwrap_or(false)
    }

    fn send_mouse(&mut self, action: mouse::Action, button: Option<mouse::Button>, position: Point<Pixels>, modifiers: Modifiers, pressed: bool) {
        let grid = self.grid.get();
        let size = mouse::EncoderSize {
            screen_width: (f32::from(grid.cell.width) * f32::from(grid.cols)) as u32,
            screen_height: (f32::from(grid.cell.height) * f32::from(grid.rows)) as u32,
            cell_width: f32::from(grid.cell.width) as u32,
            cell_height: f32::from(grid.cell.height) as u32,
            padding_top: 0,
            padding_bottom: 0,
            padding_right: 0,
            padding_left: 0,
        };
        let local = position - grid.origin;
        self.mouse_event.set_action(action).set_button(button).set_mods(mods_of(modifiers)).set_position(mouse::Position { x: f32::from(local.x), y: f32::from(local.y) });
        let mut bytes = Vec::new();
        {
            let screen = self.terminal.screen();
            if let Ok(encoder) = self.mouse_encoder.set_options_from_terminal(&screen.vt).set_size(size) {
                let _ = encoder.set_any_button_pressed(pressed).set_track_last_cell(true).encode_to_vec(&self.mouse_event, &mut bytes);
            }
        }
        if !bytes.is_empty() {
            self.terminal.write(&bytes);
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<TerminalView>) {
        self.focus(window, cx);
        if event.modifiers.secondary(cx) {
            self.open_link(event.position, cx);
            return;
        }
        if self.program_takes_mouse(event.modifiers) {
            self.send_mouse(mouse::Action::Press, Some(mouse::Button::Left), event.position, event.modifiers, true);
            return;
        }
        let (x, y) = self.cell_at(event.position);
        let grid = self.grid.get();
        let screen = self.terminal.screen();
        let Ok(cell) = screen.vt.grid_ref(GridPoint::Viewport(Coordinate { x, y })) else { return };
        let local = event.position - grid.origin;
        let selection = self
            .press
            .set_repeat_distance(f64::from(f32::from(grid.cell.width)))
            .and_then(|press| press.set_time(self.created.elapsed()))
            .and_then(|press| press.set_position(f64::from(f32::from(local.x)), f64::from(f32::from(local.y))))
            .and_then(|press| press.apply(&mut self.gesture, &screen.vt, cell));
        if let Ok(selection) = selection {
            let _ = screen.vt.set_selection(selection);
        }
        self.selecting = true;
        cx.notify();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<TerminalView>) {
        if self.selecting && event.pressed_button == Some(MouseButton::Left) {
            let (x, y) = self.cell_at(event.position);
            let grid = self.grid.get();
            let local = event.position - grid.origin;
            let geometry =
                Geometry { columns: grid.cols.into(), cell_width: f32::from(grid.cell.width) as u32, padding_left: 0, screen_height: (f32::from(grid.cell.height) * f32::from(grid.rows)) as u32 };
            let screen = self.terminal.screen();
            let Ok(cell) = screen.vt.grid_ref(GridPoint::Viewport(Coordinate { x, y })) else { return };
            let selection = self
                .drag
                .set_rectangle(event.modifiers.alt)
                .and_then(|drag| drag.set_position(f64::from(f32::from(local.x)), f64::from(f32::from(local.y))))
                .and_then(|drag| drag.apply(&mut self.gesture, &screen.vt, cell, geometry));
            if let Ok(selection) = selection {
                let _ = screen.vt.set_selection(selection);
            }
            cx.notify();
        } else if self.program_takes_mouse(event.modifiers) {
            let button = (event.pressed_button == Some(MouseButton::Left)).then_some(mouse::Button::Left);
            self.send_mouse(mouse::Action::Motion, button, event.position, event.modifiers, button.is_some());
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<TerminalView>) {
        if self.selecting {
            self.selecting = false;
            let (x, y) = self.cell_at(event.position);
            let screen = self.terminal.screen();
            let cell = screen.vt.grid_ref(GridPoint::Viewport(Coordinate { x, y })).ok();
            let _ = self.release.apply(&mut self.gesture, &screen.vt, cell);
            cx.notify();
        } else if self.program_takes_mouse(event.modifiers) {
            self.send_mouse(mouse::Action::Release, Some(mouse::Button::Left), event.position, event.modifiers, false);
        }
    }

    fn scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<TerminalView>) {
        let lines = match event.delta {
            ScrollDelta::Lines(lines) => lines.y,
            // One line stays in view, as with PageUp.
            ScrollDelta::Pages(pages) => pages.y * f32::from(self.grid.get().rows.saturating_sub(1)),
            ScrollDelta::Pixels(pixels) => f32::from(pixels.y) / f32::from(self.grid.get().cell.height.max(px(1.))),
        };
        if lines.abs() < 0.5 {
            return;
        }
        if self.program_takes_mouse(event.modifiers) {
            let button = if lines > 0. { mouse::Button::Four } else { mouse::Button::Five };
            self.send_mouse(mouse::Action::Press, Some(button), event.position, event.modifiers, false);
            self.send_mouse(mouse::Action::Release, Some(button), event.position, event.modifiers, false);
            return;
        }
        let _ = self.terminal.screen().vt.scroll_viewport(ScrollViewport::Delta(-(lines.round() as isize)));
        cx.notify();
    }

    fn scroll_to(&mut self, scroll: ScrollViewport, cx: &mut Context<TerminalView>) {
        let _ = self.terminal.screen().vt.scroll_viewport(scroll);
        cx.notify();
    }

    fn copy(&mut self, _: &CopySelection, _: &mut Window, cx: &mut Context<TerminalView>) {
        let screen = self.terminal.screen();
        let Ok(Some(selection)) = screen.vt.selection() else { return };
        let Ok(mut formatter) = Formatter::new(&screen.vt) else { return };
        let _ = formatter.set_format(Format::Plain).and_then(|formatter| formatter.set_unwrap(true)).and_then(|formatter| formatter.set_selection(Some(selection)));
        if let Ok(bytes) = formatter.format_alloc(None) {
            cx.write_to_clipboard(ClipboardItem::new_string(String::from_utf8_lossy(&bytes).into_owned()));
        }
    }

    fn paste(&mut self, _: &PasteClipboard, _: &mut Window, cx: &mut Context<TerminalView>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else { return };
        let bracketed = self.terminal.screen().vt.mode(libghostty_vt::mode::Mode::BRACKETED_PASTE).unwrap_or(false);
        let mut data = text.into_bytes();
        // Room for the bracketed paste markers.
        let mut encoded = vec![0; data.len() + 16];
        if let Ok(written) = libghostty_vt::paste::encode(&mut data, bracketed, &mut encoded) {
            self.terminal.write(&encoded[..written]);
        }
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<TerminalView>) {
        let screen = self.terminal.screen();
        if let Ok(selection) = screen.vt.select_all() {
            let _ = screen.vt.set_selection(selection);
        }
        cx.notify();
    }

    fn open_find(&mut self, _: &Find, window: &mut Window, cx: &mut Context<TerminalView>) {
        if let Some(find) = &self.find {
            find.input.update(cx, |input, cx| input.focus(window, cx));
            return;
        }
        let Ok(search) = Search::new(&self.terminal.screen().vt) else { return };
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Find"));
        input.update(cx, |input, cx| input.focus(window, cx));
        let subscription = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, _, cx| match event {
            InputEvent::Change => {
                let needle = input.read(cx).value().to_string();
                this.search(&needle);
                cx.notify();
            }
            InputEvent::PressEnter { shift, .. } => this.step(!shift, cx),
            _ => {}
        });
        self.find = Some(FindBar { input, search, status: String::new(), matches: Vec::new(), _subscription: subscription });
        cx.notify();
    }

    fn search(&mut self, needle: &str) {
        let Some(find) = &mut self.find else { return };
        let mut screen = self.terminal.screen();
        if find.search.set_needle(&mut screen.vt, needle.as_bytes()).is_ok() {
            let _ = find.search.run(&screen.vt);
        }
        find.status.clear();
    }

    /// Selects the next match toward older output, or the previous one, and scrolls to it.
    fn step(&mut self, older: bool, cx: &mut Context<TerminalView>) {
        let Some(find) = &mut self.find else { return };
        let screen = self.terminal.screen();
        let total = find.search.total_matches().unwrap_or(0);
        let found = if older { find.search.select_next(&screen.vt) } else { find.search.select_prev(&screen.vt) };
        find.status = match found {
            Ok(Some(found)) => {
                if let Ok(selection) = found.selection() {
                    let _ = screen.vt.set_selection(Some(selection));
                }
                format!("{} of {total}", found.index().unwrap_or(0) + 1)
            }
            _ => "No matches".into(),
        };
        cx.notify();
    }

    fn close_find(&mut self, _: &CloseFind, window: &mut Window, cx: &mut Context<TerminalView>) {
        self.find = None;
        self.focus(window, cx);
        cx.notify();
    }

    fn open_link(&mut self, position: Point<Pixels>, cx: &mut Context<TerminalView>) {
        let (x, y) = self.cell_at(position);
        let Some(row) = self.rows.get(y as usize) else { return };
        let line: String = row.text.iter().collect();
        let Some(link) = link_at(&line, usize::from(x)) else { return };
        if link.starts_with("http://") || link.starts_with("https://") {
            cx.open_url(&link);
            return;
        }
        let path = cwd_of(&self.terminal).join(&link);
        if path.exists() {
            cx.open_with_system(&path);
        }
    }

    fn paint_grid(&self, window: &mut Window, cx: &mut Context<TerminalView>) -> impl IntoElement {
        let rows = self.rows.clone();
        let cursor = self.cursor.filter(|_| self.terminal.exit_status().is_none());
        let focused = self.focus.is_focused(window);
        let colors = self.colors;
        let matches = self.find.as_ref().map(|find| find.matches.clone()).unwrap_or_default();
        let highlight = cx.theme().warning.opacity(0.35);
        let grid = self.grid.clone();
        let terminal = self.terminal.clone();
        let view = cx.entity_id();
        let font = self.font.clone();
        let font_size = self.font_size;
        let (synced, presented) = (self.synced, self.presented.clone());
        let (focus, entity, marked, marked_font) = (self.focus.clone(), cx.entity(), self.marked.clone(), self.font.clone());
        canvas(
            move |bounds, window, cx| {
                let text_system = window.text_system();
                let font_id = text_system.resolve_font(&font);
                let width = text_system.em_advance(font_id, font_size).unwrap_or(font_size * 0.6);
                let cell = size(width, (font_size * 1.3).round());
                let cols = (bounds.size.width / cell.width).floor().max(2.) as u16;
                let lines = (bounds.size.height / cell.height).floor().max(1.) as u16;
                let previous = grid.get();
                grid.set(Grid { origin: bounds.origin, cell, cols, rows: lines });
                if (previous.cols, previous.rows) != (cols, lines) {
                    terminal.resize(cols, lines, f32::from(cell.width) as u32, f32::from(cell.height) as u32);
                    cx.notify(view);
                }
                cell
            },
            move |bounds, cell, window, cx| {
                // Deferred effects run after `window.present()` in the frame that paints this (gpui-fast window.rs).
                cx.defer(move |_| {
                    if presented.get().0 != synced {
                        presented.set((synced, Instant::now()));
                    }
                });
                window.paint_quad(fill(bounds, hsla_of(colors.background)));
                for (y, row) in rows.iter().enumerate() {
                    let top = bounds.origin.y + cell.height * y as f32;
                    for (start, end, color) in &row.backgrounds {
                        let origin = point(bounds.origin.x + cell.width * f32::from(*start), top);
                        window.paint_quad(fill(Bounds::new(origin, size(cell.width * f32::from(end - start), cell.height)), *color));
                    }
                    for (row_y, start, end) in &matches {
                        if usize::from(*row_y) == y {
                            let origin = point(bounds.origin.x + cell.width * f32::from(*start), top);
                            window.paint_quad(fill(Bounds::new(origin, size(cell.width * f32::from(end - start + 1), cell.height)), highlight));
                        }
                    }
                    for (start, text, runs) in &row.segments {
                        let line = window.text_system().shape_line(text.clone(), font_size, runs, Some(cell.width));
                        let _ = line.paint(point(bounds.origin.x + cell.width * f32::from(*start), top), cell.height, TextAlign::Left, None, window, cx);
                    }
                }
                if let Some((x, y)) = cursor {
                    let origin = point(bounds.origin.x + cell.width * f32::from(x), bounds.origin.y + cell.height * f32::from(y));
                    let block = Bounds::new(origin, cell);
                    let color = hsla_of(colors.cursor);
                    if focused {
                        window.paint_quad(fill(block, color.opacity(0.7)))
                    } else {
                        window.paint_quad(outline(block, color, BorderStyle::Solid))
                    }
                    if let Some(marked) = marked {
                        let underline = UnderlineStyle { thickness: px(1.), color: Some(hsla_of(colors.foreground)), wavy: false };
                        let run = TextRun {
                            len: marked.len(),
                            font: marked_font,
                            color: hsla_of(colors.foreground),
                            background_color: Some(hsla_of(colors.background)),
                            underline: Some(underline),
                            strikethrough: None,
                        };
                        let line = window.text_system().shape_line(marked.into(), font_size, &[run], Some(cell.width));
                        let _ = line.paint(origin, cell.height, TextAlign::Left, None, window, cx);
                    }
                }
                window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
            },
        )
        .size_full()
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<TerminalView>) -> impl IntoElement {
        let generation = self.terminal.show();
        if generation != self.generation {
            // A new terminal state: the search and the gesture point into the old one, and its colors are unset.
            self.generation = generation;
            self.find = None;
            self.gesture = Gesture::new().expect("a selection gesture");
            self.selecting = false;
            self.render_state = RenderState::new().expect("a render state");
            self.themed = None;
        }
        self.apply_theme(cx);
        self.sync();
        let theme = cx.theme();
        let exited = self.terminal.exit_status().map(|status| match status.signal() {
            Some(signal) => format!("Ended by {signal}."),
            None => format!("Exited with code {}.", status.exit_code()),
        });
        let find = self.find.as_ref().map(|find| {
            h_flex()
                .key_context("TerminalFind")
                .gap_2()
                .p_1()
                .border_b_1()
                .border_color(theme.border)
                .child(ui::input(&find.input).w(px(240.)))
                .child(div().text_xs().text_color(theme.muted_foreground).child(find.status.clone()))
                .child(ui::icon_button("find-close", Variant::Ghost, IconName::Close, "Close find").on_click(cx.listener(|this, _, window, cx| this.close_find(&CloseFind, window, cx))))
        });
        let subtitle = self.terminals.upgrade().map(|terminals| {
            let terminals = terminals.read(cx);
            dock::subtitle(&self.terminal.id, &terminals.cwd, terminals.branch.as_deref(), cx)
        });
        v_flex()
            .id(SharedString::from(format!("terminal-{}", self.terminal.id)))
            .test_support()
            .size_full()
            .px_2()
            .pb_2()
            .children(subtitle)
            .on_action(cx.listener(Self::close_find))
            .on_action(cx.listener(|this, _: &FindPrevious, _, cx| this.step(false, cx)))
            .children(find)
            .children(exited.map(|text| div().px_2().py_1().text_xs().text_color(theme.muted_foreground).bg(theme.muted).child(text)))
            .child(
                div()
                    .id("grid")
                    .flex_1()
                    .min_h_0()
                    .track_focus(&self.focus)
                    .key_context("Terminal")
                    .cursor(CursorStyle::IBeam)
                    .on_key_down(cx.listener(Self::write_key))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                    .on_mouse_move(cx.listener(Self::mouse_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
                    .on_scroll(cx.listener(Self::scroll))
                    .on_action(cx.listener(Self::copy))
                    .on_action(cx.listener(Self::paste))
                    .on_action(cx.listener(Self::select_all))
                    .on_action(cx.listener(Self::open_find))
                    .on_action(cx.listener(|this, _: &PageUp, _, cx| this.scroll_to(ScrollViewport::Delta(1 - this.grid.get().rows as isize), cx)))
                    .on_action(cx.listener(|this, _: &PageDown, _, cx| this.scroll_to(ScrollViewport::Delta(this.grid.get().rows as isize - 1), cx)))
                    .on_action(cx.listener(|this, _: &ScrollTop, _, cx| this.scroll_to(ScrollViewport::Top, cx)))
                    .on_action(cx.listener(|this, _: &ScrollBottom, _, cx| this.scroll_to(ScrollViewport::Bottom, cx)))
                    .on_action(cx.listener(|this, _: &SendTab, _, _| this.terminal.write(b"\t")))
                    .on_action(cx.listener(|this, _: &SendBackTab, _, _| this.terminal.write(b"\x1b[Z")))
                    .context_menu(|menu, _, _| {
                        menu.menu_with_icon("Copy", IconName::Copy, Box::new(CopySelection))
                            .menu_with_icon("Paste", AppIcon::ClipboardPaste, Box::new(PasteClipboard))
                            .separator()
                            .menu_with_icon("Select All", AppIcon::Scan, Box::new(SelectAll))
                            .menu_with_icon("Find", IconName::Search, Box::new(Find))
                    })
                    .child(self.paint_grid(window, cx)),
            )
    }
}

/// Text typed through the platform's input path: what an input method commits goes to the program as UTF-8, what it
/// is still composing is the only text there is to read, select or mark.
impl EntityInputHandler for TerminalView {
    fn text_for_range(&mut self, range: Range<usize>, adjusted: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<TerminalView>) -> Option<String> {
        let marked: Vec<u16> = self.marked.as_deref()?.encode_utf16().collect();
        let range = range.start.min(marked.len())..range.end.min(marked.len());
        *adjusted = Some(range.clone());
        Some(String::from_utf16_lossy(&marked[range]))
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<TerminalView>) -> Option<UTF16Selection> {
        let end = self.marked.as_deref().map_or(0, |marked| marked.encode_utf16().count());
        Some(UTF16Selection { range: end..end, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<TerminalView>) -> Option<Range<usize>> {
        self.marked.as_deref().map(|marked| 0..marked.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<TerminalView>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<TerminalView>) {
        self.marked = None;
        if text.is_empty() {
            cx.notify();
        } else {
            self.send(text.as_bytes(), cx);
        }
    }

    fn replace_and_mark_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: Option<Range<usize>>, _: &mut Window, cx: &mut Context<TerminalView>) {
        self.marked = (!text.is_empty()).then(|| text.to_string());
        cx.notify();
    }

    /// The cursor's cell, where the input method places its candidate window.
    fn bounds_for_range(&mut self, _: Range<usize>, _: Bounds<Pixels>, _: &mut Window, _: &mut Context<TerminalView>) -> Option<Bounds<Pixels>> {
        let grid = self.grid.get();
        let (x, y) = self.cursor.unwrap_or_default();
        Some(Bounds::new(point(grid.origin.x + grid.cell.width * f32::from(x), grid.origin.y + grid.cell.height * f32::from(y)), grid.cell))
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<TerminalView>) -> Option<usize> {
        None
    }
}

/// A terminal is a tab of the window's dock.
impl BasePanel for TerminalView {
    fn panel_name(&self) -> &'static str {
        dock::TERMINAL
    }

    /// The tab's own close button asks first while the process runs; the dock's would close at once.
    fn closable(&self, _: &App) -> bool {
        false
    }

    fn on_added_to(&mut self, group: WeakEntity<TabGroup>, _: &mut Window, _: &mut Context<TerminalView>) {
        self.group = group;
    }

    fn set_active(&mut self, active: bool, _: &mut Window, _: &mut Context<TerminalView>) {
        self.displayed = active;
    }

    fn dump(&self, _: &App) -> PanelState {
        PanelState { info: PanelInfo::panel(serde_json::json!({ "terminal": self.terminal.id })), ..PanelState::new(self.panel_name()) }
    }
}

impl Panel for TerminalView {
    fn title(&mut self, _: &mut Window, cx: &mut Context<TerminalView>) -> impl IntoElement {
        let theme = cx.theme();
        let dot = match self.terminal.activity() {
            Activity::Working => Some(theme.primary),
            Activity::Done => Some(theme.success),
            Activity::Idle => None,
        };
        let id = &self.terminal.id;
        let (closing, hovered) = (self.terminal.clone(), self.terminal.clone());
        let floating = self.terminals.upgrade().is_none_or(|terminals| dock::placement_of(terminals.read(cx).dock.read(cx), PanelId::from(cx.entity_id())).is_none());
        let area = self.terminals.upgrade().map(|terminals| terminals.read(cx).dock.downgrade()).unwrap_or_else(WeakEntity::new_invalid);
        let (panel, menu_id) = (PanelId::from(cx.entity_id()), id.clone());
        let title = h_flex()
            .id(SharedString::from(format!("tab-{id}")))
            .test_support()
            .gap_1()
            // A lone tab draws as the dock's title bar, which sets no size: without this it reads larger than the tabs beside it.
            .text_size(ui::TEXT)
            .child(Icon::new(IconName::SquareTerminal).size_4())
            .child(div().max_w(px(160.)).truncate().child(self.title.clone()))
            .children(dot.map(|color| div().size(px(6.)).rounded_full().bg(color)))
            .child(ui::icon_button(SharedString::from(format!("close-{id}")), Variant::Ghost, IconName::Close, "Close terminal").on_click(move |_, window, cx| {
                cx.stop_propagation();
                close(vec![closing.clone()], floating, window, cx);
            }))
            .context_menu(move |menu, _, cx| dock::tab_menu(menu, &area, panel, &menu_id, cx));
        // TopLeft: a lone tab's title fills its row, so a centered card would float off the tab.
        HoverCard::new(SharedString::from(format!("tab-card-{id}")))
            .anchor(Anchor::TopLeft)
            .trigger(title)
            .content(move |_, _, _| div().id(SharedString::from(format!("tab-card-body-{}", hovered.id))).test_support().max_w(px(360.)).text_sm().child(cwd_of(&hovered).display().to_string()))
    }

    fn title_suffix(&mut self, _: &mut Window, _: &mut Context<TerminalView>) -> Option<impl IntoElement> {
        Some(dock::new_tab_button(&self.terminal.id, self.terminals.clone(), &self.focus))
    }
}

impl EventEmitter<PanelEvent> for TerminalView {}

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The terminals of the session's worktree, each a tab of the window's dock; a new one opens in the bottom dock.
pub struct Terminals {
    pub cwd: String,
    /// The branch checked out in `cwd`, as the window last read it.
    pub branch: Option<String>,
    dock: Entity<DockArea>,
    active: Option<String>,
    views: HashMap<String, Entity<TerminalView>>,
    /// The project's quick commands, read off the UI thread; the error when its `agent.json` or `t3.json` is broken.
    pub commands: Result<Vec<QuickCommand>, String>,
    /// The local servers processes working in `cwd` listen on, as the last scan found them.
    pub servers: Vec<crate::ports::Server>,
    /// When the last round of port scans started.
    scanned: Option<Instant>,
    _scans: Option<Task<()>>,
    _watch: Task<()>,
    _drop_hidden: Task<()>,
}

impl Terminals {
    /// The terminals of `cwd`, put in `dock`; `root` holds the script approvals, `layers` the settings over its project.
    pub fn new(cwd: String, root: &Path, layers: Layers, dock: Entity<DockArea>, window: &mut Window, cx: &mut Context<Terminals>) -> Terminals {
        let started = terminal::watch(&cwd);
        let watch = cx.spawn_in(window, async move |this, cx| {
            while started.recv().await.is_ok() {
                if this.update_in(cx, |terminals, window, cx| terminals.sync(window, cx)).is_err() {
                    break;
                }
            }
        });
        let drop_hidden = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(60)).await;
                if this.update(cx, |terminals, cx| terminals.drop_hidden(terminal::HIDDEN_LIMIT, cx)).is_err() {
                    break;
                }
            }
        });
        let stored = terminal::stored_shells(&cwd);
        let first = terminal::in_dir(&cwd).is_empty() && stored.is_empty();
        let read = cx.background_spawn({
            let cwd = PathBuf::from(&cwd);
            async move { ProjectFile::read(&cwd, &layers) }
        });
        let root = root.to_path_buf();
        cx.spawn_in(window, async move |this, cx| {
            let project = read.await;
            let _ = this.update_in(cx, |terminals, window, cx| {
                if first && let Ok(project) = &project {
                    terminals.open_default_tabs(&project.tabs, &root, window, cx);
                }
                terminals.commands = project.map(|project| project.commands);
                cx.notify();
            });
        })
        .detach();
        let mut terminals = Terminals {
            commands: Ok(Vec::new()),
            cwd,
            branch: None,
            dock,
            active: None,
            views: HashMap::new(),
            servers: Vec::new(),
            scanned: None,
            _scans: None,
            _watch: watch,
            _drop_hidden: drop_hidden,
        };
        // After a restart, the worktree's shells come back with the scrollback they kept.
        if !terminal::in_dir(&terminals.cwd).iter().any(|terminal| terminal.name.starts_with("shell-")) {
            for name in stored {
                if let Err(error) = terminal::spawn(&terminals.cwd, &name, None, &[], true) {
                    report(error, window, cx);
                }
            }
        }
        terminals.sync(window, cx);
        terminals
    }

    /// Looks for the worktree's local servers now and twice more over the next seconds, unless a round started less than
    /// `PORT_GAP` ago. Runs on events (a window activated, a turn ended, terminal output), never on a timer of its own.
    pub fn scan_ports(&mut self, cx: &mut Context<Terminals>) {
        if self.scanned.is_some_and(|at| at.elapsed() < PORT_GAP) {
            return;
        }
        self.scanned = Some(Instant::now());
        let dir = PathBuf::from(&self.cwd);
        self._scans = Some(cx.spawn(async move |this, cx| {
            for wait in PORT_SCANS {
                cx.background_executor().timer(wait).await;
                let dir = dir.clone();
                let found = cx.background_spawn(async move { crate::ports::listening(&dir) }).await;
                let changed = this.update(cx, |terminals, cx| {
                    if terminals.servers != found {
                        terminals.servers = found;
                        cx.notify();
                    }
                });
                if changed.is_err() {
                    return;
                }
            }
        }));
    }

    /// Counts the terminals on screen as shown, then drops the scrollback of every terminal not shown for `limit`.
    pub fn drop_hidden(&self, limit: Duration, cx: &App) {
        for view in self.views.values().map(|view| view.read(cx)).filter(|view| view.displayed) {
            view.terminal.show();
        }
        terminal::drop_hidden(limit);
    }

    /// A folder's first terminals are the default tabs of agent.json. A cloned repo writes that file, so each command
    /// runs only once the user approved its text for the repo, as a setup script does.
    fn open_default_tabs(&mut self, tabs: &[QuickCommand], root: &Path, window: &mut Window, cx: &mut Context<Terminals>) {
        let repo = workspace::repo_of(Path::new(&self.cwd)).unwrap_or_else(|_| PathBuf::from(&self.cwd));
        for script in tabs.iter().cloned() {
            if workspace::approved(root, &repo, &script.command).unwrap_or(false) {
                if let Err(error) = terminal::spawn(&self.cwd, &format!("script-{}", script.name), Some(&script_command(&script)), &[], false) {
                    report(error, window, cx);
                }
                continue;
            }
            let (terminals, root, repo) = (cx.weak_entity(), root.to_path_buf(), repo.clone());
            let ask = Ask { script: script.command.clone(), file: "agent.json" };
            // Deferred: the terminals are made before the window's root, which a dialog needs.
            window.defer(cx, move |window, cx| {
                ask_to_run(ask, "in a default tab", true, window, cx, move |consent, window, cx| {
                    let Some(command) = consent else { return };
                    let _ = terminals.update(cx, |terminals, cx| match workspace::approve(&root, &repo, &command) {
                        Ok(()) => terminals.run_script(&QuickCommand { command, ..script }, window, cx),
                        Err(error) => report(error, window, cx),
                    });
                });
            });
        }
    }

    /// Moves the shown terminal to a window of its own, opening a shell first when the worktree has none.
    pub fn float(&mut self, window: &mut Window, cx: &mut Context<Terminals>) {
        if self.views.is_empty() {
            self.new_shell(window, cx);
        }
        if let Some(view) = self.active_view().cloned() {
            pop_out(&self.dock, view, window, cx);
        }
    }

    fn active_view(&self) -> Option<&Entity<TerminalView>> {
        self.views.get(self.active.as_ref()?)
    }

    /// Shows or hides the bottom dock; with no terminal yet, opens a shell.
    pub fn toggle(&mut self, window: &mut Window, cx: &mut Context<Terminals>) {
        if self.views.is_empty() {
            return self.new_shell(window, cx);
        }
        let open = self.dock.update(cx, |dock, cx| {
            dock.toggle_dock(DockPlacement::Bottom, window, cx);
            dock.is_dock_open(DockPlacement::Bottom)
        });
        if open {
            self.focus_active(window, cx);
        }
    }

    /// A tab for every terminal of the worktree, none for those that are gone.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Terminals>) {
        let terminals = terminal::in_dir(&self.cwd);
        // A start under an exited terminal's id replaces it, so the view must hold the registered terminal itself.
        let gone: Vec<String> = self.views.iter().filter(|(_, view)| !terminals.iter().any(|terminal| Arc::ptr_eq(terminal, &view.read(cx).terminal))).map(|(id, _)| id.clone()).collect();
        for id in gone {
            let view = self.views.remove(&id).expect("a listed view");
            self.dock.update(cx, |dock, cx| dock.remove_panel(view, window, cx));
        }
        for terminal in terminals {
            if !self.views.contains_key(&terminal.id) {
                let (id, owner) = (terminal.id.clone(), cx.weak_entity());
                let view = cx.new(|cx| TerminalView { terminals: owner, ..TerminalView::new(terminal, window, cx) });
                self.dock.update(cx, |dock, cx| dock.add_panel_view(panel_handle(view.clone()), DockPlacement::Bottom, Some(DRAWER_HEIGHT), window, cx));
                self.views.insert(id.clone(), view);
                self.active = Some(id);
            }
        }
        if self.active.as_ref().is_none_or(|id| !self.views.contains_key(id)) {
            self.active = self.ordered().last().map(|view| view.read(cx).terminal.id.clone());
        }
        cx.notify();
    }

    /// Puts the saved layout into the dock with this worktree's terminals; one the layout has no tab for opens below.
    pub fn restore(&self, state: DockAreaState, tabs: [&Entity<dock::Tab>; 4], lanes: &[Entity<crate::ui::lane::Lane>], window: &mut Window, cx: &mut Context<Terminals>) {
        for view in dock::restore(&self.dock, state, tabs, &self.ordered(), lanes, window, cx) {
            self.dock.update(cx, |dock, cx| dock.add_panel_view(panel_handle(view), DockPlacement::Bottom, Some(DRAWER_HEIGHT), window, cx));
        }
    }

    /// Takes this worktree's tabs out of the dock, its terminals left running: the window shows another worktree.
    pub fn remove_tabs(&mut self, window: &mut Window, cx: &mut Context<Terminals>) {
        for (_, view) in self.views.drain() {
            self.dock.update(cx, |dock, cx| dock.remove_panel(view, window, cx));
        }
    }

    fn ordered(&self) -> Vec<Entity<TerminalView>> {
        terminal::in_dir(&self.cwd).iter().filter_map(|terminal| self.views.get(&terminal.id).cloned()).collect()
    }

    pub fn set_branch(&mut self, branch: Option<String>, cx: &mut Context<Terminals>) {
        if self.branch != branch {
            self.branch = branch;
            cx.notify();
        }
    }

    pub fn new_shell(&mut self, window: &mut Window, cx: &mut Context<Terminals>) {
        let taken: Vec<String> = terminal::in_dir(&self.cwd).iter().map(|terminal| terminal.name.clone()).chain(terminal::stored_shells(&self.cwd)).collect();
        let name = (1..).map(|number| format!("shell-{number}")).find(|name| !taken.contains(name)).expect("a free shell number");
        self.start(&name, None, window, cx);
    }

    /// Runs `command` with `env` in a terminal of its own named `name`; while one of that name runs, shows it instead.
    pub fn run(&mut self, name: &str, command: Vec<String>, env: &[(String, String)], window: &mut Window, cx: &mut Context<Terminals>) {
        if let Some(running) = terminal::in_dir(&self.cwd).into_iter().find(|terminal| terminal.name == name) {
            if running.exit_status().is_none() {
                return self.activate(running.id.clone(), window, cx);
            }
            running.remove(true);
        }
        self.start_with(name, Some(command), env, window, cx);
    }

    /// Runs the project script `name` as the folder's config names it now.
    pub fn run_script_named(&mut self, name: &str, window: &mut Window, cx: &mut Context<Terminals>) {
        let script = self.commands.as_ref().ok().and_then(|commands| commands.iter().find(|script| script.name == name)).cloned();
        if let Some(script) = script {
            self.run_script(&script, window, cx);
        }
    }

    /// Runs a project script in its own terminal; a click while it still runs shows that terminal.
    fn run_script(&mut self, script: &QuickCommand, window: &mut Window, cx: &mut Context<Terminals>) {
        self.run(&format!("script-{}", script.name), script_command(script), &[], window, cx);
    }

    fn start(&mut self, name: &str, command: Option<Vec<String>>, window: &mut Window, cx: &mut Context<Terminals>) {
        self.start_with(name, command, &[], window, cx);
    }

    fn start_with(&mut self, name: &str, command: Option<Vec<String>>, env: &[(String, String)], window: &mut Window, cx: &mut Context<Terminals>) {
        match terminal::spawn(&self.cwd, name, command.as_deref(), env, command.is_none()) {
            Ok(terminal) => {
                self.sync(window, cx);
                self.activate(terminal.id.clone(), window, cx);
            }
            Err(error) => report(error, window, cx),
        }
    }

    fn activate(&mut self, id: String, window: &mut Window, cx: &mut Context<Terminals>) {
        let Some(view) = self.views.get(&id) else { return };
        dock::reveal(&self.dock, PanelId::from(view.entity_id()), window, cx);
        self.active = Some(id);
        self.focus_active(window, cx);
    }

    fn focus_active(&self, window: &mut Window, cx: &mut Context<Terminals>) {
        if let Some(view) = self.active_view().cloned() {
            view.update(cx, |view, cx| view.focus(window, cx));
        }
    }
}

/// Closes terminals, asking first while a process among them still runs. A floating terminal's window closes with it.
pub fn close(terminals: Vec<Arc<Terminal>>, floating: bool, window: &mut Window, cx: &mut App) {
    let remove = move |terminals: &[Arc<Terminal>], window: &mut Window| {
        for terminal in terminals {
            terminal.remove(true);
        }
        if floating {
            window.remove_window();
        }
    };
    let running = terminals.iter().filter(|terminal| terminal.exit_status().is_none()).count();
    if running == 0 {
        remove(&terminals, window);
        return;
    }
    let (title, description) = match terminals.as_slice() {
        [one] => (format!("Close \"{}\"?", tab_title(one)), "The process in this terminal stops and its scrollback is deleted.".to_string()),
        many => (format!("Close {} terminals?", many.len()), format!("The processes in {running} of them stop and their scrollback is deleted.")),
    };
    window.open_alert_dialog(cx, move |alert, _, _| {
        let terminals = terminals.clone();
        alert.title(title.clone()).description(description.clone()).ok_text("Close").show_cancel(true).on_ok(move |_, window, _| {
            remove(&terminals, window);
            true
        })
    });
}

/// Moves the terminal of `view` out of `main` into a window of its own.
pub fn pop_out(main: &Entity<DockArea>, view: Entity<TerminalView>, window: &mut Window, cx: &mut App) {
    let title = view.read(cx).title.clone().into();
    dock::pop_out(main, view, title, window, cx);
}

/// Deferred: the terminals are made before the window's root, which shows notifications.
fn report(error: String, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |window, cx| window.push_notification(Notification::error(error), cx));
}

/// `ade --bench-terminal`: 10 MB/s of colored compiler output into a visible terminal, 500 frames at 120 Hz; prints
/// the frame times while it streams.
pub fn bench_output(panel: &Entity<Terminals>, window: &mut Window, cx: &mut App) {
    const FRAMES: u32 = 500;
    const FRAME: Duration = Duration::from_micros(8_333);
    let Some(terminal) = bench_terminal(panel, window, cx) else { return };
    let mut chunk = Vec::new();
    for i in 0..120u32 {
        chunk.extend_from_slice(format!("\x1b[38;5;{}m{i:>6} \x1b[1mwarning\x1b[0m: unused variable `x{i}` in src/main.rs:{i}:{}\r\n", i % 256, i % 80).as_bytes());
    }
    let feeding = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let feeder = {
        let (terminal, feeding) = (terminal.clone(), feeding.clone());
        std::thread::spawn(move || {
            let started = Instant::now();
            let mut sent = 0u64;
            while feeding.load(std::sync::atomic::Ordering::Relaxed) {
                // 10 MB/s: send what is due, then sleep a millisecond.
                while sent < (started.elapsed().as_secs_f64() * 10_000_000.) as u64 {
                    terminal.ingest(&chunk);
                    sent += chunk.len() as u64;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            sent as f64 / started.elapsed().as_secs_f64() / 1_000_000.
        })
    };
    let started = Instant::now();
    let mut frames = Vec::new();
    for frame in 0..FRAMES {
        if let Some(wait) = (FRAME * frame).checked_sub(started.elapsed()) {
            std::thread::sleep(wait);
        }
        window.refresh();
        let drawing = Instant::now();
        window.draw(cx).clear(cx);
        frames.push(drawing.elapsed());
    }
    feeding.store(false, std::sync::atomic::Ordering::Relaxed);
    let rate = feeder.join().unwrap_or(0.);
    frames.sort();
    let ms = |p: usize| frames[(frames.len() - 1) * p / 100].as_secs_f64() * 1000.0;
    println!("p50 {:.3} ms, p95 {:.3} ms, p99 {:.3} ms, max {:.3} ms at {rate:.1} MB/s", ms(50), ms(95), ms(99), ms(100));
}

/// `ade --bench-echo`: types 1,000 keys into an idle `cat` through `dispatch_keystroke` and 1,000 as native key events,
/// printing the time from each key to the end of `present()` for the frame that shows its echo; then 200 keys each into a
/// program that does not echo and into one that has exited, printing the time each spends in the key handler.
pub fn bench_echo(panel: Entity<Terminals>, window: &mut Window, cx: &mut App) {
    let Some(terminal) = bench_terminal(&panel, window, cx) else { return };
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let dispatched = echo_times(&panel, &terminal, handle, false, cx).await;
        print_times("dispatch_keystroke, key to echo presented", dispatched);
        let native = echo_times(&panel, &terminal, handle, true, cx).await;
        print_times("native key, key to echo presented", native);
        let quiet = handler_times(&panel, handle, "no-echo", "stty -echo; exec cat > /dev/null", cx).await;
        print_times("no echo, time in the key handler", quiet);
        let exited = handler_times(&panel, handle, "exited", "exit 0", cx).await;
        print_times("program exited, so no wait, time in the key handler", exited);
        cx.update(|cx| cx.quit());
    })
    .detach();
}

async fn echo_times(panel: &Entity<Terminals>, terminal: &Terminal, handle: AnyWindowHandle, native: bool, cx: &mut AsyncApp) -> Vec<Duration> {
    let mut echoes = Vec::new();
    for i in 0..1000u64 {
        // 50 ms is three 60 Hz frames: a varying wait keeps the keys from landing at one phase of the display.
        cx.background_executor().timer(Duration::from_millis(50 + i * 7 % 17)).await;
        let before = terminal.ingested();
        let typed = Instant::now();
        if native {
            send_native_key();
        } else {
            let _ = cx.update_window(handle, |_, window, cx| window.dispatch_keystroke(Keystroke::parse("x").expect("a keystroke"), cx));
        }
        loop {
            let (frame, next_frame) = async_channel::bounded(1);
            let _ = cx.update_window(handle, |_, window, _| {
                window.on_next_frame(move |_, _| {
                    let _ = frame.try_send(());
                })
            });
            let _ = next_frame.recv().await;
            // Frame callbacks run before the frame draws, so `at` is from an earlier frame's present.
            let (shown, at) = cx.update(|cx| panel.read(cx).active_view().map(|view| view.read(cx).presented.get())).unwrap_or((0, typed));
            if shown > before {
                echoes.push(at - typed);
                break;
            }
        }
    }
    echoes
}

/// Starts `script` in a new terminal `name` and times 200 keys through the key handler.
async fn handler_times(panel: &Entity<Terminals>, handle: AnyWindowHandle, name: &str, script: &str, cx: &mut AsyncApp) -> Vec<Duration> {
    let _ = cx.update_window(handle, |_, window, cx| {
        let command = vec!["sh".into(), "-c".into(), script.into()];
        panel.update(cx, |panel, cx| panel.start(name, Some(command), window, cx));
    });
    cx.background_executor().timer(Duration::from_millis(500)).await;
    let mut handled = Vec::new();
    for _ in 0..200 {
        cx.background_executor().timer(Duration::from_millis(10)).await;
        let typed = Instant::now();
        let _ = cx.update_window(handle, |_, window, cx| window.dispatch_keystroke(Keystroke::parse("x").expect("a keystroke"), cx));
        handled.push(typed.elapsed());
    }
    handled
}

fn print_times(label: &str, mut times: Vec<Duration>) {
    times.sort();
    let ms = |p: usize| times[(times.len() - 1) * p / 100].as_secs_f64() * 1000.0;
    println!("{label}: p50 {:.3} ms, p95 {:.3} ms, p99 {:.3} ms, max {:.3} ms", ms(50), ms(95), ms(99), ms(100));
}

/// Sends an `x` key down and up through `NSApplication::sendEvent`, the path a real key press takes once AppKit dequeues it.
/// Posted with `postEvent`, it sat in the queue until the next display tick (3 to 17 ms in M4), timing AppKit's queue.
#[cfg(target_os = "macos")]
fn send_native_key() {
    use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};
    use objc2_foundation::{MainThreadMarker, NSPoint, NSString};
    const KEY_X: u16 = 7;
    let app = NSApplication::sharedApplication(MainThreadMarker::new().expect("the bench runs on the main thread"));
    let window = app.keyWindow().map_or(0, |window| window.windowNumber());
    let text = NSString::from_str("x");
    for kind in [NSEventType::KeyDown, NSEventType::KeyUp] {
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            kind,
            NSPoint::ZERO,
            NSEventModifierFlags::empty(),
            0.,
            window,
            None,
            &text,
            &text,
            false,
            KEY_X,
        )
        .expect("a key event");
        app.sendEvent(&event);
    }
}

#[cfg(not(target_os = "macos"))]
fn send_native_key() {
    unimplemented!("the native key bench posts AppKit events, macOS only")
}

/// `ade --bench-rss`: two terminals in the panel's worktree, each shown and then given 6,000 lines of colored compiler
/// output, more than its scrollback keeps.
pub fn bench_fill(panel: &Entity<Terminals>, window: &mut Window, cx: &mut App) {
    let mut output = Vec::new();
    for i in 0..6_000u32 {
        output.extend_from_slice(format!("\x1b[38;5;{}m{i:>6} \x1b[1mwarning\x1b[0m: unused variable `x{i}` in src/main.rs:{i}:{}\r\n", i % 256, i % 80).as_bytes());
    }
    for name in ["bench-1", "bench-2"] {
        // Kept on disk like a shell's, so it can drop its scrollback.
        let terminal = terminal::spawn(&panel.read(cx).cwd, name, Some(&["cat".to_string()][..]), &[], true).expect("a bench terminal");
        panel.update(cx, |panel, cx| {
            panel.sync(window, cx);
            panel.activate(terminal.id.clone(), window, cx);
        });
        // The first draw sizes the terminal to its tab, so the output wraps at the width a user sees.
        window.refresh();
        window.draw(cx).clear(cx);
        terminal.ingest(&output);
        window.refresh();
        window.draw(cx).clear(cx);
    }
}

fn bench_terminal(panel: &Entity<Terminals>, window: &mut Window, cx: &mut App) -> Option<Arc<Terminal>> {
    // Launched from a shell, the window starts behind it, and gpui-fast draws inactive windows at 30 Hz.
    cx.activate(true);
    window.activate_window();
    panel.update(cx, |panel, cx| panel.start("bench", Some(vec!["cat".into()]), window, cx));
    let terminal = panel.read(cx).active_view()?.read(cx).terminal.clone();
    window.refresh();
    Some(terminal)
}

fn tab_title(terminal: &Terminal) -> String {
    let title = terminal.title();
    if title.trim().is_empty() { terminal.name.clone() } else { title }
}

fn script_command(script: &QuickCommand) -> Vec<String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    vec![shell, "-lc".into(), script.command.clone()]
}

/// The shell's working directory as it last reported it (OSC 7), else the one it started in.
fn cwd_of(terminal: &Terminal) -> PathBuf {
    let pwd = String::from_utf8_lossy(terminal.screen().vt.pwd().unwrap_or_default()).into_owned();
    let pwd = pwd.strip_prefix("file://").map(|uri| uri.find('/').map_or(uri, |slash| &uri[slash..])).unwrap_or(&pwd).to_string();
    if pwd.is_empty() { PathBuf::from(&terminal.cwd) } else { PathBuf::from(pwd) }
}

/// The URL or path under column `col` of `line`, with a trailing `:line:col` and punctuation dropped.
pub fn link_at(line: &str, col: usize) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    let bounded = |c: char| c.is_whitespace() || "\"'`<>()[]{}|".contains(c);
    if chars.get(col).is_none_or(|c| bounded(*c)) {
        return None;
    }
    let start = chars[..col].iter().rposition(|c| bounded(*c)).map_or(0, |at| at + 1);
    let end = chars[col..].iter().position(|c| bounded(*c)).map_or(chars.len(), |at| col + at);
    let token: String = chars[start..end].iter().collect();
    let token = token.trim_end_matches(['.', ',', ';', ':', '!', '?']);
    if token.starts_with("http://") || token.starts_with("https://") {
        return Some(token.to_string());
    }
    let path = token.split(':').next().unwrap_or(token);
    (path.contains('/') || path.contains('.')).then(|| path.to_string())
}

/// `lines` of a program run without a terminal (the setup script), drawn as a terminal `cols` wide and `rows` high
/// would show them, colors and `\r` overwrites included: per row its text and runs, the blank rows at the end dropped.
pub fn draw_lines(lines: &[String], cols: u16, rows: u16, family: &Font, foreground: Hsla) -> Vec<(SharedString, Vec<TextRun>)> {
    let mut vt = Vt::new(cols, rows).expect("a terminal state");
    vt.vt_write(lines.join("\r\n").as_bytes());
    let mut render_state = RenderState::new().expect("a render state");
    let mut row_iterator = RowIterator::new().expect("a row iterator");
    let mut cell_iterator = CellIterator::new().expect("a cell iterator");
    let mut drawn = Vec::new();
    let Ok(snapshot) = render_state.update(&vt) else { return drawn };
    let Ok(mut row_iteration) = row_iterator.update(&snapshot) else { return drawn };
    while let Some(row) = row_iteration.next() {
        let Ok(mut cells) = cell_iterator.update(row) else { continue };
        let (mut text, mut runs, mut grapheme) = (String::new(), Vec::<TextRun>::new(), String::new());
        while let Some(cell) = cells.next() {
            if cell.raw_cell().and_then(|raw| raw.wide()).is_ok_and(|wide| matches!(wide, CellWide::SpacerTail | CellWide::SpacerHead)) {
                continue;
            }
            grapheme.clear();
            if cell.graphemes_len().unwrap_or(0) == 0 || cell.graphemes_utf8(&mut grapheme).is_err() {
                grapheme.push(' ');
            }
            let style = cell.style().ok();
            let bold = style.is_some_and(|style| style.bold);
            let font = Font { weight: if bold { FontWeight::BOLD } else { FontWeight::NORMAL }, ..family.clone() };
            let color = cell.fg_color().ok().flatten().map_or(foreground, hsla_of);
            let run = TextRun { len: grapheme.len(), font, color, background_color: cell.bg_color().ok().flatten().map(hsla_of), underline: None, strikethrough: None };
            match runs.last_mut() {
                Some(last) if TextRun { len: last.len, ..run.clone() } == *last => last.len += run.len,
                _ => runs.push(run),
            }
            text.push_str(&grapheme);
        }
        drawn.push((text.into(), runs));
    }
    while drawn.last().is_some_and(|(text, _)| text.trim().is_empty()) {
        drawn.pop();
    }
    drawn
}

fn build_row(mut cells: libghostty_vt::render::CellIteration<'_, '_>, colors: &Colors, family: &Font) -> RowPaint {
    let mut row = RowPaint::default();
    let mut segment = (0u16, String::new(), Vec::<TextRun>::new());
    let mut x = 0u16;
    let mut text = String::new();
    while let Some(cell) = cells.next() {
        let wide = cell.raw_cell().and_then(|raw| raw.wide()).unwrap_or(CellWide::Narrow);
        if matches!(wide, CellWide::SpacerTail | CellWide::SpacerHead) {
            row.text.push(' ');
            x += 1;
            continue;
        }
        let style = cell.style().ok();
        let mut fg = cell.fg_color().ok().flatten().unwrap_or(colors.foreground);
        let mut bg = cell.bg_color().ok().flatten();
        if style.is_some_and(|style| style.inverse) {
            let swapped = bg.unwrap_or(colors.background);
            bg = Some(fg);
            fg = swapped;
        }
        if cell.is_selected().unwrap_or(false) {
            bg = Some(colors.selection_background.unwrap_or(fg));
            fg = colors.selection_foreground.unwrap_or(colors.background);
        }
        let width = if wide == CellWide::Wide { 2 } else { 1 };
        if let Some(bg) = bg {
            let color = hsla_of(bg);
            match row.backgrounds.last_mut() {
                Some((_, end, last)) if *end == x && *last == color => *end += width,
                _ => row.backgrounds.push((x, x + width, color)),
            }
        }
        text.clear();
        if cell.graphemes_len().unwrap_or(0) == 0 || style.is_some_and(|style| style.invisible) {
            text.push(' ');
        } else {
            let _ = cell.graphemes_utf8(&mut text);
        }
        row.text.push(text.chars().next().unwrap_or(' '));
        if wide == CellWide::Wide {
            row.text.push(' ');
            // A wide glyph gets its own segment, so the forced cell width does not squeeze it into one cell.
            flush(&mut row, &mut segment, x + 2);
            segment.0 = x;
        }
        let mut color = hsla_of(fg);
        if style.is_some_and(|style| style.faint) {
            color = color.opacity(0.6);
        }
        let bold = style.is_some_and(|style| style.bold);
        let italic = style.is_some_and(|style| style.italic);
        let font_style = Font { weight: if bold { FontWeight::BOLD } else { FontWeight::NORMAL }, style: if italic { FontStyle::Italic } else { FontStyle::Normal }, ..family.clone() };
        let underline = style.filter(|style| style.underline != Underline::None).map(|style| UnderlineStyle { thickness: px(1.), color: None, wavy: style.underline == Underline::Curly });
        let strikethrough = style.filter(|style| style.strikethrough).map(|_| StrikethroughStyle { thickness: px(1.), color: None });
        let run = TextRun { len: text.len(), font: font_style, color, background_color: None, underline, strikethrough };
        match segment.2.last_mut() {
            Some(last) if TextRun { len: last.len, ..run.clone() } == *last => last.len += run.len,
            _ => segment.2.push(run),
        }
        segment.1.push_str(&text);
        x += width;
        if wide == CellWide::Wide {
            flush(&mut row, &mut segment, x);
        }
    }
    flush(&mut row, &mut segment, x);
    row
}

/// Ends the segment being built and starts the next one at `next`; a segment of blanks without style is dropped.
fn flush(row: &mut RowPaint, segment: &mut (u16, String, Vec<TextRun>), next: u16) {
    let (start, text, runs) = std::mem::replace(segment, (next, String::new(), Vec::new()));
    if !text.trim().is_empty() || runs.iter().any(|run| run.underline.is_some() || run.strikethrough.is_some()) {
        row.segments.push((start, text.into(), runs));
    }
}

fn hsla_of(rgb: Rgb) -> Hsla {
    Rgba { r: f32::from(rgb.r) / 255., g: f32::from(rgb.g) / 255., b: f32::from(rgb.b) / 255., a: 1. }.into()
}

fn rgb_of(color: Hsla) -> Rgb {
    let rgba = color.to_rgb();
    Rgb { r: (rgba.r * 255.).round() as u8, g: (rgba.g * 255.).round() as u8, b: (rgba.b * 255.).round() as u8 }
}

fn mods_of(modifiers: Modifiers) -> key::Mods {
    let mut mods = key::Mods::empty();
    mods.set(key::Mods::SHIFT, modifiers.shift);
    mods.set(key::Mods::ALT, modifiers.alt);
    mods.set(key::Mods::CTRL, modifiers.control);
    mods.set(key::Mods::SUPER, modifiers.platform);
    mods
}

/// GPUI's key name as `libghostty-vt`'s key and the character it types without modifiers.
fn key_of(name: &str) -> Option<(Key, char)> {
    let named = match name {
        "enter" => Key::Enter,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        "escape" => Key::Escape,
        "space" => return Some((Key::Space, ' ')),
        "up" => Key::ArrowUp,
        "down" => Key::ArrowDown,
        "left" => Key::ArrowLeft,
        "right" => Key::ArrowRight,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "delete" => Key::Delete,
        "insert" => Key::Insert,
        _ => {
            if let Some(number) = name.strip_prefix('f').and_then(|number| number.parse::<i32>().ok()).filter(|number| (1..=12).contains(number)) {
                return Key::try_from(Key::F1 as i32 + number - 1).ok().map(|key| (key, '\0'));
            }
            let mut chars = name.chars();
            let (Some(c), None) = (chars.next(), chars.next()) else { return None };
            let key = match c {
                'a'..='z' => Key::try_from(Key::A as i32 + (c as i32 - 'a' as i32)).ok()?,
                '0'..='9' => Key::try_from(Key::Digit0 as i32 + (c as i32 - '0' as i32)).ok()?,
                '-' => Key::Minus,
                '=' => Key::Equal,
                '[' => Key::BracketLeft,
                ']' => Key::BracketRight,
                '\\' => Key::Backslash,
                ';' => Key::Semicolon,
                '\'' => Key::Quote,
                ',' => Key::Comma,
                '.' => Key::Period,
                '/' => Key::Slash,
                '`' => Key::Backquote,
                _ => Key::Unidentified,
            };
            return Some((key, c));
        }
    };
    Some((named, '\0'))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::Path;
    use std::rc::Rc;
    use std::time::Duration;

    use gpui_kit::test::TestInput;
    use gpui_kit::{AppContext as _, ElementInputHandler, TestAppContext, px, size};
    use libghostty_vt::key::Key;

    use gpui_kit::component::WindowExt as _;
    use gpui_kit::component::dock::{DockArea, DockPlacement, PanelId};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AnyWindowHandle, Entity, point};

    use super::{TerminalView, Terminals, draw_lines, key_of, link_at};
    use crate::ui::dock::{self, Tab};
    use crate::{terminal, workspace};

    struct Blank;

    impl gpui_kit::Render for Blank {
        fn render(&mut self, _: &mut gpui_kit::Window, _: &mut gpui_kit::Context<Blank>) -> impl gpui_kit::IntoElement {
            gpui_kit::div()
        }
    }

    /// A window on the app's dock, empty tabs in the center and the right dock, with the terminals of `cwd`.
    fn terminals_in(cwd: &str, root: &Path, cx: &mut TestAppContext) -> (Entity<Terminals>, Entity<DockArea>, AnyWindowHandle) {
        let mut made = None;
        let window = cx.open_window(size(px(1000.), px(600.)), |window, cx| {
            let blank = cx.new(|_| Blank);
            let [chat, diff, files, overview] = [dock::CHAT, dock::DIFF, dock::FILES, dock::OVERVIEW].map(|name| Tab::new(name, blank.clone(), cx));
            let area = dock::area(chat, diff, files, overview, window, cx);
            made = Some((cx.new(|cx| Terminals::new(cwd.into(), root, Default::default(), area.clone(), window, cx)), area.clone()));
            gpui_kit::base::Root::new(area, window, cx)
        });
        cx.run_until_parked();
        let (terminals, area) = made.unwrap();
        (terminals, area, window.into())
    }

    fn view_of(terminals: &Entity<Terminals>, terminal: &terminal::Terminal, cx: &mut TestAppContext) -> Entity<TerminalView> {
        terminals.read_with(cx, |terminals, _| terminals.views[&terminal.id].clone())
    }

    fn wait_for_text(terminal: &terminal::Terminal, text: &str) {
        let started = std::time::Instant::now();
        while !terminal.text().contains(text) {
            assert!(started.elapsed() < Duration::from_secs(10), "the program never printed {text:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[gpui_kit::test]
    fn output_redraws_the_tab_strip_only_when_a_title_changes(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        // The PTY's reader thread wakes the views' tasks.
        cx.executor().allow_parking();
        let cwd = std::env::temp_dir().join(format!("ade-tab-strip-{}", std::process::id())).to_string_lossy().into_owned();
        std::fs::create_dir_all(&cwd).unwrap();
        let terminal = terminal::spawn(&cwd, "shell-1", Some(&["sleep".into(), "60".into()]), &[], false).unwrap();
        let (terminals, _, _) = terminals_in(&cwd, &std::env::temp_dir(), cx);
        let view = view_of(&terminals, &terminal, cx);
        let group = view.read_with(cx, |view, _| view.group.upgrade()).expect("the terminal's tab group");
        let redraws = Rc::new(Cell::new(0));
        let counted = redraws.clone();
        let _counting = cx.update(|cx| cx.observe(&group, move |_, _| counted.set(counted.get() + 1)));
        let outputs = Rc::new(Cell::new(0));
        let seen = outputs.clone();
        let _outputs = cx.update(|cx| cx.observe(&view, move |_, _| seen.set(seen.get() + 1)));
        // Past the view's throttle, so each ingest reaches it.
        let settle = |cx: &mut TestAppContext| {
            cx.executor().advance_clock(Duration::from_millis(100));
            cx.run_until_parked();
        };

        terminal.ingest(b"line one\r\nline two\r\n");
        settle(cx);
        assert!(outputs.get() > 0, "the view never saw the output");
        assert_eq!(redraws.get(), 0, "plain output redrew the tab strip");
        terminal.ingest(b"\x1b]0;cargo build\x07");
        settle(cx);
        assert!(redraws.get() > 0, "a new title did not reach the tab strip");
        terminal.remove(false);
    }

    #[gpui_kit::test]
    fn a_folders_first_terminals_are_the_default_tabs_of_agent_json(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let dir = std::env::temp_dir().join(format!("ade-s-default-tabs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (root, cwd) = (dir.join("app"), dir.join("repo"));
        std::fs::create_dir_all(&cwd).unwrap();
        std::fs::write(cwd.join("agent.json"), r#"{"commands": [{"name": "dev", "command": "sleep 30"}, {"name": "test", "command": "true"}], "tabs": ["dev"]}"#).unwrap();
        let cwd = cwd.to_string_lossy().into_owned();
        let names = || terminal::in_dir(&cwd).iter().map(|terminal| terminal.name.clone()).collect::<Vec<_>>();
        terminals_in(&cwd, &root, cx);
        assert!(names().is_empty(), "a default tab ran a cloned repo's command unapproved");
        workspace::approve(&root, Path::new(&cwd), "sleep 30").unwrap();
        let (terminals, area, _) = terminals_in(&cwd, &root, cx);
        assert_eq!(names(), ["script-dev"]);
        let view = terminals.read_with(cx, |terminals, _| terminals.views.values().next().cloned()).expect("the default tab's view");
        area.read_with(cx, |area, _| {
            assert!(area.is_dock_open(DockPlacement::Bottom));
            assert!(area.layout(DockPlacement::Bottom).unwrap().contains_panel(PanelId::from(view.entity_id())), "the default tab is not in the bottom dock");
        });
        for terminal in terminal::in_dir(&cwd) {
            terminal.remove(false);
        }
    }

    /// Tests share one process: terminals woken from another test's thread fail gpui's test scheduler.
    #[gpui_kit::test]
    fn a_terminal_of_another_worktree_does_not_wake_the_terminals(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (terminals, _, _) = terminals_in("/ade-no-such-worktree", &std::env::temp_dir(), cx);
        let other = std::env::temp_dir().join("panel-other").to_string_lossy().into_owned();
        std::fs::create_dir_all(&other).unwrap();
        std::thread::spawn(move || terminal::spawn(&other, "shell-1", Some(&["true".into()]), &[], false).unwrap().remove(false)).join().unwrap();
        cx.run_until_parked();
        terminals.read_with(cx, |terminals, _| assert!(terminals.views.is_empty()));
    }

    /// #338: a tab dropped on the right edge of its own group splits the group; both tabs keep their view, their
    /// process and their output.
    #[gpui_kit::test]
    fn a_tab_dropped_on_a_panes_edge_splits_it_and_both_tabs_keep_their_state(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let cwd = std::env::temp_dir().join(format!("ade-split-{}", std::process::id())).to_string_lossy().into_owned();
        std::fs::create_dir_all(&cwd).unwrap();
        let (terminals, area, window) = terminals_in(&cwd, &std::env::temp_dir(), cx);
        let cat = || Some(vec!["cat".to_string()]);
        cx.update_window(window, |_, window, cx| {
            terminals.update(cx, |terminals, cx| {
                terminals.start("one", cat(), window, cx);
                terminals.start("two", cat(), window, cx);
            })
        })
        .unwrap();
        let [one, two] = ["one", "two"].map(|name| terminal::in_dir(&cwd).into_iter().find(|terminal| terminal.name == name).unwrap());
        one.write(b"first\n");
        two.write(b"second\n");
        wait_for_text(&one, "first");
        wait_for_text(&two, "second");
        let views = [view_of(&terminals, &one, cx), view_of(&terminals, &two, cx)];
        let ids = views.clone().map(|view| PanelId::from(view.entity_id()));
        let group = |cx: &mut TestAppContext, panel| area.read_with(cx, |area, _| dock::group_of(area, panel));
        assert_eq!(group(cx, ids[0]), group(cx, ids[1]), "both terminals start as tabs of one group");

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let tab = window.find(format!("tab-{}", two.id)).bounds();
            let pane = window.find(format!("terminal-{}", two.id)).bounds();
            window.drag(tab.center(), point(pane.right() - px(20.), pane.center().y), cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();

        assert_ne!(group(cx, ids[0]), group(cx, ids[1]), "the drop on the edge did not split the pane");
        for (view, terminal) in views.iter().zip([&one, &two]) {
            assert_eq!(view_of(&terminals, terminal, cx), *view, "a tab got a new view");
            assert!(area.read_with(cx, |area, _| area.panel(PanelId::from(view.entity_id())).is_some()));
            assert!(terminal.exit_status().is_none(), "the split stopped {}", terminal.name);
        }
        assert!(one.text().contains("first") && two.text().contains("second"), "a tab lost its output");
        one.remove(true);
        two.remove(true);
    }

    #[gpui_kit::test]
    fn hovering_a_terminal_tab_shows_its_working_directory(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let cwd = std::env::temp_dir().join(format!("ade-tab-card-{}", std::process::id())).to_string_lossy().into_owned();
        std::fs::create_dir_all(&cwd).unwrap();
        let (terminals, _, window) = terminals_in(&cwd, &std::env::temp_dir(), cx);
        cx.update_window(window, |_, window, cx| terminals.update(cx, |terminals, cx| terminals.start("card", Some(vec!["cat".to_string()]), window, cx))).unwrap();
        let terminal = terminal::in_dir(&cwd).into_iter().find(|terminal| terminal.name == "card").unwrap();
        assert_eq!(super::cwd_of(&terminal), Path::new(&cwd), "a shell that reported no folder is in the one it started in");
        terminal.ingest(b"\x1b]7;file://host/tmp/elsewhere\x07");
        assert_eq!(super::cwd_of(&terminal), Path::new("/tmp/elsewhere"));
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.hover(format!("tab-{}", terminal.id), cx);
        })
        .unwrap();
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find(format!("tab-card-body-{}", terminal.id)).is_some(), "no card over the tab");
        })
        .unwrap();
        terminal.remove(true);
    }

    /// #338: the close button of a tab whose process runs asks first, and Cancel keeps both; an exited one closes at once.
    #[gpui_kit::test]
    fn closing_a_tab_with_a_running_terminal_asks_first(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let cwd = std::env::temp_dir().join(format!("ade-close-{}", std::process::id())).to_string_lossy().into_owned();
        std::fs::create_dir_all(&cwd).unwrap();
        let (terminals, area, window) = terminals_in(&cwd, &std::env::temp_dir(), cx);
        cx.update_window(window, |_, window, cx| terminals.update(cx, |terminals, cx| terminals.start("busy", Some(vec!["sleep".into(), "60".into()]), window, cx))).unwrap();
        let busy = terminal::in_dir(&cwd).into_iter().find(|terminal| terminal.name == "busy").unwrap();
        let panel = PanelId::from(view_of(&terminals, &busy, cx).entity_id());
        let shown = |cx: &mut TestAppContext| area.read_with(cx, |area, _| area.panel(panel).is_some());

        let close = format!("close-{}", busy.id);
        let asked = cx.update_window(window, |_, window, cx| {
            window.click(close.clone(), cx);
            window.has_active_dialog(cx)
        });
        assert!(asked.unwrap(), "closing a running terminal did not ask");
        cx.update_window(window, |_, window, cx| window.click("cancel", cx)).unwrap();
        cx.run_until_parked();
        assert!(busy.exit_status().is_none() && shown(cx), "Cancel closed the terminal");

        cx.update_window(window, |_, window, cx| {
            window.click(close.clone(), cx);
            window.render_frame(cx);
            window.click("ok", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(terminal::find(&busy.id).is_none() && !shown(cx), "Close kept the terminal");

        cx.update_window(window, |_, window, cx| terminals.update(cx, |terminals, cx| terminals.start("done", Some(vec!["true".into()]), window, cx))).unwrap();
        let done = terminal::in_dir(&cwd).into_iter().find(|terminal| terminal.name == "done").unwrap();
        done.wait();
        cx.run_until_parked();
        let asked = cx.update_window(window, |_, window, cx| {
            window.click(format!("close-{}", done.id), cx);
            window.has_active_dialog(cx)
        });
        assert!(!asked.unwrap(), "closing an exited terminal asked");
        cx.run_until_parked();
        assert!(terminal::find(&done.id).is_none());
    }

    /// #338: a terminal tab's context menu copies its id, splits it off its group and closes the others after asking.
    #[gpui_kit::test]
    fn a_terminal_tabs_context_menu_copies_its_id_splits_it_and_closes_the_others(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let cwd = std::env::temp_dir().join(format!("ade-tab-menu-{}", std::process::id())).to_string_lossy().into_owned();
        std::fs::create_dir_all(&cwd).unwrap();
        let (terminals, area, window) = terminals_in(&cwd, &std::env::temp_dir(), cx);
        for name in ["one", "two", "three"] {
            cx.update_window(window, |_, window, cx| terminals.update(cx, |terminals, cx| terminals.start(name, Some(vec!["sleep".into(), "60".into()]), window, cx))).unwrap();
        }
        let [one, two, three] = ["one", "two", "three"].map(|name| terminal::in_dir(&cwd).into_iter().find(|terminal| terminal.name == name).unwrap());
        let [one_tab, three_tab] = [&one, &three].map(|terminal| PanelId::from(view_of(&terminals, terminal, cx).entity_id()));
        let group = |cx: &mut TestAppContext, panel| area.read_with(cx, |area, _| dock::group_of(area, panel));
        let pick = |cx: &mut TestAppContext, tab: &terminal::Terminal, downs: usize| {
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                window.right_click(format!("tab-{}", tab.id), cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                for _ in 0..downs {
                    window.press("down", cx);
                }
                window.press("enter", cx);
            })
            .unwrap();
            cx.run_until_parked();
        };

        pick(cx, &one, 1);
        assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(one.id.as_str()), "Copy tab ID");

        pick(cx, &three, 2);
        assert_ne!(group(cx, three_tab), group(cx, one_tab), "Split right left the tab in its group");

        pick(cx, &one, 4);
        assert!(cx.update_window(window, |_, window, cx| window.has_active_dialog(cx)).unwrap(), "closing a running terminal beside it did not ask");
        cx.update_window(window, |_, window, cx| window.click("ok", cx)).unwrap();
        cx.run_until_parked();
        assert!(terminal::find(&two.id).is_none(), "Close other tabs kept the other terminal");
        assert!(terminal::find(&one.id).is_some() && terminal::find(&three.id).is_some(), "Close other tabs closed its own tab or one of another group");
        one.remove(true);
        three.remove(true);
    }

    /// `cat` on a PTY with echo on: what the program receives comes back to the grid.
    #[gpui_kit::test]
    fn text_from_an_input_method_and_a_dead_key_reaches_the_program_as_utf8(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        // The PTY's reader thread wakes the view's task: real I/O, which the test scheduler flags unless allowed.
        cx.executor().allow_parking();
        let cwd = std::env::temp_dir().to_string_lossy().into_owned();
        let terminal = terminal::spawn(&cwd, "input-method", Some(&["cat".into()]), &[], false).unwrap();
        let mut view = None;
        let window = cx.open_window(size(px(600.), px(300.)), |window, cx| {
            let terminal_view = cx.new(|cx| TerminalView::new(terminal.clone(), window, cx));
            terminal_view.update(cx, |terminal_view, cx| terminal_view.focus(window, cx));
            view = Some(terminal_view.clone());
            gpui_kit::base::Root::new(terminal_view, window, cx)
        });
        let view = view.unwrap();
        let shows = |text: &str| {
            let started = std::time::Instant::now();
            while !terminal.text().contains(text) {
                assert!(started.elapsed() < std::time::Duration::from_secs(10), "the program never echoed {text:?}");
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };

        // A typed key whose text has no key of its own, as an input method or a Unicode key event sends it.
        cx.simulate_input(window.into(), "ż");
        shows("ż");
        cx.update_window(window.into(), |_, window, cx| {
            let mut input = TestInput::new(ElementInputHandler::new(window.bounds(), view.clone()), window);
            input.commit_text("ąę", cx);
            // Option-e then e: the accent is marked text the program does not see, then the composed letter commits.
            input.compose_text(None, "´", Some(1..1), cx);
            assert_eq!(input.marked_text_range(cx), Some(0..1));
            input.commit_text("é", cx);
            assert_eq!(input.marked_text_range(cx), None);
        })
        .unwrap();
        shows("żąęé");
        let mut alt_gr = gpui_kit::Keystroke::parse("ctrl-alt-n").unwrap();
        alt_gr.key_char = Some("ń".into());
        cx.update_window(window.into(), |_, window, cx| window.dispatch_keystroke(alt_gr, cx)).unwrap();
        shows("żąęéń");
        assert!(!terminal.text().contains('´'), "marked text is not sent to the program");
        terminal.remove(false);
    }

    #[test]
    fn a_link_is_the_url_or_path_under_the_cursor() {
        let line = "see https://example.com/a?b=1, then src/main.rs:12:5 and (docs/x.md).";
        assert_eq!(link_at(line, 8).as_deref(), Some("https://example.com/a?b=1"));
        assert_eq!(link_at(line, 40).as_deref(), Some("src/main.rs"));
        assert_eq!(link_at(line, 60).as_deref(), Some("docs/x.md"));
        assert_eq!(link_at(line, 1), None);
        assert_eq!(link_at(line, 3), None);
    }

    #[test]
    fn script_lines_draw_with_their_colors_and_carriage_returns() {
        let lines = ["\x1b[31mfailed\x1b[0m ok".to_string(), "[#   ] 25%\r[####] 100%".to_string()];
        let rows = draw_lines(&lines, 40, 12, &gpui_kit::font("Menlo"), gpui_kit::black());
        let texts: Vec<_> = rows.iter().map(|(text, _)| text.trim_end().to_string()).collect();
        assert_eq!(texts, ["failed ok", "[####] 100%"]);
        let (_, runs) = &rows[0];
        assert_eq!(runs[0].len, "failed".len());
        assert_ne!(runs[0].color, runs[1].color, "the red word has its own color");
        assert_eq!(runs[1].color, gpui_kit::black());
    }

    #[test]
    fn keys_map_to_ghostty_keys() {
        assert_eq!(key_of("a"), Some((Key::A, 'a')));
        assert_eq!(key_of("7"), Some((Key::Digit7, '7')));
        assert_eq!(key_of("f5"), Some((Key::F5, '\0')));
        assert_eq!(key_of("enter"), Some((Key::Enter, '\0')));
        assert_eq!(key_of("shift"), None);
    }
}
