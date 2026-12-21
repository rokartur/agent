//! What the focus keeper decides, apart from X: given what happened to the windows of one toplevel, what to ask the server for.
//!
//! A window of the app is a tree (`tauri-runtime-cef`, `platform/linux/window.rs`):
//!
//! ```text
//! toplevel             GTK's, the one the window manager manages
//!   focus window       GTK's 1x1 window at -1,-1: where GTK puts the X input focus when the window manager offers it
//!   host               the runtime's X11 container for Chromium's windows
//!     browser          Chromium's own window, one for each webview of the window
//! ```
//!
//! Under a window manager GTK answers `WM_TAKE_FOCUS` by moving the focus to its focus window, a sibling of the host, so the
//! keys go to GTK and never to Chromium. This module says when the focus must move on to a browser window, and to which.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// An X window id.
pub type Window = u32;

/// How soon a focus on the toplevel itself is looked at again: GTK's own move to its focus window follows within milliseconds
/// (17 ms in the traces of openbox). A window manager that never asks GTK is told apart by this wait running out once, after
/// which the keeper answers such a focus at once.
pub const JUDGE_AFTER: Duration = Duration::from_millis(20);

/// More corrections than this within [`FIGHT_WINDOW`] mean something else takes the focus back each time.
const FIGHT_LIMIT: usize = 6;
const FIGHT_WINDOW: Duration = Duration::from_secs(1);
/// The keeper stands down this long after a fight, and for good after [`GIVE_UP_AFTER`] of them.
const STAND_DOWN: Duration = Duration::from_secs(3);
const GIVE_UP_AFTER: u32 = 3;

/// The detail of an X focus event, the same numbers in the core protocol and in XInput 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detail {
    Ancestor,
    Virtual,
    Inferior,
    Nonlinear,
    NonlinearVirtual,
    Pointer,
    PointerRoot,
    None,
}

impl Detail {
    pub fn from_code(code: u8) -> Option<Self> {
        Some(match code {
            0 => Self::Ancestor,
            1 => Self::Virtual,
            2 => Self::Inferior,
            3 => Self::Nonlinear,
            4 => Self::NonlinearVirtual,
            5 => Self::Pointer,
            6 => Self::PointerRoot,
            7 => Self::None,
            _ => return None,
        })
    }

    /// Whether the window the event names is itself the window that got (or lost) the focus, not one the change passed through
    /// or one the pointer is in. `Ancestor`: the focus moved to the window from an ancestor, `Inferior`: from a descendant,
    /// `Nonlinear`: from an unrelated window.
    fn is_the_window(self) -> bool {
        matches!(self, Self::Ancestor | Self::Inferior | Self::Nonlinear)
    }
}

/// The mode of an X focus event: normal changes, and those a keyboard grab makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Grab,
    Ungrab,
    WhileGrabbed,
    PassiveGrab,
    PassiveUngrab,
}

impl Mode {
    pub fn from_code(code: u8) -> Option<Self> {
        Some(match code {
            0 => Self::Normal,
            1 => Self::Grab,
            2 => Self::Ungrab,
            3 => Self::WhileGrabbed,
            4 => Self::PassiveGrab,
            5 => Self::PassiveUngrab,
            _ => return None,
        })
    }

    /// Whether a grab (a menu that has the keyboard, a drag) is what the event is about: whoever holds a grab has the keys.
    fn is_grab(self) -> bool {
        matches!(self, Self::Grab | Self::WhileGrabbed | Self::PassiveGrab)
    }
}

/// An X FocusIn event.
#[derive(Clone, Copy, Debug)]
pub struct FocusIn {
    pub window: Window,
    pub detail: Detail,
    pub mode: Mode,
    /// The server time of the event; a request made with it is ignored by the server if the focus changed since.
    pub time: u32,
    pub device: u16,
}

