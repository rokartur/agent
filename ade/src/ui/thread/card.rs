//! The card of a session that opens over its title after a rest of the pointer (`session-card.tsx`).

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
        project: project_of(session),
        status: None,
        remote: session.remote_host.is_some() || session.remote_cwd.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::session;
    use super::*;

    #[test]
    fn a_card_names_the_last_part_of_the_project_or_the_folder() {
        let mut info = session("one");
        assert_eq!(of(&info).project, "project");
        info.project = "C:\\work\\app\\".into();
        assert_eq!(project_of(&info), "app");
        info.project = String::new();
        assert_eq!(project_of(&info), "~/project");
    }
}
