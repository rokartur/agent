//! Drafts set aside with mod+S, after T3 Code's `useComposerStash.ts`, `ComposerStashBadge.tsx` and `docs/user/composer.md`
//! at 3f4e5a2. The list is the window's: a draft stashed in one session can be taken out in another. What is stored
//! outlives a restart; the files of a stashed draft live only as long as the window does. A draft of a private session,
//! and a side question, are kept in memory only: nothing of them is written anywhere. Copyright (c) 2026 T3 Tools Inc. MIT
//! license in ade/web/public/licenses/t3-code-MIT.txt.

use std::collections::{BTreeMap, BTreeSet};

use gpui_kit::{App, AppContext as _, Context, Entity, Global};
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation as _;

use super::attachments::{Attachment, LIMITS, Sized, check};
use super::pasted_keys::names_saved_key;
use crate::storage;

const KEY: &str = "ade:composer-stash:v1";
pub const MAX_ENTRIES: usize = 100;
/// The files of a stashed draft are let go after a day.
const FILE_LIFETIME: u64 = 24 * 60 * 60 * 1000;
pub const FULL: &str = "The stash holds 100 prompts. Restore or delete one to make room; the composer was left as-is.";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub text: String,
    /// What was attached. The files themselves are kept by the window, apart from this record.
    pub files: Vec<Sized>,
    /// The session the draft was written in.
    pub session: String,
    /// Only attachments and saved keys are bound to their source host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    pub at: u64,
}

impl Entry {
    /// Its files, or the keys it names, are on the computer it was written for.
    fn bound_to_host(&self) -> bool {
        !self.files.is_empty() || names_saved_key(&self.text)
    }

    pub fn can_restore(&self, environment: &str, session: &str) -> bool {
        // Old entries predate host labels. Restore those only in the original conversation.
        !self.bound_to_host() || self.environment.as_ref().map_or(self.session == session, |own| own == environment)
    }

    /// One line for a stashed draft, as T3 Code's `stashEntrySnippet`: its text with the line breaks gone, cut at 90
    /// characters and never inside one, or what it carries when it has no text.
    pub fn preview(&self) -> String {
        const CHARS: usize = 90;
        let line = self.text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !line.is_empty() {
            let mut units = 0;
            let cut = line.grapheme_indices(true).find(|(_, letter)| {
                units += letter.encode_utf16().count();
                units > CHARS
            });
            return cut.map_or(line.clone(), |(at, _)| format!("{}…", line[..at].trim_end()));
        }
        let count = self.files.len();
        if count == 0 {
            return "(empty)".into();
        }
        let images = self.files.iter().filter(|file| file.kind.starts_with("image/")).count();
        let noun = if images == count {
            "image"
        } else if images == 0 {
            "file"
        } else {
            "attachment"
        };
        format!("({count} {noun}{})", if count == 1 { "" } else { "s" })
    }
}