/// What to do about an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing.
    Leave,
    /// Put the focus of `device` on `window`. `time` is the server time of the event this answers, or 0 (current time).
    Give { window: Window, time: u32, device: u16 },
    /// The toplevel itself got the focus: ask who holds it after [`JUDGE_AFTER`] and call [`Keeper::judge`].
    Judge { time: u32, device: u16 },
    /// A window manager took the focus back each time: the keeper left the focus alone for [`STAND_DOWN`].
    StandDown,
    /// It happened again and again: the keeper stops for this window.
    GiveUp,
}

/// The state of one toplevel's keeper.
#[derive(Debug)]
pub struct Keeper {
    toplevel: Window,
    /// GTK's own windows of this toplevel: its focus windows.
    gtk: Vec<Window>,
    /// The browsers' windows that are on screen, oldest first.
    browsers: Vec<Window>,
    /// The browser window that last held the focus: the one the person was using.
    last: Option<Window>,
    given: VecDeque<Instant>,
    quiet_until: Option<Instant>,
    fights: u32,
    /// A focus on the toplevel is being waited out: GTK may still move it on to its focus window.
    waiting: bool,
    /// The wait ran out with the toplevel still holding the focus: under this window manager GTK is never asked to take it, so
    /// the next such focus is answered at once, without the wait.
    silent: bool,
}

impl Keeper {
    pub fn new(toplevel: Window) -> Self {
        Self { toplevel, gtk: Vec::new(), browsers: Vec::new(), last: None, given: VecDeque::new(), quiet_until: None, fights: 0, waiting: false, silent: false }
    }

    /// The windows found under the toplevel: GTK's focus windows and the browsers' windows that are viewable. `true` when a
    /// browser window is new, which is a reason to look at who holds the focus.
    pub fn set_tree(&mut self, gtk: Vec<Window>, browsers: Vec<Window>) -> bool {
        let appeared = browsers.iter().any(|window| !self.browsers.contains(window));
        self.gtk = gtk;
        self.browsers = browsers;
        if self.last.is_some_and(|last| !self.browsers.contains(&last)) {
            self.last = None;
        }
        appeared
    }

    pub fn toplevel(&self) -> Window {
        self.toplevel
    }

    /// Whether the window is one of GTK's own in this toplevel: the toplevel or a focus window.
    pub fn is_gtk(&self, window: Window) -> bool {
        window == self.toplevel || self.gtk.contains(&window)
    }

    /// The window that should have the keys: the browser the person used last, else the oldest on screen.
    fn target(&self) -> Option<Window> {
        self.last.filter(|last| self.browsers.contains(last)).or_else(|| self.browsers.first().copied())
    }

    /// An X FocusIn event on a window of this toplevel.
    pub fn focus_in(&mut self, event: FocusIn, now: Instant) -> Verdict {
        if event.mode.is_grab() || !event.detail.is_the_window() {
            return Verdict::Leave;
        }
        if self.browsers.contains(&event.window) {
            self.last = Some(event.window);
            return Verdict::Leave;
        }
        if event.window == self.toplevel {
            // The focus came from outside the window: the window manager activated it, and GTK may now answer by taking the
            // focus on to its own window. One that came from a window below (a browser window that went away or was hidden)
            // is no activation, and nothing is learned from it.
            let activated = event.detail != Detail::Inferior;
            if activated && self.silent {
                return self.give(event.time, event.device, now);
            }
            self.waiting = activated;
            return Verdict::Judge { time: event.time, device: event.device };
        }
        if self.gtk.contains(&event.window) {
            // GTK did answer: the wait is the way to go under this window manager.
            self.waiting = false;
            self.silent = false;
            return self.give(event.time, event.device, now);
        }
        Verdict::Leave
    }

    /// The answer to [`Verdict::Judge`]: `holder` is the window that has the focus after the wait, `time` the time of the event
    /// that asked. A toplevel that still holds it after the wait means GTK is not going to take it on.
    pub fn judge(&mut self, holder: Window, time: u32, device: u16, now: Instant) -> Verdict {
        if std::mem::take(&mut self.waiting) && holder == self.toplevel {
            self.silent = true;
        }
        self.settle(holder, time, device, now)
    }

