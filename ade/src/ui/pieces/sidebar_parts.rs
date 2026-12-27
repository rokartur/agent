use ade_host::client_access::QueuedMessage;
use ade_host::updates::state::ReleaseNote;
use ade_host::updates::{Channel, Status, Step, UpdateState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::query;
use crate::ui::sessions::queue::HostQueue;
use crate::ui::sidebar::ShownUpdate;

fn update(status: Status) -> UpdateState {
    UpdateState {
        status,
        channel: Channel::Latest,
        current_version: "0.1.149".into(),
        available_version: Some("0.1.150".into()),
        downloaded_version: None,
        release_notes: Vec::new(),
        omitted_release_count: 0,
        download_percent: None,
        checked_at: None,
        message: None,
        error_step: None,
        refused: false,
        can_retry: false,
        not_applied_version: None,
        rolled_back_from: None,
        revision: 0,
    }
}

fn updates() -> [(UpdateState, Option<u32>); 4] {
    let note = |version: &str, body: &str| ReleaseNote { version: version.into(), body: body.into() };
    let ready = UpdateState { downloaded_version: Some("0.1.150".into()), ..update(Status::Downloaded) };
    [
        (UpdateState { release_notes: vec![note("0.1.150", "The sidebar is faster.\nLists of thousands scroll."), note("0.1.149", "")], omitted_release_count: 2, ..update(Status::Available) }, None),
        (ready.clone(), None),
        (ready, Some(4)),
        (UpdateState { error_step: Some(Step::Verify), refused: true, can_retry: true, message: Some("The signature does not match. Agent kept 0.1.149.".into()), ..update(Status::Error) }, None),
    ]
}

fn messages() -> Vec<QueuedMessage> {
    let message = |id: &str, text: &str, held, error: &str| QueuedMessage { id: id.into(), text: text.into(), from: "Shortcuts".into(), held, error: error.into() };
    vec![message("1", "Run the tests again and tell me which of them still fail", true, ""), message("2", "Then write the notes", false, "The session is archived.")]
}

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let queue = window.use_keyed_state("queue", cx, |_, cx| {
        let queue = HostQueue::new("piece".into(), cx);
        query::set("queued-messages/piece", messages(), cx);
        queue
    });
    let shown = updates().into_iter().enumerate().map(|(at, (state, countdown))| window.use_keyed_state(("update", at), cx, |window, cx| ShownUpdate::new(state, countdown, window, cx)));
    let shown: Vec<_> = shown.collect();
    div().flex().flex_col().items_start().gap(px(16.)).p(px(24.)).child(div().w(px(480.)).child(queue)).children(shown).into_any_element()
}
