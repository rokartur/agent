//! `index.log` as `Store::open` reads it, replayed without opening the store: which record each session, project and
//! the layout read from, which records a newer record replaced, and which records only a newer Agent reads. The rules
//! are `ade_core::store`'s own (`IndexRecord`, `Incompatible`, `Store::compact`); the tests check them against
//! `Store::open` itself.

use std::collections::HashSet;
use std::ops::Range;

use ade_core::store::{Project, SessionMeta};
use serde_json::Value;

use super::frames::{self, Scan};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Session(String),
    Project(String),
    Layout,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A record this build reads, and what it sets.
    Readable(Key),
    /// A whole record this build cannot read: a newer Agent's. It hides the key it names until a readable record of
    /// that key follows, as `Incompatible::observe` does.
    Newer(Option<Key>),
}

#[derive(Clone, Debug)]
pub struct Entry {
    /// The record in the file, header included.
    pub range: Range<usize>,
    pub kind: Kind,
}

/// One replay of the index's whole records, in file order.
#[derive(Clone, Debug)]
pub struct Index {
    pub scan: Scan,
    pub entries: Vec<Entry>,
    /// Each project and session `Store::open` lists, in its order, with the entry it reads from.
    pub projects: Vec<(String, usize)>,
    pub sessions: Vec<(String, usize)>,
    pub layout: Option<usize>,
    /// Keys whose latest record only a newer Agent reads: this build leaves them out.
    pub hidden: HashSet<Key>,
}

pub fn valid_session_id(id: &str) -> bool {
    !matches!(id, "" | "." | "..") && !id.contains(['/', '\\', '\0']) && !(cfg!(windows) && id.contains(':'))
}

/// What one record is to this build, as `IndexRecord::try_from` decides it.
pub fn classify(payload: &[u8]) -> Kind {
    let Ok(value) = serde_json::from_slice::<Value>(payload) else { return Kind::Newer(None) };
    let readable = match value.get("kind") {
        Some(kind) if kind == "project" => serde_json::from_value::<Project>(value.clone()).ok().map(|project| Key::Project(project.path)),
        Some(kind) if kind == "layout" => layout_reads(&value).then_some(Key::Layout),
        None if value["id"].as_str().is_some_and(valid_session_id) => serde_json::from_value::<SessionMeta>(value.clone()).ok().map(|meta| Key::Session(meta.id)),
        _ => None,
    };
    match readable {
        Some(key) => Kind::Readable(key),
        None => Kind::Newer(hidden_key(&value)),
    }
}

/// `Layout` in `ade_core::store`: `kind`, a `dock` of any shape, and an `id` that is absent or `null`.
fn layout_reads(value: &Value) -> bool {
    value.as_object().is_some_and(|object| object.contains_key("dock") && object.get("id").is_none_or(Value::is_null))
}

/// The key an unreadable record hides, as `Incompatible::observe` reads it.
fn hidden_key(value: &Value) -> Option<Key> {
    match value.get("kind") {
        None => value["id"].as_str().map(|id| Key::Session(id.to_owned())),
        Some(kind) if kind == "project" => value["path"].as_str().map(|path| Key::Project(path.to_owned())),
        Some(kind) if kind == "layout" => Some(Key::Layout),
        _ => None,
    }
}

fn put(list: &mut Vec<(String, usize)>, name: &str, at: usize) {
    match list.iter_mut().find(|(known, _)| known == name) {
        Some(entry) => entry.1 = at,
        None => list.push((name.to_owned(), at)),
    }
}

/// Replays every whole record of `bytes`, those after a damaged one included: a repair keeps them.
pub fn read(bytes: &[u8]) -> Index {
    let scan = frames::scan(bytes);
    let entries: Vec<Entry> = (0..scan.frames.len()).map(|at| Entry { range: scan.frames[at].clone(), kind: classify(scan.payload(bytes, at)) }).collect();
    let (mut projects, mut sessions, mut layout) = (Vec::new(), Vec::new(), None);
    let mut hidden = HashSet::new();
    for (at, entry) in entries.iter().enumerate() {
        match &entry.kind {
            Kind::Newer(Some(key)) => {
                hidden.insert(key.clone());
            }
            Kind::Newer(None) => {}
            Kind::Readable(key) => {
                hidden.remove(key);
                match key {
                    Key::Session(id) => put(&mut sessions, id, at),
                    Key::Project(path) => put(&mut projects, path, at),
                    Key::Layout => layout = Some(at),
                }
            }
        }
    }
    sessions.retain(|(id, _)| !hidden.contains(&Key::Session(id.clone())));
    projects.retain(|(path, _)| !hidden.contains(&Key::Project(path.clone())));
    if hidden.contains(&Key::Layout) {
        layout = None;
    }
    Index { scan, entries, projects, sessions, layout, hidden }
}

