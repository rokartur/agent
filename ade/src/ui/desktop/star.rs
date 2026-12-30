//! The GitHub star prompt, after T3 Code's GitHubStarPrompt (`onboarding-star.tsx`): after more than five sent prompts it
//! waits for 30 seconds without input in the focused window and asks once per run to star Agent's own repository. The star
//! goes through the GitHub CLI's sign-in, and the repository's page opens when that cannot star. Any way of closing the
//! prompt dismisses it for good, in every window: Agent records it (`onboarding.json`). The toast takes no focus, so it
//! never interrupts typing.

use std::rc::Rc;
use std::time::{Duration, Instant};

use ade_host::onboarding::{StarAction, StarOutcome, onboarding_star, onboarding_state};
use gpui_kit::{AnyWindowHandle, App, Global, SharedString, Task, Window};

use crate::i18n::tr;
use crate::ui::kit::toast_stack::{self, Stays, Toast, show};
use crate::{host, storage};

/// Where the prompt keeps its count and a dismissal: separate keys, so a count never undoes a dismissal.
const SENT: &str = "agent:github-star-prompt:sent";
const DISMISSED: &str = "agent:github-star-prompt:dismissed";
/// The prompt asks once more than this many prompts were sent.
const PROMPTS_BEFORE_ASKING: u64 = 5;
/// How long the focused window goes without input before the prompt asks.
const IDLE: Duration = Duration::from_secs(30);
const TOAST: &str = "github-star-prompt";
const THANKS: Duration = Duration::from_secs(5);

/// What the prompt reads and does; tests give fakes.
trait Ask {
    /// Whether Agent recorded a dismissal, which all windows share; None when it cannot say.
    fn stored(&self, cx: &mut App) -> Task<Option<bool>>;
    /// Whether the GitHub CLI's account starred Agent already; None when it cannot tell.
    fn starred(&self, cx: &mut App) -> Task<Option<bool>>;
    /// Ends once the focused window went a while without input.
    fn idle(&self, cx: &mut App) -> Task<()>;
    /// Shows the prompt; false when nothing can show it now.
    fn show(&self, cx: &mut App) -> bool;
}

#[derive(Default)]
struct Star {
    shown: bool,
    asking: bool,
    dismissed: bool,
    /// The last input in any window of the app.
    touched: Option<Instant>,
}

impl Global for Star {}

fn is_dismissed(cx: &App) -> bool {
    storage::get(DISMISSED, cx).is_some_and(|kept| kept == "true")
}

fn dismiss_here(cx: &mut App) {
    cx.default_global::<Star>().dismissed = true;
    storage::set(DISMISSED, "true", cx);
}

/// Every check after the count reads the latest answer: another window can dismiss meanwhile.
async fn may_ask(ask: &dyn Ask, cx: &mut gpui_kit::AsyncApp) -> bool {
    if cx.update(|cx| is_dismissed(cx)) {
        return false;
    }
    let stored = cx.update(|cx| ask.stored(cx)).await;
    if stored == Some(true) {
        cx.update(dismiss_here);
    }
    stored == Some(false)
}

/// Counts a sent prompt, and asks for a star when its time comes. The composer calls it after each prompt it sent, but not
/// for a session that keeps no record.
pub fn record_prompt_sent(window: &Window, cx: &mut App) {
    record(Rc::new(Real(window.window_handle())), cx).detach();
}

fn record(ask: Rc<dyn Ask>, cx: &mut App) -> Task<()> {
    let star = cx.default_global::<Star>();
    let (shown, asking, dismissed) = (star.shown, star.asking, star.dismissed);
    if asking || is_dismissed(cx) {
        return Task::ready(());
    }
    if shown {
        // It asks once per run. A dismissal of this run comes back to where the prompt keeps it.
        if dismissed {
            dismiss_here(cx);
        }
        return Task::ready(());
    }
    let sent = storage::get(SENT, cx).and_then(|sent| sent.parse::<u64>().ok()).unwrap_or(0) + 1;
    storage::set(SENT, sent.to_string(), cx);
    if sent <= PROMPTS_BEFORE_ASKING {
        return Task::ready(());
    }
    cx.global_mut::<Star>().asking = true;
    cx.spawn(async move |cx| {
        let shown = async {
            if !may_ask(&*ask, cx).await {
                return false;
            }
            match cx.update(|cx| ask.starred(cx)).await {
                Some(false) => {}
                Some(true) => {
                    cx.update(dismiss_here);
                    return false;
                }
                None => return false,
            }
            cx.update(|cx| ask.idle(cx)).await;
            may_ask(&*ask, cx).await && cx.update(|cx| ask.show(cx))
        }
        .await;
        cx.update(|cx| {
            let star = cx.global_mut::<Star>();
            (star.asking, star.shown) = (false, shown);
        });
    })
}

