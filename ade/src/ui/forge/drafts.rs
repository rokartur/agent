//! The review being written for a pull request: its line comments and its text. They outlive the page they were typed on
//! (another tab, another session, a restart) and leave only once the host took them: what a failed send held stays, as
//! does what was typed while a send was on its way. A private session's drafts are its own and stay in memory
//! (`forge-drafts.ts`).

use std::collections::{BTreeMap, HashSet};

use gpui_kit::{App, AppContext as _, BorrowAppContext as _, Entity, Global};
use serde::Serialize;
use serde_json::Value;

use crate::storage;
use crate::ui::kit::diff_review::DiffComment;

pub const KEY: &str = "ade:forge-review-drafts:v1";

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ReviewDraft {
    pub comments: Vec<DiffComment>,
    pub text: String,
}

impl ReviewDraft {
    pub fn is_empty(&self) -> bool {
        self.comments.is_empty() && self.text.is_empty()
    }

    /// This draft without what the host took: the comments sent, and the text unless it was edited meanwhile. A host
    /// that takes a review one part at a time may have stopped after `posted` of them, the comments first and then the
    /// text.
    pub fn without(&self, sent: &ReviewDraft, posted: Option<usize>) -> ReviewDraft {
        let parts: Vec<&DiffComment> = sent.comments.iter().filter(|comment| !comment.text.trim().is_empty()).collect();
        let gone: HashSet<&str> = match posted {
            None => sent.comments.iter().map(|comment| comment.id.as_str()).collect(),
            Some(posted) => parts.iter().take(posted).map(|comment| comment.id.as_str()).collect(),
        };
        let took_text = posted.is_none_or(|posted| posted > parts.len()) && self.text == sent.text;
        ReviewDraft { comments: self.comments.iter().filter(|comment| !gone.contains(comment.id.as_str())).cloned().collect(), text: if took_text { String::new() } else { self.text.clone() } }
    }
}

/// Every draft of the app; a view observes it.
pub struct ReviewDrafts {
    kept: BTreeMap<String, ReviewDraft>,
    /// Those of private sessions, by session and page.
    secret: BTreeMap<String, ReviewDraft>,
}

struct Shared(Entity<ReviewDrafts>);

impl Global for Shared {}

/// Another version's value, or a damaged one, holds no drafts; a comment that cannot be read goes alone.
fn read(stored: Option<Value>) -> BTreeMap<String, ReviewDraft> {
    let Some(Value::Object(stored)) = stored else { return BTreeMap::new() };
    let drafts = stored.into_iter().map(|(page, mut draft)| {
        let comments = match draft["comments"].take() {
            Value::Array(comments) => comments.into_iter().filter_map(|comment| serde_json::from_value(comment).ok()).collect(),
            _ => Vec::new(),
        };
        (page, ReviewDraft { comments, text: draft["text"].as_str().unwrap_or_default().into() })
    });
    drafts.filter(|(_, draft)| !draft.is_empty()).collect()
}

pub fn drafts(cx: &mut App) -> Entity<ReviewDrafts> {
    if !cx.has_global::<Shared>() {
        let kept = read(storage::load(KEY, cx));
        let drafts = cx.new(|_| ReviewDrafts { kept, secret: BTreeMap::new() });
        cx.set_global(Shared(drafts));
    }
    cx.update_global(|shared: &mut Shared, _| shared.0.clone())
}

/// Whose draft: that of `page`, a pull request's address. Ordinary sessions share one for each pull request. A private
/// session neither shows its draft to another session nor changes theirs.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub page: String,
    pub private_to: Option<String>,
}

impl Place {
    fn key(&self) -> String {
        self.private_to.as_ref().map_or_else(|| self.page.clone(), |session| format!("{session} {}", self.page))
    }

    pub fn draft(&self, cx: &mut App) -> ReviewDraft {
        let drafts = drafts(cx);
        let drafts = drafts.read(cx);
        let map = if self.private_to.is_some() { &drafts.secret } else { &drafts.kept };
        map.get(&self.key()).cloned().unwrap_or_default()
    }

    pub fn change(&self, cx: &mut App, change: impl FnOnce(&mut ReviewDraft)) {
        let mut draft = self.draft(cx);
        change(&mut draft);
        let all = drafts(cx);
        let stored = all.update(cx, |drafts, cx| {
            let map = if self.private_to.is_some() { &mut drafts.secret } else { &mut drafts.kept };
            if draft.is_empty() {
                map.remove(&self.key())
            } else {
                map.insert(self.key(), draft)
            };
            cx.notify();
            self.private_to.is_none().then(|| serde_json::to_string(&drafts.kept).ok()).flatten()
        });
        if let Some(stored) = stored {
            storage::set(KEY, stored, cx);
        }
    }

