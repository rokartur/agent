//! Review comments on lines of a file that are not sent yet (`file-comments.ts`, `useReviewQueue`). Every window shows
//! the same ones; they are in no file and no conversation until they are sent.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use ade_host::review::{ReviewComment, review_prompt};
use gpui_kit::{App, Context, Global, Subscription};

/// The scope of comments made in the Files tab: the uncommitted changes of the session's own checkout.
pub const SCOPE: &str = "git:uncommitted:";

/// The lines a comment is about, counted from 1, and their text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Anchor {
    pub path: String,
    pub start: u32,
    pub end: u32,
    pub excerpt: String,
}

impl Anchor {
    pub fn label(&self) -> String {
        if self.start == self.end { format!("{}:{}", self.path, self.start) } else { format!("{}:{}-{}", self.path, self.start, self.end) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    pub id: u64,
    pub at: Anchor,
    /// On a line the change takes away.
    pub removed: bool,
    /// Its first line is one the change takes away.
    pub from_removed: bool,
    pub text: String,
    /// When it was written, in milliseconds since 1970.
    pub made: i64,
}

impl Comment {
    pub fn label(&self) -> String {
        format!("{}{}", self.at.label(), if self.removed { " (removed)" } else { "" })
    }
}

/// A session and a scope of its changes.
pub type Key = (String, String);

#[derive(Default)]
struct Store {
    drafts: BTreeMap<Key, Vec<Comment>>,
    /// Being sent, or why the last sending failed.
    sending: HashMap<Key, Option<String>>,
    last: u64,
}

impl Global for Store {}

impl Store {
    /// Takes `items` away, but not one that was written anew since they were read.
    fn remove(&mut self, key: &Key, items: &[Comment]) {
        if let Some(drafts) = self.drafts.get_mut(key) {
            drafts.retain(|draft| !items.contains(draft));
            if drafts.is_empty() {
                self.drafts.remove(key);
            }
        }
    }
}

/// Draws `view` again when a comment changes, wherever it does.
pub fn watch<V: 'static>(cx: &mut gpui_kit::Context<V>) -> gpui_kit::Subscription {
    cx.observe_global::<Store>(|_, cx| cx.notify())
}

pub fn read(key: &Key, cx: &App) -> Vec<Comment> {
    cx.try_global::<Store>().and_then(|store| store.drafts.get(key)).cloned().unwrap_or_default()
}

/// The scopes of `session` with comments: they are sent apart, so that one checkout never takes another's.
pub fn scopes(session: &str, cx: &App) -> Vec<Key> {
    let Some(store) = cx.try_global::<Store>() else { return Vec::new() };
    store.drafts.keys().filter(|(own, _)| own == session).cloned().collect()
}

pub fn add(key: Key, at: Anchor, removed: bool, text: &str, cx: &mut App) {
    let store = cx.default_global::<Store>();
    store.last += 1;
    store.drafts.entry(key).or_default().push(Comment { id: store.last, at, removed, from_removed: removed, text: text.trim().into(), made: jiff::Timestamp::now().as_millisecond() });
}

/// An id for a comment another view made.
pub fn new_id(cx: &mut App) -> u64 {
    let store = cx.default_global::<Store>();
    store.last += 1;
    store.last
}

/// Calls `changed` whenever a comment came, went or was sent.
pub fn observe<V: 'static>(cx: &mut Context<V>, changed: impl FnMut(&mut V, &mut Context<V>) + 'static) -> Subscription {
    cx.observe_global::<Store>(changed)
}

pub fn remove(key: &Key, comment: &Comment, cx: &mut App) {
    cx.default_global::<Store>().remove(key, std::slice::from_ref(comment));
}

/// Writes `comment` anew; false when it changed or left meanwhile.
pub fn edit(key: &Key, comment: &Comment, text: &str, cx: &mut App) -> bool {
    let store = cx.default_global::<Store>();
    let Some(draft) = store.drafts.get_mut(key).and_then(|drafts| drafts.iter_mut().find(|draft| *draft == comment)) else { return false };
    draft.text = text.trim().into();
    true
}

/// Puts `comments` in the place of those of `key`: the diff moves them when their lines move.
pub fn set(key: Key, comments: Vec<Comment>, cx: &mut App) {
    let store = cx.default_global::<Store>();
    if comments.is_empty() { drop(store.drafts.remove(&key)) } else { drop(store.drafts.insert(key, comments)) }
}

pub fn busy(key: &Key, cx: &App) -> bool {
    cx.try_global::<Store>().is_some_and(|store| store.sending.get(key) == Some(&None))
}

/// Why the last sending failed. The comments are still here.
pub fn problem(key: &Key, cx: &App) -> Option<String> {
    cx.try_global::<Store>()?.sending.get(key)?.clone()
}

