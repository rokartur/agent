//! Settings → Chat: the composer and follow-ups, thread titles, where side conversations open, the CLI's subagents and
//! how a thread opens (`settings-transcript.tsx`, `side-chat-settings.tsx`).
//! Adapted from T3 Code, apps/web/src/components/settings/SettingsPanels.tsx (ChatSettingsPanel) at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window};
use serde_json::{Map, Value, json};

use super::device::{Toggle, combo, select, toggle};
use super::layout::{Group, Row, Section};
use super::{Place, generators, limits, others};
use crate::i18n::{tr, tr_with};
use crate::prefs::{self, FileLinks, FollowUp, SendShortcut};
use crate::storage;

/// Where a subagent, a side chat or a thread of another computer opens, kept on this device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OpenTarget {
    #[default]
    Panel,
    Main,
}

pub(super) const OPEN_TARGET_KEY: &str = "agent.settings.side-chat.v1";

fn parse(text: Option<&str>) -> (OpenTarget, Map<String, Value>) {
    let Some(Value::Object(mut stored)) = text.and_then(|text| serde_json::from_str(text).ok()) else { return Default::default() };
    stored.remove("version");
    let target = if stored.remove("sideThreadOpenTarget").is_some_and(|target| target == "main") { OpenTarget::Main } else { OpenTarget::Panel };
    // What another build keeps there stays.
    (target, stored)
}

fn serialize(target: OpenTarget, mut rest: Map<String, Value>) -> String {
    rest.insert("version".into(), json!(1));
    rest.insert("sideThreadOpenTarget".into(), json!(if target == OpenTarget::Main { "main" } else { "panel" }));
    Value::Object(rest).to_string()
}

/// Read when something opens: a change moves nothing that is open.
pub fn open_target(cx: &App) -> OpenTarget {
    parse(storage::get(OPEN_TARGET_KEY, cx).as_deref()).0
}

pub fn set_open_target(target: OpenTarget, cx: &mut App) {
    let rest = parse(storage::get(OPEN_TARGET_KEY, cx).as_deref()).1;
    storage::set(OPEN_TARGET_KEY, serialize(target, rest), cx);
    cx.refresh_windows();
}

const MODIFIER: &str = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" };

pub(super) fn rows(place: &Place, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let project = place.chat_project.clone();
    let view = match &project {
        Some(project) => super::view(Some(project.clone()), cx).data(cx).cloned(),
        None => None,
    }
    .or_else(|| super::view(None, cx).data(cx).cloned());
    let enter_sends =
        view.and_then(|view| view.pages.iter().flat_map(|page| &page.fields).find(|field| field.path == ["enter_sends"]).map(|field| field.value.clone())).is_none_or(|value| value != false);
    let mut body = vec![
        Section::new(tr("Composer", cx)).id("composer").child(Group::new().children(composer(enter_sends, window, cx))).into_any_element(),
        Section::new(tr("Follow-ups", cx)).id("follow-ups").child(Group::new().child(follow_ups(enter_sends, cx))).into_any_element(),
    ];
    body.extend(generators::thread(project.as_deref(), window, cx));
    body.push(Section::new(tr("Subagents and side chats", cx)).id("side-threads").child(Group::new().child(open_target_row(cx))).into_any_element());
    body.push(Section::new(tr("File links", cx)).id("file-links").child(Group::new().child(file_links_row(cx))).into_any_element());
    body.extend(limits::section(limits::Group::Subagents, false, window, cx));
    body.push(others::agent_defaults("chat", false, place, window, cx));
    let last = Toggle {
        id: "open-threads-at-last-user-message",
        title: "Open threads at your last message",
        description: "Show your last message at the top with the reply below it, instead of jumping to the end.",
        name: None,
        reset: Some("Reset open threads at your last message to default"),
        on: |prefs| &mut prefs.open_at_last_prompt,
    };
    body.push(Section::new(tr("Opening threads", cx)).id("opening-threads").child(Group::new().child(toggle(last, false, window, cx))).into_any_element());
    body
}

/// What Enter does until the device chooses: a prompt is sent, or the project's `enter_sends` leaves that to ⌘ Enter.
fn shortcut(chosen: Option<SendShortcut>, enter_sends: bool) -> SendShortcut {
    chosen.unwrap_or(if enter_sends { SendShortcut::Enter } else { SendShortcut::ModEnter })
}