    /// The host took `what`, or `posted` parts of it.
    pub fn sent(&self, what: &ReviewDraft, posted: Option<usize>, cx: &mut App) {
        self.change(cx, |draft| *draft = draft.without(what, posted));
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use serde_json::json;

    use super::super::model::tests::comment;
    use super::*;

    fn draft(comments: &[(&str, &str)], text: &str) -> ReviewDraft {
        ReviewDraft { comments: comments.iter().map(|(id, text)| comment(id, text)).collect(), text: text.into() }
    }

    fn page(number: u64, private_to: Option<&str>) -> Place {
        Place { page: format!("pull/{number}"), private_to: private_to.map(Into::into) }
    }

    #[gpui_kit::test]
    fn they_come_back_after_a_restart_one_for_each_pull_request(cx: &mut TestAppContext) {
        cx.update(|cx| {
            storage::install(None, cx);
            page(7, None).change(cx, |draft| draft.comments.push(comment("a", "Fix this")));
            page(7, None).change(cx, |draft| draft.text = "Almost".into());
            page(8, None).change(cx, |draft| draft.text = "Other".into());
            let after = read(storage::load(KEY, cx));
            assert_eq!(after["pull/7"], draft(&[("a", "Fix this")], "Almost"));
            assert_eq!(after["pull/8"].text, "Other");
            assert!(page(9, None).draft(cx).is_empty());
            page(8, None).change(cx, |draft| draft.text.clear());
            assert_eq!(read(storage::load(KEY, cx)).len(), 1);
        });
    }

    #[test]
    fn a_damaged_store_loses_only_what_is_damaged() {
        assert!(read(None).is_empty() && read(Some(json!([1]))).is_empty());
        let whole = serde_json::to_value(comment("a", "Fix this")).unwrap();
        let kept = read(Some(json!({ "pull/7": { "comments": [{}, whole] }, "pull/8": { "text": 1 }, "pull/9": null })));
        assert_eq!(kept.into_iter().collect::<Vec<_>>(), [("pull/7".to_string(), draft(&[("a", "Fix this")], ""))]);
    }

    #[test]
    fn only_what_was_sent_leaves() {
        let sent = draft(&[("a", "x")], "Done");
        assert_eq!(draft(&[("a", "x"), ("b", "x")], "Done").without(&sent, None), draft(&[("b", "x")], ""));
        assert_eq!(draft(&[("a", "x")], "Done, and").without(&sent, None).text, "Done, and");
    }

    #[test]
    fn a_host_that_stopped_part_of_the_way_keeps_the_parts_it_did_not_take() {
        // An empty comment is never sent, so it is not one of the parts.
        let whole = draft(&[("a", "x"), ("empty", " "), ("b", "x"), ("c", "x")], "Done");
        assert_eq!(whole.without(&whole, Some(2)), draft(&[("empty", " "), ("c", "x")], "Done"));
        assert_eq!(whole.without(&whole, Some(3)), draft(&[("empty", " ")], "Done"));
        assert_eq!(whole.without(&whole, Some(4)), draft(&[("empty", " ")], ""));
    }

    #[gpui_kit::test]
    fn a_private_sessions_draft_and_an_ordinary_one_never_meet_and_only_one_is_stored(cx: &mut TestAppContext) {
        cx.update(|cx| {
            storage::install(None, cx);
            let (own, ordinary) = (page(7, Some("p")), page(7, None));
            own.change(cx, |draft| draft.text = "Secret".into());
            assert!(ordinary.draft(cx).is_empty() && page(7, Some("another")).draft(cx).is_empty());
            ordinary.change(cx, |draft| draft.text = "Ordinary".into());
            own.change(cx, |draft| draft.text = "Secret, too".into());
            assert_eq!((ordinary.draft(cx).text, own.draft(cx).text), ("Ordinary".into(), "Secret, too".into()));
            let stored = storage::get(KEY, cx).unwrap();
            assert!(stored.contains("Ordinary") && !stored.contains("Secret"));
            let sent = own.draft(cx);
            own.sent(&sent, None, cx);
            assert_eq!((ordinary.draft(cx).text, own.draft(cx).text), ("Ordinary".into(), String::new()));
        });
    }
}
