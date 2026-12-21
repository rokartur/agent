//! L-02, tauri-apps/tauri#16189: an idle window keeps the main thread at 100 % of a core.
//!
//! `tauri-runtime-cef` runs CEF with `external_message_pump`, so CEF's UI thread runs on `MessagePumpExternal`, a
//! `base::MessagePumpForUI`, which on Linux is `base::MessagePumpGlib`. Its `Run` never executes (the runtime's own GLib source
//! drives CEF through `OnScheduleMessagePumpWork`), but the base class's constructor attached a work source to the default GLib
//! context, and `MessagePumpGlib::HandlePrepare` returns a poll timeout of 0 while `state_` is null, which it is outside `Run`.
//! Every blocking `g_main_context_iteration` of the host's event loop returns at once, and the loop spins.
//! Chromium fixed `HandlePrepare` in crrev.com/c/8829952; a CEF built from it does not need this.
//!
//! The source has nothing left to do, so it is destroyed. It is recognised by what it is, not by where it sits: its `prepare`
//! lives in `libcef.so`, its priority is `G_PRIORITY_DEFAULT_IDLE` and it polls one pipe, its wakeup pipe. Chromium's X11 source
//! polls the X socket and its observer source polls nothing, so neither matches. `MessagePumpGlib`'s destructor destroys the
//! source again, which GLib treats as a no-op.

use std::ffi::{CStr, c_int, c_void};
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;

use glib_sys as glib;

/// What the file descriptor a source polls is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fd {
    Pipe,
    Other,
}

/// What is known of one source of a GLib context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// Whether the source's `prepare` function is in Chromium's library.
    pub in_chromium: bool,
    pub priority: i32,
    pub fds: Vec<Fd>,
}

/// Whether the source is the work source of an idle `MessagePumpGlib`.
pub fn is_idle_work_source(candidate: &Candidate) -> bool {
    candidate.in_chromium && candidate.priority == glib::G_PRIORITY_DEFAULT_IDLE && candidate.fds == [Fd::Pipe]
}

/// Destroys Chromium's idle work source on the default GLib context and says how many it destroyed. `0` is the answer on a CEF
/// that has fixed it, and on one whose source looks different from what this knows. Call it once, after CEF started: in the
/// `setup` of the app, on the main thread.
pub fn quiet_main_loop() -> usize {
    // SAFETY: the default context is always valid, and `in_libcef` only reads the addresses it is given.
    unsafe { quiet(glib::g_main_context_default(), in_libcef) }
}

/// Destroys the sources of `context` that [`is_idle_work_source`] names, `in_chromium` deciding which function addresses are
/// Chromium's. Returns the number destroyed.
///
/// # Safety
/// `context` must be a valid GLib main context, and no other thread may destroy its sources while this runs.
pub unsafe fn quiet(context: *mut glib::GMainContext, in_chromium: impl Fn(*const c_void) -> bool) -> usize {
    // SAFETY: the calls are GLib's public API on a valid context. A source found by id stays valid until it is destroyed, which
    // only this function does here. Source ids are handed out in order, so the id a source attached now gets bounds the search.
    unsafe {
        let probe = glib::g_idle_source_new();
        let bound = glib::g_source_attach(probe, context);
        glib::g_source_destroy(probe);
        glib::g_source_unref(probe);
        let mut destroyed = 0;
        for id in 1..bound {
            let source = glib::g_main_context_find_source_by_id(context, id);
            if source.is_null() || !is_idle_work_source(&describe(source, &in_chromium)) {
                continue;
            }
            glib::g_source_destroy(source);
            destroyed += 1;
        }
        destroyed
    }
}

/// # Safety
/// `source` must point to a live source.
unsafe fn describe(source: *mut glib::GSource, in_chromium: &impl Fn(*const c_void) -> bool) -> Candidate {
    // SAFETY: `GSource`'s fields are public in GLib's headers; a live source has valid `source_funcs` and a list of poll fds.
    unsafe {
        let prepare = (*source).source_funcs.as_ref().and_then(|funcs| funcs.prepare);
        let mut fds = Vec::new();
        let mut node = (*source).poll_fds;
        while let Some(entry) = node.as_ref() {
            if let Some(poll) = (entry.data as *const glib::GPollFD).as_ref() {
                fds.push(kind(poll.fd));
            }
            node = entry.next;
        }
        Candidate { in_chromium: prepare.is_some_and(|prepare| in_chromium(prepare as *const c_void)), priority: glib::g_source_get_priority(source), fds }
    }
}

