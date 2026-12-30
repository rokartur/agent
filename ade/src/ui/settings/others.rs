//! What other areas draw of the settings: the settings keep the navigation, the search, the scopes and the way to a
//! single row.

use std::rc::Rc;

use ade_host::thread::Transcript;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, SharedString, Window, div, px};

use super::Place;
use super::generators::{self, Task};
use super::layout::{Group, Row, Section, scroll_to_top};
use crate::i18n::tr;
use crate::ui::automations::tasks::OpenSession;
use crate::ui::environments::EnvironmentsSettings;
use crate::ui::environments::client_access::ClientAccessSettings;
use crate::ui::environments::external_mcp::ExternalMcpSettings;
use crate::ui::environments::linked::LinkedHostsSettings;
use crate::ui::forge::{Extras, SourceControl};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::sidebar::LayoutEditor;
use crate::ui::thread::details::items::{Items, customize};
use crate::ui::{automations, diagnostics, providers, tools};

/// A page another area draws whole: voice, providers, devices, scheduled-tasks, source-control, connections, access,
/// tools, diagnostics, diagnostics-details, secrets and browser, by `place.section`.
pub(super) fn page(place: &Place, window: &mut Window, cx: &mut App) -> AnyElement {
    match place.section.as_ref() {
        "browser" => crate::ui::browser::settings_page(place.project.is_some(), window, cx),
        "devices" => crate::ui::device::settings_page(window, cx),
        "voice" => crate::ui::voice::settings_page(place.chat_project.as_deref(), window, cx),
        "connections" => {
            // A session starts on another computer in the chat's project.
            let project = place.chat_project.clone();
            let environments =
                window.use_keyed_state(SharedString::from(format!("environments/{}", project.as_deref().unwrap_or_default())), cx, |window, cx| EnvironmentsSettings::new(project, window, cx));
            both(environments, window.use_keyed_state("linked hosts", cx, LinkedHostsSettings::new))
        }
        "access" => {
            let clients = window.use_keyed_state("client access", cx, ClientAccessSettings::new);
            let list = clients.read(cx).clients.clone();
            let manage = move |window: &mut Window, cx: &mut App| scroll_to_top(list.bounds(), window, cx);
            both(clients, window.use_keyed_state("external mcp", cx, |window, cx| ExternalMcpSettings::new(manage, window, cx)))
        }
        "scheduled-tasks" => {
            let session = place.session.as_ref();
            let agent = session.map(|session| session.command.clone()).unwrap_or_default();
            let session = session.map(|session| OpenSession { id: session.id.clone(), title: if session.title.is_empty() { session.id.clone() } else { session.title.clone() } });
            automations::settings_page(place.project.clone(), agent, session, window, cx)
        }
        "source-control" => {
            let project = place.project.clone();
            let extras = Extras {
                generator: Some(Rc::new(|window, cx| generators::choice(Task::Vcs, window, cx))),
                secret: Some(Rc::new(|input, window, cx| providers::secrets::source(input, false, false, window, cx))),
            };
            let of = SharedString::from(format!("source control {}", project.as_deref().unwrap_or_default()));
            window.use_keyed_state(of, cx, |window, cx| SourceControl::new(project, extras, window, cx)).into_any_element()
        }
        "providers" => providers::settings_page(place, window, cx),
        "secrets" => providers::secrets::settings_page(window, cx),
        "tools" => tools::settings_page(place, window, cx),
        "diagnostics-details" => diagnostics::details_page(window, cx),
        _ => diagnostics::settings_page(place, window, cx),
    }
}

fn both(first: impl IntoElement, second: impl IntoElement) -> AnyElement {
    div().flex().flex_col().gap(px(16.)).min_w_0().child(first).child(second).into_any_element()
}

/// The agents' own settings of a page (`agent-defaults.tsx`): "general", "chat" or "labs". It calls `behavior::sections`
/// and `limits::section` for theirs.
pub(super) fn agent_defaults(area: &'static str, locked: bool, _: &Place, window: &mut Window, cx: &mut App) -> AnyElement {
    div().flex().flex_col().gap(px(32.)).children(providers::agent_defaults(area, locked, window, cx)).into_any_element()
}

/// What a thread's row in the sidebar shows and where, under the appearance page; the editor opens in a dialog.
pub(super) fn thread_row_layout(window: &mut Window, cx: &mut App) -> AnyElement {
    let editor = window.use_keyed_state("thread row layout", cx, |_, cx| LayoutEditor::new(cx));
    let (own, opens, resets) = (!editor.read(cx).is_default(cx), editor.clone(), editor);
    let title = tr("Sidebar thread rows", cx);
    let button = Button::new("customize").variant(Variant::Secondary).size_of(Size::Sm).label(tr("Customize", cx));
    let button = button.on_click(move |_, window, cx| LayoutEditor::open(&opens, window, cx));
    let mut row = Row::new(title.clone()).id("sidebar-row-layout").description(tr("Choose what sidebar thread rows show, and where.", cx)).control(button);
    if own {
        row = row.reset(tr("Reset sidebar thread rows to default", cx), move |_, cx| resets.update(cx, |editor, cx| editor.reset(cx)));
    }
    Section::new(tr("Sidebar", cx)).child(Group::new().child(row)).into_any_element()
}

/// The way to the welcome page that lists every project found (`ImportProjectsSetting`): `onboarding::settings`.
pub(super) fn import_projects(window: &mut Window, cx: &mut App) -> AnyElement {
    crate::ui::onboarding::import_projects_setting(window, cx).into_any_element()
}

/// The scripts and the settings of a project (`ProjectSettings`): `projects::settings_page`.
pub(super) fn project_scripts(project: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    crate::ui::projects::settings_page(project.to_owned(), window, cx)
}

/// The popover that picks and orders the items of the thread details (`thread-details-items.tsx`).
pub(super) fn details_items(window: &mut Window, cx: &mut App) -> AnyElement {
    let items = window.use_keyed_state("details items", cx, |_, cx| Items::new(cx));
    customize(&items, true, cx).into_any_element()
}

/// What a turn does at a provider's limit (`limit-recovery.tsx`).
pub(super) fn limit_recovery(_: &Place, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    providers::limit_recovery(window, cx).into_iter().collect()
}

/// The version, the channel and the updates (`update-settings.tsx`).
pub(super) fn update_settings(_: &Place, window: &mut Window, cx: &mut App) -> AnyElement {
    crate::ui::desktop::updates::about::section(window, cx)
}

/// Shows the welcome again (`onboarding-settings.tsx`).
pub(super) fn welcome_page(_: &Place, window: &mut Window, cx: &mut App) -> AnyElement {
    crate::ui::onboarding::welcome_page_setting(window, cx).into_any_element()
}

/// The switch and the choices of workflows (`session-workflows.tsx`).
pub(super) fn workflow_labs(_: &Place, window: &mut Window, cx: &mut App) -> AnyElement {
    automations::workflow_labs(window, cx)
}

/// The picker of a secret of 1Password or the keychain beside a key's field (`secret-provider.tsx`).
pub(super) fn secret_source(input: &Entity<InputState>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    providers::secrets::source(input, false, false, window, cx)
}

/// The stored rows of an archived session, read-only: `ThreadView` of `LiveThread::stored`, without rows that are pages,
/// links that open nothing. None for a session without rows.
pub(super) fn archived_conversation(id: &str, records: Rc<Transcript>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    crate::ui::thread::archived(id, records, window, cx)
}
