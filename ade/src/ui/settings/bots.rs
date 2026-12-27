//! Settings → Bots: whether the sidebar shows them, the read-only mode of every bot, and the way to the import
//! (`settings-bots.tsx`). The switch only changes what this device shows.

use ade_host::bots::{BotChange, View, bots_change, bots_view};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window};

use super::layout::{Group, Row, Section, Work, follow};
use crate::i18n::tr;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::switch::Switch;
use crate::ui::nav::{BotPlace, Go, Page, go};
use crate::{host, prefs, query};

/// The bots under the key every view of them shares.
const BOTS: &str = "bots";

pub(super) fn rows(window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let on = prefs::get(cx).show_bots;
    let title = tr("Bots", cx);
    let words = tr("Show bots and their teams in the sidebar, with an Inbox, active work and a calendar. Turning it off keeps every bot, session and pin.", cx);
    let switch = Switch::new("switch", on).name(title.clone()).on_change(|on, _, cx| prefs::change(cx, |prefs| prefs.show_bots = on));
    let mut rows = vec![Row::new(title.clone()).id("bots").description(words).control(switch).into_any_element()];
    if on {
        rows.push(read_only(window, cx));
        let import =
            Button::new("import").variant(Variant::Secondary).size_of(Size::Sm).label(tr("Import", cx)).on_click(|_, window, cx| go(Go::Page(Page::Bots(BotPlace::Import(String::new()))), window, cx));
        let words = tr("Bring a bot over with its conversations, memory and routines.", cx);
        rows.push(Row::new(tr("Import from Grok Bot", cx)).id("bots-import").description(words).control(import).into_any_element());
    }
    vec![Section::new(title).hidden().child(Group::new().children(rows)).into_any_element()]
}

fn read_only(window: &mut Window, cx: &mut App) -> AnyElement {
    let held = query::query::<View, _>(BOTS, bots_view, cx);
    for event in ["bots", "automations", "session-progress"] {
        query::refresh_on(event, BOTS, cx);
    }
    follow(&held, window, cx);
    let work = Work::of("read only", window, cx);
    let (known, on) = (held.data(cx).is_some(), held.data(cx).is_some_and(|bots| bots.read_only));
    let error = Some(work.read(cx).error.clone()).filter(|error| !error.is_empty());
    let title = tr("Read-only bots", cx);
    let switch = Switch::new("switch", on).name(title.clone()).disabled(!known).on_change(move |on, _, cx| {
        let change = move |cx: &mut App| host::call(move |app| async move { bots_change(app, BotChange::ReadOnly { on }).await.map(|_| ()) }, cx);
        Work::run(&work, change, |_, cx| query::invalidate(BOTS, cx), cx);
    });
    Row::new(title).id("bots-read-only").description(tr("Bots start nothing new until you turn this off. Work that already runs goes on.", cx)).status(error).control(switch).into_any_element()
}
