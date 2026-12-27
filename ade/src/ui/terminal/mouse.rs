//! The mouse in a terminal: the program has it when it asked for it, else it selects text (`libghostty-vt`'s gestures,
//! with the words and the overrides of xterm.js).

use std::time::{Duration, Instant};

use gpui_kit::{Modifiers, MouseButton, Pixels, Point};
use libghostty_vt::Terminal as Vt;
use libghostty_vt::mouse::{self, Action, Button};
use libghostty_vt::point::{Coordinate, Point as Cell};
use libghostty_vt::selection::gesture::{Autoscroll, AutoscrollTickEvent, DragEvent, Geometry, Gesture, PressEvent, ReleaseEvent};
use libghostty_vt::terminal::ScrollViewport;

use super::grid::Place;
use super::keys::mods_of;

/// What ends a word for a double click.
pub const WORD_ENDS: [char; 13] = [' ', '(', ')', '[', ']', '{', '}', '\'', ',', '"', '`', '\t', '\0'];
/// How often a selection dragged past the edge scrolls on.
pub const DRAG_SCROLL: Duration = Duration::from_millis(50);
/// How soon a second click has to follow.
const REPEAT: Duration = Duration::from_millis(500);
/// Past the edge by this much, it scrolls the most.
const DRAG_FAR: f32 = 50.;
const DRAG_LINES: f32 = 15.;

pub struct Mouse {
    encoder: mouse::Encoder<'static>,
    event: mouse::Event<'static>,
    gesture: Gesture<'static>,
    press: PressEvent<'static>,
    drag: DragEvent<'static>,
    tick: AutoscrollTickEvent<'static>,
    release: ReleaseEvent<'static>,
    created: Instant,
    /// A part of a line the wheel has turned.
    turned: f32,
    /// The button whose press the program got.
    pub held: Option<MouseButton>,
    pub selecting: bool,
}

/// Whether the program has the mouse. Shift takes it back, on a Mac Option does.
pub fn programs(vt: &Vt<'static>, modifiers: Modifiers) -> bool {
    let ours = if cfg!(target_os = "macos") { modifiers.alt } else { modifiers.shift };
    !ours && vt.is_mouse_tracking().unwrap_or(false)
}

fn button_of(button: MouseButton) -> Option<Button> {
    match button {
        MouseButton::Left => Some(Button::Left),
        MouseButton::Right => Some(Button::Right),
        MouseButton::Middle => Some(Button::Middle),
        _ => None,
    }
}

impl Mouse {
    pub fn new() -> Mouse {
        let mut press = PressEvent::new().expect("a press");
        let mut drag = DragEvent::new().expect("a drag");
        let mut tick = AutoscrollTickEvent::new().expect("a tick");
        let _ = press.set_word_boundary_codepoints(Some(&WORD_ENDS[..]));
        let _ = press.set_repeat_interval(Some(REPEAT));
        let _ = drag.set_word_boundary_codepoints(Some(&WORD_ENDS[..]));
        let _ = tick.set_word_boundary_codepoints(Some(&WORD_ENDS[..]));
        Mouse {
            encoder: mouse::Encoder::new().expect("a mouse encoder"),
            event: mouse::Event::new().expect("a mouse event"),
            gesture: Gesture::new().expect("a selection gesture"),
            press,
            drag,
            tick,
            release: ReleaseEvent::new().expect("a release"),
            created: Instant::now(),
            turned: 0.,
            held: None,
            selecting: false,
        }
    }

    /// The report of a mouse event as the program asked for it.
    pub fn report(&mut self, action: Action, button: Option<Button>, at: Point<Pixels>, modifiers: Modifiers, place: Place, vt: &Vt<'static>) -> Vec<u8> {
        let whole = |length: Pixels| f32::from(length).round().max(1.) as u32;
        let size = mouse::EncoderSize {
            screen_width: whole(place.cell.width * f32::from(place.cols)),
            screen_height: whole(place.cell.height * f32::from(place.rows)),
            cell_width: whole(place.cell.width),
            cell_height: whole(place.cell.height),
            padding_top: 0,
            padding_bottom: 0,
            padding_right: 0,
            padding_left: 0,
        };
        // The encoder knows whole pixels only, so it gets the middle of the cell under the pointer.
        let (column, row) = place.cell_at(at);
        let middle = |cell: u16, length: u32| f32::from(cell) * length as f32 + length as f32 / 2.;
        let position = mouse::Position { x: middle(column, size.cell_width), y: middle(row, size.cell_height) };
        self.event.set_action(action).set_button(button).set_mods(mods_of(modifiers)).set_position(position);
        let mut bytes = Vec::new();
        if let Ok(encoder) = self.encoder.set_options_from_terminal(vt).set_size(size) {
            let pressed = action != Action::Release && button.is_some();
            let _ = encoder.set_any_button_pressed(pressed).set_track_last_cell(true).encode_to_vec(&self.event, &mut bytes);
        }
        bytes
    }

