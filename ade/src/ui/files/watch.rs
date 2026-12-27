//! Hears that something in a session's folder changed, for as long as it is kept.

use std::sync::atomic::{AtomicU32, Ordering};

use ade_host::files::{Watches, unwatch_files, watch_files};
use ade_host::shell::{AppHandle, Channel, Window as Caller};
use gpui_kit::{Context, Task, Window};

pub struct Watch {
    app: AppHandle,
    caller: Caller,
    token: u32,
    _hearing: Task<()>,
}

impl Watch {
    pub fn new<V: 'static>(session: &str, window: &mut Window, cx: &mut Context<V>, changed: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static) -> Watch {
        static LAST: AtomicU32 = AtomicU32::new(0);
        let token = LAST.fetch_add(1, Ordering::Relaxed) + 1;
        let (app, caller) = (crate::host::app(cx), crate::host::caller(window, cx));
        // One place is enough: a change during the reading of the last one is heard once more.
        let (send, heard) = async_channel::bounded(1);
        let channel = Channel::new(move |()| !matches!(send.try_send(()), Err(async_channel::TrySendError::Closed(()))));
        let started = {
            let (caller, session) = (caller.clone(), session.to_string());
            crate::host::blocking(move |app| watch_files(caller, app.state(), app.state::<Watches>(), session, token, channel), cx)
        };
        let hearing = cx.spawn_in(window, async move |this, cx| {
            // The error may hold a private path. The list of files says what is wrong where a person can act on it.
            if started.await.is_err() {
                eprintln!("ade: cannot watch files");
            }
            while heard.recv().await.is_ok() {
                if this.update_in(cx, |view, window, cx| changed(view, window, cx)).is_err() {
                    break;
                }
            }
        });
        Watch { app, caller, token, _hearing: hearing }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        unwatch_files(self.caller.clone(), self.app.state(), self.token);
    }
}
