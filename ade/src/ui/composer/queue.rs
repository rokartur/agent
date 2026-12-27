//! The window's queue of messages sent while the agent works, after T3 Code's `QueuedRunsControl.tsx` and
//! `docs/user/composer.md` at 3f4e5a2: they go one at a time when the agent is idle, Stop holds them until Resume, and one
//! can be opened in the composer without losing the draft that was there. Copyright (c) 2026 T3 Tools Inc. MIT license in
//! ade/web/public/licenses/t3-code-MIT.txt.
//!
//! A session served by `agent serve` queues on its server instead (`session_action`); this queue is for every other
//! adapter, and for messages with attachments. The queues are kept outside the composer: a session's thread goes when
//! another session is opened, and the messages that wait for its agent must still be there when it is shown again. None
//! of this outlives the window.

use std::collections::BTreeMap;

use gpui_kit::{App, AppContext as _, Entity, Global};

#[derive(Clone, Debug, PartialEq)]
pub struct Entry<F> {
    pub id: u64,
    pub text: String,
    pub files: Vec<F>,
    /// Explicitly submitted in the local composer. Never set by prompt retries.
    pub shell: bool,
    /// Why the last try to send it failed.
    pub error: Option<String>,
}

impl<F> Default for Entry<F> {
    fn default() -> Entry<F> {
        Entry { id: 0, text: String::new(), files: Vec::new(), shell: false, error: None }
    }
}

/// The draft an edit displaced: it comes back when the edit ends.
#[derive(Clone, Debug, PartialEq)]
pub struct Held<F> {
    pub text: String,
    pub files: Vec<F>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Queue<F> {
    pub entries: Vec<Entry<F>>,
    /// Held by Stop, or by a message that could not be sent.
    pub paused: bool,
    /// The entry open in the composer.
    pub editing: Option<(u64, Held<F>)>,
}

impl<F> Default for Queue<F> {
    fn default() -> Self {
        Queue { entries: Vec::new(), paused: false, editing: None }
    }
}

impl<F: Clone> Queue<F> {
    pub fn get(&self, id: u64) -> Option<&Entry<F>> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// Sending a new message continues a held queue, behind the messages already waiting.
    pub fn enqueue(&mut self, entry: Entry<F>) {
        self.entries.push(entry);
        self.paused = false;
    }

    /// The entry leaves the queue: removed, or to be sent.
    pub fn take(&mut self, id: u64) -> Option<Entry<F>> {
        let at = self.entries.iter().position(|entry| entry.id == id)?;
        let entry = self.entries.remove(at);
        // Nothing left to hold.
        self.paused &= !self.entries.is_empty();
        self.editing.take_if(|(editing, _)| *editing == id);
        Some(entry)
    }

    pub fn move_by(&mut self, id: u64, by: isize) {
        if let Some(from) = self.entries.iter().position(|entry| entry.id == id)
            && let Some(to) = from.checked_add_signed(by).filter(|to| *to < self.entries.len())
        {
            self.entries.swap(from, to);
        }
    }

    pub fn to_front(&mut self, id: u64) {
        if let Some(at) = self.entries.iter().position(|entry| entry.id == id) {
            self.entries[..=at].rotate_right(1);
        }
    }

    pub fn pause(&mut self) {
        self.paused |= !self.entries.is_empty();
    }

    pub fn resume(&mut self) {
        self.paused = false;
        self.entries.iter_mut().for_each(|entry| entry.error = None);
    }

    /// A private command refused before execution because the server started another turn.
    pub fn defer(&mut self, entry: Entry<F>) {
        self.entries.insert(0, entry);
    }

    /// It could not be sent: back to the front, with the reason.
    pub fn restore(&mut self, entry: Entry<F>, error: String) {
        self.entries.insert(0, Entry { error: Some(error), ..entry });
        self.paused = true;
    }

    /// Opens an entry in the composer. None while another is open there.
    pub fn edit(&mut self, id: u64, held: Held<F>) -> Option<&Entry<F>> {
        if self.editing.is_some() || self.get(id).is_none() {
            return None;
        }
        self.editing = Some((id, held));
        self.get(id)
    }

    /// Ends the edit with the message as it is now; an empty one leaves the queue. The draft it displaced.
    pub fn save(&mut self, text: String, files: Vec<F>) -> Option<Held<F>> {
        let (id, held) = self.editing.take()?;
        if text.trim().is_empty() && files.is_empty() {
            self.take(id);
        } else if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) {
            *entry = Entry { id, shell: entry.shell && text.starts_with('!'), text, files, error: None };
        }
        Some(held)
    }

    pub fn cancel(&mut self) -> Option<Held<F>> {
        self.editing.take().map(|(_, held)| held)
    }

    /// The message to send now: the oldest, when the agent is idle and nothing holds the queue. The one open in the
    /// composer waits for its edit, and the ones behind it wait for it.
    pub fn next(&self, idle: bool) -> Option<&Entry<F>> {
        self.entries.first().filter(|first| idle && !self.paused && self.editing.as_ref().is_none_or(|(id, _)| *id != first.id))
    }

    /// The entries it shows: all of a short or unfolded one, else the first ones, the row left over being the button's.
    pub fn shown(&self, expanded: bool) -> &[Entry<F>] {
        if expanded || !self.folds() { &self.entries } else { &self.entries[..VISIBLE_ROWS - 1] }
    }

