//! Settings → Archive: the archived sessions, each with a preview and the way back (`settings-archive.tsx`).

use std::rc::Rc;

use ade_core::sidebar::View;
use ade_host::sidebar::file_sessions;
use ade_host::thread::session_records;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Role, SharedString, Window, div, px};

use super::layout::{Work, follow, problem, waiting};
use super::others;
use crate::i18n::tr;
use crate::look::{look, text};
use crate::ui::data;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::context_menu::context_menu;
use crate::ui::kit::menu::Item;
use crate::ui::kit::tooltip::Tooltip;
use crate::{host, query};

/// The archive as the sidebar's list has it.
const VIEW: fn() -> View = || View { show_archived: true, show_hidden: true, ..View::default() };

fn unarchive(work: &Entity<Work>, id: String, cx: &mut App) {
    let done = |_, cx: &mut App| {
        for key in [data::SIDEBAR, data::SESSIONS, data::VIEWS, data::ACTIVITY, "branch-options"] {
            query::invalidate(key, cx);
        }
    };
    let file = move |cx: &mut App| host::blocking(move |app| file_sessions(app.clone(), app.state(), app.state(), vec![id], None, false, None), cx);
    Work::run(work, file, done, cx);
}

pub(super) fn rows(window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let held = data::sidebar(VIEW(), cx);
    follow(&held, window, cx);
    let Some(listing) = held.data(cx).cloned() else {
        return vec![match held.error(cx).cloned() {
            Some(error) => problem(error, cx).into_any_element(),
            None => waiting(tr("Loading…", cx), window, cx),
        }];
    };
    let rows: Vec<_> = listing.groups.iter().flat_map(|group| &group.rows).filter(|row| row.archived).cloned().collect();
    if rows.is_empty() {
        let words = tr("No archived sessions.", cx);
        return vec![text(div(), 400, 16., 24.).id("empty").role(Role::Status).aria_label(words.clone()).text_color(look(cx).foreground).child(words).into_any_element()];
    }
    let work = Work::of("restore", window, cx);
    let preview = window.use_keyed_state("preview", cx, |_, _| None::<String>);
    let (busy, error) = (work.read(cx).busy, work.read(cx).problem(cx));
    let line = look(cx).border_subtle;
    let secondary = look(cx).text_secondary;
    let list = rows.into_iter().enumerate().map(|(at, row)| {
        let shown = preview.read(cx).as_deref() == Some(&row.id);
        let restore: Rc<dyn Fn(&mut App)> = {
            let (work, id) = (work.clone(), row.id.clone());
            Rc::new(move |cx| unarchive(&work, id.clone(), cx))
        };
        let path = text(div(), 400, 12., 16.).id("path").w_full().truncate().text_color(secondary).child(row.cwd.clone());
        let words = div().id("words").min_w_0().flex_1().child(text(div(), 400, 14., 20.).truncate().child(row.title.clone())).child(Tooltip::text(row.cwd.clone()).on(path));
        let pick = restore.clone();
        let words = context_menu(words, move |items, _, cx| {
            let pick = pick.clone();
            items.item(Item::new(tr("Unarchive", cx)).disabled(busy).on_select(move |_, cx| pick(cx)))
        });
        let look_at = {
            let (preview, id) = (preview.clone(), row.id.clone());
            let label = tr(if shown { "Close preview" } else { "Preview" }, cx);
            Button::new("preview").variant(Variant::Ghost).size_of(Size::Sm).label(label).on_click(move |_, _, cx| {
                query::invalidate(&records_key(&id), cx);
                preview.update(cx, |preview, cx| {
                    *preview = (preview.as_ref() != Some(&id)).then(|| id.clone());
                    cx.notify();
                })
            })
        };
        let back = Button::new("unarchive").variant(Variant::Secondary).size_of(Size::Sm).label(tr("Unarchive", cx)).disabled(busy).on_click(move |_, _, cx| restore(cx));
        let id: SharedString = format!("archived {}", row.id).into();
        div()
            .id(id)
            .role(Role::ListItem)
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(12.))
            .py(px(12.))
            .when(at > 0, |item| item.border_t_1().border_color(line))
            .child(words)
            .child(look_at)
            .child(back)
            .children(shown.then(|| archived(&row.id, window, cx)))
    });
    let list: Vec<_> = list.collect();
    let list = div().id("archived sessions").role(Role::List).aria_label(tr("Archived sessions", cx)).flex().flex_col().children(list);
    error.into_iter().chain([list.into_any_element()]).collect()
}

fn records_key(id: &str) -> String {
    format!("archive-preview {id}")
}

/// The stored rows alone: a preview starts no process and shows no app of an archived session.
fn archived(id: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let of = id.to_owned();
    let records = query::blocking(records_key(id), move |app| session_records(app.state(), app.state(), of.clone()), cx);
    follow(&records, window, cx);
    if let Some(error) = records.error(cx).cloned() {
        return problem(error, cx).into_any_element();
    }
    let Some(records) = records.data(cx).cloned() else {
        return waiting(tr("Loading…", cx), window, cx);
    };
    let conversation = others::archived_conversation(id, records, window, cx);
    let words = tr("This thread is archived and read-only. Unarchive it to continue.", cx);
    div()
        .id("archived conversation")
        .w_full()
        .role(Role::Region)
        .aria_label(tr("Archived conversation", cx))
        .children(conversation.map(|conversation| div().relative().h(px(320.)).overflow_hidden().child(conversation)))
        .child(text(div().id("read-only").role(Role::Status), 400, 14., 20.).p(px(12.)).text_color(look(cx).text_secondary).child(words))
        .into_any_element()
}