fn composer(enter_sends: bool, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let flags = [
        Toggle {
            id: "show-skills-in-slash-menu",
            title: "Show skills in the slash menu",
            description: "Include skills alongside commands when typing /.",
            name: None,
            reset: Some("Reset skills in the slash menu to default"),
            on: |prefs| &mut prefs.show_skills_in_slash_menu,
        },
        Toggle {
            id: "composer-rich-text",
            title: "Rich text composer",
            description: "Show formatted Markdown as you type.",
            name: None,
            reset: Some("Reset rich text composer to default"),
            on: |prefs| &mut prefs.composer_rich_text_enabled,
        },
        Toggle {
            id: "resize-image-attachments",
            title: "Resize image attachments",
            description: "Scale large images to 2,000 pixels on the longest side before sending.",
            name: None,
            reset: Some("Reset resize image attachments to default"),
            on: |prefs| &mut prefs.resize_image_attachments,
        },
    ];
    let mut rows: Vec<_> = flags.into_iter().map(|flag| toggle(flag, false, window, cx)).collect();
    let chosen = prefs::get(cx).send_shortcut;
    let title = tr("Send shortcut", cx);
    let with = |source: &str| tr_with(source, &[("modifier", &MODIFIER)], cx);
    let options =
        vec![(SendShortcut::Enter, "Enter".into()), (SendShortcut::ModEnterMultiline, with("{modifier} + Enter for multiline prompts")), (SendShortcut::ModEnter, with("{modifier} + Enter always"))];
    let choice = combo(title.clone(), shortcut(chosen, enter_sends), options, false, |value, cx| prefs::change(cx, |prefs| prefs.send_shortcut = Some(value)));
    let row = Row::new(title).id("send-shortcut").description(tr("Choose when Enter sends a prompt or inserts a new line.", cx)).control(choice);
    let row = if chosen.is_some() { row.reset(tr("Reset send shortcut to default", cx), |_, cx| prefs::change(cx, |prefs| prefs.send_shortcut = None)) } else { row };
    rows.push(row.into_any_element());
    rows
}

fn follow_ups(enter_sends: bool, cx: &mut App) -> AnyElement {
    let now = prefs::get(cx).clone();
    let alternate = match shortcut(now.send_shortcut, enter_sends) {
        SendShortcut::ModEnterMultiline => {
            tr_with("Press {modifier} + Enter for single-line prompts or {modifier} + Shift + Enter for multiline prompts to do the opposite for one message.", &[("modifier", &MODIFIER)], cx)
        }
        shortcut => {
            let keys = format!("{MODIFIER}{}", if shortcut == SendShortcut::Enter { " + Enter" } else { " + Shift + Enter" });
            tr_with("Press {keys} to do the opposite for one message.", &[("keys", &keys)], cx)
        }
    };
    let title = tr("Follow-up behavior", cx);
    let options = vec![(None, tr("Default", cx)), (Some(FollowUp::Queue), tr("Queue", cx)), (Some(FollowUp::Steer), tr("Steer", cx))];
    // Without a choice of its own the device follows the CLI session's `mid_turn`.
    let set = |value: Option<FollowUp>, cx: &mut App| prefs::change(cx, |prefs| (prefs.follow_up_behavior, prefs.follow_up_override) = (value.unwrap_or_default(), value.is_some()));
    let choice = combo(title.clone(), now.follow_up_override.then_some(now.follow_up_behavior), options, false, set);
    let words = format!("{} {alternate}", tr("Queue follow-ups while the agent runs or steer the current run.", cx));
    let row = Row::new(title).id("follow-up-behavior").description(words).control(choice);
    if now.follow_up_override { row.reset(tr("Reset follow-up behavior to default", cx), move |_, cx| set(None, cx)) } else { row }.into_any_element()
}

fn open_target_row(cx: &mut App) -> AnyElement {
    let title = "Open subagents and side chats in";
    let now = open_target(cx);
    let other = if now == OpenTarget::Panel { "main view" } else { "side panel" };
    let words = format!("Where a click opens a subagent, a side chat, or a thread on a linked environment. {MODIFIER}-click or middle-click opens it in the {other} instead.");
    let options = vec![(OpenTarget::Panel, "Side panel".into()), (OpenTarget::Main, "Main view".into())];
    let choice = select(title.into(), now, options, false, set_open_target);
    let row = Row::new(title).id("side-thread-open-target").beside().description(words).control(choice);
    if now == OpenTarget::default() { row } else { row.reset("Reset where subagents and side chats open to default", |_, cx| set_open_target(OpenTarget::default(), cx)) }.into_any_element()
}

fn file_links_row(cx: &mut App) -> AnyElement {
    let title = tr("Open file links in", cx);
    let now = prefs::get(cx).file_link_open_target;
    let set = |target, cx: &mut App| prefs::change(cx, |prefs| prefs.file_link_open_target = target);
    let choice = select(title.clone(), now, vec![(FileLinks::Dialog, tr("Dialog", cx)), (FileLinks::Panel, tr("Side panel", cx))], false, set);
    let words = tr("Where a click on a file in the chat opens it. The dialog leaves the side panel as it is.", cx);
    let row = Row::new(title).id("file-link-open-target").beside().description(words).control(choice);
    if now == FileLinks::default() { row } else { row.reset(tr("Reset where file links open to default", cx), move |_, cx| set(FileLinks::default(), cx)) }.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_open_target_keeps_what_another_build_wrote() {
        let (target, rest) = parse(Some(r#"{"version":1,"sideThreadOpenTarget":"main","later":[1]}"#));
        assert_eq!(target, OpenTarget::Main);
        assert_eq!(serde_json::from_str::<Value>(&serialize(OpenTarget::Panel, rest)).unwrap(), json!({"version": 1, "sideThreadOpenTarget": "panel", "later": [1]}));
        assert_eq!([parse(None).0, parse(Some("[]")).0, parse(Some(r#"{"sideThreadOpenTarget":"window"}"#)).0], [OpenTarget::Panel; 3]);
    }

    #[test]
    fn enter_follows_the_project_until_the_device_chooses() {
        assert_eq!(
            [shortcut(None, true), shortcut(None, false), shortcut(Some(SendShortcut::ModEnterMultiline), true)],
            [SendShortcut::Enter, SendShortcut::ModEnter, SendShortcut::ModEnterMultiline]
        );
    }
}