impl Index {
    /// Sessions, projects and the layout this build shows.
    pub fn live(&self) -> usize {
        self.sessions.len() + self.projects.len() + usize::from(self.layout.is_some())
    }

    /// Records this build reads: `written` in `Store`, which compacts once it passes 4× `live`.
    pub fn readable(&self) -> usize {
        self.entries.iter().filter(|entry| matches!(entry.kind, Kind::Readable(_))).count()
    }

    pub fn newer(&self) -> usize {
        self.entries.len() - self.readable()
    }

    /// The entries `reclaimed` keeps, in the order it writes them: `Store::compact`'s, newer records first.
    fn kept(&self) -> Vec<usize> {
        let mut kept: Vec<usize> = (0..self.entries.len()).filter(|&at| matches!(self.entries[at].kind, Kind::Newer(_))).collect();
        kept.extend(self.projects.iter().map(|(_, at)| *at));
        kept.extend(self.sessions.iter().map(|(_, at)| *at));
        kept.extend(self.layout);
        kept
    }

    /// Readable records a later one replaced, or that a newer Agent's record hides: what `Reclaim` drops.
    pub fn superseded(&self) -> (usize, u64) {
        let kept: HashSet<usize> = self.kept().into_iter().collect();
        let dropped = (0..self.entries.len()).filter(|at| !kept.contains(at));
        dropped.fold((0, 0), |(count, bytes), at| (count + 1, bytes + self.entries[at].range.len() as u64))
    }

    /// The index rewritten as `Store::compact` writes it, with each kept record's bytes as they are in the file.
    pub fn reclaimed(&self, bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for at in self.kept() {
            out.extend_from_slice(&bytes[self.entries[at].range.clone()]);
        }
        out
    }

    /// The record `Store::open` reads session `id` from, or why it reads none.
    pub fn session(&self, id: &str) -> Lookup {
        if let Some((_, at)) = self.sessions.iter().find(|(known, _)| known == id) {
            return Lookup::Readable(*at);
        }
        if self.hidden.contains(&Key::Session(id.to_owned())) { Lookup::Newer } else { Lookup::Absent }
    }

    /// Every session id and project path a record names, readable or not.
    pub fn named(&self) -> (HashSet<String>, HashSet<String>) {
        let (mut sessions, mut projects) = (HashSet::new(), HashSet::new());
        for entry in &self.entries {
            match &entry.kind {
                Kind::Readable(Key::Session(id)) | Kind::Newer(Some(Key::Session(id))) => {
                    sessions.insert(id.clone());
                }
                Kind::Readable(Key::Project(path)) | Kind::Newer(Some(Key::Project(path))) => {
                    projects.insert(path.clone());
                }
                _ => {}
            }
        }
        (sessions, projects)
    }

    /// The state a store opened on this index would have, for comparing two indexes: each key and the bytes it reads.
    pub fn state<'a>(&self, bytes: &'a [u8]) -> State<'a> {
        let payload = |at: usize| &bytes[self.entries[at].range.start + 8..self.entries[at].range.end];
        let mut newer: Vec<&[u8]> = (0..self.entries.len()).filter(|&at| matches!(self.entries[at].kind, Kind::Newer(_))).map(payload).collect();
        newer.sort();
        let mut projects: Vec<(String, &[u8])> = self.projects.iter().map(|(path, at)| (path.clone(), payload(*at))).collect();
        projects.sort();
        let mut sessions: Vec<(String, &[u8])> = self.sessions.iter().map(|(id, at)| (id.clone(), payload(*at))).collect();
        sessions.sort();
        let mut hidden: Vec<String> = self.hidden.iter().map(|key| format!("{key:?}")).collect();
        hidden.sort();
        State { projects, sessions, layout: self.layout.map(payload), newer, hidden }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Lookup {
    Readable(usize),
    /// A newer Agent saved it last.
    Newer,
    Absent,
}

