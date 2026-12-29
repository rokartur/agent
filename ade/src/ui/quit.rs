//! The question before Agent quits while a turn runs: the shortcut is held or pressed twice (`useQuitHold`). The window is
//! the progress bar: a front of cells erases it while the key is held and gives it back on release.

use std::time::{Duration, Instant};

use gpui_kit::base::TOP_PRIORITY;
use gpui_kit::prelude::*;
use gpui_kit::{Bounds, Context, Empty, EventEmitter, Hsla, Pixels, Subscription, Task, Window, canvas, deferred, div, fill, point, px, size};

use crate::i18n::{tr, tr_with};
use crate::look::elements::Asks;
use crate::look::{look, raised, text};
use crate::prefs::{self, ConfirmQuit};
use crate::{host, ui::keys};

/// How long the shortcut is held to quit.
const HOLD: Duration = Duration::from_millis(1200);
/// How soon a second press follows the first.
const TWICE: Duration = Duration::from_millis(500);
/// A full sweep once the key is let go, or once quitting has begun.
const SWEEP: Duration = Duration::from_millis(260);

const CELL: f32 = 6.;
const SCATTER: f32 = 14.;
const WOBBLE: f32 = 3.;
const GLOW: f32 = 12.;

/// The app stayed open: what the user wrote could not be saved.
pub struct Failed(pub String);

#[derive(Default)]
pub struct Quit {
    asking: Option<Asking>,
    last: Option<Instant>,
    /// It saves and leaves: the window stays covered until the app is gone, whatever keys or focus do meanwhile.
    closing: bool,
    /// How much of the window is erased, 0 to 1, and when that was last drawn.
    erased: f32,
    drawn: Option<Instant>,
    /// What the front wobbles by.
    seconds: f32,
    /// When the shortcut was last heard to be down, and whether its key repeats by now.
    #[cfg(not(target_os = "macos"))]
    beat: Option<(Instant, bool)>,
    _changes: Vec<Subscription>,
}

struct Asking {
    /// Press it again rather than hold it.
    twice: bool,
    _end: Task<()>,
}

impl EventEmitter<Failed> for Quit {}

impl Quit {
    /// Once in a window: from then on Quit's key is held or pressed twice there.
    pub fn new(window: &mut Window, cx: &mut Context<Quit>) -> Quit {
        keys::skip(window, ["ade::Quit"], cx);
        let (this, own) = (cx.weak_entity(), window.window_handle());
        let changes = vec![
            // After the keymap's own listener, which `skip` has started.
            cx.intercept_keystrokes(move |event, window, cx| {
                if window.window_handle() != own || event.keystroke.is_modifier_key() {
                    return;
                }
                let (quits, repeats) = (!keys::taken(cx) && keys::pressing("ade::Quit", cx), keys::held(cx));
                if quits {
                    keys::take(cx);
                }
                let _ = this.update(cx, |quit, cx| match (quits, repeats) {
                    (true, false) => quit.pressed(cx),
                    (true, true) => quit.repeated(),
                    (false, false) => quit.cancel(cx),
                    (false, true) => {}
                });
            }),
            host::on_in("quit-menu", window, cx, |quit: &mut Quit, _: (), _, cx| quit.leave(cx)),
            host::on_in("quit", window, cx, |quit, _: (), _, cx| quit.ask(false, false, cx)),
            cx.observe_window_activation(window, |quit, window, cx| {
                if !window.is_window_active() {
                    quit.cancel(cx);
                }
            }),
        ];
        Quit { _changes: changes, ..Quit::default() }
    }