/// Sends the comments of `key` to its session as one message.
pub fn send(key: Key, cx: &mut App) {
    let items = read(&key, cx);
    if items.is_empty() || busy(&key, cx) {
        return;
    }
    let text = |item: &Comment| ReviewComment { path: item.at.path.clone(), start: item.at.start, end: item.at.end, removed: item.removed, text: item.text.clone() };
    let prompt = review_prompt(items.iter().map(text).collect());
    cx.default_global::<Store>().sending.insert(key.clone(), None);
    let session = key.0.clone();
    let sent = crate::host::call(|app| ade_host::ipc::send_prompt(app, session, prompt, Vec::new()), cx);
    cx.spawn(async move |cx| {
        let sent = sent.await;
        cx.update(|cx| {
            let store = cx.default_global::<Store>();
            store.sending.remove(&key);
            match sent {
                Ok(_) => store.remove(&key, &items),
                Err(problem) => drop(store.sending.insert(key, Some(problem))),
            }
        });
    })
    .detach();
}

/// The lines of `text` a selection of its bytes touches. One that ends at the start of a line does not touch it.
pub fn of_selection(path: &str, text: &str, selection: Range<usize>) -> Anchor {
    let line = |at: usize| text[..at].bytes().filter(|byte| *byte == b'\n').count();
    let last = selection.end.saturating_sub(1).max(selection.start);
    // `last` may be inside of a character.
    let last = (0..=last.min(text.len())).rev().find(|at| text.is_char_boundary(*at)).unwrap_or_default();
    let from = text[..selection.start].rfind('\n').map_or(0, |at| at + 1);
    let to = text[last..].find('\n').map_or(text.len(), |at| last + at);
    Anchor { path: path.into(), start: line(selection.start) as u32 + 1, end: line(last) as u32 + 1, excerpt: text[from..to].replace("\r\n", "\n").trim_end_matches('\r').into() }
}

/// The blocks of a Markdown file, each with the lines it was written on.
pub fn of_markdown(path: &str, source: &str) -> Vec<Anchor> {
    let text = source.replace("\r\n", "\n");
    let lines: Vec<&str> = text.split('\n').collect();
    let Ok(markdown::mdast::Node::Root(root)) = markdown::to_mdast(&super::kind::mask_frontmatter(&text), &markdown::ParseOptions::gfm()) else { return Vec::new() };
    let shown = |node: &&markdown::mdast::Node| !matches!(node, markdown::mdast::Node::Definition(_) | markdown::mdast::Node::FootnoteDefinition(_));
    let block = |node: &markdown::mdast::Node| {
        let place = node.position()?;
        let (start, end) = (place.start.line, place.end.line.min(lines.len()));
        Some(Anchor { path: path.into(), start: start as u32, end: end as u32, excerpt: lines.get(start - 1..end)?.join("\n") })
    };
    root.children.iter().filter(shown).filter_map(block).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor(start: u32, end: u32, excerpt: &str) -> Anchor {
        Anchor { path: "notes.md".into(), start, end, excerpt: excerpt.into() }
    }

    #[test]
    fn a_selection_takes_whole_lines_but_not_the_one_it_only_reaches() {
        let of = |range| of_selection("notes.md", "A\nB\nC", range);
        assert_eq!([of(0..4), of(2..2), of(4..5), of(0..1)], [anchor(1, 2, "A\nB"), anchor(2, 2, "B"), anchor(3, 3, "C"), anchor(1, 1, "A")]);
        assert_eq!(of_selection("notes.md", "Zażółć\r\ngęś", 2..10), anchor(1, 1, "Zażółć"));
    }

    #[test]
    fn markdown_blocks_keep_their_lines_through_a_header_and_fences() {
        let text = "---\r\ntitle: Page\r\n---\r\n# Heading\r\n\r\nOne *word*\r\nand two\r\n\r\n~~~text\r\nA\r\n\r\nB\r\n~~~\r\n";
        let found = of_markdown("notes.md", text);
        assert_eq!(found.iter().map(|at| (at.start, at.end)).collect::<Vec<_>>(), [(1, 3), (4, 4), (6, 7), (9, 13)]);
        assert_eq!((found[2].excerpt.as_str(), found[3].excerpt.as_str()), ("One *word*\nand two", "~~~text\nA\n\nB\n~~~"));
        assert_eq!((found[1].label().as_str(), found[3].label().as_str()), ("notes.md:4", "notes.md:9-13"));
    }

    #[gpui_kit::test]
    fn what_was_sent_leaves_and_what_changed_meanwhile_stays(cx: &mut gpui_kit::TestAppContext) {
        let key: Key = ("one".into(), SCOPE.into());
        cx.update(|cx| {
            add(key.clone(), anchor(1, 2, "A\nB"), false, " Keep the line ", cx);
            add(key.clone(), anchor(1, 2, "A\nB"), false, "Later", cx);
            let sent = read(&key, cx);
            assert_eq!(sent[0].text, "Keep the line");
            assert!(edit(&key, &sent[1], "Edited during send", cx));
            assert!(!edit(&key, &sent[1], "Of an old copy", cx));
            cx.global_mut::<Store>().remove(&key, &sent);
            assert_eq!(read(&key, cx).iter().map(|item| item.text.as_str()).collect::<Vec<_>>(), ["Edited during send"]);
            assert_eq!((scopes("one", cx).len(), scopes("two", cx).len()), (1, 0));
            remove(&key, &read(&key, cx)[0], cx);
            assert!(scopes("one", cx).is_empty());
        });
    }
}
