//! Settings → Bots (`settings-bots.tsx`): the panel's switch, the read-only mode of every bot, and the way to the
//! import. The switch only changes what this device shows: the bots, their sessions and pins stay.

use ade_host::bots::BotChange;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, SharedString, Window, div, px};

use super::parts::{button, go};
use super::state;
use crate::i18n::tr;
use crate::look::{look, text};
use crate::prefs;
use crate::ui::kit::button::Variant;
use crate::ui::kit::switch::Switch;
use crate::ui::nav::BotPlace;

/// A row of the bots' settings, which the settings page draws in its own dress.
pub struct Row {
    pub id: &'static str,
    pub title: SharedString,
    pub description: SharedString,
    /// What went wrong.
    pub status: Option<SharedString>,
    pub control: AnyElement,
}

/// The rows; two of them only while bots are shown.
pub fn settings(window: &mut Window, cx: &mut App) -> Vec<Row> {
    let on = prefs::get(cx).show_bots;
    let error = window.use_keyed_state("bots-settings-error", cx, |_, _| None::<SharedString>);
    let shows = Switch::new("bots-switch", on).name(tr("Bots", cx)).on_change(|on, _, cx| prefs::change(cx, |prefs| prefs.show_bots = on));
    let mut rows = vec![Row {
        id: "bots",
        title: tr("Bots", cx),
        description: tr("Show bots and their teams in the sidebar, with an Inbox, active work and a calendar. Turning it off keeps every bot, session and pin.", cx),
        status: None,
        control: shows.into_any_element(),
    }];
    let Some(bots) = on.then(|| state::bots(cx)) else { return rows };
    let view = bots.data(cx).cloned();
    let failed = error.clone();
    let read_only = Switch::new("bots-read-only-switch", view.as_ref().is_some_and(|view| view.read_only)).name(tr("Read-only bots", cx)).disabled(view.is_none()).on_change(move |on, _, cx| {
        let failed = failed.clone();
        failed.update(cx, |error, _| *error = None);
        let changed = state::change(BotChange::ReadOnly { on }, cx);
        cx.spawn(async move |cx| {
            if let Err(problem) = changed.await {
                cx.update(|cx| {
                    failed.update(cx, |error, cx| {
                        *error = Some(problem.into());
                        cx.notify();
                    });
                });
            }
        })
        .detach();
    });
    rows.push(Row {
        id: "bots-read-only",
        title: tr("Read-only bots", cx),
        description: tr("Bots start nothing new until you turn this off. Work that already runs goes on.", cx),
        status: error.read(cx).clone(),
        control: read_only.into_any_element(),
    });
    rows.push(Row {
        id: "bots-import",
        title: tr("Import from Grok Bot", cx),
        description: tr("Bring a bot over with its conversations, memory and routines.", cx),
        status: None,
        control: button("bots-import-open", tr("Import", cx), Variant::Secondary).on_click(|_, window, cx| go(BotPlace::Import(String::new()), window, cx)).into_any_element(),
    });
    rows
}
