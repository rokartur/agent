//! Settings → Threads: the sidebar's Working section, auto-settle and snooze options, how a reply streams, what happens
//! at a usage limit, and how long the CLI keeps its sessions.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window};

use super::device::combo;
use super::layout::{Group, Row, Section, advanced};
use super::{Place, limits, others, sidebar};
use crate::i18n::tr;
use crate::prefs::{self, Streaming};

const STREAMING: &str = "response-streaming";

pub(super) fn rows(place: &Place, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let threads = sidebar::threads(window, cx);
    let threads = sidebar::listed(threads, cx);
    let more = advanced(&[STREAMING.into()], |_, cx| vec![streaming(cx)], window, cx);
    let mut body = vec![Section::new(tr("Threads", cx)).hidden().child(Group::new().child(threads).child(more)).into_any_element()];
    body.extend(others::limit_recovery(place, window, cx));
    body.extend(limits::section(limits::Group::PruneSessions, false, window, cx));
    body
}

/// A turn keeps the mode it started with; a change applies from the next one.
fn streaming(cx: &mut App) -> AnyElement {
    let now = prefs::get(cx).response_streaming_mode;
    let title = tr("Response streaming", cx);
    let words = match now {
        Streaming::Turn => "Text appears once the agent finishes its turn.",
        Streaming::Paragraph => "Each paragraph or code block appears as soon as it is complete.",
        Streaming::Live => "Text appears as the agent writes it.",
    };
    let modes = [(Streaming::Turn, "Wait for the full response"), (Streaming::Paragraph, "Show finished paragraphs"), (Streaming::Live, "Show text as it arrives")];
    let options = modes.map(|(mode, label)| (mode, tr(label, cx))).to_vec();
    let choice = combo(title.clone(), now, options, false, |mode, cx| prefs::change(cx, |prefs| prefs.response_streaming_mode = mode));
    let row = Row::new(title).id(STREAMING).description(tr(words, cx)).control(choice);
    if now == Streaming::default() { row } else { row.reset(tr("Reset response streaming to default", cx), |_, cx| prefs::change(cx, |prefs| prefs.response_streaming_mode = Default::default())) }
        .into_any_element()
}
