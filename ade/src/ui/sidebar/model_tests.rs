//! What T3 Code 0.1.18 does with the same rows (`threadList.ts`, `threadSettled.ts`, `Sidebar.logic.ts`), and ADE's own
//! Group by project.

use serde_json::json;

use super::*;

pub const NOW: i64 = 1_797_411_600_000;

pub fn iso(at: i64) -> String {
    super::super::snooze::iso(Timestamp::from_millisecond(at).unwrap())
}

pub fn row(id: &str) -> Row {
    Row {
        id: id.into(),
        title: id.to_uppercase(),
        cwd: "/work/repo".into(),
        project: "/work/repo".into(),
        project_label: "repo".into(),
        monogram: Some("R".into()),
        ago: "now".into(),
        status: Status::Idle,
        state: "Idle".into(),
        agent: "codex".into(),
        section: Section::Active,
        archived: false,
        coordinator: false,
        nested: false,
        children: 0,
        version: String::new(),
    }
}

pub fn info(id: &str) -> SessionView {
    SessionView {
        id: id.into(),
        updated: (NOW - 60_000) as u64,
        created: (NOW - 3_600_000) as u64,
        order: None,
        unread: false,
        titled: true,
        parent: String::new(),
        forked_from: String::new(),
        side: false,
        draft: false,
        attachments: 0,
        links: Vec::new(),
        host: None,
        branch: None,
        preview: String::new(),
        draft_text: String::new(),
        draft_paths: Vec::new(),
        sidebar: json!({}),
    }
}

/// A thread to change before it is listed.
pub struct Made {
    pub row: Row,
    pub info: SessionView,
    pub draft: bool,
    pub children: Vec<Made>,
}

pub fn made(id: &str) -> Made {
    Made { row: row(id), info: info(id), draft: false, children: Vec::new() }
}

impl Made {
    pub fn section(mut self, section: Section) -> Made {
        self.row.section = section;
        self
    }
    pub fn status(mut self, status: Status) -> Made {
        self.row.status = status;
        self
    }
    pub fn updated(mut self, at: i64) -> Made {
        self.info.updated = at as u64;
        self
    }
    pub fn kept(mut self, kept: Value) -> Made {
        self.info.sidebar = kept;
        self
    }
    pub fn with(mut self, change: impl FnOnce(&mut Made)) -> Made {
        change(&mut self);
        self
    }
    pub fn thread(self) -> Rc<Thread> {
        let info = Info { kept: Kept::read(&self.info.sidebar), view: self.info };
        Rc::new(Thread { row: self.row, draft: self.draft, hidden: false, info: Some(Rc::new(info)), children: self.children.into_iter().map(Made::thread).collect() })
    }
}

fn list(made: impl IntoIterator<Item = Made>) -> Rows {
    made.into_iter().map(Made::thread).collect()
}

fn keys(items: &[Item]) -> Vec<String> {
    items.iter().map(Item::key).collect()
}

static NONE: std::sync::LazyLock<Aliases> = std::sync::LazyLock::new(Aliases::new);

pub fn asked(prefs: &Prefs) -> Asked<'_> {
    Asked { prefs, current: None, dragging: false, settled: SETTLED_FIRST, show_hidden: false, show_archived: false, whole: &[], aliases: &NONE }
}

fn built(rows: &[Rc<Thread>], asked: Asked) -> Vec<Item> {
    items(&partition(rows, asked.prefs, NOW), &[], asked)
}

fn at(items: &[Item], key: &str) -> usize {
    items.iter().position(|item| item.key() == key).unwrap_or_else(|| panic!("no {key} in {:?}", keys(items)))
}

#[test]
fn a_group_keeps_what_another_build_stored_with_it() {
    let raw = json!([{"id": "g", "name": "Launch", "icon": null, "color": "blue", "collapsed": true, "later": [1]}]);
    assert_eq!(json!(Prefs::read(&json!({ "threadGroups": raw, "threadGroupsEnabled": true })).groups), raw);
    assert!(Prefs::read(&json!({ "threadGroups": [{"id": "g", "name": " "}, 4, {"name": "x"}] })).groups.is_empty());
}

#[test]
fn a_snooze_ends_at_its_time_or_when_the_thread_asks_for_the_user_after_it() {
    let (later, earlier) = (iso(NOW + 3_600_000), iso(NOW - 60_000));
    let shelf = |kept: Value, status, updated| shelf_of(&made("a").section(Section::Snoozed).status(status).updated(updated).kept(kept).thread(), NOW, true, false);
    let since = |at: i64| json!({ "snoozedUntil": later, "snoozedAt": iso(at) });
    assert_eq!(shelf(since(NOW - 600_000), Status::Idle, NOW), Shelf::Snoozed);
    assert_eq!(shelf(json!({ "snoozedUntil": earlier }), Status::Idle, NOW), Shelf::Active);
    assert_eq!(shelf(json!({ "snoozedUntil": INDEFINITE }), Status::Idle, NOW), Shelf::Snoozed);
    for status in [Status::NeedsYou, Status::Failed, Status::Done] {
        // Asked before the snooze it means "ask me later"; what is new wakes it (BAR-39).
        assert_eq!(shelf(since(NOW - 1_000), status, NOW - 1_000), Shelf::Snoozed);
        assert_eq!(shelf(since(NOW - 1_000), status, NOW), Shelf::Active);
        assert_eq!(shelf(json!({}), status, NOW), Shelf::Snoozed);
    }
    assert_eq!(shelf(json!({}), Status::Idle, NOW), Shelf::Snoozed);
}

#[test]
fn the_keyboard_skips_what_only_divides_and_follows_a_row_that_moved() {
    let prefs = Prefs::default();
    let before = built(&list([made("a"), made("b"), made("c"), made("t").section(Section::Settled)]), asked(&prefs));
    let (c, settled) = (at(&before, "row:c"), at(&before, "shelf:settled"));
    assert_eq!((move_focus(&before, c, true), move_focus(&before, settled, false), move_focus(&before, settled, true)), (settled, c, settled));
    let next = |stood: Option<Stood>, items: &[Item]| stood.unwrap().after(items).map(|at| items[at].key());
    let b = Stood::at(&before, at(&before, "row:b"));
    // b is settled, and Settled is folded: the row now where b was has the keyboard (BAR-44).
    let after = built(&list([made("a"), made("c"), made("b").section(Section::Settled)]), asked(&prefs));
    assert_eq!(next(b.clone(), &after).as_deref(), Some("row:c"));
    let pinned = built(&list([made("b").section(Section::Pinned), made("a"), made("c")]), asked(&prefs));
    assert_eq!(next(b.clone(), &pinned).as_deref(), Some("row:b"));
    assert_eq!(next(Stood::at(&before, settled), &after[..2]).as_deref(), Some("row:a"));
    assert_eq!(b.unwrap().after(&[]), None);
    let nested = built(&list([made("p").with(|made| made.children.push(self::made("k"))), made("a")]), asked(&prefs));
    let gone = built(&list([made("a"), made("p"), made("k").section(Section::Settled)]), asked(&prefs));
    assert_eq!(next(Stood::at(&nested, at(&nested, "row:k")), &gone).as_deref(), Some("row:p"));
}
