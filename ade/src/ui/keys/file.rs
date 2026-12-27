//! `~/.agents/app/keybindings.json` as the windows read and write it, through the host's `keybindings`, which tells
//! `keybindings-changed` after any change on disk, as T3 Code's server watches its file.

use std::sync::Mutex;

use ade_core::store::Store;
use ade_host::keybindings::{KeyFile, keybinding_file, open_keybinding_file, write_keybinding_file};
use ade_host::shell::AppHandle;
use gpui_kit::{App, SharedString, Task};

use super::rules::{Context, Edit, Issue, KeyState, document_text};
use crate::{host, query};

const KEY: &str = "keybinding-file";

/// The start of the host's answer when the file changed since it was read.
const CHANGED_ON_DISK: &str = "keybindings.json changed on disk";

fn read(app: &AppHandle) -> KeyFile {
    keybinding_file(app.state::<Mutex<Store>>())
}

/// keybindings.json, read once and again after every change the host tells of.
pub fn held(cx: &mut App) -> query::Held<KeyFile> {
    query::refresh_on("keybindings-changed", KEY, cx);
    query::blocking(KEY, |app| Ok(read(&app)), cx).fresh_for(query::ALWAYS, cx)
}

/// Where the file is, once it was read.
pub fn path(cx: &mut App) -> Option<SharedString> {
    held(cx).data(cx).map(|file| file.path.clone().into())
}

/// Reads the file again, for a change made while the host could not watch it.
pub fn reload(cx: &mut App) {
    query::invalidate(KEY, cx);
}

/// The rules and problems of `file`, the defaults while it is not read yet.
pub fn state(file: Option<&KeyFile>, context: &Context) -> KeyState {
    match file {
        Some(KeyFile { error: Some(error), .. }) => KeyState::unreadable(error, context),
        file => KeyState::read(file.and_then(|file| file.text.as_deref()), context),
    }
}

/// Applies `edit` to keybindings.json as it is on disk now, and shows the result at once. When the file changes between
/// the read and the write, as an editor saving it, the edit is made again on the new file; a second change is an error.
pub fn edit(edit: impl Fn(&KeyState) -> Edit + Send + 'static, context: &'static Context, cx: &App) -> Task<Result<(), String>> {
    let saved = host::blocking(
        move |app| {
            let apply = || {
                let file = read(&app);
                let next = edit(&state(Some(&file), context))?;
                write_keybinding_file(app.state::<Mutex<Store>>(), file.text, document_text(&next))
            };
            apply().or_else(|error| if error.contains(CHANGED_ON_DISK) { apply() } else { Err(error) })
        },
        cx,
    );
    cx.spawn(async move |cx| {
        let saved = saved.await;
        cx.update(|cx| match saved {
            Ok(file) => {
                query::set(KEY, file, cx);
                Ok(())
            }
            Err(error) => {
                reload(cx);
                Err(error)
            }
        })
    })
}

/// Opens keybindings.json in the editor the system has for it, writing an empty object first where there is none.
pub fn open(cx: &App) -> Task<Result<(), String>> {
    host::blocking(|app| open_keybinding_file(app.state::<Mutex<Store>>()), cx)
}

#[cfg(feature = "driver")]
pub fn pretend(path: &str, text: &str, cx: &mut App) {
    query::set(KEY, KeyFile { path: path.into(), text: Some(text.into()), error: None }, cx);
}

/// The problem to warn of now, given the one already warned of: once per distinct problem, so a reload of the same file
/// says nothing again (T3 Code's KeybindingsConfigWarning).
pub fn warning(issues: &[Issue], warned: &mut Option<String>) -> Option<String> {
    let message = issues.first().map(|issue| issue.message.clone());
    let new = message != *warned;
    warned.clone_from(&message);
    message.filter(|_| new)
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use serde_json::json;

    use super::super::commands::context;
    use super::super::rules;
    use super::*;

    #[test]
    fn warns_once_per_distinct_problem_again_after_a_fix_and_never_for_a_file_that_is_fine() {
        let issues = |text: &str| KeyState::read(Some(text), context(false, false)).issues().to_vec();
        let mut warned = None;
        assert!(warning(&issues("{"), &mut warned).is_some());
        assert_eq!(warning(&issues("{"), &mut warned), None);
        assert!(warning(&issues("[1]"), &mut warned).is_some());
        assert_eq!(warning(&[], &mut warned), None);
        assert!(warning(&issues("{"), &mut warned).is_some());
    }

    #[gpui_kit::test]
    async fn an_edit_is_made_on_the_file_as_it_is_on_disk_and_shows_at_once(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("keybindings.json");
        host::tests::host(cx, |app| {
            app.manage(Mutex::new(Store::open(root.path()).unwrap()));
        });
        let file = cx.update(held);
        std::fs::write(&path, r#"{"ade::CommandPalette": null}"#).unwrap();
        let context = context(false, false);
        let edited = cx.update(|cx| edit(|state| rules::set_key(state, context, "ade::ToggleSidebar", Some("cmd-shift-u")), context, cx)).await;
        assert_eq!(edited, Ok(()));
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(serde_json::from_str::<serde_json::Value>(&text).unwrap(), json!({ "ade::CommandPalette": null, "ade::ToggleSidebar": "cmd-shift-u" }));
        assert_eq!(cx.update(|cx| file.data(cx).unwrap().text.clone()), Some(text));
        // A file that is no keybindings document is never written over.
        std::fs::write(&path, "{").unwrap();
        let refused = cx.update(|cx| edit(|state| rules::reset(state, "ade::ToggleSidebar"), context, cx)).await;
        assert!(refused.unwrap_err().contains("unchanged"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
    }
}
