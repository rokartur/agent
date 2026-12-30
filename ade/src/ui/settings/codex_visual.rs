//! The HTML displays of Codex the user approved for a project, each to be taken back (`settings-codex-visual.tsx`). The
//! page of the tools shows it.

use std::sync::Mutex;

use ade_core::store::Store;
use ade_host::ipc::codex_visual_approvals;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window};

use super::layout::{Work, follow};
use crate::host;
use crate::i18n::tr;
use crate::query;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::tools::layout::{self, Row, about, group, note};

pub fn section(project: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let key = format!("tool-settings/{project}/codex-visual");
    let asked = project.to_string();
    let held = query::blocking(key.clone(), move |app| codex_visual_approvals(app.state::<Mutex<Store>>(), asked.clone(), None), cx);
    follow(&held, window, cx);
    let work = Work::of("codex-visual", window, cx);
    let (busy, error) = (work.read(cx).busy, work.read(cx).error.clone());
    let error = Some(error).filter(|error| !error.is_empty()).or_else(|| held.error(cx).cloned());
    let accounts = held.data(cx).cloned();
    let mut rows: Vec<AnyElement> = error.map(|error| note(error, true, window, cx).into_any_element()).into_iter().collect();
    if accounts.as_ref().is_some_and(|accounts| accounts.is_empty()) {
        rows.push(note(tr("No saved HTML approvals for this project.", cx), false, window, cx).into_any_element());
    }
    for (index, account) in accounts.iter().flat_map(|accounts| accounts.iter()).enumerate() {
        let (work, key, project, account) = (work.clone(), key.clone(), project.to_string(), account.clone());
        let name = if account.is_empty() { tr("Default Codex account", cx) } else { account.clone().into() };
        let revoke = Button::new(("revoke", index)).variant(Variant::Primary).size_of(Size::Sm).label(tr("Revoke approval", cx)).disabled(busy).on_click(move |_, _, cx| {
            let (key, project, account) = (key.clone(), project.clone(), account.clone());
            let change = |cx: &mut App| host::blocking(move |app| codex_visual_approvals(app.state::<Mutex<Store>>(), project, Some(account)), cx);
            Work::run(&work, change, move |accounts, cx| query::set(&key, accounts, cx), cx);
        });
        rows.push(Row::new(("account", index), tr("Display HTML in chat", cx)).description(name).control(revoke).into_any_element());
    }
    let words = tr("Revoking approval makes Codex ask again the next time it displays HTML in this project.", cx);
    layout::section("tools-codex-visual", tr("Codex project approvals", cx)).description(about(words, cx)).child(group(rows, cx)).into_any_element()
}