/// How long ago a draft was stashed, short enough for the end of a row.
pub fn age(at: u64, now: u64) -> String {
    let minutes = now.saturating_sub(at) / 60_000;
    match minutes {
        0 => "just now".into(),
        1..60 => format!("{minutes}m ago"),
        60..1440 => format!("{}h ago", minutes / 60),
        _ => format!("{}d ago", minutes / 1440),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Stash,
    Restore,
    Menu,
    None,
}

/// What mod+S does: a draft is stashed; an empty composer takes back the only stashed draft, or opens the list when there
/// are several to choose from.
pub fn key_action(empty: bool, count: usize) -> KeyAction {
    match (empty, count) {
        (false, _) => KeyAction::Stash,
        (true, 0) => KeyAction::None,
        (true, 1) => KeyAction::Restore,
        _ => KeyAction::Menu,
    }
}

/// The composer's text once `stashed` is taken out: what was being typed stays, the stashed draft follows it.
pub fn restore_into(draft: &str, stashed: &str) -> String {
    if draft.trim().is_empty() { stashed.into() } else { format!("{draft}\n\n{stashed}") }
}

/// Why a stashed draft cannot be taken out beside the files the composer already holds: together they are one message,
/// with its limits. Nothing is taken then, so nothing is lost. A composer without files takes the stashed draft as it was
/// set aside, whatever it holds.
pub fn restore_problem(draft: &[Sized], stashed: &[Sized], large: bool) -> Option<String> {
    const KEPT: &str = "The stashed prompt was left in the stash; send or remove the composer's attachments first.";
    if draft.is_empty() || stashed.is_empty() {
        return None;
    }
    if draft.len() + stashed.len() > LIMITS.files {
        return Some(format!("Only {} files fit in one message: the composer has {} and the stashed prompt {}. {KEPT}", LIMITS.files, draft.len(), stashed.len()));
    }
    let mut all = draft.to_vec();
    for file in stashed {
        if let Some(reason) = check(file, &all, large) {
            return Some(format!("{reason} {KEPT}"));
        }
        all.push(file.clone());
    }
    None
}

/// A side question is never stored, as a draft of one is never saved.
fn is_side_question(text: &str) -> bool {
    let text = text.trim_start();
    text.get(..4).is_some_and(|name| name.eq_ignore_ascii_case("/btw")) && text[4..].chars().next().is_none_or(char::is_whitespace)
}

pub struct Draft {
    pub text: String,
    pub files: Vec<Attachment>,
    pub session: String,
    pub environment: Option<String>,
    pub private: bool,
}

pub struct Stash {
    pub list: Vec<Entry>,
    files: BTreeMap<String, Vec<Attachment>>,
    memory_only: BTreeSet<String>,
    serial: u64,
}

struct Shared(Entity<Stash>);

impl Global for Shared {}

/// The stash of the window.
pub fn stash(cx: &mut App) -> Entity<Stash> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    // Another version's or a damaged value reads as empty.
    let stored: Vec<serde_json::Value> = storage::load(KEY, cx).unwrap_or_default();
    let list = stored.into_iter().filter_map(|entry| serde_json::from_value(entry).ok()).take(MAX_ENTRIES).collect();
    let stash = cx.new(|_| Stash { list, files: BTreeMap::new(), memory_only: BTreeSet::new(), serial: 0 });
    cx.set_global(Shared(stash.clone()));
    stash
}

impl Stash {
    fn commit(&mut self, cx: &mut Context<Self>) {
        let stored: Vec<&Entry> = self.list.iter().filter(|entry| !self.memory_only.contains(&entry.id)).collect();
        storage::save(KEY, &stored, cx);
        cx.notify();
    }

    /// Sets a draft aside. The error says why it was not stashed.
    pub fn add(&mut self, draft: Draft, now: u64, cx: &mut Context<Self>) -> Result<(), &'static str> {
        if draft.text.trim().is_empty() && draft.files.is_empty() {
            return Ok(());
        }
        if self.list.len() >= MAX_ENTRIES {
            return Err(FULL);
        }
        self.serial += 1;
        let id = format!("stash-{now}-{}", self.serial);
        let mut entry = Entry { id: id.clone(), text: draft.text, files: draft.files.iter().map(|file| file.sized.clone()).collect(), session: draft.session, environment: None, at: now };
        if entry.bound_to_host() {
            entry.environment = draft.environment;
        }
        if draft.private || is_side_question(&entry.text) {
            self.memory_only.insert(id.clone());
        }
        if !draft.files.is_empty() {
            self.files.insert(id, draft.files);
        }
        self.list.insert(0, entry);
        self.commit(cx);
        Ok(())
    }

    /// Takes an entry out: it leaves the stash, and its files come along when the window still holds them.
    pub fn take(&mut self, id: &str, now: u64, cx: &mut Context<Self>) -> Option<(Entry, Option<Vec<Attachment>>)> {
        let at = self.list.iter().position(|entry| entry.id == id)?;
        let held = self.has_files(id, now);
        let entry = self.list.remove(at);
        let files = self.files.remove(id).filter(|_| held);
        self.memory_only.remove(id);
        self.commit(cx);
        let files = if entry.files.is_empty() { Some(Vec::new()) } else { files };
        Some((entry, files))
    }

    /// Whether the window still holds the files of an entry that has some.
    pub fn has_files(&self, id: &str, now: u64) -> bool {
        self.files.contains_key(id) && self.list.iter().any(|entry| entry.id == id && now.saturating_sub(entry.at) < FILE_LIFETIME)
    }
}
