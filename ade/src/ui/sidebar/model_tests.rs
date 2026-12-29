//! What T3 Code 0.1.18 does with the same rows (`threadList.ts`, `threadSettled.ts`, `Sidebar.logic.ts`), and ADE's own
//! Group by project.

use serde_json::json;

use super::super::prefs::{active_space, key, save_space};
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
    pub fn project(mut self, project: &str) -> Made {
        self.row.project = project.into();
        self.row.project_label = folder_name(project).into();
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
    fn group(self, group: &str) -> Made {
        self.kept(json!({ "group": group }))
    }
    fn order(mut self, order: i64) -> Made {
        self.info.order = Some(order);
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

fn ids(rows: &[Rc<Thread>]) -> Vec<&str> {
    rows.iter().map(|row| row.id()).collect()
}

fn keys(items: &[Item]) -> Vec<String> {
    items.iter().map(Item::key).collect()
}

pub fn prefs(raw: Value) -> Prefs {
    Prefs::read(&raw)
}

fn grouped(more: Value) -> Prefs {
    let mut raw = json!({ "threadGroupsEnabled": true, "threadGroups": [{"id": "g1", "name": "Launch"}, {"id": "g2", "name": "Docs"}] });
    raw.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    prefs(raw)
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
fn preferences_start_from_t3s_defaults_and_drop_what_is_out_of_range() {
    let prefs = Prefs::default();
    assert!(prefs.working_shelf && prefs.confirm_delete && prefs.auto_settle_on_merge && prefs.shelves.working);
    assert!(!prefs.boring && !prefs.multiline && !prefs.groups_enabled && !prefs.confirm_unpin && !prefs.confirm_archive && !prefs.hide_tagged);
    assert!(!prefs.auto_settle_keep_pull_requests && !prefs.shelves.snoozed && !prefs.shelves.settled);
    assert_eq!((prefs.auto_settle_days, prefs.project_sort, prefs.thread_sort, prefs.grouping), (Some(7), ProjectSort::UpdatedAt, ThreadSort::UpdatedAt, Grouping::Repository));
    assert_eq!(prefs.snooze_presets, super::super::snooze::defaults());
    let odd = Prefs::read(&json!({
        "sidebarAutoSettleAfterDays": 500, "hiddenThreadTags": ["wip", 1, null, "later"], "sidebarProjectSortOrder": "alphabetical", "confirmThreadDelete": "yes",
        "snoozePresets": [{"kind": "after", "minutes": 0}], "hiddenNavigationEntries": ["issues", "schedules"],
        "sidebarRowLayout": {"project": "top", "sparkline": "bottom", "middle": ["title", 4], "bad": 7},
    }));
    assert_eq!((odd.auto_settle_days, odd.project_sort, odd.confirm_delete), (Some(7), ProjectSort::UpdatedAt, true));
    assert_eq!((&odd.hidden_tags[..], &odd.snooze_presets), (&["wip".to_string(), "later".into()][..], &prefs.snooze_presets));
    assert_eq!(Value::from(odd.row_layout), json!({"project": "top", "sparkline": "bottom", "middle": ["title"]}));
    assert_eq!(odd.hidden_navigation, [super::super::prefs::Entry::Issues]);
    for (days, kept) in [(json!(null), None), (json!(1), Some(1)), (json!(90), Some(90)), (json!(0), Some(7)), (json!(91), Some(7)), (json!(1.5), Some(7))] {
        assert_eq!(Prefs::read(&json!({ "sidebarAutoSettleAfterDays": days })).auto_settle_days, kept);
    }
}

#[test]
fn a_group_keeps_what_another_build_stored_with_it() {
    let raw = json!([{"id": "g", "name": "Launch", "icon": null, "color": "blue", "collapsed": true, "later": [1]}]);
    assert_eq!(json!(Prefs::read(&json!({ "threadGroups": raw, "threadGroupsEnabled": true })).groups), raw);
    assert!(Prefs::read(&json!({ "threadGroups": [{"id": "g", "name": " "}, 4, {"name": "x"}] })).groups.is_empty());
}

#[test]
fn a_space_needs_a_name_and_projects_and_matches_the_scope_in_any_order() {
    let raw =
        json!({ "projectSpaces": [{"name": "Work", "projects": ["/a", "/b"]}, {"name": " ", "projects": ["/x"]}, {"name": "Empty", "projects": []}, null, 4, {"name": "Home", "projects": ["/c"]}] });
    let spaces = Prefs::read(&raw).spaces;
    let names = |spaces: &[super::super::prefs::Space]| spaces.iter().map(|space| space.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&spaces), ["Work", "Home"]);
    assert_eq!(active_space(&spaces, &["/b".into(), "/a".into()]).map(|space| space.name.as_str()), Some("Work"));
    assert!(active_space(&spaces, &["/a".into()]).is_none() && active_space(&spaces, &[]).is_none());
    assert_eq!(names(&save_space(&spaces, " Lab ", &["/d".into()])), ["Work", "Home", "Lab"]);
    let renamed = save_space(&spaces, "work", &["/d".into()]);
    assert_eq!((names(&renamed), &renamed[0].projects), (vec!["work".into(), "Home".into()], &vec!["/d".to_string()]));
    assert_eq!(save_space(&spaces, "  ", &["/d".into()]), spaces);
}

#[test]
fn hiding_the_last_computer_of_the_scope_widens_it_until_it_shows_again() {
    let computers = BTreeMap::from([("/work/repo".to_string(), vec![LOCAL.to_string()]), ("/work/other".into(), vec![LOCAL.into(), "studio".into()])]);
    let scoped = prefs(json!({ "projectScope": ["/work/repo"] }));
    let hidden = scoped.hide_environments(&[LOCAL.into()], &computers);
    assert_eq!(hidden, [(key::HIDDEN_ENVIRONMENTS, json!([LOCAL])), (key::PROJECT_SCOPE, json!([])), (key::REMEMBERED_SCOPE, json!(["/work/repo"]))]);
    let widened = prefs(hidden.into_iter().map(|(key, value)| (key.to_string(), value)).collect::<serde_json::Map<_, _>>().into());
    let shown = widened.hide_environments(&[], &computers);
    assert_eq!(shown, [(key::HIDDEN_ENVIRONMENTS, json!([])), (key::PROJECT_SCOPE, json!(["/work/repo"])), (key::REMEMBERED_SCOPE, json!([]))]);
    assert_eq!(scoped.hide_environments(&["studio".into()], &computers).len(), 1);
}

#[test]
fn the_footer_lists_the_entries_the_device_keeps() {
    use super::super::prefs::Entry;
    let some = prefs(json!({ "hiddenNavigationEntries": ["issues"] }));
    assert_eq!(some.navigation().collect::<Vec<_>>(), [Entry::PullRequests, Entry::Usage]);
    assert_eq!((some.navigation_summary(), Prefs::default().navigation_summary()), ("2 of 3 on".into(), "3 of 3 on".into()));
}

#[test]
fn a_pinned_thread_stays_out_of_working_and_a_grouped_one_in_its_group() {
    let shelf = |made: Made, working, grouped| shelf_of(&made.thread(), NOW, working, grouped);
    assert_eq!(shelf(made("a").section(Section::Pinned).status(Status::Working), true, false), Shelf::Pinned);
    assert_eq!(shelf(made("b").status(Status::Working), true, false), Shelf::Working);
    assert_eq!(shelf(made("b").status(Status::Waiting), true, false), Shelf::Working);
    assert_eq!(shelf(made("b").status(Status::Working), false, false), Shelf::Active);
    assert_eq!(shelf(made("c").status(Status::Working), true, true), Shelf::Active);
    assert_eq!(shelf(made("d").status(Status::NeedsYou), true, false), Shelf::Active);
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
fn a_turn_sent_after_the_settle_reopens_the_thread() {
    let shelf = |status, updated, kept: Value| shelf_of(&made("a").section(Section::Settled).status(status).updated(updated).kept(kept).thread(), NOW, true, false);
    let settled = iso(NOW - 600_000);
    assert_eq!(shelf(Status::Idle, NOW, json!({ "settledAt": settled })), Shelf::Settled);
    assert_eq!(shelf(Status::Working, NOW, json!({ "settledAt": settled })), Shelf::Working);
    assert_eq!(shelf(Status::Working, NOW, json!({ "settledAt": settled, "settledRunning": true })), Shelf::Settled);
}

#[test]
fn each_shelf_has_its_own_order() {
    let rows = list([
        made("s1").section(Section::Snoozed).kept(json!({ "snoozedUntil": INDEFINITE })),
        made("s2").section(Section::Snoozed).kept(json!({ "snoozedUntil": iso(NOW + 7_200_000) })),
        made("s3").section(Section::Snoozed).kept(json!({ "snoozedUntil": iso(NOW + 60_000) })),
        made("t1").section(Section::Settled).kept(json!({ "settledAt": iso(NOW - 50_000) })),
        made("t2").section(Section::Settled).kept(json!({ "settledAt": iso(NOW - 5_000) })),
        made("w1").status(Status::Working).updated(NOW - 9_000),
        made("w2").status(Status::Working).updated(NOW - 1_000),
        made("a1").updated(NOW - 1_000),
        made("a2").status(Status::NeedsYou).updated(NOW - 90_000),
        made("a3").status(Status::Done).updated(NOW - 5_000),
    ]);
    let parts = partition(&rows, &Prefs::default(), NOW);
    assert_eq!((ids(&parts.snoozed), ids(&parts.settled)), (vec!["s3", "s2", "s1"], vec!["t2", "t1"]));
    assert_eq!((ids(&parts.working), ids(&parts.active)), (vec!["w2", "w1"], vec!["a3", "a2", "a1"]));
    assert_eq!((parts.woke.len(), parts.next_wake), (0, Some(NOW + 60_000)));
    assert_eq!(partition(&rows[..1], &Prefs::default(), NOW).next_wake, None);
}

#[test]
fn what_ended_is_listed_for_the_window_to_store() {
    let rows = list([
        made("x").section(Section::Snoozed).kept(json!({ "snoozedUntil": iso(NOW - 1) })),
        made("y").section(Section::Settled).status(Status::Working).updated(NOW).kept(json!({ "settledAt": iso(NOW - 9) })),
        made("d").kept(json!({ "discardedAt": iso(NOW - 1000) })).with(|made| made.draft = true),
        made("a"),
    ]);
    let parts = partition(&rows, &Prefs::default(), NOW);
    assert_eq!(parts.woke, ["x", "y"]);
    assert!(parts.drafts.is_empty());
    assert_eq!(parts.discarded, [("d".to_string(), NOW - 1000)]);
}

fn project(title: &str, monogram: Option<&str>, rows: Vec<Row>) -> Group {
    Group { title: title.into(), kind: Kind::Project { label: folder_name(title).into(), monogram: monogram.map(Into::into), pinned: false, hidden: false }, rows }
}

#[test]
fn cores_groups_join_the_kept_state_with_the_nested_rows_under_theirs() {
    let nested = |id: &str| Row { nested: true, ..row(id) };
    let mut hidden = project("/work/hidden", Some("H"), vec![row("h")]);
    hidden.kind = Kind::Project { label: "hidden".into(), monogram: None, pinned: false, hidden: true };
    let groups = [Group { title: "Drafts".into(), kind: Kind::Drafts, rows: vec![row("draft")] }, project("/work/repo", Some("R"), vec![row("p"), nested("child"), row("p")]), hidden];
    let rows = threads(&groups, &infos(&[info("p"), info("child")], &[]));
    assert_eq!(ids(&rows), ["draft", "p", "h"]);
    assert!(rows[0].draft && rows[2].hidden && !rows[1].draft && !rows[1].hidden);
    assert_eq!((ids(&rows[1].children), rows[1].info.is_some(), rows[0].info.is_some()), (vec!["child"], true, false));
}

#[test]
fn the_inbox_lists_drafts_pinned_needs_you_working_and_idle_then_the_folded_shelves() {
    let rows = list([
        made("d").with(|made| made.draft = true),
        made("p").section(Section::Pinned),
        made("a"),
        made("n").status(Status::NeedsYou),
        made("u").with(|made| made.info.unread = true),
        made("w").status(Status::Working),
        made("s").section(Section::Snoozed),
        made("t").section(Section::Settled),
    ]);
    let prefs = Prefs::default();
    let items = built(&rows, asked(&prefs));
    assert_eq!(
        keys(&items),
        [
            "row:d",
            "divider:drafts",
            "boundary:pinned",
            "row:p",
            "boundary:needs-you",
            "row:n",
            "row:u",
            "shelf:working",
            "row:w",
            "boundary:active",
            "row:a",
            "spacer",
            "shelf:snoozed",
            "shelf:settled"
        ]
    );
    let shelves: Vec<_> = items.iter().filter_map(|item| if let Item::Shelf { is, count, expanded } = item { Some((*is, *count, *expanded)) } else { None }).collect();
    assert_eq!(shelves, [(Shelf::Working, 1, true), (Shelf::Snoozed, 1, false), (Shelf::Settled, 1, false)]);
}

#[test]
fn a_folded_shelf_keeps_the_open_thread_and_settled_comes_in_pages() {
    let prefs = Prefs::default();
    let rows = list([made("a"), made("t").section(Section::Settled)]);
    assert_eq!(keys(&built(&rows, Asked { current: Some("t"), ..asked(&prefs) })), ["boundary:active", "row:a", "spacer", "shelf:settled", "row:t"]);
    let rows = list((0..12).map(|index| made(&format!("t{index}")).section(Section::Settled).kept(json!({ "settledAt": iso(NOW - index * 1000) }))));
    let open = self::prefs(json!({ "shelvesExpanded": { "settled": true } }));
    let shown = |settled, current| built(&rows, Asked { settled, current, ..asked(&open) }).iter().filter(|item| item.row().is_some()).count();
    assert_eq!((shown(SETTLED_FIRST, None), shown(SETTLED_FIRST, Some("t11")), shown(35, None)), (10, 11, 12));
    assert_eq!(built(&rows, asked(&open)).last(), Some(&Item::More { of: More::Settled, count: 2 }));
}

#[test]
fn an_empty_list_is_empty_and_settled_stands_under_any_other() {
    let prefs = Prefs::default();
    assert_eq!(built(&[], asked(&prefs)), []);
    assert_eq!(keys(&built(&list([made("a")]), asked(&prefs))), ["boundary:active", "row:a", "spacer", "shelf:settled"]);
}

#[test]
fn a_drag_shows_the_empty_pinned_and_idle_to_drop_on() {
    let (rows, prefs) = (list([made("n").status(Status::NeedsYou)]), Prefs::default());
    let boundaries = |dragging| built(&rows, Asked { dragging, ..asked(&prefs) }).iter().filter_map(|item| if let Item::Boundary { is, .. } = item { Some(*is) } else { None }).collect::<Vec<_>>();
    assert_eq!(boundaries(false), [Boundary::NeedsYou]);
    assert_eq!(boundaries(true), [Boundary::Pinned, Boundary::NeedsYou, Boundary::Idle]);
}

#[test]
fn a_groups_members_stand_under_its_heading_in_one_place() {
    let rows = list([
        made("a").updated(NOW - 1_000),
        made("g-old").status(Status::NeedsYou).updated(NOW - 90_000).group("g1"),
        made("b").updated(NOW - 5_000),
        made("g-new").status(Status::Working).updated(NOW - 2_000).group("g1"),
    ]);
    let open = grouped(json!({}));
    let items = built(&rows, asked(&open));
    // The member that needs the user takes the whole group to Needs you.
    assert_eq!(keys(&items)[..5], ["boundary:needs-you", "group:g1", "row:g-old", "row:g-new", "boundary:active"]);
    let Item::Group(heading) = &items[1] else { panic!() };
    assert_eq!((heading.urgency, heading.rows.len()), (Some(Status::NeedsYou), 2));
    let folded = grouped(json!({ "threadGroups": [{"id": "g1", "name": "Launch", "collapsed": true}] }));
    assert!(!keys(&built(&rows, asked(&folded))).contains(&"row:g-old".into()));
    // With groups off the members are plain rows and keep their group.
    let off = built(&rows, asked(&grouped(json!({ "threadGroupsEnabled": false }))));
    assert_eq!((off.iter().filter(|item| matches!(item, Item::Group(_))).count(), off.iter().filter(|item| item.row().is_some()).count()), (0, 4));
}

#[test]
fn a_pinned_member_takes_its_group_to_pinned_with_the_others_after_it() {
    let rows = list([
        made("p").section(Section::Pinned).order(5),
        made("q1").section(Section::Pinned).order(10).group("g1"),
        // Never dragged, so it has no place: by its age alone it would come first.
        made("q2").group("g1"),
        made("a"),
    ]);
    let prefs = grouped(json!({}));
    assert_eq!(ids(&partition(&rows, &prefs, NOW).pinned), ["p", "q1", "q2"]);
    assert_eq!(keys(&built(&rows, asked(&prefs)))[1..5], ["row:p", "group:g1", "row:q1", "row:q2"]);
}

#[test]
fn the_plain_sidebar_lists_active_by_project_six_rows_a_folder() {
    let mut made_rows = vec![made("p").section(Section::Pinned)];
    made_rows.extend((0..8).map(|index| made(&format!("r{index}")).status(if index == 0 { Status::Working } else { Status::Idle }).updated(NOW - index)));
    made_rows.extend([made("o").project("/work/other"), made("s").section(Section::Snoozed)]);
    let (rows, prefs) = (list(made_rows), prefs(json!({ "boringSidebarEnabled": true })));
    let items = built(&rows, asked(&prefs));
    assert_eq!(keys(&items)[1..3], ["row:p", "folder:/work/repo"]);
    assert!(!keys(&items).contains(&"shelf:working".into()));
    assert_eq!(items[at(&items, "more:/work/repo")], Item::More { of: More::Folder("/work/repo".into()), count: 2 });
    assert!(at(&items, "shelf:snoozed") > at(&items, "folder:/work/other"));
    let whole = ["/work/repo".to_string()];
    let all = built(&rows, Asked { whole: &whole, ..asked(&prefs) });
    assert_eq!(all[at(&all, "more:/work/repo")], Item::More { of: More::Folder("/work/repo".into()), count: 0 });
    assert_eq!(all.iter().filter(|item| item.row().is_some_and(|row| row.folder.as_deref() == Some("/work/repo"))).count(), 8);
}

#[test]
fn the_folders_keep_the_order_the_preferences_ask_for() {
    let rows = list([made("0").project("/one").updated(3), made("1").project("/two").updated(5), made("2").project("/three").updated(4)]);
    let order = |raw: Value, known: &[Folder]| {
        let prefs = prefs(raw);
        items(&partition(&rows, &prefs, NOW), known, asked(&prefs)).iter().filter_map(|item| if let Item::Folder(folder) = item { Some(folder.project.clone()) } else { None }).collect::<Vec<_>>()
    };
    assert_eq!(order(json!({ "boringSidebarEnabled": true }), &[]), ["/two", "/three", "/one"]);
    let manual = json!({ "boringSidebarEnabled": true, "sidebarProjectSortOrder": "manual", "projectOrder": ["/one", "/two"] });
    assert_eq!(order(manual.clone(), &[]), ["/one", "/two", "/three"]);
    // A pinned project has its folder first, though nothing is in it.
    let mut empty = project("/empty", Some("E"), Vec::new());
    empty.kind = Kind::Project { label: "empty".into(), monogram: None, pinned: true, hidden: false };
    assert_eq!(order(manual, &known_folders(&[empty])), ["/empty", "/one", "/two", "/three"]);
}

#[test]
fn hidden_tags_leave_the_list() {
    let rows = list([made("a"), made("b").kept(json!({ "tags": ["bot"] }))]);
    let prefs = prefs(json!({ "hideTaggedThreads": true, "hiddenThreadTags": ["bot"] }));
    assert_eq!(keys(&built(&rows, asked(&prefs))), ["boundary:active", "row:a", "spacer", "shelf:settled"]);
    let other = self::prefs(json!({ "hideTaggedThreads": true, "hiddenThreadTags": ["wip"] }));
    assert!(keys(&built(&rows, asked(&other))).contains(&"row:b".into()));
    let any = self::prefs(json!({ "hideTaggedThreads": true }));
    assert!(!keys(&built(&rows, asked(&any))).contains(&"row:b".into()));
}

fn inbox_rows() -> Rows {
    list([
        made("d").with(|made| made.draft = true),
        made("p").section(Section::Pinned),
        made("a"),
        made("b"),
        made("w").status(Status::Working),
        made("s").section(Section::Snoozed),
        made("t").section(Section::Settled),
    ])
}

#[test]
fn the_next_and_previous_keys_walk_the_list_round() {
    let prefs = prefs(json!({ "shelvesExpanded": { "snoozed": true, "settled": true } }));
    let order = traversal(&built(&inbox_rows(), Asked { current: Some("a"), ..asked(&prefs) }));
    assert_eq!(order, ["d", "p", "w", "a", "b", "s", "t"]);
    let step = |from, forward| adjacent(&order, from, forward).map(String::as_str);
    assert_eq!([step(Some("a"), true), step(Some("a"), false), step(Some("t"), true), step(Some("d"), false)], [Some("b"), Some("w"), Some("d"), Some("t")]);
    // From a thread the list leaves out, or none, it is an end.
    assert_eq!([step(Some("gone"), true), step(Some("gone"), false), step(None, true), step(None, false)], [Some("d"), Some("t"), Some("d"), Some("t")]);
    let only = ["a".to_string()];
    assert_eq!((adjacent(&only, Some("a"), true), adjacent(&only, Some("x"), false), adjacent(&[], None, true)), (None, Some(&only[0]), None));
}

#[test]
fn the_keys_skip_what_a_fold_hides_but_not_the_open_thread() {
    let folded = prefs(json!({ "shelvesExpanded": { "working": false } }));
    assert_eq!(traversal(&built(&inbox_rows(), Asked { current: Some("s"), ..asked(&folded) })), ["d", "p", "a", "b", "s"]);
    let groups = grouped(json!({ "threadGroups": [{"id": "g1", "name": "Launch", "collapsed": true}] }));
    let rows = list([made("a"), made("m1").group("g1"), made("m2").group("g1")]);
    assert_eq!(traversal(&built(&rows, Asked { current: Some("m2"), ..asked(&groups) })), ["m2", "a"]);
    let boring = prefs(json!({ "boringSidebarEnabled": true, "collapsedProjectFolders": ["/work/other"] }));
    let rows = list([made("a").updated(NOW - 1_000), made("o1").project("/work/other"), made("o2").project("/work/other")]);
    assert_eq!(traversal(&built(&rows, Asked { current: Some("o2"), ..asked(&boring) })), ["a", "o2"]);
    let crew = list([made("c").with(|made| made.children.push(self::made("c1"))), made("z")]);
    assert_eq!(traversal(&built(&crew, asked(&Prefs::default()))), ["c", "c1", "z"]);
}

#[test]
fn a_folded_crew_member_starts_from_its_coordinators_row() {
    let order = ["d", "p", "a"].map(String::from);
    let from = |id: &str, parents: &[(&str, &str)]| listed_ancestor(&order, id, |id| parents.iter().find(|(child, _)| *child == id).map(|(_, parent)| parent.to_string()));
    let parents = [("kid", "a"), ("grandkid", "kid")];
    assert_eq!([from("grandkid", &parents), from("a", &parents), from("lost", &parents)], ["a", "a", "lost"]);
    // Core's empty parent ends the walk, and so does a loop.
    assert_eq!([from("top", &[("top", "")]), from("x", &[("x", "y"), ("y", "x")])], ["top", "x"]);
}

fn drop(items: &[Item], dragged: &str, on: &str) -> Option<Drop> {
    let dragged = match dragged.split_once(':') {
        Some(("group", id)) => Dragged::Group(id.into()),
        Some(("folder", id)) => Dragged::Folder(id.into()),
        _ => Dragged::Thread(dragged.into()),
    };
    drop_on(items, &dragged, at(items, on))
}

fn reorder(target: &str, section: Section, ungroup: bool) -> Option<Drop> {
    Some(Drop::Reorder { target: target.into(), section, ungroup })
}

#[test]
fn a_row_is_filed_by_the_section_it_lands_in() {
    let prefs = Prefs::default();
    let items = built(&list([made("p").section(Section::Pinned), made("a"), made("b")]), Asked { dragging: true, ..asked(&prefs) });
    assert_eq!(drop(&items, "a", "row:a"), None);
    assert_eq!(drop(&items, "a", "row:p"), reorder("p", Section::Pinned, false));
    assert_eq!(drop(&items, "p", "row:b"), reorder("b", Section::Active, false));
    assert_eq!(drop(&items, "a", "shelf:settled"), Some(Drop::File(Section::Settled)));
    assert_eq!((drop(&items, "a", "boundary:pinned"), drop(&items, "a", "boundary:active")), (Some(Drop::File(Section::Pinned)), None));
}

#[test]
fn a_row_joins_the_group_it_lands_in_and_leaves_it_among_the_loose_rows() {
    let prefs = grouped(json!({}));
    let rows = list([made("a"), made("m1").group("g1"), made("m2").group("g1"), made("b"), made("c")]);
    let items = built(&rows, Asked { dragging: true, ..asked(&prefs) });
    let join = |target: Option<&str>| Some(Drop::Join { group: "g1".into(), target: target.map(Into::into) });
    assert_eq!((drop(&items, "a", "group:g1"), drop(&items, "c", "row:m2")), (join(None), join(Some("m2"))));
    assert_eq!(drop(&items, "m1", "row:a"), reorder("a", Section::Active, true));
    assert_eq!(drop(&items, "m2", "row:c"), reorder("c", Section::Active, true));
    assert_eq!((drop(&items, "m1", "boundary:active"), drop(&items, "a", "boundary:active")), (Some(Drop::Ungroup), None));
    // Among its members it only moves.
    assert_eq!(drop(&items, "m2", "row:m1"), reorder("m1", Section::Active, false));
}

#[test]
fn groups_have_a_section_above_idle_that_counts_them() {
    let prefs = grouped(json!({}));
    let rows = list([made("a"), made("m1").group("g1"), made("n1").group("g2"), made("m2").group("g1"), made("b"), made("w").status(Status::Working)]);
    let items = built(&rows, asked(&prefs));
    let place = at(&items, "boundary:groups");
    assert_eq!(items[place], Item::Boundary { is: Boundary::Groups, count: 2 });
    let under = ["boundary:groups", "group:g1", "row:m1", "row:m2", "group:g2", "row:n1", "boundary:active", "row:a", "row:b"];
    assert_eq!(keys(&items)[place..place + under.len()], under);
    assert_eq!(items[at(&items, "boundary:active")], Item::Boundary { is: Boundary::Idle, count: 2 });
    // A thread of a group that is gone is a loose one.
    assert!(!keys(&built(&list([made("x").group("gone")]), asked(&prefs))).contains(&"boundary:groups".into()));
}

#[test]
fn a_gap_opens_where_the_dragged_threads_go_above_a_row() {
    let prefs = grouped(json!({}));
    let rows = list([made("p").section(Section::Pinned), made("a"), made("b"), made("c"), made("m1").group("g1"), made("n1").group("g2")]);
    let items = built(&rows, Asked { dragging: true, ..asked(&prefs) });
    let lands = |ids: &[&str], on: &str| {
        let ids: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
        landing(&items, &Dragged::Thread(ids[0].clone()), &ids, at(&items, on))
    };
    assert_eq!((lands(&["a"], "row:c"), lands(&["a", "b"], "row:m1")), (Some(Landing::Above), Some(Landing::Above)));
    assert_eq!((lands(&["a"], "group:g1"), lands(&["a"], "boundary:pinned"), lands(&["a"], "shelf:settled")), (Some(Landing::Into), Some(Landing::Into), Some(Landing::Into)));
    // On one of the dragged rows nothing moves.
    assert_eq!((lands(&["a", "b"], "row:b"), lands(&["a"], "row:b")), (None, Some(Landing::Above)));
    let heading = |on: &str| landing(&items, &Dragged::Group("g1".into()), &[], at(&items, on));
    assert_eq!((heading("group:g2"), heading("row:n1"), heading("row:a")), (Some(Landing::Above), Some(Landing::Into), None));

    let folders = self::prefs(json!({ "boringSidebarEnabled": true }));
    let rows = list([made("a"), made("b"), made("o").project("/work/other")]);
    let items = built(&rows, asked(&folders));
    let lands = |ids: &[&str]| landing(&items, &Dragged::Thread("a".into()), &ids.iter().map(|id| id.to_string()).collect::<Vec<_>>(), at(&items, "row:o"));
    // Another project takes one thread at a time.
    assert_eq!((lands(&["a"]), lands(&["a", "b"])), (Some(Landing::Into), None));
}

#[test]
fn a_groups_heading_moves_with_its_members_within_its_section() {
    let prefs = grouped(json!({}));
    let rows = list([made("p").section(Section::Pinned), made("a"), made("m1").group("g1"), made("m2").group("g1"), made("b"), made("n1").group("g2"), made("c")]);
    let items = built(&rows, Asked { dragging: true, ..asked(&prefs) });
    let to = |target: &str| Some(Drop::MoveGroup { group: "g1".into(), target: target.into(), section: Section::Active, members: vec!["m1".into(), "m2".into()] });
    // On another group it goes above that group's heading, not into it.
    assert_eq!((drop(&items, "group:g1", "group:g2"), drop(&items, "group:g1", "row:n1")), (to("n1"), to("n1")));
    // The loose rows are listed apart from the groups.
    for nowhere in ["group:g1", "row:m2", "row:a", "row:c", "row:p", "shelf:settled"] {
        assert_eq!(drop(&items, "group:g1", nowhere), None, "{nowhere}");
    }
    let pinned = list([made("p").section(Section::Pinned).order(1), made("q1").section(Section::Pinned).order(2).group("g2"), made("q2").group("g2")]);
    let items = built(&pinned, Asked { dragging: true, ..asked(&prefs) });
    assert_eq!(drop(&items, "group:g2", "row:p"), Some(Drop::MoveGroup { group: "g2".into(), target: "p".into(), section: Section::Pinned, members: vec!["q1".into()] }));
    let moves = group_moves(&["m1", "m2", "m3"].map(String::from), "t");
    assert_eq!(moves.iter().map(|(moved, above)| (moved.as_str(), above.as_str())).collect::<Vec<_>>(), [("m3", "t"), ("m2", "m3"), ("m1", "m2")]);
}

#[test]
fn a_folder_moves_both_ways_among_the_folders_pinned_as_it_is() {
    let rows = list(["/one", "/two", "/three"].map(|project| made(&project[1..]).project(project)));
    let prefs = prefs(json!({ "boringSidebarEnabled": true, "sidebarProjectSortOrder": "manual", "projectOrder": ["/one", "/two", "/three"] }));
    let mut items = built(&rows, asked(&prefs));
    let order = |order: [&str; 3]| Some(Drop::MoveFolder { order: order.map(String::from).to_vec() });
    assert_eq!(drop(&items, "folder:/one", "folder:/three"), order(["/two", "/three", "/one"]));
    assert_eq!(drop(&items, "folder:/three", "folder:/one"), order(["/three", "/one", "/two"]));
    assert_eq!((drop(&items, "folder:/one", "folder:/one"), drop(&items, "folder:/one", "row:two")), (None, None));
    let one = at(&items, "folder:/one");
    if let Item::Folder(folder) = &mut items[one] {
        folder.pinned = true;
    }
    assert_eq!((drop(&items, "folder:/three", "folder:/one"), drop(&items, "folder:/one", "folder:/three")), (None, None));
    // A thread asks to move to another project, and nothing for its own.
    let to = Some(Drop::Move { project: "/two".into() });
    assert_eq!((drop(&items, "one", "folder:/two"), drop(&items, "one", "row:two"), drop(&items, "one", "folder:/one")), (to.clone(), to, None));
}

#[test]
fn a_thread_that_joins_a_sleeping_group_sleeps_until_its_last_member_wakes() {
    let (soon, later) = (iso(NOW + 3_600_000), iso(NOW + 7_200_000));
    let asleep = |id: &str, until: &str| made(id).section(Section::Snoozed).kept(json!({ "group": "g1", "snoozedUntil": until, "snoozedAt": iso(NOW - 1000) }));
    let wake = |joins: Made, more: Vec<Made>| {
        let mut members = vec![asleep("m1", &soon), asleep("m2", &later)];
        members.extend(more);
        joined_wake(&joins.thread(), &list(members), "g1", NOW)
    };
    assert_eq!(wake(made("a"), vec![]).as_ref(), Some(&later));
    // A settled member does not count, nor a crew member on its parent's rail.
    let resting = vec![made("s").section(Section::Settled).group("g1"), made("k").group("g1").with(|made| made.row.nested = true)];
    assert_eq!(wake(made("a"), resting).as_ref(), Some(&later));
    assert_eq!(wake(made("a"), vec![made("m3").group("g1")]), None);
    let raised = made("m4").section(Section::Snoozed).status(Status::NeedsYou).updated(NOW).kept(json!({ "group": "g1", "snoozedUntil": later, "snoozedAt": iso(NOW - 5000) }));
    assert_eq!(wake(made("a"), vec![raised]), None);
    assert_eq!(joined_wake(&made("a").thread(), &[], "g1", NOW), None);
    for joins in [
        made("q").status(Status::NeedsYou),
        made("f").status(Status::Failed),
        made("p").section(Section::Pinned),
        made("t").section(Section::Settled),
        made("x").with(|made| made.row.archived = true),
        made("z").section(Section::Snoozed).kept(json!({ "snoozedUntil": soon })),
        asleep("m1", &soon),
    ] {
        assert_eq!(wake(joins, vec![]), None);
    }
    // A snooze that is over does not keep it awake.
    assert_eq!(wake(made("w").section(Section::Snoozed).kept(json!({ "snoozedUntil": iso(NOW - 1) })), vec![]).as_ref(), Some(&later));
}

#[test]
fn a_sweep_picks_every_row_it_passed() {
    let order = ["a", "b", "c", "d"].map(String::from);
    assert_eq!(sweep_range(&order, "b", "d"), ["b", "c", "d"]);
    assert_eq!(sweep_range(&order, "c", "a"), ["a", "b", "c"]);
    assert_eq!((sweep_range(&order, "c", "zz"), sweep_range(&order, "zz", "a").len()), (&["c".to_string()][..], 0));
}

#[test]
fn picking_starts_at_the_open_thread_and_goes_on_from_the_last() {
    let order = ["a", "b", "c", "d"].map(String::from);
    let picked = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
    assert_eq!(pick(&[], Some("a"), &order, "c", false), ["a", "c"]);
    assert_eq!(pick(&[], Some("a"), &order, "c", true), ["a", "b", "c"]);
    assert_eq!(pick(&[], Some("gone"), &order, "c", true), ["c"]);
    assert_eq!(pick(&picked(&["a", "c"]), None, &order, "a", false), ["c"]);
    assert_eq!(pick(&picked(&["d"]), None, &order, "b", true), ["d", "b", "c"]);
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

#[test]
fn auto_settle_takes_the_idle_threads_and_leaves_the_others() {
    let day = 86_400_000;
    let old = |id: &str| made(id).updated(NOW - 8 * day);
    let rows = list([
        old("idle"),
        made("recent").updated(NOW - day),
        old("pinned").section(Section::Pinned),
        old("asks").status(Status::NeedsYou),
        old("watch").status(Status::Waiting),
        old("running").status(Status::Working),
        old("starting").status(Status::Starting),
        old("never").kept(json!({ "autoSettle": "never" })),
    ]);
    let none = HashSet::new();
    let settles = |rows: &Rows, raw: Value, now, since, closed: &HashSet<String>| auto_settle(rows, &prefs(raw), now, since, closed);
    assert_eq!(settles(&rows, json!({}), NOW, 0, &none), ["idle"]);
    assert!(settles(&rows, json!({ "sidebarAutoSettleAfterDays": null }), NOW, 0, &none).is_empty());
    // It first ran on this device 2 days ago: nothing has been idle for 7 days since.
    let rows = list([made("ancient").updated(1), made("recent").updated(NOW - 9 * day)]);
    assert!(settles(&rows, json!({}), NOW, NOW - 2 * day, &none).is_empty());
    assert_eq!(settles(&rows, json!({}), NOW + 6 * day, NOW - 2 * day, &none), ["ancient", "recent"]);
    // The last closed pull request settles a thread whatever its age (BAR-35).
    let linked = list([made("linked").updated(1).with(|made| made.info.links = vec![("pr".into(), 1), ("pr".into(), 2)])]);
    let closed = HashSet::from(["linked".to_string()]);
    let keep = |more: (&str, Value)| json!({ "sidebarAutoSettleKeepPullRequests": true, more.0: more.1 });
    assert!(settles(&linked, keep(("x", json!(0))), NOW, 0, &none).is_empty());
    assert_eq!(settles(&linked, keep(("sidebarAutoSettleAfterDays", json!(null))), NOW, 0, &closed), ["linked"]);
    assert!(settles(&linked, keep(("sidebarAutoSettleOnMerge", json!(false))), NOW, 0, &closed).is_empty());
    let read = |links: &[(u64, &str)]| all_closed(&[1, 2], &links.iter().map(|(number, state)| (*number, state.to_string())).collect::<Vec<_>>());
    assert!(read(&[(1, "MERGED"), (2, "closed")]) && !read(&[(1, "MERGED")]) && !read(&[(1, "MERGED"), (2, "OPEN")]) && !all_closed(&[], &[]));
}

fn by_project() -> (Vec<Group>, Infos) {
    let kind = |label: &str, pinned, hidden| Kind::Project { label: label.into(), monogram: Some("R".into()), pinned, hidden };
    let of = |section| move |id: &str| Row { section, ..row(id) };
    let groups = vec![
        Group { title: "Drafts".into(), kind: Kind::Drafts, rows: vec![row("d")] },
        Group {
            title: "/work/repo".into(),
            kind: kind("repo", true, false),
            rows: vec![of(Section::Pinned)("a"), of(Section::Settled)("b"), Row { children: 1, ..row("c") }, Row { nested: true, ..row("c1") }, of(Section::Snoozed)("s")],
        },
        Group { title: "/work/site".into(), kind: kind("site", false, false), rows: vec![] },
        Group { title: "/work/old".into(), kind: kind("old", false, true), rows: vec![Row { project: "/work/old".into(), ..row("h") }] },
        Group { title: "Archived".into(), kind: Kind::Archived, rows: vec![Row { archived: true, ..row("z") }] },
    ];
    let views: Vec<SessionView> = ["d", "a", "b", "c", "c1", "s", "h", "z"].map(info).into();
    let infos = infos(&views, &[]);
    (groups, infos)
}

#[test]
fn group_by_project_lists_cores_folders_with_every_row_the_drafts_first_and_the_archive_last() {
    let ((groups, infos), prefs) = (by_project(), Prefs::default());
    let items = project_items(&groups, &infos, &[], NOW, asked(&prefs));
    assert_eq!(
        keys(&items),
        ["row:d", "divider:drafts", "folder:/work/repo", "row:a", "row:b", "row:c", "row:c1", "row:s", "folder:/work/site", "folder:/work/old", "row:h", "spacer", "shelf:archived", "row:z"]
    );
    let folder = |key: &str| if let Item::Folder(folder) = &items[at(&items, key)] { (folder.count, folder.pinned, folder.hidden, folder.collapsed) } else { panic!() };
    assert_eq!((folder("folder:/work/repo"), folder("folder:/work/old")), ((5, true, false, false), (1, false, true, false)));
    let shelf = |id: &str| items[at(&items, &format!("row:{id}"))].row().map(|row| (row.shelf, row.depth)).unwrap();
    assert_eq!([shelf("a"), shelf("b"), shelf("c1")], [(Shelf::Pinned, 0), (Shelf::Settled, 0), (Shelf::Active, 1)]);
    assert_eq!([shelf("s"), shelf("z"), shelf("d")], [(Shelf::Snoozed, 0), (Shelf::Archived, 0), (Shelf::Drafts, 0)]);
    assert_eq!(drop(&items, "c", "row:a"), reorder("a", Section::Pinned, false));
}

#[test]
fn a_folded_folder_keeps_the_open_thread_and_a_discarded_draft_is_not_listed() {
    let (groups, mut infos) = by_project();
    let folded = prefs(json!({ "collapsedProjectFolders": ["/work/repo"] }));
    for (current, row) in [("b", "row:b"), ("c1", "row:c1")] {
        let items = project_items(&groups, &infos, &[], NOW, Asked { current: Some(current), ..asked(&folded) });
        assert_eq!(keys(&items)[2..5], ["folder:/work/repo", row, "folder:/work/site"]);
        assert!(matches!(&items[2], Item::Folder(folder) if folder.collapsed && folder.count == 5 && folder.urgency.is_none()));
    }
    infos.insert("d".into(), self::infos(&[SessionView { sidebar: json!({ "discardedAt": iso(NOW - 1000) }), ..info("d") }], &[])["d"].clone());
    assert_eq!(keys(&project_items(&groups, &infos, &[], NOW, asked(&folded)))[0], "folder:/work/repo");
}

#[test]
fn a_projects_bots_come_before_its_sessions_and_have_a_folder_of_their_own() {
    let (groups, infos) = by_project();
    let bots = [("/work/repo".to_string(), vec!["docs".to_string(), "tests".into()]), ("/work/beacon".into(), vec!["lone".into()])];
    let listed = |raw: Value| keys(&project_items(&groups[1..2], &infos, &bots, NOW, asked(&prefs(raw))));
    let open = listed(json!({}));
    assert_eq!((&open[..4], &open[open.len() - 2..]), (&["folder:/work/repo", "bot:docs", "bot:tests", "row:a"].map(String::from)[..], &["folder:/work/beacon", "bot:lone"].map(String::from)[..]));
    assert_eq!(listed(json!({ "collapsedProjectFolders": ["/work/repo", "/work/beacon"] })), ["folder:/work/repo", "folder:/work/beacon"]);
    assert!(!listed(json!({ "projectScope": ["/work/repo"] })).contains(&"folder:/work/beacon".into()));
    let alone = project_items(&[], &infos, &bots, NOW, asked(&Prefs::default()));
    assert!(matches!(&alone[0], Item::Folder(folder) if folder.count == 2 && folder.monogram.as_deref() == Some("R")));
}

#[test]
fn a_bots_sessions_leave_no_project_but_a_pinned_one_and_what_they_started_stay() {
    let nested = |id: &str| Row { nested: true, ..row(id) };
    let loose = |rows| project("/home/me/.agents/app/scratch", None, rows);
    let rows = vec![row("mine"), Row { section: Section::Pinned, ..row("kept") }, row("bots"), nested("bots-1"), nested("started"), row("last"), nested("under")];
    let of_bots = ["a", "kept", "bots", "bots-1"].map(String::from).into();
    let repo = project("/work/repo", Some("R"), vec![row("a")]);
    let left = without_bot_sessions(&[repo.clone(), loose(rows)], &of_bots);
    assert_eq!(left[0], repo);
    assert_eq!(left[1].rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), ["mine", "kept", "started", "last", "under"]);
    // What a bot's session started is not put under the row before it.
    assert_eq!(ids(&threads(&left[1..], &Infos::new())), ["mine", "kept", "started", "last"]);
    assert_eq!(without_bot_sessions(&[loose(vec![row("bots")])], &of_bots), []);
}

#[test]
fn matching_checkouts_share_a_folder_and_their_rows_keep_their_project() {
    let groups: Vec<Group> = ["a", "b", "c", "d"].map(|id| project(&format!("/{id}"), None, vec![Row { project: format!("/{id}"), ..row(id) }])).into();
    let infos = infos(&[SessionView { host: Some("studio".into()), ..info("a") }, info("b"), info("c"), info("d")], &[]);
    let key = "example.org/team/project";
    let checkouts: HashMap<String, Checkout> = [("a", "src"), ("b", "src"), ("c", "web")].map(|(id, relative)| (id.to_string(), Checkout { key: key.into(), relative: relative.into() })).into();
    let aliases = |raw| repository_folders(&groups, &infos, &checkouts, &prefs(raw));
    let by_path = json!({ "sidebarProjectGroupingMode": "separate", "sidebarProjectGroupingOverrides": { key: "repository_path" } });
    let found = aliases(by_path);
    assert_eq!(found, Aliases::from([("a".to_string(), "/b".to_string())]));
    let prefs = Prefs::default();
    let items = project_items(&groups, &infos, &[], NOW, Asked { aliases: &found, ..asked(&prefs) });
    assert_eq!(keys(&items), ["folder:/b", "row:b", "row:a", "folder:/c", "row:c", "folder:/d", "row:d"]);
    let row = items[2].row().unwrap();
    assert_eq!((row.folder.as_deref(), row.thread.row.project.as_str()), (Some("/b"), "/a"));
    assert_eq!(aliases(json!({ "sidebarProjectGroupingMode": "separate" })).len(), 0);
    assert_eq!(aliases(json!({})).len(), 2);
    assert_eq!(aliases(json!({ "sidebarProjectGroupingOverrides": { key: "separate" } })).len(), 0);
}
