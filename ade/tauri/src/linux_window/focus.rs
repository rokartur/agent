//! L-01, tauri-apps/tauri#16251 and #16351: under a window manager the keyboard never reaches the page.
//!
//! GTK answers the window manager's `WM_TAKE_FOCUS` by moving the X input focus to its own 1x1 focus window, a sibling of the
//! host that holds Chromium's windows, so a key goes to GTK and is lost (the trace is in `plans/ade-t3-evidence/linux-window.md`).
//! Without a window manager the focus is PointerRoot and the key follows the pointer into Chromium's window, which hides it.
//!
//! The keeper is one thread and one X connection for each toplevel. It listens to the XInput 2 focus events of the toplevel and
//! the windows below it, and when GTK has just taken the focus it puts it on Chromium's window, with the server time of the
//! event it answers, so the server drops the request if anything else (another application, the person) took the focus since.
//!
//! What it does not do: it selects no key events and grabs nothing, it never touches a window outside the toplevel's own tree,
//! and it gives the focus only when a window of that tree has just got it, so another application's focus stays where it is.
//!
//! It also keeps the app's own page under the browser tabs (see [`keep_shell_below`]).
//!
//! One thing it does besides: after each time it gives the focus it tells the window manager what time it is (see [`apply`]).

use std::collections::HashSet;
use std::error::Error;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::errors::{ConnectionError, ReplyError};
use x11rb::protocol::Event;
use x11rb::protocol::xinput::{self, ConnectionExt as _, Device, XIEventMask};
use x11rb::protocol::xproto::{Atom, AtomEnum, ChangeWindowAttributesAux, ConfigureWindowAux, ConnectionExt as _, EventMask, MapState, PropMode, StackMode, WindowClass};
use x11rb::rust_connection::RustConnection;

use super::policy::{Detail, FocusIn, JUDGE_AFTER, Keeper, Mode, Verdict, Window};

/// The first master keyboard of the X server, when it cannot be asked.
const DEFAULT_KEYBOARD: u16 = 3;

/// The property of the toplevel that [`apply`] appends nothing to, to make an event with the server's time.
const CLOCK_PROPERTY: &[u8] = b"_ADE_LINUX_WINDOW_CLOCK";

/// `ADE_LINUX_WINDOW_TRACE=1` prints each focus event the keeper answers and what it did about it: for finding out what a window
/// manager does with the focus, and for bug reports.
fn tracing() -> bool {
    static TRACE: OnceLock<bool> = OnceLock::new();
    *TRACE.get_or_init(|| std::env::var_os("ADE_LINUX_WINDOW_TRACE").is_some_and(|value| value != "0"))
}

/// Starts the keeper of a toplevel, once: a second call for the same window does nothing. The thread ends with the window.
pub fn attach(toplevel: Window) {
    static ATTACHED: OnceLock<Mutex<HashSet<Window>>> = OnceLock::new();
    let attached = ATTACHED.get_or_init(Default::default);
    if !attached.lock().unwrap_or_else(PoisonError::into_inner).insert(toplevel) {
        return;
    }
    let spawned = std::thread::Builder::new().name("ade-focus-keeper".into()).spawn(move || {
        if let Err(error) = run(toplevel) {
            eprintln!("ade: linux window: the keyboard focus of window {toplevel:#x} is left to the window manager: {error}");
        }
        ATTACHED.get_or_init(Default::default).lock().unwrap_or_else(PoisonError::into_inner).remove(&toplevel);
    });
    if let Err(error) = spawned {
        attached.lock().unwrap_or_else(PoisonError::into_inner).remove(&toplevel);
        eprintln!("ade: linux window: no thread for the keyboard focus of window {toplevel:#x}: {error}");
    }
}

