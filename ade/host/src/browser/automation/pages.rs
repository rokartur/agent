//! The pages an agent's own commands open, such as `npx vite --open`. A command carries a proof of its thread in its
//! environment, which opens a page in that thread's browser and gives none of the browser tools.

use std::sync::Mutex;

use ade_core::store::{SessionMeta, Store};
use serde_json::json;

use super::super::Browsers;
use super::{WINDOW, eligible, session_of, token};
use crate::shell::AppHandle;

/// A page for the window to open in `session`'s panel, or in the system's browser when the user chose that.
const EVENT: &str = "session-page";
/// Apart from the tokens of the browser tools, which name a session alone.
const PURPOSE: &str = "page:";

/// What the commands of `meta`'s agent show; None where the thread has no browser of its own in the window.
pub fn proof(app: &AppHandle, meta: &SessionMeta) -> Option<String> {
    eligible(meta).then(|| secret(app)).flatten().map(|key| token(&key, &format!("{PURPOSE}{}", meta.id)))
}

/// Whether the window has taken `url` for the thread `proof` names.
pub fn open(app: &AppHandle, proof: &str, url: &str) -> bool {
    let Some(id) = secret(app).and_then(|key| named(&key, proof)) else { return false };
    let known = app.state::<Mutex<Store>>().lock().unwrap().session(&id).is_some_and(|meta| eligible(&meta));
    known && app.window(WINDOW).is_some() && app.emit_to(WINDOW, EVENT, json!({"session": id, "url": url})).is_ok()
}

fn secret(app: &AppHandle) -> Option<String> {
    app.try_state::<Browsers>()?.inner().agents.key.get().cloned()
}

fn named(key: &str, proof: &str) -> Option<String> {
    session_of(key, proof)?.strip_prefix(PURPOSE).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proof_opens_pages_of_its_thread_and_no_tool() {
        let page = token("key", "page:one.two");
        assert_eq!(named("key", &page).as_deref(), Some("one.two"));
        assert_eq!(named("key", &page.replacen("one", "other", 1)), None, "a proof names its thread");
        assert_eq!(named("key", &token("key", "one.two")), None, "a token of the tools is another thing");
        assert_ne!(session_of("key", &page).as_deref(), Some("one.two"), "and a page's proof is none for the tools");
    }
}
