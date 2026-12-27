//! The GitHub star prompt (`onboarding-star.tsx`): after more than five sent prompts it waits for 30 seconds without
//! input in the focused window and asks once per launch to star Agent's own repository. Star goes through the GitHub
//! CLI's sign-in and opens the repository's page when that cannot star. Any way of closing the prompt dismisses it for
//! good, in every window. The toast takes no focus, so it never interrupts typing.

use std::rc::Rc;
use std::time::{Duration, Instant};

use ade_host::onboarding::{self as host_side, OnboardingState, StarAction};
use gpui_kit::prelude::*;
use gpui_kit::{AnyWindowHandle, App, AsyncApp, Context, DispatchPhase, Entity, Global, MouseDownEvent, ScrollEvent, Subscription, WeakEntity, Window, canvas};

use super::model::{StarPrompt, StarSession};
use crate::query::Held;
use crate::ui::kit::toast_stack::{self, Stays, Toast};
use crate::{host, storage};

/// How long the focused window goes without input before the prompt asks.
const IDLE: Duration = Duration::from_secs(30);
const TOAST: &str = "github-star-prompt";
const THANKS: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Closed,
    Asking,
    Starring,
}

/// Hosts the prompt in the main window.
pub struct Star {
    session: Rc<StarSession>,
    phase: Phase,
    /// The last press, key or scroll in the window, or when it came to the front.
    last: Instant,
    window: AnyWindowHandle,
    _hears: [Subscription; 3],
}

struct Host(WeakEntity<Star>);

impl Global for Host {}

/// The prompt's way to the window's storage, the host and the toast.
struct Deps {
    star: WeakEntity<Star>,
    cx: AsyncApp,
}

impl StarPrompt for Deps {
    fn stored(&self, key: &str) -> Option<String> {
        self.cx.update(|cx| storage::get(key, cx))
    }

    fn store(&self, key: &str, value: String) {
        self.cx.update(|cx| storage::set(key, value, cx));
    }

    async fn dismissal(&self) -> Option<bool> {
        let state = self.cx.update(|cx| host::blocking(host_side::onboarding_state, cx));
        state.await.ok().map(|state| state.star_dismissed)
    }

    async fn starred(&self) -> Option<bool> {
        let checked = self.cx.update(|cx| host::call(|app| host_side::onboarding_star(app, StarAction::Check), cx));
        checked.await.ok().map(|outcome| outcome.starred)
    }

    async fn idle(&self) {
        loop {
            let left = self.cx.update(|cx| {
                let star = self.star.upgrade()?;
                let (last, window) = (star.read(cx).last, star.read(cx).window);
                let active = window.update(cx, |_, window, _| window.is_window_active()).unwrap_or(false);
                let left = IDLE.saturating_sub(last.elapsed());
                (!active || !left.is_zero()).then_some(left)
            });
            let Some(left) = left else { return };
            // The window came to the front since, or is still in the back.
            self.cx.background_executor().timer(left.max(Duration::from_secs(1))).await;
        }
    }

    fn show(&self) -> bool {
        self.cx.update(|cx| {
            let Some(star) = self.star.upgrade() else { return false };
            let window = star.read(cx).window;
            window.update(cx, |_, window, cx| star.update(cx, |star, cx| star.ask(window, cx))).unwrap_or(false)
        })
    }
}

/// Counts a sent prompt, and asks for a star when its time comes. The composer calls it after each prompt it sent.
pub fn prompt_sent(cx: &mut App) {
    let Some(star) = cx.try_global::<Host>().map(|host| host.0.clone()) else { return };
    let Some(session) = star.upgrade().map(|star| star.read(cx).session.clone()) else { return };
    cx.spawn(async move |cx| session.prompt_sent(&Deps { star, cx: cx.clone() }).await).detach();
}