/// Runs the keeper of one toplevel until the window is destroyed, the X connection ends, or the keeper gives up.
pub(super) fn run(toplevel: Window) -> Result<(), Box<dyn Error>> {
    let (conn, _) = RustConnection::connect(None)?;
    // XInput 2 is what gives the focus events their server time. Without it there is no safe way to answer one.
    conn.xinput_xi_query_version(2, 0)?.reply()?;
    let device = master_keyboard(&conn).unwrap_or(DEFAULT_KEYBOARD);
    let clock = conn.intern_atom(false, CLOCK_PROPERTY)?.reply()?.atom;
    let mut keeper = Keeper::new(toplevel);
    // Some window managers finish mapping the popup before our subscriptions arrive,
    // while the first tree snapshot still has no viewable Chromium child. Reconcile
    // startup only, on this window's worker. Once mapped, the event loop blocks normally.
    for delay_ms in [0, 20, 40, 80, 160, 320, 640] {
        if delay_ms != 0 {
            std::thread::sleep(Duration::from_millis(delay_ms));
        }
        if rescan(&conn, &mut keeper, toplevel)? {
            break;
        }
    }
    eprintln!("ade: linux window: keeping the keyboard focus of window {toplevel:#x} on Chromium's window");
    // The window may be opened while the person is already in it: GTK may hold the focus now.
    look(&conn, &mut keeper, device, clock, None)?;

    let mut judge: Option<(Instant, u32, u16)> = None;
    loop {
        let Some(event) = next_event(&conn, judge.map(|(at, ..)| at))? else {
            if let Some((_, time, device)) = judge.take()
                && !look(&conn, &mut keeper, device, clock, Some(time))?
            {
                return Ok(());
            }
            continue;
        };
        match event {
            Event::XinputFocusIn(event) => {
                let (Some(detail), Some(mode)) = (Detail::from_code(event.detail.into()), Mode::from_code(event.mode.into())) else { continue };
                let verdict = keeper.focus_in(FocusIn { window: event.event, detail, mode, time: event.time, device: event.deviceid }, Instant::now());
                if tracing() {
                    eprintln!("ade: linux window: {toplevel:#x}: focus in {:#x} {detail:?} {mode:?} at {} -> {verdict:?}", event.event, event.time);
                }
                match verdict {
                    Verdict::Judge { time, device } => judge = Some((Instant::now() + JUDGE_AFTER, time, device)),
                    verdict => {
                        if matches!(verdict, Verdict::Give { .. }) {
                            judge = None;
                        }
                        if !apply(&conn, verdict, toplevel, clock)? {
                            return Ok(());
                        }
                    }
                }
            }
            Event::DestroyNotify(event) if event.window == toplevel => return Ok(()),
            // A resize of the app's page while it is the lowest one, which is each step of a window's resize, asks nothing.
            Event::ConfigureNotify(event) if event.event != toplevel && event.above_sibling != x11rb::NONE => keep_shell_below(&conn, event.event)?,
            Event::Error(error) if tracing() => eprintln!("ade: linux window: {toplevel:#x}: the X server answered a request with an error: {error:?}"),
            tree_event @ (Event::CreateNotify(_) | Event::DestroyNotify(_) | Event::ReparentNotify(_) | Event::MapNotify(_) | Event::UnmapNotify(_) | Event::VisibilityNotify(_)) => {
                if tracing() {
                    eprintln!("ade: linux window: {toplevel:#x}: {}", describe(&tree_event));
                }
                let appeared = rescan(&conn, &mut keeper, toplevel)?;
                if appeared && !look(&conn, &mut keeper, device, clock, None)? {
                    return Ok(());
                }
            }
            _ => {}
        }
    }
}

/// What a structure event of the toplevel's tree says, for the trace.
fn describe(event: &Event) -> String {
    match event {
        Event::CreateNotify(event) => format!("window {:#x} created in {:#x}", event.window, event.parent),
        Event::DestroyNotify(event) => format!("window {:#x} destroyed", event.window),
        Event::ReparentNotify(event) => format!("window {:#x} moved into {:#x}", event.window, event.parent),
        Event::VisibilityNotify(event) => format!("window {:#x} visibility changed", event.window),
        Event::MapNotify(event) => format!("window {:#x} mapped", event.window),
        Event::UnmapNotify(event) => format!("window {:#x} unmapped", event.window),
        _ => String::new(),
    }
}