    /// A look at who holds the focus with no event behind it: when the keeper starts, or a browser window has just appeared. There
    /// is no time to answer, so the request is made at the current time (0), and nothing is learned from it. An older time would
    /// not do: a window manager that asks for the focus again when it already holds it (no event, but the server's time for the
    /// last change moves on) would make the server drop the request. The cost of the current time is that the server's time for
    /// the last change is ahead of what a window manager has seen, which `focus::apply` makes up for by telling it the time.
    pub fn look(&mut self, holder: Window, device: u16, now: Instant) -> Verdict {
        self.settle(holder, 0, device, now)
    }

    fn settle(&mut self, holder: Window, time: u32, device: u16, now: Instant) -> Verdict {
        if self.is_gtk(holder) {
            return self.give(time, device, now);
        }
        if self.browsers.contains(&holder) {
            self.last = Some(holder);
        }
        Verdict::Leave
    }

    fn give(&mut self, time: u32, device: u16, now: Instant) -> Verdict {
        let Some(window) = self.target() else { return Verdict::Leave };
        if self.quiet_until.is_some_and(|until| now < until) {
            return Verdict::Leave;
        }
        while self.given.front().is_some_and(|at| now.duration_since(*at) >= FIGHT_WINDOW) {
            self.given.pop_front();
        }
        if self.given.len() >= FIGHT_LIMIT {
            self.given.clear();
            self.fights += 1;
            if self.fights >= GIVE_UP_AFTER {
                return Verdict::GiveUp;
            }
            self.quiet_until = Some(now + STAND_DOWN);
            return Verdict::StandDown;
        }
        self.given.push_back(now);
        Verdict::Give { window, time, device }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOP: Window = 0x600008;
    const GTK_FOCUS: Window = 0x600009;
    const BROWSER: Window = 0xe00002;
    const BROWSER_2: Window = 0xe00010;
    const OTHER: Window = 0x400001;

    fn keeper() -> Keeper {
        let mut keeper = Keeper::new(TOP);
        assert!(keeper.set_tree(vec![GTK_FOCUS], vec![BROWSER]));
        keeper
    }

    fn focus_in(window: Window, detail: Detail, time: u32) -> FocusIn {
        FocusIn { window, detail, mode: Mode::Normal, time, device: 3 }
    }

    #[test]
    fn gtk_taking_the_focus_hands_it_to_the_browser_at_the_time_of_the_event() {
        let mut keeper = keeper();
        // What the window manager and GTK did in the traces: the toplevel, then GTK's focus window.
        assert_eq!(keeper.focus_in(focus_in(GTK_FOCUS, Detail::Ancestor, 15_190_401), Instant::now()), Verdict::Give { window: BROWSER, time: 15_190_401, device: 3 });
    }

    #[test]
    fn the_toplevel_getting_the_focus_is_judged_later() {
        let mut keeper = keeper();
        let now = Instant::now();
        for detail in [Detail::Ancestor, Detail::Inferior, Detail::Nonlinear] {
            assert_eq!(keeper.focus_in(focus_in(TOP, detail, 7), now), Verdict::Judge { time: 7, device: 3 });
        }
        // Still held by GTK after the wait: now the browser gets it.
        assert_eq!(keeper.judge(GTK_FOCUS, 7, 3, now), Verdict::Give { window: BROWSER, time: 7, device: 3 });
        assert_eq!(keeper.judge(TOP, 7, 3, now), Verdict::Give { window: BROWSER, time: 7, device: 3 });
        // GTK's move on to its focus window was answered already, the browser holds it: nothing to do.
        assert_eq!(keeper.judge(BROWSER, 7, 3, now), Verdict::Leave);
        // Another application took it in the meantime.
        assert_eq!(keeper.judge(OTHER, 7, 3, now), Verdict::Leave);
    }

    #[test]
    fn a_window_manager_that_never_asks_gtk_is_answered_at_once_after_the_first_time() {
        let mut keeper = keeper();
        let start = Instant::now();
        // The first activation: the toplevel keeps the focus for the whole wait, so GTK is not going to move it.
        assert_eq!(keeper.focus_in(focus_in(TOP, Detail::Nonlinear, 5), start), Verdict::Judge { time: 5, device: 3 });
        assert_eq!(keeper.judge(TOP, 5, 3, start), Verdict::Give { window: BROWSER, time: 5, device: 3 });
        // The next ones are answered with no wait.
        assert_eq!(keeper.focus_in(focus_in(TOP, Detail::Nonlinear, 9), start + Duration::from_secs(2)), Verdict::Give { window: BROWSER, time: 9, device: 3 });
        assert_eq!(keeper.focus_in(focus_in(TOP, Detail::Ancestor, 11), start + Duration::from_secs(4)), Verdict::Give { window: BROWSER, time: 11, device: 3 });
        // GTK does answer after all (another window manager, or a slow moment): the wait comes back.
        assert_eq!(keeper.focus_in(focus_in(GTK_FOCUS, Detail::Ancestor, 12), start + Duration::from_secs(6)), Verdict::Give { window: BROWSER, time: 12, device: 3 });
        assert_eq!(keeper.focus_in(focus_in(TOP, Detail::Nonlinear, 14), start + Duration::from_secs(8)), Verdict::Judge { time: 14, device: 3 });
    }

    #[test]
    fn only_an_activation_that_the_toplevel_kept_is_learned_from() {
        let now = Instant::now();
        // The focus returning from a window below is no activation: it is judged, and it teaches nothing.
        let mut keeper = keeper();
        assert_eq!(keeper.focus_in(focus_in(TOP, Detail::Inferior, 3), now), Verdict::Judge { time: 3, device: 3 });
        assert!(matches!(keeper.judge(TOP, 3, 3, now), Verdict::Give { .. }));
        assert_eq!(keeper.focus_in(focus_in(TOP, Detail::Nonlinear, 4), now + Duration::from_secs(2)), Verdict::Judge { time: 4, device: 3 });
        // Another application took the focus during the wait: nothing learned either.
        assert_eq!(keeper.judge(OTHER, 4, 3, now), Verdict::Leave);
        assert_eq!(keeper.focus_in(focus_in(TOP, Detail::Nonlinear, 6), now + Duration::from_secs(4)), Verdict::Judge { time: 6, device: 3 });
        // A look with no event behind it (a browser window just appeared) is not the end of a wait, and teaches nothing: the toplevel
        // holding the focus then may be GTK about to move it on. It is answered at the current time.
        assert_eq!(keeper.look(TOP, 3, now + Duration::from_secs(5)), Verdict::Give { window: BROWSER, time: 0, device: 3 });
        assert_eq!(keeper.focus_in(focus_in(TOP, Detail::Nonlinear, 8), now + Duration::from_secs(6)), Verdict::Judge { time: 8, device: 3 });
        // Once it is learned, the way back from a window below still waits.
        let mut keeper = keeper_silent(now);
        assert_eq!(keeper.focus_in(focus_in(TOP, Detail::Inferior, 3), now + Duration::from_secs(2)), Verdict::Judge { time: 3, device: 3 });
    }

    #[test]
    fn a_look_does_not_end_the_wait_it_happens_in() {
        let mut keeper = keeper();
        let now = Instant::now();
        assert_eq!(keeper.focus_in(focus_in(TOP, Detail::Nonlinear, 1), now), Verdict::Judge { time: 1, device: 3 });
        // A browser window appears while the keeper waits, and the look finds the toplevel holding the focus.
        assert!(matches!(keeper.look(TOP, 3, now), Verdict::Give { .. }));
        // The wait then runs out as it was meant to.
        assert!(matches!(keeper.judge(TOP, 1, 3, now), Verdict::Give { .. }));
        assert!(matches!(keeper.focus_in(focus_in(TOP, Detail::Nonlinear, 2), now + Duration::from_secs(2)), Verdict::Give { .. }));
    }

    /// A keeper that has seen the toplevel keep the focus once.
    fn keeper_silent(now: Instant) -> Keeper {
        let mut keeper = keeper();
        assert_eq!(keeper.focus_in(focus_in(TOP, Detail::Nonlinear, 1), now), Verdict::Judge { time: 1, device: 3 });
        assert!(matches!(keeper.judge(TOP, 1, 3, now), Verdict::Give { .. }));
        keeper
    }

    #[test]
    fn events_that_are_not_about_the_window_getting_the_focus_are_left_alone() {
        let mut keeper = keeper();
        let now = Instant::now();
        // Windows the change passed through, and the pointer's windows: the focus is not theirs.
        for detail in [Detail::Virtual, Detail::NonlinearVirtual, Detail::Pointer, Detail::PointerRoot, Detail::None] {
            assert_eq!(keeper.focus_in(focus_in(GTK_FOCUS, detail, 1), now), Verdict::Leave, "{detail:?}");
            assert_eq!(keeper.focus_in(focus_in(TOP, detail, 1), now), Verdict::Leave, "{detail:?}");
        }
        // A window of someone else.
        assert_eq!(keeper.focus_in(focus_in(OTHER, Detail::Nonlinear, 1), now), Verdict::Leave);
    }

    #[test]
    fn a_grab_keeps_the_keys_with_its_owner() {
        let mut keeper = keeper();
        let now = Instant::now();
        // A GTK menu holds the keyboard: the focus events it makes are not a reason to move anything.
        for mode in [Mode::Grab, Mode::WhileGrabbed, Mode::PassiveGrab] {
            let event = FocusIn { window: GTK_FOCUS, detail: Detail::Nonlinear, mode, time: 1, device: 3 };
            assert_eq!(keeper.focus_in(event, now), Verdict::Leave, "{mode:?}");
        }
        // When it lets go, the focus window it left the keyboard on is GTK's: the browser takes it.
        for mode in [Mode::Ungrab, Mode::PassiveUngrab] {
            let event = FocusIn { window: GTK_FOCUS, detail: Detail::Nonlinear, mode, time: 9, device: 3 };
            assert_eq!(keeper.focus_in(event, now), Verdict::Give { window: BROWSER, time: 9, device: 3 }, "{mode:?}");
        }
    }

    #[test]
    fn a_browser_holding_the_focus_is_remembered_and_wins_the_next_time() {
        let mut keeper = Keeper::new(TOP);
        assert!(keeper.set_tree(vec![GTK_FOCUS], vec![BROWSER, BROWSER_2]));
        let now = Instant::now();
        // With no history the oldest browser window is the one.
        assert_eq!(keeper.focus_in(focus_in(GTK_FOCUS, Detail::Ancestor, 1), now), Verdict::Give { window: BROWSER, time: 1, device: 3 });
        // The person goes to the second webview (a click, or the app's own set_focus).
        assert_eq!(keeper.focus_in(focus_in(BROWSER_2, Detail::Nonlinear, 2), now), Verdict::Leave);
        assert_eq!(keeper.focus_in(focus_in(GTK_FOCUS, Detail::Ancestor, 3), now), Verdict::Give { window: BROWSER_2, time: 3, device: 3 });
        // That webview goes away: back to the oldest.
        assert!(!keeper.set_tree(vec![GTK_FOCUS], vec![BROWSER]));
        assert_eq!(keeper.focus_in(focus_in(GTK_FOCUS, Detail::Ancestor, 4), now), Verdict::Give { window: BROWSER, time: 4, device: 3 });
    }

    #[test]
    fn no_browser_window_means_nothing_to_give() {
        let mut keeper = Keeper::new(TOP);
        assert!(!keeper.set_tree(vec![GTK_FOCUS], vec![]));
        assert_eq!(keeper.focus_in(focus_in(GTK_FOCUS, Detail::Ancestor, 1), Instant::now()), Verdict::Leave);
        // The browser appears: a look with no event behind it finds GTK holding the focus, and gives it.
        assert!(keeper.set_tree(vec![GTK_FOCUS], vec![BROWSER]));
        // The same tree again is not news.
        assert!(!keeper.set_tree(vec![GTK_FOCUS], vec![BROWSER]));
        assert_eq!(keeper.look(GTK_FOCUS, 3, Instant::now()), Verdict::Give { window: BROWSER, time: 0, device: 3 });
    }

    #[test]
    fn a_look_asks_at_the_current_time_whichever_of_gtks_windows_holds_the_focus_and_whatever_it_saw_before() {
        let now = Instant::now();
        // GTK's focus window holds the focus: a window manager that asks GTK took it a moment ago. The toplevel holds it: one that
        // never asks (i3). There is no event of the keeper's to answer.
        assert_eq!(keeper().look(GTK_FOCUS, 3, now), Verdict::Give { window: BROWSER, time: 0, device: 3 });
        assert_eq!(keeper().look(TOP, 3, now), Verdict::Give { window: BROWSER, time: 0, device: 3 });
        // Events it saw before change nothing: the one that holds the focus now may have been asked for since, with no event.
        let mut seen = keeper();
        assert!(matches!(seen.focus_in(focus_in(GTK_FOCUS, Detail::Ancestor, 40), now), Verdict::Give { time: 40, .. }));
        assert_eq!(seen.look(TOP, 3, now), Verdict::Give { window: BROWSER, time: 0, device: 3 });
        // A browser window that holds it is remembered, and another application's window is nothing to answer.
        let mut keeper = keeper();
        assert_eq!(keeper.look(BROWSER, 3, now), Verdict::Leave);
        assert_eq!(keeper.look(OTHER, 3, now), Verdict::Leave);
    }

    #[test]
    fn a_window_manager_that_takes_the_focus_back_gets_a_pause_and_then_no_more_gifts() {
        let mut keeper = keeper();
        let start = Instant::now();
        let at = |keeper: &mut Keeper, millis: u64| keeper.focus_in(focus_in(GTK_FOCUS, Detail::Ancestor, 1), start + Duration::from_millis(millis));
        for step in 0..FIGHT_LIMIT as u64 {
            assert!(matches!(at(&mut keeper, step * 10), Verdict::Give { .. }), "gift {step}");
        }
        assert_eq!(at(&mut keeper, 100), Verdict::StandDown);
        // Quiet for the pause.
        assert_eq!(at(&mut keeper, 1_000), Verdict::Leave);
        assert_eq!(at(&mut keeper, 2_900), Verdict::Leave);
        // After it, it starts again, and a second fight is a second pause.
        for step in 0..FIGHT_LIMIT as u64 {
            assert!(matches!(at(&mut keeper, 3_200 + step * 10), Verdict::Give { .. }), "gift {step} after the pause");
        }
        assert_eq!(at(&mut keeper, 3_300), Verdict::StandDown);
        for step in 0..FIGHT_LIMIT as u64 {
            assert!(matches!(at(&mut keeper, 6_400 + step * 10), Verdict::Give { .. }));
        }
        assert_eq!(at(&mut keeper, 6_500), Verdict::GiveUp);
    }

    #[test]
    fn slow_changes_are_not_a_fight() {
        let mut keeper = keeper();
        let start = Instant::now();
        // An activation every 300 ms for a minute never reaches the limit.
        for step in 0..200u64 {
            let event = focus_in(GTK_FOCUS, Detail::Ancestor, 1);
            assert!(matches!(keeper.focus_in(event, start + Duration::from_millis(step * 300)), Verdict::Give { .. }), "step {step}");
        }
    }

    #[test]
    fn codes_map_to_the_protocol_names() {
        assert_eq!(Detail::from_code(0), Some(Detail::Ancestor));
        assert_eq!(Detail::from_code(3), Some(Detail::Nonlinear));
        assert_eq!(Detail::from_code(7), Some(Detail::None));
        assert_eq!(Detail::from_code(8), None);
        assert_eq!(Mode::from_code(0), Some(Mode::Normal));
        assert_eq!(Mode::from_code(2), Some(Mode::Ungrab));
        assert_eq!(Mode::from_code(6), None);
    }
}
