//! The card of a session that opens over its title after a rest of the pointer.

use ade_host::window::SessionInfo;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, ElementId};

use crate::ui::sidebar::card::{self, Of};

/// `element` with the card of a session, built while it is open.
pub fn hovered(id: impl Into<ElementId>, element: impl IntoElement, of: Of) -> AnyElement {
    card::hover(id, element, of).into_any_element()
}

/// The last part of the project's path, or of its folder.
fn project_of(session: &SessionInfo) -> String {
    session.project.split(['\\', '/']).rfind(|part| !part.is_empty()).unwrap_or(&session.folder).to_string()
}

pub fn of(session: &SessionInfo) -> Of {
    Of {
        id: session.id.clone(),
        cwd: session.cwd.clone(),
        title: session.title.clone(),
        project: session.project.clone(),
        label: project_of(session),
        agent: ade_core::agents::name(&session.command).to_string(),
        host: session.remote_host.clone().or_else(|| ade_core::agents::attach::host(&session.command).map(Into::into)),
        failed: false,
    }
}