/// The next event, or `None` once `deadline` has passed. Without a deadline it waits as long as it takes: an idle app costs nothing.
fn next_event(conn: &RustConnection, deadline: Option<Instant>) -> Result<Option<Event>, ConnectionError> {
    let Some(deadline) = deadline else { return conn.wait_for_event().map(Some) };
    loop {
        if let Some(event) = conn.poll_for_event()? {
            return Ok(Some(event));
        }
        let now = Instant::now();
        if now >= deadline {
            return Ok(None);
        }
        std::thread::sleep((deadline - now).min(Duration::from_millis(5)));
    }
}

/// Asks who holds the focus now and answers it as the keeper says: [`Keeper::judge`] for the end of a wait that began with the
/// focus event of server time `time`, [`Keeper::look`] when there is no event behind it. `false` when the keeper gave up.
fn look(conn: &RustConnection, keeper: &mut Keeper, device: u16, clock: Atom, time: Option<u32>) -> Result<bool, Box<dyn Error>> {
    let holder = conn.xinput_xi_get_focus(device)?.reply()?.focus;
    let now = Instant::now();
    let verdict = match time {
        Some(time) => keeper.judge(holder, time, device, now),
        None => keeper.look(holder, device, now),
    };
    if tracing() {
        eprintln!("ade: linux window: {:#x}: look ({}), holder {holder:#x} -> {verdict:?}", keeper.toplevel(), if time.is_some() { "after the wait" } else { "no event" });
    }
    Ok(apply(conn, verdict, keeper.toplevel(), clock)?)
}

/// Does what the verdict says. `false` when the keeper gave up.
///
/// A focus given is followed by an empty append to a property of the toplevel. The server keeps the time of the request that last
/// moved the focus and ignores every request made with an earlier one, and the keeper's own is as late as the event it answers. A
/// window manager makes its requests with the time of the last event it saw (i3 does, and a transient dialog it focuses a moment
/// later is ignored when nothing it saw is as late: the dialog gets no keys). An append is a property event with the server's time,
/// which the window manager selected on the toplevel, so what it sees next is later than the keeper's request, as if the window
/// manager had itself seen the focus move. The property is the app's own and stays empty.
fn apply(conn: &RustConnection, verdict: Verdict, toplevel: Window, clock: Atom) -> Result<bool, ConnectionError> {
    match verdict {
        Verdict::Give { window, time, device } => {
            conn.xinput_xi_set_focus(window, time, device)?;
            conn.change_property(PropMode::APPEND, toplevel, clock, AtomEnum::CARDINAL, 32, 0, &[])?;
            conn.flush()?;
        }
        Verdict::StandDown => eprintln!("ade: linux window: something takes the keyboard focus back each time, the keeper waits a few seconds"),
        Verdict::GiveUp => {
            eprintln!("ade: linux window: something keeps taking the keyboard focus back, the keeper stops for window {toplevel:#x}");
            return Ok(false);
        }
        Verdict::Leave | Verdict::Judge { .. } => {}
    }
    Ok(true)
}

/// The first master keyboard: the device whose focus the core requests of GTK and the window manager change.
fn master_keyboard(conn: &RustConnection) -> Option<u16> {
    let devices = conn.xinput_xi_query_device(Device::ALL_MASTER).ok()?.reply().ok()?;
    devices.infos.iter().find(|info| info.type_ == xinput::DeviceType::MASTER_KEYBOARD).map(|info| info.deviceid)
}

/// What a scan wants to know of a window.
struct Info {
    viewable: bool,
    input_output: bool,
    tiny: bool,
}

fn info(conn: &RustConnection, window: Window) -> Result<Option<Info>, ConnectionError> {
    let attributes = conn.get_window_attributes(window)?;
    let geometry = conn.get_geometry(window)?;
    match (attributes.reply(), geometry.reply()) {
        (Ok(attributes), Ok(geometry)) => {
            Ok(Some(Info { viewable: attributes.map_state == MapState::VIEWABLE, input_output: attributes.class == WindowClass::INPUT_OUTPUT, tiny: geometry.width <= 2 && geometry.height <= 2 }))
        }
        (Err(ReplyError::ConnectionError(error)), _) | (_, Err(ReplyError::ConnectionError(error))) => Err(error),
        // The window is gone: the structure events that follow say so.
        _ => Ok(None),
    }
}