    /// Saves what is not saved yet and quits, unless the user goes on with a document that is being edited.
    pub fn leave(&mut self, cx: &mut Context<Quit>) {
        if self.closing {
            return;
        }
        self.closing = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            // Not before this window is free: the document it edits asks about its edits in it.
            if !cx.update(super::settings::memory::can_leave) {
                let _ = this.update(cx, |quit, cx| quit.stay(cx));
                return;
            }
            let saved = cx.update(super::drafts::flush).await;
            let _ = this.update(cx, |quit, cx| match saved {
                Ok(()) => ade_host::window::quit(&host::app(cx)),
                Err(error) => {
                    quit.stay(cx);
                    cx.emit(Failed(format!("Agent stayed open because saving failed. {error}")));
                }
            });
        })
        .detach();
    }

    fn stay(&mut self, cx: &mut Context<Quit>) {
        self.closing = false;
        self.cancel(cx);
    }

    #[cfg(target_os = "macos")]
    fn repeated(&mut self) {}

    #[cfg(not(target_os = "macos"))]
    fn repeated(&mut self) {
        self.beat = Some((Instant::now(), true));
    }

    /// Whether the shortcut is still down.
    #[cfg(target_os = "macos")]
    fn is_down(&self) -> bool {
        held()
    }

    /// Elsewhere a held key is known by its repeats, of which the first takes up to 700 ms.
    #[cfg(not(target_os = "macos"))]
    fn is_down(&self) -> bool {
        self.beat.is_some_and(|(at, repeats)| at.elapsed() < Duration::from_millis(if repeats { 150 } else { 700 }))
    }

    fn cancel(&mut self, cx: &mut Context<Quit>) {
        self.last = None;
        self.release(cx);
    }

    /// The shortcut went down; a repeat of a held key is no press.
    fn pressed(&mut self, cx: &mut Context<Quit>) {
        let mode = prefs::get(cx).confirm_quit;
        if mode == ConfirmQuit::Direct {
            return self.leave(cx);
        }
        let now = Instant::now();
        let second = self.last.is_some_and(|last| now - last <= TWICE);
        self.last = Some(now);
        #[cfg(not(target_os = "macos"))]
        {
            self.beat = Some((now, false));
        }
        self.ask(mode == ConfirmQuit::DoubleClick, true, cx);
        if second {
            self.leave(cx);
        }
    }

    fn release(&mut self, cx: &mut Context<Quit>) {
        if !self.closing && self.asking.take().is_some() {
            cx.notify();
        }
    }

    /// `key` stops it when the shortcut is let go; the closed window or the menu asks without one.
    fn ask(&mut self, twice: bool, key: bool, cx: &mut Context<Quit>) {
        if self.closing {
            return;
        }
        let end = cx.spawn(async move |this, cx| {
            let began = Instant::now();
            while began.elapsed() < if twice { TWICE } else { HOLD } {
                cx.background_executor().timer(Duration::from_millis(40)).await;
                let Ok(down) = this.read_with(cx, |quit, _| quit.is_down()) else { return };
                if key && !twice && !down {
                    let _ = this.update(cx, |quit, cx| quit.release(cx));
                    return;
                }
            }
            let _ = this.update(cx, |quit, cx| {
                if twice {
                    quit.cancel(cx);
                } else {
                    quit.leave(cx);
                }
            });
        });
        self.asking = Some(Asking { twice, _end: end });
        cx.notify();
    }

    /// Moves the front by the time since it was last drawn.
    fn sweep(&mut self) {
        let now = Instant::now();
        let elapsed = self.drawn.map_or(Duration::ZERO, |drawn| now - drawn).as_secs_f32();
        let by = match &self.asking {
            None => -elapsed / SWEEP.as_secs_f32(),
            Some(_) if self.closing => elapsed / SWEEP.as_secs_f32(),
            Some(_) => elapsed / HOLD.as_secs_f32(),
        };
        self.seconds += elapsed;
        self.erased = (self.erased + by).clamp(0., 1.);
        self.drawn = (self.asking.is_some() || self.erased > 0.).then_some(now);
    }
}

fn noise(x: f32, y: f32) -> f32 {
    let wave = (x * 127.1 + y * 311.7).sin() * 43758.547;
    wave - wave.floor()
}

/// Where the front is: before the first column at progress 0, and at 1 far enough for the last one to be bare.
fn front_at(progress: f32, columns: f32) -> f32 {
    progress * (columns + SCATTER + 2. * WOBBLE + GLOW) - WOBBLE
}

/// How many cells the front is past this one.
fn passed(x: f32, y: f32, front: f32, seconds: f32) -> f32 {
    front - x - noise(x, y) * SCATTER - (y * 0.16 + seconds * 3.).sin() * WOBBLE
}

