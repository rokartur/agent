//! Which Session the chat shows, which ones the lanes show, and the back and forward history: a plain value the
//! window asks, then applies the answer to the dock.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placement {
    pub chat: String,
    pub lanes: Vec<String>,
    /// The sessions the chat showed before and after the current one; the last is the nearest.
    pub back: Vec<String>,
    pub forward: Vec<String>,
}

impl Placement {
    pub fn new(chat: &str) -> Placement {
        Placement { chat: chat.into(), ..Placement::default() }
    }

    /// Shown in the chat or a lane.
    pub fn shown(&self, id: &str) -> bool {
        self.chat == id || self.lanes.iter().any(|lane| lane == id)
    }

    /// The chat moves to `id` by a pick, not a step: the history gets the one it leaves and loses what was ahead.
    pub fn show(&mut self, id: &str) {
        if self.chat == id {
            return;
        }
        self.back.push(std::mem::replace(&mut self.chat, id.into()));
        self.forward.clear();
    }

    /// One step back or forward, over the sessions `exists` no longer finds; the chat moves there.
    pub fn go(&mut self, back: bool, exists: impl Fn(&str) -> bool) -> Option<String> {
        let (from, to) = if back { (&mut self.back, &mut self.forward) } else { (&mut self.forward, &mut self.back) };
        let id = std::iter::from_fn(|| from.pop()).find(|id| exists(id))?;
        to.push(std::mem::replace(&mut self.chat, id.clone()));
        Some(id)
    }

    /// After a send with `mod+enter` from `from`: the first session in `order` that `waits` on the user, else the one
    /// after `from`, going round; a session the chat or a lane shows is skipped.
    pub fn next_after_send(&self, from: &str, order: &[String], waits: impl Fn(&str) -> bool) -> Option<String> {
        let waiting = order.iter().filter(|id| !self.shown(id)).find(|id| waits(id));
        let start = order.iter().position(|id| id == from).map_or(0, |at| at + 1);
        let after = order.iter().cycle().skip(start).take(order.len()).find(|id| !self.shown(id));
        waiting.or(after).cloned()
    }

    /// What the chat shows once `deleted` goes: unchanged when it shows another, else the first other in `order`,
    /// else None, and the window opens a new session.
    pub fn after_delete(&self, deleted: &str, order: &[String]) -> Option<Option<String>> {
        if self.chat != deleted {
            return None;
        }
        Some(order.iter().find(|id| *id != deleted).cloned())
    }
}