    pub fn report_press(&mut self, pressed: MouseButton, at: Point<Pixels>, modifiers: Modifiers, place: Place, vt: &Vt<'static>) -> Vec<u8> {
        self.held = Some(pressed);
        self.report(Action::Press, button_of(pressed), at, modifiers, place, vt)
    }

    pub fn report_move(&mut self, at: Point<Pixels>, modifiers: Modifiers, place: Place, vt: &Vt<'static>) -> Vec<u8> {
        self.report(Action::Motion, self.held.and_then(button_of), at, modifiers, place, vt)
    }

    pub fn report_release(&mut self, released: MouseButton, at: Point<Pixels>, modifiers: Modifiers, place: Place, vt: &Vt<'static>) -> Vec<u8> {
        self.held = None;
        self.report(Action::Release, button_of(released), at, modifiers, place, vt)
    }

    /// How many lines the wheel turned, `turn` of them now: whole ones, the rest waits. A trackpad's small steps count
    /// less, as in xterm.js.
    pub fn turn(&mut self, turn: f32, fine: bool) -> f32 {
        self.turned += if fine { turn * 0.3 } else { turn };
        let lines = self.turned.trunc();
        self.turned -= lines;
        lines
    }

    /// A press that selects: a cell, the word of a second click, the line of a third.
    pub fn select_from(&mut self, at: Point<Pixels>, place: Place, vt: &Vt<'static>) {
        let (x, y) = place.cell_at(at);
        let Ok(cell) = vt.grid_ref(Cell::Viewport(Coordinate { x, y: y.into() })) else { return };
        let (local, reach) = (at - place.origin, f64::from(f32::from(place.cell.width)));
        let time = self.created.elapsed();
        let selection = self
            .press
            .set_repeat_distance(Some(reach))
            .and_then(|press| press.set_time(Some(time)))
            .and_then(|press| press.set_position(f64::from(f32::from(local.x)), f64::from(f32::from(local.y))))
            .and_then(|press| press.apply(&mut self.gesture, vt, cell));
        if let Ok(selection) = selection {
            let _ = vt.set_selection(selection);
        }
        self.selecting = true;
    }

    /// The pointer moved with the button down. `block` selects a rectangle.
    pub fn select_to(&mut self, at: Point<Pixels>, block: bool, place: Place, vt: &Vt<'static>) {
        let (x, y) = place.cell_at(at);
        let Ok(cell) = vt.grid_ref(Cell::Viewport(Coordinate { x, y: y.into() })) else { return };
        let local = at - place.origin;
        let selection = self
            .drag
            .set_rectangle(Some(block))
            .and_then(|drag| drag.set_position(f64::from(f32::from(local.x)), f64::from(f32::from(local.y))))
            .and_then(|drag| drag.apply(&mut self.gesture, vt, cell, geometry(place)));
        if let Ok(selection) = selection {
            let _ = vt.set_selection(selection);
        }
    }

    /// Whether the selection goes past the edge and the terminal has to scroll.
    pub fn scrolls(&self, vt: &Vt<'static>) -> bool {
        self.selecting && self.gesture.query(vt).autoscroll().is_ok_and(|scroll| scroll != Autoscroll::None)
    }