fn kind(fd: c_int) -> Fd {
    let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
    // SAFETY: `fstat` fills the struct when it returns 0, and only then is it read.
    let known = unsafe { libc::fstat(fd, stat.as_mut_ptr()) } == 0;
    if known && unsafe { stat.assume_init() }.st_mode & libc::S_IFMT == libc::S_IFIFO { Fd::Pipe } else { Fd::Other }
}

/// Whether `address` is in `libcef.so`.
fn in_libcef(address: *const c_void) -> bool {
    let mut info = std::mem::MaybeUninit::<libc::Dl_info>::uninit();
    // SAFETY: `dladdr` fills the struct when it returns non-zero; `dli_fname` then names the object that holds the address.
    unsafe {
        if libc::dladdr(address, info.as_mut_ptr()) == 0 {
            return false;
        }
        let info = info.assume_init();
        !info.dli_fname.is_null() && Path::new(std::ffi::OsStr::from_bytes(CStr::from_ptr(info.dli_fname).to_bytes())).file_name().is_some_and(|name| name == "libcef.so")
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn candidate(in_chromium: bool, priority: i32, fds: Vec<Fd>) -> Candidate {
        Candidate { in_chromium, priority, fds }
    }

    #[test]
    fn only_chromiums_idle_source_with_one_pipe_is_the_work_source() {
        let idle = glib::G_PRIORITY_DEFAULT_IDLE;
        assert!(is_idle_work_source(&candidate(true, idle, vec![Fd::Pipe])));
        // Chromium's X11 source: its X socket.
        assert!(!is_idle_work_source(&candidate(true, glib::G_PRIORITY_DEFAULT, vec![Fd::Other])));
        assert!(!is_idle_work_source(&candidate(true, idle, vec![Fd::Other])));
        // Chromium's observer source polls nothing.
        assert!(!is_idle_work_source(&candidate(true, idle, vec![])));
        // The runtime's own pump source: the same shape, from the app's code, not Chromium's library.
        assert!(!is_idle_work_source(&candidate(false, idle, vec![Fd::Pipe])));
        // A source of Chromium's at another priority, or with more than one fd.
        assert!(!is_idle_work_source(&candidate(true, glib::G_PRIORITY_HIGH, vec![Fd::Pipe])));
        assert!(!is_idle_work_source(&candidate(true, idle, vec![Fd::Pipe, Fd::Pipe])));
    }

    #[test]
    fn this_binary_is_not_libcef() {
        assert!(!in_libcef(is_idle_work_source as *const c_void));
        assert!(!in_libcef(std::ptr::null()));
        // libc, which the test binary links, is not it either.
        assert!(!in_libcef(libc::fstat as *const c_void));
    }

    /// Sources for a private context. One that `spins` asks for a zero timeout and is never ready, as Chromium's work source does;
    /// the others would block the iteration.
    mod fake {
        use super::*;

        unsafe extern "C" fn prepare_spinning(_: *mut glib::GSource, timeout: *mut c_int) -> glib::gboolean {
            unsafe { *timeout = 0 };
            glib::GFALSE
        }
        unsafe extern "C" fn prepare_quiet(_: *mut glib::GSource, timeout: *mut c_int) -> glib::gboolean {
            unsafe { *timeout = -1 };
            glib::GFALSE
        }
        unsafe extern "C" fn check(_: *mut glib::GSource) -> glib::gboolean {
            glib::GFALSE
        }
        unsafe extern "C" fn dispatch(_: *mut glib::GSource, _: glib::GSourceFunc, _: glib::gpointer) -> glib::gboolean {
            glib::GTRUE
        }

        /// Attaches a source to `context` that polls `fd` (when given), and returns its id. `poll` is where the poll fd lives:
        /// it must outlive the source.
        pub fn attach(context: *mut glib::GMainContext, priority: c_int, fd: Option<c_int>, spins: bool, poll: &mut glib::GPollFD) -> u32 {
            let funcs = Box::leak(Box::new(glib::GSourceFuncs {
                prepare: Some(if spins { prepare_spinning } else { prepare_quiet }),
                check: Some(check),
                dispatch: Some(dispatch),
                finalize: None,
                closure_callback: None,
                closure_marshal: None,
            }));
            // SAFETY: a fresh source of the plain `GSource` size.
            unsafe {
                let source = glib::g_source_new(funcs, std::mem::size_of::<glib::GSource>() as u32);
                if let Some(fd) = fd {
                    *poll = glib::GPollFD { fd, events: glib::G_IO_IN as _, revents: 0 };
                    glib::g_source_add_poll(source, poll);
                }
                glib::g_source_set_priority(source, priority);
                let id = glib::g_source_attach(source, context);
                glib::g_source_unref(source);
                id
            }
        }
    }

    fn alive(context: *mut glib::GMainContext, id: u32) -> bool {
        // SAFETY: a valid context.
        !unsafe { glib::g_main_context_find_source_by_id(context, id) }.is_null()
    }

    unsafe extern "C" fn tick(_: glib::gpointer) -> glib::gboolean {
        glib::GFALSE
    }

    /// How long one blocking iteration of `context` takes with a 150 ms timer pending.
    fn blocking_iteration(context: *mut glib::GMainContext) -> Duration {
        // SAFETY: a valid context; the timer removes itself after it fires, and it is the only thing the iteration waits for.
        unsafe {
            let timer = glib::g_timeout_source_new(150);
            glib::g_source_set_callback(timer, Some(tick), std::ptr::null_mut(), None);
            glib::g_source_attach(timer, context);
            glib::g_source_unref(timer);
            // Attaching a source wakes the context up, and a wake-up ends an iteration however long it was to block: let it pass.
            glib::g_main_context_iteration(context, glib::GFALSE);
            let started = Instant::now();
            glib::g_main_context_iteration(context, glib::GTRUE);
            started.elapsed()
        }
    }

    #[test]
    fn the_main_loop_blocks_again_once_the_work_source_is_gone_and_other_sources_stay() {
        let poll = || glib::GPollFD { fd: 0, events: 0, revents: 0 };
        let (mut work_fd, mut urgent_fd, mut socket_fd, mut bare_fd) = (poll(), poll(), poll(), poll());
        // SAFETY: a private context of the test, and sources it attaches itself.
        unsafe {
            let context = glib::g_main_context_new();
            let mut pipe = [0 as c_int; 2];
            assert_eq!(libc::pipe(pipe.as_mut_ptr()), 0);
            let mut sockets = [0 as c_int; 2];
            assert_eq!(libc::socketpair(libc::AF_UNIX, libc::SOCK_STREAM, 0, sockets.as_mut_ptr()), 0);
            let work = fake::attach(context, glib::G_PRIORITY_DEFAULT_IDLE, Some(pipe[0]), true, &mut work_fd);
            let urgent = fake::attach(context, glib::G_PRIORITY_DEFAULT, Some(pipe[0]), false, &mut urgent_fd);
            let socket = fake::attach(context, glib::G_PRIORITY_DEFAULT_IDLE, Some(sockets[0]), false, &mut socket_fd);
            let bare = fake::attach(context, glib::G_PRIORITY_DEFAULT_IDLE, None, false, &mut bare_fd);

            // The spin: a source that asks for a zero timeout keeps the iteration from blocking, with a timer still pending.
            let spinning = blocking_iteration(context);
            assert!(spinning < Duration::from_millis(50), "the fake sources should keep the iteration from blocking, as Chromium's does ({spinning:?})");

            // Chromium's library is, for this test, any address.
            let destroyed = quiet(context, |_| true);
            assert_eq!(destroyed, 1, "only the idle priority source with one pipe is the work source");
            assert!(!alive(context, work));
            for (id, what) in [(urgent, "the source at the default priority"), (socket, "the source that polls a socket"), (bare, "the source with no fd")] {
                assert!(alive(context, id), "{what} must stay");
            }
            // And nothing more is destroyed, with Chromium's library anywhere or nowhere.
            assert_eq!(quiet(context, |_| true), 0);
            assert_eq!(quiet(context, |_| false), 0);

            // With the work source gone the iteration waits for its timer. (The timer of the spinning run is still pending, so the
            // wait is what is left of it.)
            let blocked = blocking_iteration(context);
            assert!(blocked >= Duration::from_millis(100) && blocked < Duration::from_secs(5), "the iteration should wait for its timer ({blocked:?})");

            glib::g_main_context_unref(context);
            for fd in pipe.into_iter().chain(sockets) {
                libc::close(fd);
            }
        }
    }
}