/// Notes an input in some window: the wait starts over. Input inside another app or a web page never reaches it; the next
/// one that does restarts the wait.
pub fn touched(cx: &mut App) {
    let now = cx.background_executor().now();
    cx.default_global::<Star>().touched = Some(now);
}

struct Real(AnyWindowHandle);

fn starring(action: StarAction, cx: &App) -> Task<Result<StarOutcome, String>> {
    host::call(move |app| onboarding_star(app, action), cx)
}

impl Ask for Real {
    fn stored(&self, cx: &mut App) -> Task<Option<bool>> {
        let state = host::blocking(onboarding_state, cx);
        cx.spawn(async move |_| state.await.ok().map(|state| state.star_dismissed))
    }

    fn starred(&self, cx: &mut App) -> Task<Option<bool>> {
        let checked = starring(StarAction::Check, cx);
        cx.spawn(async move |_| checked.await.ok().map(|outcome| outcome.starred))
    }

    fn idle(&self, cx: &mut App) -> Task<()> {
        touched(cx);
        let window = self.0;
        cx.spawn(async move |cx| {
            loop {
                let left = cx.update(|cx| {
                    let since = cx.global::<Star>().touched.map_or(IDLE, |at| cx.background_executor().now() - at);
                    // One that a test drives never is in front.
                    let active = window.update(cx, |_, window, _| window.is_window_active() || window.is_inspected()).unwrap_or(false);
                    // A window out of focus is looked at again a full wait later.
                    if active { IDLE.saturating_sub(since) } else { IDLE }
                });
                if left.is_zero() {
                    return;
                }
                cx.background_executor().timer(left).await;
            }
        })
    }

    fn show(&self, cx: &mut App) -> bool {
        self.0.update(cx, |_, window, cx| ask(window, cx)).is_ok()
    }
}

/// The prompt itself.
pub fn ask(window: &mut Window, cx: &mut App) {
    let toast = Toast::info(tr("Enjoying Agent?", cx)).description(tr("Give us a star on GitHub to let us know!", cx)).action(tr("Star on GitHub", cx), star).dismiss(tr("Dismiss", cx));
    show(asking(toast), window, cx);
}

/// Closing the prompt by any way, while it asks or stars, dismisses it for good, as T3 Code's `onClose` does.
fn asking(toast: Toast) -> Toast {
    toast.id(TOAST).stays(Stays::UntilClosed).on_close(|_, _, cx| {
        dismiss_here(cx);
        starring(StarAction::Dismiss, cx).detach();
    })
}

fn star(_: &SharedString, window: &mut Window, cx: &mut App) {
    // The same toast stays after its button and shows the work under way.
    show(asking(Toast::loading(tr("Starring…", cx))), window, cx);
    let starred = starring(StarAction::Star, cx);
    window
        .spawn(cx, async move |cx| {
            let starred = starred.await;
            let _ = cx.update(|window, cx| {
                if !toast_stack::shows(TOAST, window, cx) {
                    return;
                }
                let error = match starred {
                    Ok(outcome) => {
                        dismiss_here(cx);
                        if outcome.starred {
                            let thanks = Toast::success(tr("Thanks for the star!", cx)).description(tr("It really helps Agent grow.", cx));
                            show(thanks.id(TOAST).stays(Stays::For(THANKS)), window, cx);
                        } else {
                            // The repository's page opened in the browser instead.
                            toast_stack::dismiss(TOAST, window, cx);
                        }
                        return;
                    }
                    Err(error) => error,
                };
                show(asking(Toast::info(tr("Could not star Agent", cx)).description(error).action(tr("Try again", cx), star)), window, cx);
            });
        })
        .detach();
}

/// Agent's record says the prompt was dismissed, in another window or an earlier run: it goes from this one.
pub fn dismissed_elsewhere(window: &mut Window, cx: &mut App) {
    dismiss_here(cx);
    toast_stack::dismiss(TOAST, window, cx);
}