    /// One step of that, faster the farther the pointer is.
    pub fn scroll_selection(&mut self, at: Point<Pixels>, block: bool, place: Place, vt: &mut Vt<'static>) {
        let (top, bottom) = (place.origin.y, place.origin.y + place.cell.height * f32::from(place.rows));
        let past = if at.y < top { f32::from(at.y - top) } else { f32::from((at.y - bottom).max(Pixels::ZERO)) };
        let lines = (past.clamp(-DRAG_FAR, DRAG_FAR) / DRAG_FAR * (DRAG_LINES - 1.)).round() + past.signum();
        let _ = vt.scroll_viewport(ScrollViewport::Delta(lines as isize));
        let (x, y) = place.cell_at(at);
        let local = at - place.origin;
        let selection = self
            .tick
            .set_rectangle(Some(block))
            .and_then(|tick| tick.set_position(f64::from(f32::from(local.x)), f64::from(f32::from(local.y))))
            .and_then(|tick| tick.apply(&mut self.gesture, vt, Coordinate { x, y: y.into() }, geometry(place)));
        if let Ok(selection) = selection {
            let _ = vt.set_selection(selection);
        }
    }

    pub fn select_end(&mut self, at: Point<Pixels>, place: Place, vt: &Vt<'static>) {
        self.selecting = false;
        let (x, y) = place.cell_at(at);
        let cell = vt.grid_ref(Cell::Viewport(Coordinate { x, y: y.into() })).ok();
        let _ = self.release.apply(&mut self.gesture, vt, cell);
    }
}

fn geometry(place: Place) -> Geometry {
    let whole = |length: Pixels| f32::from(length).round().max(1.) as u32;
    Geometry { columns: place.cols.into(), cell_width: whole(place.cell.width), padding_left: 0, screen_height: whole(place.cell.height * f32::from(place.rows)) }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{point, px, size};

    use super::*;

    const PLACE: Place = Place { origin: Point { x: px(10.), y: px(10.) }, cell: gpui_kit::Size { width: px(8.), height: px(16.) }, cols: 20, rows: 4 };

    fn cell(column: f32, row: f32) -> Point<Pixels> {
        point(px(10. + column * 8. + 1.), px(10. + row * 16. + 4.))
    }

    #[test]
    fn a_program_gets_the_presses_it_asked_for() {
        assert_eq!(PLACE.cell, size(px(8.), px(16.)));
        let (mut mouse, mut vt) = (Mouse::new(), Vt::new(20, 4).unwrap());
        assert!(!programs(&vt, Modifiers::default()));
        vt.vt_write(b"\x1b[?1002h\x1b[?1006h");
        assert!(programs(&vt, Modifiers::default()));
        let over = if cfg!(target_os = "macos") { Modifiers::alt() } else { Modifiers::shift() };
        assert!(!programs(&vt, over));
        assert_eq!(mouse.report_press(MouseButton::Left, cell(2., 1.), Modifiers::default(), PLACE, &vt), b"\x1b[<0;3;2M");
        assert_eq!(mouse.report_move(cell(3., 1.), Modifiers::default(), PLACE, &vt), b"\x1b[<32;4;2M");
        assert_eq!(mouse.report_release(MouseButton::Left, cell(3., 1.), Modifiers::default(), PLACE, &vt), b"\x1b[<0;4;2m");
        assert_eq!(mouse.report(Action::Press, Some(Button::Four), cell(0., 0.), Modifiers::default(), PLACE, &vt), b"\x1b[<64;1;1M");
    }

    #[test]
    fn the_wheel_waits_for_a_whole_line() {
        let mut mouse = Mouse::new();
        assert_eq!([0.6, 0.6, -0.4, -3.].map(|turn| mouse.turn(turn, false)), [0., 1., 0., -3.]);
        assert_eq!([mouse.turn(3., true), mouse.turn(1., true)], [0., 1.]);
    }

    #[test]
    fn a_drag_selects_cells_and_a_second_click_a_word() {
        let (mut mouse, mut vt) = (Mouse::new(), Vt::new(20, 4).unwrap());
        vt.vt_write(b"one (two-three) four");
        let selected = |vt: &Vt<'static>| super::super::selected(vt).map(|selected| selected.text);
        mouse.select_from(cell(0., 0.), PLACE, &vt);
        mouse.select_to(point(cell(2., 0.).x + px(6.), cell(2., 0.).y), false, PLACE, &vt);
        mouse.select_end(cell(2., 0.), PLACE, &vt);
        assert_eq!(selected(&vt).as_deref(), Some("one"));
        for _ in 0..2 {
            mouse.select_from(cell(6., 0.), PLACE, &vt);
            mouse.select_end(cell(6., 0.), PLACE, &vt);
        }
        assert_eq!(selected(&vt).as_deref(), Some("two-three"));
    }
}
