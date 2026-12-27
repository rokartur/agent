//! What other areas draw of the settings. Each function stands until its area has the page, and then calls it: the
//! settings keep the navigation, the search, the scopes and the way to a single row.

use std::rc::Rc;

use ade_host::thread::Transcript;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Empty, Entity, Window, div, px};

use super::Place;
use crate::ui::unbuilt::note;
use crate::ui::{diagnostics, providers, tools};

fn wait(name: &str, cx: &App) -> AnyElement {
    div().h(px(120.)).child(note(name, cx)).into_any_element()
}

/// A page another area draws whole: voice, providers, devices, scheduled-tasks, source-control, connections, access,
/// tools, diagnostics, diagnostics-details, secrets and browser, by `place.section`.
pub(super) fn page(place: &Place, window: &mut Window, cx: &mut App) -> AnyElement {
    match place.section.as_ref() {
        "diagnostics" => diagnostics::settings_page(place, window, cx),
        "diagnostics-details" => diagnostics::details_page(window, cx),
        "providers" => providers::settings_page(place, window, cx),
        "secrets" => providers::secrets::settings_page(window, cx),
        "tools" => tools::settings_page(place, window, cx),
        section => wait(section, cx),
    }
}

/// The agents' own settings of a page (`agent-defaults.tsx`): "general", "chat" or "labs". It calls `behavior::sections`
/// and `limits::section` for theirs.
pub(super) fn agent_defaults(area: &'static str, locked: bool, _: &Place, window: &mut Window, cx: &mut App) -> AnyElement {
    div().flex().flex_col().gap(px(32.)).children(providers::agent_defaults(area, locked, window, cx)).into_any_element()
}

/// The editor of what a thread's row in the sidebar shows and where (`sidebar-layout-editor.tsx`), under the
/// appearance page.
pub(super) fn thread_row_layout(_: &mut Window, cx: &mut App) -> AnyElement {
    wait("thread row layout", cx)
}

/// The way to the welcome page that lists every project found (`ImportProjectsSetting`): `onboarding::settings`.
pub(super) fn import_projects(_: &mut Window, cx: &mut App) -> AnyElement {
    wait("import projects", cx)
}

/// The scripts and the settings of a project (`ProjectSettings`): `projects::settings_page`.
pub(super) fn project_scripts(_project: &str, _: &mut Window, cx: &mut App) -> AnyElement {
    wait("project scripts", cx)
}

/// The popover that picks and orders the items of the thread details (`thread-details-items.tsx`).
pub(super) fn details_items(_: &mut Window, _: &mut App) -> AnyElement {
    Empty.into_any_element()
}

/// What a turn does at a provider's limit (`limit-recovery.tsx`).
pub(super) fn limit_recovery(_: &Place, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    providers::limit_recovery(window, cx).into_iter().collect()
}

/// The version, the channel and the updates (`update-settings.tsx`).
pub(super) fn update_settings(_: &Place, _: &mut Window, cx: &mut App) -> AnyElement {
    wait("updates", cx)
}

/// Shows the welcome again (`onboarding-settings.tsx`).
pub(super) fn welcome_page(_: &Place, _: &mut Window, cx: &mut App) -> AnyElement {
    wait("welcome", cx)
}

/// The switch and the choices of workflows (`session-workflows.tsx`).
pub(super) fn workflow_labs(_: &Place, _: &mut Window, cx: &mut App) -> AnyElement {
    wait("workflows", cx)
}

/// The picker of a secret of 1Password or the keychain beside a key's field (`secret-provider.tsx`).
pub(super) fn secret_source(input: &Entity<InputState>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    providers::secrets::source(input, false, false, window, cx)
}

/// The stored rows of an archived session, read-only: `ThreadView` of `LiveThread::stored`, without rows that are pages,
/// links that open nothing. None for a session without rows.
pub(super) fn archived_conversation(_id: &str, _records: Rc<Transcript>, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}