impl Star {
    pub fn new(state: &Held<OnboardingState>, window: &mut Window, cx: &mut Context<Star>) -> Star {
        cx.set_global(Host(cx.weak_entity()));
        let hears = [
            // A dismissal from another window, or from an earlier run, closes the prompt here.
            cx.observe_in(&**state, window, |star: &mut Star, state, window, cx| {
                if state.read(cx).data.as_ref().is_some_and(|state| state.star_dismissed) {
                    star.dismissed(cx);
                    if star.phase == Phase::Asking {
                        star.phase = Phase::Closed;
                        toast_stack::dismiss(TOAST, window, cx);
                    }
                }
            }),
            cx.observe_keystrokes(|star: &mut Star, _, _, _| star.last = Instant::now()),
            cx.observe_window_activation(window, |star: &mut Star, _, _| star.last = Instant::now()),
        ];
        Star { session: Rc::default(), phase: Phase::Closed, last: Instant::now(), window: window.window_handle(), _hears: hears }
    }

    fn dismissed(&self, cx: &mut Context<Star>) {
        // Not through `Deps`: the app is already being updated.
        self.session.note_dismissal();
        storage::set(super::model::STAR_DISMISSED_KEY, "true", cx);
    }

    fn ask(&mut self, window: &mut Window, cx: &mut Context<Star>) -> bool {
        if self.phase != Phase::Closed {
            return false;
        }
        self.phase = Phase::Asking;
        let toast = Toast::info("Enjoying Agent?").description("Give us a star on GitHub to let us know!");
        self.offer(toast, "Star on GitHub", window, cx);
        true
    }

    fn offer(&self, toast: Toast, label: &'static str, window: &mut Window, cx: &mut Context<Star>) {
        let star = cx.weak_entity();
        let act = move |_: &gpui_kit::SharedString, window: &mut Window, cx: &mut App| {
            let _ = star.update(cx, |star, cx| star.star(window, cx));
        };
        let toast = self.closes(toast.id(TOAST).stays(Stays::UntilClosed).action(label, act).dismiss("Dismiss"), cx);
        toast_stack::show(toast, window, cx);
    }

    /// Closing the prompt by any way, while it asks or stars, dismisses it for good.
    fn closes(&self, toast: Toast, cx: &mut Context<Star>) -> Toast {
        let star = cx.weak_entity();
        toast.on_close(move |_, _, cx| {
            let _ = star.update(cx, |star, cx| {
                star.phase = Phase::Closed;
                star.dismissed(cx);
                host::call(|app| host_side::onboarding_star(app, StarAction::Dismiss), cx).detach();
            });
        })
    }

    fn star(&mut self, window: &mut Window, cx: &mut Context<Star>) {
        self.phase = Phase::Starring;
        let toast = self.closes(Toast::loading("Starring…").id(TOAST), cx);
        toast_stack::show(toast, window, cx);
        let starred = host::call(|app| host_side::onboarding_star(app, StarAction::Star), cx);
        cx.spawn_in(window, async move |this, cx| {
            let starred = starred.await;
            let _ = this.update_in(cx, |star, window, cx| {
                if star.phase != Phase::Starring {
                    return;
                }
                match starred {
                    Ok(outcome) => {
                        star.dismissed(cx);
                        star.phase = Phase::Closed;
                        if outcome.starred {
                            let thanks = Toast::success("Thanks for the star!").id(TOAST).description("It really helps Agent grow.").stays(Stays::For(THANKS));
                            toast_stack::show(thanks, window, cx);
                        } else {
                            // The repository's page opened in the browser instead.
                            toast_stack::dismiss(TOAST, window, cx);
                        }
                    }
                    Err(error) => {
                        star.phase = Phase::Asking;
                        star.offer(Toast::info("Could not star Agent").description(error), "Try again", window, cx);
                    }
                }
            });
        })
        .detach();
    }
}

/// Takes no room: it only notes when the window was last used.
pub fn watcher(star: &Entity<Star>) -> impl IntoElement {
    let star = star.downgrade();
    canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            let used = {
                let star = star.clone();
                move |phase: DispatchPhase, cx: &mut App| {
                    if phase == DispatchPhase::Capture {
                        let _ = star.update(cx, |star, _| star.last = Instant::now());
                    }
                }
            };
            let pressed = used.clone();
            window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| pressed(phase, cx));
            window.on_mouse_event(move |_: &ScrollEvent, phase, _, cx| used(phase, cx));
        },
    )
    .absolute()
    .size_0()
}
