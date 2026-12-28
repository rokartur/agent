//! The question before Agent quits while a turn runs: the shortcut is held or pressed twice (`useQuitHold`).

use std::time::{Duration, Instant};

use gpui_kit::prelude::*;
use gpui_kit::{Animation, AnimationExt as _, Context, Empty, EventEmitter, Subscription, Task, Window, div, px, relative};

use crate::i18n::tr_with;
use crate::look::elements::Asks;
use crate::look::{look, radius, raised, text};
use crate::prefs::{self, ConfirmQuit};
use crate::{host, ui::keys};

/// How long the shortcut is held to quit.
const HOLD: Duration = Duration::from_millis(1200);
/// How soon a second press follows the first.
const TWICE: Duration = Duration::from_millis(500);

/// The app stayed open: what the user wrote could not be saved.
pub struct Failed(pub String);

#[derive(Default)]
pub struct Quit {
    asking: Option<Asking>,
    last: Option<Instant>,
    count: usize,
    /// When the shortcut was last heard to be down, and whether its key repeats by now.
    #[cfg(not(target_os = "macos"))]
    beat: Option<(Instant, bool)>,
    _changes: Vec<Subscription>,
}

struct Asking {
    /// Press it again rather than hold it.
    twice: bool,
    count: usize,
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
            host::on_in("quit-menu", window, cx, |quit: &mut Quit, _: (), _, cx| quit.finish(cx)),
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
        cx.spawn(async move |this, cx| {
            // Not before this window is free: the document it edits asks about its edits in it.
            if !cx.update(super::settings::memory::can_leave) {
                return;
            }
            let saved = cx.update(super::drafts::flush).await;
            let _ = this.update(cx, |_, cx| match saved {
                Ok(()) => ade_host::window::quit(&host::app(cx)),
                Err(error) => cx.emit(Failed(format!("Agent stayed open because saving failed. {error}"))),
            });
        })
        .detach();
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
        let now = Instant::now();
        if mode == ConfirmQuit::Direct || self.last.is_some_and(|last| now - last <= TWICE) {
            return self.finish(cx);
        }
        self.last = Some(now);
        #[cfg(not(target_os = "macos"))]
        {
            self.beat = Some((now, false));
        }
        self.ask(mode == ConfirmQuit::DoubleClick, true, cx);
    }

    fn finish(&mut self, cx: &mut Context<Quit>) {
        self.cancel(cx);
        self.leave(cx);
    }

    fn release(&mut self, cx: &mut Context<Quit>) {
        if self.asking.take().is_some() {
            cx.notify();
        }
    }

    /// `key` stops it when the shortcut is let go; the closed window or the menu asks without one.
    fn ask(&mut self, twice: bool, key: bool, cx: &mut Context<Quit>) {
        self.count += 1;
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
                    quit.finish(cx);
                }
            });
        });
        self.asking = Some(Asking { twice, count: self.count, _end: end });
        cx.notify();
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Quit>) -> impl IntoElement {
        let Some(asking) = &self.asking else { return Empty.into_any_element() };
        let shortcut = keys::hint("ade::Quit", cx).unwrap_or_default();
        let said = if asking.twice { "Press {shortcut} again to quit." } else { "Keep holding {shortcut} or press it twice to quit." };
        let said = tr_with(said, &[("shortcut", &shortcut)], cx);
        let look = look(cx);
        let bar =
            div().h_full().rounded_full().bg(look.accent).with_animation(("quit", asking.count as u64), Animation::new(if asking.twice { TWICE } else { HOLD }), |bar, done| bar.w(relative(done)));
        let card = div()
            .id("quit")
            .role(gpui_kit::Role::AlertDialog)
            .aria_label(crate::i18n::tr("Quitting", cx))
            .child(Asks)
            .flex()
            .flex_col()
            .w(px(300.))
            .gap(px(8.))
            .rounded(radius::XL)
            .border_1()
            .border_color(look.border)
            .bg(look.surface)
            .p(px(16.))
            .shadow(raised())
            .child(said)
            .child(div().h(px(4.)).w_full().overflow_hidden().rounded_full().bg(look.surface_muted).child(bar));
        div().absolute().inset_0().flex().items_center().justify_center().child(text(card, 400, 14., 20.)).into_any_element()
    }
}
