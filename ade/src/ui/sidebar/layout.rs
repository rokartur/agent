//! Which items a thread's row shows and on which of its lines (`sidebarRowLayout`).

use serde_json::{Map, Value};

use super::prefs::StoredLayout;

pub const LINES: [&str; 4] = ["top", "middle", "bottom", "hidden"];
const HIDDEN: usize = 3;
const SPACERS: usize = 6;

const DEFAULT: [&[&str]; 4] = [&["title", "time"], &["projectIcon", "projectName", "spacer", "environment:wide"], &[], &["branch:wide", "terminals", "subagents", "pullRequest", "issues", "agents"]];

/// An item without its form: `title:wrap` is the title.
pub fn item(token: &str) -> &str {
    token.split(':').next().unwrap_or(token)
}

pub fn known(token: &str) -> bool {
    DEFAULT.iter().copied().flatten().any(|each| item(each) == item(token))
}

/// The items of each line, `LINES` in order, and what a later build keeps beside them.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub lines: [Vec<String>; 4],
    pub extra: Map<String, Value>,
}

struct Placing {
    layout: Layout,
    seen: Vec<String>,
    spacers: usize,
}

impl Placing {
    fn add(&mut self, line: usize, token: &str) {
        let id = item(token);
        if id == "spacer" {
            if line != HIDDEN && self.spacers < SPACERS {
                self.spacers += 1;
                self.layout.lines[line].push(token.into());
            }
            return;
        }
        if known(token) {
            if self.seen.iter().any(|seen| seen == id) || id == "title" && line == HIDDEN {
                return;
            }
            self.seen.push(id.into());
        }
        self.layout.lines[line].push(token.into());
    }
}

/// Every item in one place. What this build does not know keeps its line and form, and the first desktop builds stored
/// an item's line in place of a line's items.
pub fn resolve(raw: &StoredLayout) -> Layout {
    let mut placing = Placing { layout: Layout { lines: Default::default(), extra: raw.clone() }, seen: Vec::new(), spacers: 0 };
    let items = |line: &str| raw.get(line).and_then(Value::as_array);
    for (at, line) in LINES.iter().enumerate() {
        placing.layout.extra.remove(*line);
        // The middle line was called `title` once.
        let list = items(line).or_else(|| items("title").filter(|_| *line == "middle" && !raw.contains_key("middle")));
        for token in list.into_iter().flatten().filter_map(Value::as_str) {
            placing.add(at, token);
        }
    }
    for (id, line) in raw {
        let line = line.as_str().map(|line| if line == "title" { "middle" } else { line });
        if let Some(at) = LINES.iter().position(|each| Some(*each) == line)
            && known(id)
        {
            placing.add(at, id);
            placing.layout.extra.remove(id);
        }
    }
    let by_item = !LINES.iter().any(|line| items(line).is_some());
    for (at, tokens) in DEFAULT.iter().enumerate() {
        for token in tokens.iter().filter(|token| **token != "spacer" || by_item) {
            placing.add(at, token);
        }
    }
    placing.layout
}

impl Layout {
    /// Whether an empty `line` is drawn all the same.
    pub fn keeps(&self, line: usize) -> bool {
        self.extra.get("keep").and_then(Value::as_array).is_some_and(|keep| keep.iter().any(|kept| kept == LINES[line]))
    }

    pub fn is_hidden(&self, id: &str) -> bool {
        self.lines[HIDDEN].iter().any(|token| item(token) == id)
    }

    /// With an item moved to the place `to` of `line`, or to its end. The title is always shown, and a spacer has
    /// nothing to hide.
    pub fn moved(&self, from: (usize, usize), line: usize, to: Option<usize>) -> Layout {
        let mut next = self.clone();
        let token = &self.lines[from.0][from.1];
        if !known(token) || line == HIDDEN && ["title", "spacer"].contains(&item(token)) {
            return next;
        }
        let token = next.lines[from.0].remove(from.1);
        let end = next.lines[line].len();
        next.lines[line].insert(to.unwrap_or(end).min(end), token);
        next
    }

    /// With one more spacer at the end of the first line, while there may be another.
    pub fn with_spacer(&self) -> Option<Layout> {
        let spacers = self.lines.iter().flatten().filter(|token| item(token) == "spacer").count();
        (spacers < SPACERS).then(|| {
            let mut next = self.clone();
            next.lines[0].push("spacer".into());
            next
        })
    }

    pub fn stored(&self) -> Value {
        let mut stored = self.extra.clone();
        stored.extend(LINES.iter().zip(&self.lines).map(|(line, items)| (line.to_string(), items.clone().into())));
        stored.into()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(raw: Value) -> Layout {
        resolve(raw.as_object().unwrap())
    }

    #[test]
    fn an_edit_keeps_the_items_forms_and_lines_of_a_later_build() {
        let layout = read(json!({ "top": ["title:wrap", "future:short"], "middle": ["branch:next"], "bottom": [], "hidden": ["title"], "later": ["next"] }));
        let moved = layout.moved((0, 0), 2, None);
        assert_eq!(read(moved.stored()), moved);
        assert_eq!(moved.extra["later"], json!(["next"]));
        assert!(moved.lines[1].contains(&"branch:next".into()) && moved.lines[0].contains(&"future:short".into()) && moved.lines[2].contains(&"title:wrap".into()));
        assert!(!moved.is_hidden("title"));
        assert_eq!(layout.moved((0, 0), HIDDEN, None), layout);
    }

    #[test]
    fn the_first_builds_form_and_an_empty_one_read_too() {
        let old = read(json!({ "projectName": "bottom", "title": "top", "unrecognized": "future" }));
        assert_eq!(old.extra, *json!({ "unrecognized": "future" }).as_object().unwrap());
        assert!(old.lines[2].contains(&"projectName".into()) && old.lines[0].contains(&"title".into()));
        let empty = read(json!({}));
        assert_eq!(empty.lines, DEFAULT.map(|line| line.iter().map(|token| token.to_string()).collect::<Vec<_>>()));
        assert!(read(json!({ "keep": ["bottom"] })).keeps(2) && !empty.keeps(2));
        let six = std::iter::successors(Some(empty), Layout::with_spacer).last().unwrap();
        assert_eq!((six.lines.iter().flatten().filter(|token| *token == "spacer").count(), read(six.stored())), (6, six.clone()));
    }
}