fn paint(bounds: Bounds<Pixels>, erased: f32, seconds: f32, background: Hsla, accent: Hsla, window: &mut Window) {
    let (columns, rows) = ((bounds.size.width / px(CELL)).ceil(), (bounds.size.height / px(CELL)).ceil() as usize);
    let front = front_at(erased, columns);
    let square = |x: f32, y: f32, inset: f32| Bounds::new(bounds.origin + point(px(x * CELL + inset), px(y * CELL + inset)), size(px(CELL - 2. * inset), px(CELL - 2. * inset)));
    // Only the columns near the front are drawn cell by cell.
    let bare = (front - SCATTER - WOBBLE - GLOW).floor().max(0.);
    window.paint_quad(fill(Bounds::new(bounds.origin, size(px(bare * CELL), bounds.size.height)), background));
    for x in bare as usize..columns.min(front + WOBBLE).ceil().max(0.) as usize {
        for y in 0..rows {
            let (x, y) = (x as f32, y as f32);
            let depth = passed(x, y, front, seconds);
            if depth <= 0. {
                continue;
            }
            window.paint_quad(fill(square(x, y, 0.), background));
            if depth < GLOW {
                window.paint_quad(fill(square(x, y, 1.), accent.opacity(1. - depth / GLOW)));
            }
        }
    }
}

/// Whether a key that is no modifier is down. macOS sends no key-up while command is held, so it is asked.
#[cfg(target_os = "macos")]
fn held() -> bool {
    // An end to end test holds its keys in the driver; the keyboard of whoever is at this Mac is not its business.
    #[cfg(feature = "driver")]
    if ade_host::harness() {
        return crate::e2e::HOLDING.load(std::sync::atomic::Ordering::Relaxed);
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
    }
    // Command, shift, caps lock, option, control, their right twins and fn.
    let modifiers = 54..=63;
    // SAFETY: it reads the state of the keyboard for this login session (0) and takes any key code.
    (0..127).any(|key| !modifiers.contains(&key) && unsafe { CGEventSourceKeyState(0, key) })
}

impl Render for Quit {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Quit>) -> impl IntoElement {
        self.sweep();
        if self.drawn.is_none() {
            return Empty.into_any_element();
        }
        window.request_animation_frame();
        let look = look(cx);
        let (erased, seconds, background, accent) = (self.erased, self.seconds, look.background, look.system_accent);
        let cover = div().id("quit-cover").data("erased", format!("{erased:.2}")).absolute().inset_0();
        let cover = if look.reduced_motion {
            cover.bg(background.opacity(erased))
        } else {
            // One layer: ordering thousands of cells against each other costs more than drawing them.
            let front = move |bounds, _, window: &mut Window, _: &mut _| window.paint_layer(bounds, |window| paint(bounds, erased, seconds, background, accent, window));
            cover.child(canvas(|_, _, _| (), front).size_full())
        };
        let pill = self.asking.as_ref().map(|asking| {
            let shortcut = keys::hint("ade::Quit", cx).unwrap_or_default();
            let said = match asking.twice {
                _ if self.closing => tr("Closing Agent", cx),
                true => tr_with("Press {shortcut} again to quit.", &[("shortcut", &shortcut)], cx),
                false => tr_with("Keep holding {shortcut} or press it twice to quit.", &[("shortcut", &shortcut)], cx),
            };
            let pill = div()
                .id("quit")
                .role(gpui_kit::Role::AlertDialog)
                .aria_label(tr("Quitting", cx))
                .child(Asks)
                .rounded_full()
                .border_1()
                .border_color(look.border)
                .bg(look.surface_raised)
                .shadow(raised())
                .px(px(16.))
                .py(px(8.))
                .child(said);
            div().absolute().inset_0().flex().items_center().justify_center().child(text(pill, 400, 14., 20.))
        });
        deferred(div().absolute().inset_0().child(cover).children(pill)).with_priority(TOP_PRIORITY).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_front_leaves_the_whole_window_alone_at_0_and_has_erased_all_of_it_at_1() {
        const COLUMNS: usize = 40;
        for seconds in [0., 0.7, 1.9, 3.3] {
            let depths = |progress: f32| -> Vec<f32> {
                let front = front_at(progress, COLUMNS as f32);
                (0..COLUMNS * 60).map(|cell| passed((cell % COLUMNS) as f32, (cell / COLUMNS) as f32, front, seconds)).collect()
            };
            assert!(depths(0.).into_iter().all(|depth| depth <= 0.));
            assert!(depths(1.).into_iter().all(|depth| depth > GLOW));
            let half = depths(0.5);
            let erased = half.iter().filter(|depth| **depth > 0.).count() as f32 / half.len() as f32;
            assert!((0.3..0.9).contains(&erased), "{erased}");
        }
    }
}