#[derive(Debug, PartialEq, Eq)]
pub struct State<'a> {
    projects: Vec<(String, &'a [u8])>,
    sessions: Vec<(String, &'a [u8])>,
    layout: Option<&'a [u8]>,
    newer: Vec<&'a [u8]>,
    hidden: Vec<String>,
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::doctor::frames::framed;
    use serde_json::json;

    pub fn index(records: &[Value]) -> Vec<u8> {
        let payloads: Vec<Vec<u8>> = records.iter().map(|record| serde_json::to_vec(record).unwrap()).collect();
        framed(payloads.iter().map(Vec::as_slice))
    }

    pub fn session(id: &str, title: &str) -> Value {
        json!({"id": id, "cwd": "/code/app", "command": ["agent", "acp"], "title": title, "updated": 1})
    }

    pub fn project(path: &str, name: &str) -> Value {
        json!({"kind": "project", "path": path, "name": name})
    }

    #[test]
    fn records_read_as_ade_core_reads_them() {
        let read = |value: Value| classify(&serde_json::to_vec(&value).unwrap());
        assert_eq!(read(session("a", "A")), Kind::Readable(Key::Session("a".into())));
        assert_eq!(read(project("/p", "P")), Kind::Readable(Key::Project("/p".into())));
        assert_eq!(read(json!({"kind": "layout", "id": null, "dock": {"kind": "tabs"}})), Kind::Readable(Key::Layout));
        assert_eq!(read(json!({"kind": "layout", "dock": null})), Kind::Readable(Key::Layout));
        // A field of a newer type, a newer kind, a layout with an id: unreadable, and each hides what it names.
        assert_eq!(read(json!({"id": "a", "updated": "yesterday"})), Kind::Newer(Some(Key::Session("a".into()))));
        assert_eq!(read(json!({"kind": "project", "path": "/p", "name": 7})), Kind::Newer(Some(Key::Project("/p".into()))));
        assert_eq!(read(json!({"kind": "layout", "id": "x", "dock": {}})), Kind::Newer(Some(Key::Layout)));
        assert_eq!(read(json!({"kind": "workspace", "id": "w"})), Kind::Newer(None));
        assert_eq!(read(json!({"id": "../escape"})), Kind::Newer(Some(Key::Session("../escape".into()))));
        assert_eq!(read(json!([1, 2])), Kind::Newer(None));
        assert_eq!(classify(b"not json"), Kind::Newer(None));
    }

    #[test]
    fn the_last_readable_record_wins_and_a_newer_one_hides_its_key_until_a_readable_one_follows() {
        let records = [
            session("a", "first"),
            project("/p", "P"),
            session("b", "B"),
            session("a", "second"),
            json!({"id": "b", "updated": "newer"}),
            json!({"kind": "layout", "dock": {}}),
            json!({"kind": "project", "path": "/p", "name": 1}),
            project("/p", "P again"),
            json!({"kind": "layout", "id": 1, "dock": {}}),
        ];
        let bytes = index(&records);
        let read = read(&bytes);
        assert_eq!(read.sessions, [("a".to_string(), 3)]);
        assert_eq!(read.projects, [("/p".to_string(), 7)]);
        assert_eq!(read.layout, None, "a newer layout record hides the older one");
        assert_eq!((read.live(), read.readable(), read.newer()), (2, 6, 3));
        assert_eq!(read.session("b"), Lookup::Newer);
        assert_eq!(read.session("a"), Lookup::Readable(3));
        assert_eq!(read.session("c"), Lookup::Absent);
        // Kept: the three newer records, then /p, then a. Dropped: a's first, /p's first, b's readable one, the layout.
        let (count, _) = read.superseded();
        assert_eq!(count, 4);
        let again = super::read(&read.reclaimed(&bytes));
        assert_eq!(again.state(&read.reclaimed(&bytes)), read.state(&bytes));
        assert_eq!(again.superseded().0, 0);
    }
}
