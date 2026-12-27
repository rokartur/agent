//! Drafts set aside with mod+S, after T3 Code's `useComposerStash.ts`, `ComposerStashBadge.tsx` and `docs/user/composer.md`
//! at 3f4e5a2. The list is the window's: a draft stashed in one session can be taken out in another. What is stored
//! outlives a restart; the files of a stashed draft live only as long as the window does. A draft of a private session,
//! and a side question, are kept in memory only: nothing of them is written anywhere. Copyright (c) 2026 T3 Tools Inc. MIT
//! license in ade/web/public/licenses/t3-code-MIT.txt.

use std::collections::{BTreeMap, BTreeSet};

use gpui_kit::{App, AppContext as _, Context, Entity, Global};
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation as _;

use super::attachments::MediaKind;
use super::attachments::{Attachment, LIMITS, Sized, check, media_kind};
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

    /// Whether the entry carries a picture, for the glyph of its row.
    pub fn is_image(entry: &Entry) -> bool {
        entry.files.first().is_some_and(|file| media_kind(&file.name, &file.kind) == MediaKind::Image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(text: &str, files: &[(&str, u64, &str)]) -> Entry {
        let files = files.iter().map(|(name, size, kind)| Sized { name: name.to_string(), size: *size, kind: kind.to_string() }).collect();
        Entry { id: "1".into(), text: text.into(), files, session: "a".into(), environment: None, at: 0 }
    }

    #[test]
    fn a_row_shows_one_line_or_what_the_draft_carries() {
        assert_eq!(entry("  one\n two  ", &[]).preview(), "one two");
        assert_eq!(entry(&"a".repeat(90), &[]).preview(), "a".repeat(90));
        assert_eq!(entry(&"a".repeat(91), &[]).preview(), format!("{}…", "a".repeat(90)));
        assert_eq!(entry(&format!("{}👩‍👩‍👧 end", "a".repeat(89)), &[]).preview(), format!("{}…", "a".repeat(89)));
        assert_eq!(entry(" ", &[]).preview(), "(empty)");
        assert_eq!(entry("", &[("a.png", 1, "image/png")]).preview(), "(1 image)");
        assert_eq!(entry("", &[("a.png", 1, "image/png"), ("b.txt", 1, "text/plain")]).preview(), "(2 attachments)");
        assert_eq!(entry("", &[("b.txt", 1, "text/plain"), ("c.txt", 1, "")]).preview(), "(2 files)");
    }

    #[test]
    fn ages_are_short() {
        const MINUTE: u64 = 60_000;
        for (passed, shown) in [(0, "just now"), (59 * MINUTE, "59m ago"), (60 * MINUTE, "1h ago"), (23 * 60 * MINUTE, "23h ago"), (49 * 60 * MINUTE, "2d ago")] {
            assert_eq!(age(5, 5 + passed), shown);
        }
        assert_eq!(age(10, 5), "just now");
    }

    #[test]
    fn the_key_stashes_restores_or_opens_the_list() {
        assert_eq!([key_action(false, 0), key_action(true, 0), key_action(true, 1), key_action(true, 2)], [KeyAction::Stash, KeyAction::None, KeyAction::Restore, KeyAction::Menu]);
        assert_eq!(restore_into(" ", "stashed"), "stashed");
        assert_eq!(restore_into("typed", "stashed"), "typed\n\nstashed");
    }

    #[test]
    fn a_draft_with_files_goes_back_only_to_its_own_computer() {
        let mut with_file = entry("x", &[("a.txt", 1, "")]);
        assert!(with_file.can_restore("studio", "a") && !with_file.can_restore("studio", "b"));
        with_file.environment = Some("local".into());
        assert!(with_file.can_restore("local", "b") && !with_file.can_restore("studio", "a"));
        assert!(entry("x", &[]).can_restore("studio", "b"));
    }

    #[test]
    fn files_that_do_not_fit_beside_the_drafts_stay_in_the_stash() {
        let file = |size| Sized { name: "a.png".into(), size, kind: String::new() };
        assert_eq!(restore_problem(&[], &vec![file(1); 200], false), None);
        assert!(restore_problem(&vec![file(1); 60], &vec![file(1); 41], false).unwrap().starts_with("Only 100 files fit in one message: the composer has 60 and the stashed prompt 41."));
        assert!(restore_problem(&[file(1)], &[file(11 << 20)], false).unwrap().contains("Images can be up to 10 MB."));
    }

    #[test]
    fn side_questions_are_never_stored() {
        assert!(is_side_question(" /BTW what") && is_side_question("/btw"));
        assert!(!is_side_question("/btwx") && !is_side_question("btw"));
    }
}