/// The children of a window. A window that is gone has none: the structure events that follow say so, and the toplevel's own
/// destruction ends the keeper.
fn children(conn: &RustConnection, window: Window) -> Result<Vec<Window>, ConnectionError> {
    match conn.query_tree(window)?.reply() {
        Ok(tree) => Ok(tree.children),
        Err(ReplyError::ConnectionError(error)) => Err(error),
        Err(ReplyError::X11Error(_)) => Ok(Vec::new()),
    }
}

/// Before the first webview there are only GTK's tiny focus child and the
/// runtime's content host. Confirm the latter exists on the server, without
/// waiting for the window manager to make the frame visible.
pub(super) fn wait_for_host(toplevel: Window) -> Result<(), Box<dyn Error>> {
    let (conn, _) = RustConnection::connect(None)?;
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        for child in conn.query_tree(toplevel)?.reply()?.children {
            if info(&conn, child)?.is_some_and(|candidate| candidate.input_output && !candidate.tiny) {
                return Ok(());
            }
        }
        if Instant::now() >= deadline {
            return Err("The browser host did not appear.".into());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Puts the app's own page under the browser tabs of `host`. Chromium raises its window when it first gets the activation, over
/// the tabs, which are its siblings: the tab is then covered, takes no pointer and tells its page it is hidden. The app's page
/// is the one that fills the host. It may be raised before or after a tab is placed, so placing a tab cannot settle it.
fn keep_shell_below(conn: &RustConnection, host: Window) -> Result<(), ConnectionError> {
    let area = |window: Window| -> Result<Option<(i16, i16, u16, u16)>, ConnectionError> {
        match conn.get_geometry(window)?.reply() {
            Ok(at) => Ok(Some((at.x, at.y, at.width, at.height))),
            Err(ReplyError::ConnectionError(error)) => Err(error),
            Err(ReplyError::X11Error(_)) => Ok(None),
        }
    };
    let Some((_, _, width, height)) = area(host)? else { return Ok(()) };
    // From the lowest to the highest.
    for (depth, window) in children(conn, host)?.into_iter().enumerate() {
        if area(window)? == Some((0, 0, width, height)) {
            if depth > 0 {
                conn.configure_window(window, &ConfigureWindowAux::new().stack_mode(StackMode::BELOW))?;
                conn.flush()?;
            }
            break;
        }
    }
    Ok(())
}

/// Reads the tree under the toplevel into the keeper, and asks for the events it needs from each window of it. Tiny children are
/// GTK's focus windows; the grandchildren under the others (the hosts) that are on screen are the browsers' windows. `true` when
/// a browser window is new.
fn rescan(conn: &RustConnection, keeper: &mut Keeper, toplevel: Window) -> Result<bool, Box<dyn Error>> {
    // Only the focus coming in: the keeper acts on a window getting the focus, and what loses it is no concern of its.
    let select_focus = |window: Window| -> Result<(), ConnectionError> {
        conn.xinput_xi_select_events(window, &[xinput::EventMask { deviceid: Device::ALL_MASTER.into(), mask: vec![XIEventMask::FOCUS_IN] }])?;
        Ok(())
    };
    let watch = |window: Window, mask: EventMask| -> Result<(), ConnectionError> {
        conn.change_window_attributes(window, &ChangeWindowAttributesAux::new().event_mask(mask))?;
        Ok(())
    };
    // The toplevel's own destruction, and its children's coming and going.
    watch(toplevel, EventMask::STRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_NOTIFY)?;
    select_focus(toplevel)?;
    let mut gtk = Vec::new();
    let mut browsers = Vec::new();
    for child in children(conn, toplevel)? {
        let Some(child_info) = info(conn, child)? else { continue };
        select_focus(child)?;
        if child_info.tiny {
            gtk.push(child);
            continue;
        }
        watch(child, EventMask::SUBSTRUCTURE_NOTIFY)?;
        for browser in children(conn, child)? {
            // The window manager may map its own frame after all the app's windows are mapped.
            // That makes Chromium viewable without a MapNotify anywhere in our subtree. Subscribe
            // before reading map_state so the change cannot fall between the two requests.
            watch(browser, EventMask::VISIBILITY_CHANGE)?;
            let Some(browser_info) = info(conn, browser)? else { continue };
            select_focus(browser)?;
            if browser_info.viewable && browser_info.input_output {
                browsers.push(browser);
            }
        }
        keep_shell_below(conn, child)?;
    }
    conn.flush()?;
    if tracing() {
        eprintln!("ade: linux window: {toplevel:#x}: the tree has focus windows {gtk:x?} and browser windows {browsers:x?}");
    }
    Ok(keeper.set_tree(gtk, browsers))
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, PoisonError, mpsc};

    use x11rb::COPY_DEPTH_FROM_PARENT;
    use x11rb::protocol::xproto::{CreateWindowAux, InputFocus};

    use super::*;

    /// The X input focus is one for the whole server: the tests that move it take turns.
    static TURN: Mutex<()> = Mutex::new(());

    /// The tree of a window of the app, made by hand on the display of the test: the toplevel, GTK's focus window, the host, a
    /// browser window. The test plays GTK and the window manager; a second toplevel plays another application.
    struct Tree {
        conn: RustConnection,
        toplevel: Window,
        gtk: Window,
        host: Window,
        browser: Window,
        other: Window,
    }

    fn window(conn: &RustConnection, parent: Window, x: i16, y: i16, width: u16, height: u16) -> Window {
        let id = conn.generate_id().unwrap();
        conn.create_window(COPY_DEPTH_FROM_PARENT, id, parent, x, y, width, height, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new()).unwrap();
        conn.map_window(id).unwrap();
        id
    }

    /// `None` when there is no X display to test on (nothing to fail, nothing tested).
    fn tree() -> Option<Tree> {
        let (conn, screen) = RustConnection::connect(None).ok()?;
        conn.xinput_xi_query_version(2, 0).ok()?.reply().ok()?;
        let root = conn.setup().roots[screen].root;
        let toplevel = window(&conn, root, 10, 10, 400, 300);
        let gtk = window(&conn, toplevel, -1, -1, 1, 1);
        let host = window(&conn, toplevel, 0, 0, 400, 300);
        let browser = window(&conn, host, 0, 0, 400, 300);
        let other = window(&conn, root, 500, 10, 200, 200);
        conn.flush().ok()?;
        Some(Tree { conn, toplevel, gtk, host, browser, other })
    }

    #[test]
    fn host_can_be_confirmed_before_the_browser_exists() {
        let Some(tree) = tree() else { return };
        tree.conn.destroy_window(tree.browser).unwrap().check().unwrap();
        tree.conn.unmap_window(tree.toplevel).unwrap().check().unwrap();
        wait_for_host(tree.toplevel).unwrap();
        tree.conn.destroy_window(tree.toplevel).unwrap().check().unwrap();
        assert!(wait_for_host(tree.toplevel).is_err());
    }

    fn focus_of(conn: &RustConnection) -> Window {
        conn.get_input_focus().unwrap().reply().unwrap().focus
    }

    /// The time of the next change of `property` on `window` that the connection selected.
    fn property_time(conn: &RustConnection, window: Window, property: Atom) -> u32 {
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            if let Some(Event::PropertyNotify(event)) = conn.poll_for_event().unwrap()
                && event.window == window
                && event.atom == property
            {
                return event.time;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no change of a property on window {window:#x}");
    }

    /// The server's time now, as a client gets it: an empty append to a property of its own window, and the event that follows.
    fn server_time(conn: &RustConnection, window: Window, property: Atom) -> u32 {
        conn.change_property(PropMode::APPEND, window, property, AtomEnum::CARDINAL, 32, 0, &[]).unwrap();
        conn.flush().unwrap();
        property_time(conn, window, property)
    }

    fn until(what: &str, mut check: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            if check() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("{what}");
    }

    #[test]
    fn the_apps_page_stays_under_a_browser_tab() {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(tree) = tree() else { return };
        let conn = &tree.conn;
        let tab = window(conn, tree.host, 200, 50, 200, 250);
        let raise = |window| conn.configure_window(window, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE)).unwrap().check().unwrap();
        // Raised before the keeper starts, and again while it runs.
        raise(tree.browser);
        let toplevel = tree.toplevel;
        std::thread::spawn(move || run(toplevel).map_err(|error| error.to_string()));
        let order = || children(conn, tree.host).unwrap();
        until("the tab stayed covered at the start", || order() == [tree.browser, tab]);
        raise(tree.browser);
        until("the raised page stayed over the tab", || order() == [tree.browser, tab]);
        // A second tab over the first keeps its place.
        let second = window(conn, tree.host, 200, 50, 200, 250);
        raise(tree.browser);
        until("the page stayed over two tabs", || order() == [tree.browser, tab, second]);
        conn.destroy_window(toplevel).unwrap().check().unwrap();
    }

    #[test]
    fn a_popup_becomes_viewable_when_its_window_manager_maps_the_frame() {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(tree) = tree() else { return };
        let conn = &tree.conn;
        let root = conn.query_tree(tree.toplevel).unwrap().reply().unwrap().root;
        let frame = window(conn, root, 0, 0, 400, 300);
        conn.unmap_window(frame).unwrap();
        conn.reparent_window(tree.toplevel, frame, 0, 0).unwrap();
        conn.map_window(tree.toplevel).unwrap();
        let mut keeper = Keeper::new(tree.toplevel);
        assert!(!rescan(conn, &mut keeper, tree.toplevel).unwrap());
        while conn.poll_for_event().unwrap().is_some() {}
        conn.map_window(frame).unwrap();
        conn.flush().unwrap();
        until("the frame appeared without a browser visibility event", || matches!(conn.poll_for_event().unwrap(), Some(Event::VisibilityNotify(event)) if event.window == tree.browser));
        assert!(rescan(conn, &mut keeper, tree.toplevel).unwrap());
        assert!(matches!(keeper.look(tree.toplevel, DEFAULT_KEYBOARD, Instant::now()), Verdict::Give { window, .. } if window == tree.browser));
    }

    #[test]
    fn the_browser_gets_the_focus_whenever_gtk_takes_it_and_never_from_another_window() {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(tree) = tree() else {
            eprintln!("no X display: the focus keeper's test is skipped");
            return;
        };
        let conn = &tree.conn;
        let (done_tx, done_rx) = mpsc::channel();
        let toplevel = tree.toplevel;
        std::thread::spawn(move || done_tx.send(run(toplevel).map_err(|error| error.to_string())).unwrap());

        // GTK's answer to WM_TAKE_FOCUS, repeated until the keeper is listening: the focus ends on the browser.
        let take_for_gtk = || {
            conn.set_input_focus(InputFocus::PARENT, tree.gtk, x11rb::CURRENT_TIME).unwrap();
            conn.flush().unwrap();
        };
        until("the keeper never moved the focus from GTK's window to the browser's", || {
            take_for_gtk();
            std::thread::sleep(Duration::from_millis(100));
            focus_of(conn) == tree.browser
        });

        // Activation after activation: another application has the focus, then the window manager activates this window again. The
        // pause keeps the rounds apart enough not to look like something that takes the focus back each time (the keeper's limit).
        for round in 0..5 {
            conn.set_input_focus(InputFocus::PARENT, tree.other, x11rb::CURRENT_TIME).unwrap();
            conn.flush().unwrap();
            std::thread::sleep(Duration::from_millis(300));
            assert_eq!(focus_of(conn), tree.other, "round {round}: the keeper took the focus from another window");
            // The window manager gives the focus to the toplevel, and GTK moves it on to its own window.
            conn.set_input_focus(InputFocus::PARENT, tree.toplevel, x11rb::CURRENT_TIME).unwrap();
            conn.set_input_focus(InputFocus::PARENT, tree.gtk, x11rb::CURRENT_TIME).unwrap();
            conn.flush().unwrap();
            until(&format!("round {round}: the focus did not reach the browser's window"), || focus_of(conn) == tree.browser);
        }

        // A window manager that does not ask GTK: the toplevel keeps the focus, and the keeper looks again after a moment.
        conn.set_input_focus(InputFocus::PARENT, tree.toplevel, x11rb::CURRENT_TIME).unwrap();
        conn.flush().unwrap();
        until("the toplevel held the focus and the keeper never gave it on", || focus_of(conn) == tree.browser);

        // Nothing moves by itself.
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(focus_of(conn), tree.browser);

        // The window goes away, and the keeper with it.
        conn.destroy_window(tree.toplevel).unwrap();
        conn.flush().unwrap();
        let result = done_rx.recv_timeout(Duration::from_secs(5)).expect("the keeper did not stop with its window");
        assert_eq!(result, Ok(()));
        conn.destroy_window(tree.other).unwrap();
        conn.flush().unwrap();
    }

    #[test]
    fn a_window_manager_working_from_an_old_time_is_not_ignored_after_the_keeper_gave_the_focus() {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(tree) = tree() else {
            eprintln!("no X display: the focus keeper's test is skipped");
            return;
        };
        let conn = &tree.conn;
        let own = conn.intern_atom(false, b"_ADE_LINUX_WINDOW_TEST_CLOCK").unwrap().reply().unwrap().atom;
        let clock = conn.intern_atom(false, CLOCK_PROPERTY).unwrap().reply().unwrap().atom;
        // The test is the window manager: it sees the property events of the toplevel and of another window, as a real one does.
        for window in [tree.toplevel, tree.other] {
            conn.change_window_attributes(window, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE)).unwrap();
        }
        let (done_tx, done_rx) = mpsc::channel();
        let toplevel = tree.toplevel;
        std::thread::spawn(move || done_tx.send(run(toplevel).map_err(|error| error.to_string())).unwrap());
        until("the keeper never moved the focus from GTK's window to the browser's", || {
            conn.set_input_focus(InputFocus::PARENT, tree.gtk, x11rb::CURRENT_TIME).unwrap();
            conn.flush().unwrap();
            std::thread::sleep(Duration::from_millis(100));
            focus_of(conn) == tree.browser
        });

        // It read the server's time from an event, and works from that time for a while: its requests are as old as the event.
        let old = server_time(conn, tree.other, own);
        std::thread::sleep(Duration::from_millis(300));
        // It activates the toplevel with that time. Nothing moved the focus since, so the server takes it, and the keeper answers
        // the event, which is 300 ms later than the time of the request.
        conn.set_input_focus(InputFocus::PARENT, tree.toplevel, old).unwrap();
        conn.flush().unwrap();
        let told = property_time(conn, tree.toplevel, clock);
        assert_eq!(focus_of(conn), tree.browser, "the keeper did not give the focus on");
        assert!(told.wrapping_sub(old) >= 250, "the window manager was told {told}, which is not later than the event it answered ({old} + 300)");

        // What the append makes up for: a request with the old time is older than the keeper's, and the server drops it.
        conn.set_input_focus(InputFocus::PARENT, tree.other, old).unwrap();
        assert_eq!(focus_of(conn), tree.browser, "the server took a request older than the keeper's");
        // With the time of the event it saw last it is not dropped.
        conn.set_input_focus(InputFocus::PARENT, tree.other, told).unwrap();
        assert_eq!(focus_of(conn), tree.other, "the server dropped a request with the time of the keeper's own event");

        conn.destroy_window(tree.toplevel).unwrap();
        conn.flush().unwrap();
        assert_eq!(done_rx.recv_timeout(Duration::from_secs(5)).expect("the keeper did not stop with its window"), Ok(()));
        conn.destroy_window(tree.other).unwrap();
        conn.flush().unwrap();
    }

    #[test]
    fn the_browser_window_that_had_the_focus_gets_it_back() {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(tree) = tree() else {
            eprintln!("no X display: the focus keeper's test is skipped");
            return;
        };
        let conn = &tree.conn;
        // A second webview of the same window (the app's browser tab): another browser window under the host.
        let second = window(conn, tree.host, 0, 0, 400, 300);
        conn.flush().unwrap();
        let (done_tx, done_rx) = mpsc::channel();
        let toplevel = tree.toplevel;
        std::thread::spawn(move || done_tx.send(run(toplevel).map_err(|error| error.to_string())).unwrap());

        // The window manager activates the window and GTK takes the focus: with no history the oldest browser window gets it.
        let activate = |until_focus: Window, what: &str| {
            until(what, || {
                conn.set_input_focus(InputFocus::PARENT, tree.toplevel, x11rb::CURRENT_TIME).unwrap();
                conn.set_input_focus(InputFocus::PARENT, tree.gtk, x11rb::CURRENT_TIME).unwrap();
                conn.flush().unwrap();
                std::thread::sleep(Duration::from_millis(100));
                focus_of(conn) == until_focus
            });
        };
        activate(tree.browser, "the oldest browser window never got the focus");

        // The person clicks into the second webview: Chromium puts the focus there. Every activation after that returns it there.
        conn.set_input_focus(InputFocus::PARENT, second, x11rb::CURRENT_TIME).unwrap();
        conn.flush().unwrap();
        std::thread::sleep(Duration::from_millis(150));
        for round in 0..3 {
            conn.set_input_focus(InputFocus::PARENT, tree.other, x11rb::CURRENT_TIME).unwrap();
            conn.flush().unwrap();
            std::thread::sleep(Duration::from_millis(300));
            conn.set_input_focus(InputFocus::PARENT, tree.toplevel, x11rb::CURRENT_TIME).unwrap();
            conn.set_input_focus(InputFocus::PARENT, tree.gtk, x11rb::CURRENT_TIME).unwrap();
            conn.flush().unwrap();
            until(&format!("round {round}: the focus did not return to the second webview"), || focus_of(conn) == second);
        }

        // And back to the first one.
        conn.set_input_focus(InputFocus::PARENT, tree.browser, x11rb::CURRENT_TIME).unwrap();
        conn.flush().unwrap();
        std::thread::sleep(Duration::from_millis(150));
        activate(tree.browser, "the focus did not return to the first webview");

        conn.destroy_window(tree.toplevel).unwrap();
        conn.flush().unwrap();
        assert_eq!(done_rx.recv_timeout(Duration::from_secs(5)).expect("the keeper did not stop with its window"), Ok(()));
        conn.destroy_window(tree.other).unwrap();
        conn.flush().unwrap();
    }

    #[test]
    fn a_browser_window_that_appears_while_gtk_holds_the_focus_gets_it() {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(tree) = tree() else {
            eprintln!("no X display: the focus keeper's test is skipped");
            return;
        };
        let conn = &tree.conn;
        // The app's window opens with no browser in it yet, and GTK holds the focus.
        conn.destroy_window(tree.browser).unwrap();
        conn.set_input_focus(InputFocus::PARENT, tree.gtk, x11rb::CURRENT_TIME).unwrap();
        conn.flush().unwrap();
        let (done_tx, done_rx) = mpsc::channel();
        let toplevel = tree.toplevel;
        std::thread::spawn(move || done_tx.send(run(toplevel).map_err(|error| error.to_string())).unwrap());
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(focus_of(conn), tree.gtk, "with no browser window there is nowhere to move the focus");

        // Chromium creates its window under the host and maps it.
        let browser = window(conn, tree.host, 0, 0, 400, 300);
        conn.flush().unwrap();
        until("the new browser window never got the focus", || focus_of(conn) == browser);

        conn.destroy_window(tree.toplevel).unwrap();
        conn.flush().unwrap();
        assert_eq!(done_rx.recv_timeout(Duration::from_secs(5)).expect("the keeper did not stop with its window"), Ok(()));
        conn.destroy_window(tree.other).unwrap();
        conn.flush().unwrap();
    }
}