    /// Whether the queue has a fold at all.
    pub fn folds(&self) -> bool {
        self.entries.len() > VISIBLE_ROWS
    }
}

/// A queue longer than this folds: it shows its first messages and a button that shows the rest.
const VISIBLE_ROWS: usize = 3;

struct Queues<F: 'static> {
    sessions: BTreeMap<String, Entity<Queue<F>>>,
    serial: u64,
}

impl<F: 'static> Global for Queues<F> {}

impl<F: 'static> Default for Queues<F> {
    fn default() -> Self {
        Queues { sessions: BTreeMap::new(), serial: 0 }
    }
}

/// The queue of session `id`.
pub fn queue_of<F: Clone + 'static>(id: &str, cx: &mut App) -> Entity<Queue<F>> {
    if let Some(queue) = cx.default_global::<Queues<F>>().sessions.get(id) {
        return queue.clone();
    }
    let queue = cx.new(|_| Queue::default());
    cx.global_mut::<Queues<F>>().sessions.insert(id.into(), queue.clone());
    queue
}

/// An id for a new entry, unique in the window.
pub fn next_id<F: 'static>(cx: &mut App) -> u64 {
    let queues = cx.default_global::<Queues<F>>();
    queues.serial += 1;
    queues.serial
}

/// Every session with messages waiting, for a caller that must not lose them, such as a detach.
pub fn waiting<F: 'static>(cx: &App) -> Vec<String> {
    let Some(queues) = cx.try_global::<Queues<F>>() else { return Vec::new() };
    queues.sessions.iter().filter(|(_, queue)| !queue.read(cx).entries.is_empty()).map(|(id, _)| id.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: u64) -> Entry<&'static str> {
        Entry { id, text: format!("message {id}"), ..Entry::default() }
    }

    fn queue(count: u64) -> Queue<&'static str> {
        Queue { entries: (1..=count).map(entry).collect(), ..Queue::default() }
    }

    fn ids(queue: &Queue<&'static str>) -> Vec<u64> {
        queue.entries.iter().map(|entry| entry.id).collect()
    }

    fn held(text: &str) -> Held<&'static str> {
        Held { text: text.into(), files: vec!["a.png"] }
    }

    #[test]
    fn they_go_one_at_a_time_when_the_agent_is_idle() {
        let mut two = queue(2);
        assert_eq!(two.next(false), None);
        assert_eq!(two.next(true).unwrap().id, 1);
        two.pause();
        assert_eq!(two.next(true), None);
        two.enqueue(entry(3));
        assert_eq!((two.paused, ids(&two)), (false, vec![1, 2, 3]));
        assert_eq!(queue(0).next(true), None);
    }

    #[test]
    fn the_last_one_taken_ends_the_hold() {
        let mut two = queue(2);
        two.pause();
        two.take(1);
        assert!(two.paused);
        two.take(2);
        assert_eq!(two, Queue::default());
        two.pause();
        assert!(!two.paused);
        assert_eq!(two.take(9), None);
    }

    #[test]
    fn a_message_moves_up_down_and_to_the_front() {
        let mut three = queue(3);
        three.move_by(1, -1);
        three.move_by(3, 1);
        assert_eq!(ids(&three), [1, 2, 3]);
        three.move_by(1, 1);
        assert_eq!(ids(&three), [2, 1, 3]);
        three.to_front(3);
        assert_eq!(ids(&three), [3, 2, 1]);
    }

    #[test]
    fn one_that_could_not_be_sent_is_first_and_holds_the_queue_until_resume() {
        let mut two = queue(2);
        let first = two.take(1).unwrap();
        two.restore(first, "no network".into());
        assert_eq!((ids(&two), two.paused, two.entries[0].error.as_deref()), (vec![1, 2], true, Some("no network")));
        two.resume();
        assert_eq!((two.paused, two.entries[0].error.as_deref()), (false, None));
        let first = two.take(1).unwrap();
        two.defer(first);
        assert_eq!((ids(&two), two.paused), (vec![1, 2], false));
    }

    #[test]
    fn an_edit_holds_the_draft_and_gives_it_back() {
        let mut two = queue(2);
        two.entries[0].shell = true;
        assert_eq!(two.edit(1, held("my draft")).unwrap().text, "message 1");
        assert_eq!(two.edit(2, held("other")), None);
        assert_eq!(two.next(true), None);
        assert_eq!(two.save("!ls".into(), vec!["b.png"]), Some(held("my draft")));
        assert_eq!(two.entries[0], Entry { id: 1, text: "!ls".into(), files: vec!["b.png"], shell: true, error: None });
        two.edit(1, held("my draft"));
        two.save("ls".into(), Vec::new());
        assert!(!two.entries[0].shell);
        // An empty message leaves the queue, and the draft still comes back.
        two.edit(1, held("my draft"));
        assert_eq!(two.save("  ".into(), Vec::new()), Some(held("my draft")));
        assert_eq!(ids(&two), [2]);
        two.edit(2, held("kept"));
        assert_eq!(two.cancel(), Some(held("kept")));
        assert_eq!((two.cancel(), two.save("x".into(), Vec::new())), (None, None));
    }

    #[test]
    fn a_long_queue_folds() {
        assert_eq!((queue(3).shown(false).len(), queue(3).folds()), (3, false));
        assert_eq!((queue(4).shown(false).len(), queue(4).shown(true).len()), (2, 4));
    }
}
