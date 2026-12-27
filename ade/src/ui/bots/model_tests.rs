//! The tests of `bots-model.test.ts`, and the bots they and the views' tests stand on (`bots-fixture.ts`).

use ade_core::bots::plan::Found;
use ade_core::bots::{Link, Source, Version};

use super::*;
use crate::ui::bots::templates::templates;

/// 2026-12-21, 12:00 UTC.
pub const NOW: u64 = 1_797_854_400_000;

pub fn bot(id: &str) -> Bot {
    Bot { id: id.into(), name: id.into(), avatar: 1, ..crate::ui::bots::new_bot() }
}

pub fn job(id: &str, of: &str, state: JobState) -> Job {
    Job { id: id.into(), bot: of.into(), title: format!("Job {id}"), state, created: NOW, updated: NOW, ..Job::default() }
}

pub fn session(id: &str, of: &str) -> BotSession {
    BotSession {
        id: id.into(),
        bot: of.into(),
        title: format!("Session {id}"),
        said: String::new(),
        project: String::new(),
        updated: NOW,
        unread: false,
        running: false,
        asks: false,
        failed: false,
        archived: false,
    }
}

pub fn approval(id: &str, of: &str, verdict: Verdict) -> Approval {
    Approval { id: id.into(), bot: of.into(), kind: "pr".into(), number: 1, title: "Merge #1".into(), head: "abc".into(), merge: true, verdict, at: NOW, ..Approval::default() }
}

pub fn rule(id: &str, of: &str, proposed: &str) -> Memory {
    Memory { id: id.into(), bot: of.into(), proposed: Some(Version { text: proposed.into(), source: Source::default(), at: NOW, by_user: false }), ..Memory::default() }
}

pub fn view() -> View {
    View { read_only: false, bots: vec![], memories: vec![], jobs: vec![], rooms: vec![], approvals: vec![], sessions: vec![], imports: vec![], revision: 1 }
}

fn status(view: View) -> BotStatus {
    let view = View { bots: vec![bot("ada")], ..view };
    status_of(&view.bots[0], by_bot(&view).get("ada"))
}

fn unread(job: Job) -> Job {
    Job { unread: true, ..job }
}

#[test]
fn a_question_or_an_error_stands_before_running_work_and_that_before_a_result() {
    let jobs = [unread(job("1", "ada", JobState::Done)), job("2", "ada", JobState::Working), unread(job("3", "ada", JobState::Failed)), job("4", "ada", JobState::Waiting)];
    let of = |count: usize| status(View { jobs: jobs[..count].to_vec(), ..view() });
    assert_eq!([0, 1, 2, 3, 4].map(of), [BotStatus::Idle, BotStatus::Unread, BotStatus::Working, BotStatus::Failed, BotStatus::Asks]);
}

#[test]
fn an_open_approval_and_a_proposed_rule_need_the_user_and_a_decided_one_does_not() {
    assert_eq!(status(View { approvals: vec![approval("a", "ada", Verdict::Open)], ..view() }), BotStatus::Asks);
    assert_eq!(status(View { approvals: vec![approval("a", "ada", Verdict::Approved)], ..view() }), BotStatus::Idle);
    assert_eq!(status(View { memories: vec![rule("m", "ada", "Write short")], ..view() }), BotStatus::Asks);
}

#[test]
fn a_parts_result_is_its_captains_to_read_and_an_archived_session_is_quiet() {
    assert_eq!(status(View { jobs: vec![Job { parent: "0".into(), ..unread(job("1", "ada", JobState::Done)) }], ..view() }), BotStatus::Idle);
    assert_eq!(status(View { sessions: vec![BotSession { asks: true, archived: true, ..session("s", "ada") }], ..view() }), BotStatus::Idle);
}

fn line(view: View, profile: impl Fn(&mut Bot)) -> Line {
    let mut ada = Bot { role: "Writes the notes".into(), ..bot("ada") };
    profile(&mut ada);
    let view = View { bots: vec![ada], ..view };
    let of = by_bot(&view);
    line_of(&view.bots[0], of.get("ada"), status_of(&view.bots[0], of.get("ada")))
}

fn says(text: &str, tone: LineTone) -> Line {
    Line { text: text.into(), tone }
}

#[test]
fn a_line_is_its_question_then_its_work_then_what_it_said_last_and_its_role_until_it_said_something() {
    let same = |_: &mut Bot| ();
    assert_eq!(line(view(), same), says("Writes the notes", LineTone::Plain));
    assert_eq!(line(view(), |bot| bot.role.clear()).text, "No messages yet");
    let old = Job { report: "Older.".into(), updated: NOW - 9, ..job("1", "ada", JobState::Done) };
    let said = BotSession { said: "## **Notes** for `2.4` are [ready](x)\nMore.".into(), ..session("s", "ada") };
    assert_eq!(line(View { jobs: vec![old.clone()], sessions: vec![said.clone()], ..view() }, same), says("Notes for 2.4 are ready", LineTone::Plain));
    let running = Job { title: "Checks main".into(), ..job("2", "ada", JobState::Working) };
    assert_eq!(line(View { jobs: vec![old, running.clone()], sessions: vec![said], ..view() }, same), says("Checks main", LineTone::Working));
    let waits = Job { session: "q".into(), ..job("3", "ada", JobState::Waiting) };
    let asked = BotSession { asks: true, said: "Which topic?".into(), ..session("q", "ada") };
    assert_eq!(line(View { jobs: vec![running, waits], sessions: vec![asked], ..view() }, same), says("Which topic?", LineTone::Asks));
    assert_eq!(line(View { approvals: vec![approval("a", "ada", Verdict::Open)], ..view() }, same), says("Merge #1", LineTone::Asks));
    assert_eq!(line(View { memories: vec![rule("m", "ada", "Write short")], ..view() }, same), says("Proposes a memory", LineTone::Asks));
}

#[test]
fn a_line_says_what_failed_and_that_a_paused_bot_is_paused() {
    let failed = Job { report: "No quota left.".into(), ..unread(job("1", "ada", JobState::Failed)) };
    assert_eq!(line(View { jobs: vec![failed], ..view() }, |_| ()), says("No quota left.", LineTone::Failed));
    let said = BotSession { said: "Done.".into(), ..session("s", "ada") };
    assert_eq!(line(View { sessions: vec![said], ..view() }, |bot| bot.state = BotState::Paused).text, "Paused");
}

#[test]
fn a_headline_starts_with_the_first_words_past_rules_and_code_fences() {
    assert_eq!(headline("---\n```ts\n\n- **Żuk** works"), "Żuk works");
    assert_eq!(headline("***\n"), "");
    assert_eq!(headline("a [b] and [c](d) [e"), "a [b] and c [e");
}

fn team() -> View {
    let of = |id: &str, project: &str, group: &str| Bot { project: project.into(), group: group.into(), ..bot(id) };
    View {
        bots: vec![
            bot("lone"),
            Bot { captain: true, ..bot("cap") },
            of("web", "", "Site"),
            of("api", "", "Backend"),
            of("deploy", "/work/api", ""),
            of("docs", "/work/api", "Site"),
            Bot { captain: true, ..of("lead", "/work/api", "") },
            Bot { state: BotState::Archived, ..bot("old") },
        ],
        ..view()
    }
}

/// What the tests vary of a panel.
struct Panel<'a> {
    view: &'a View,
    filter: PanelFilter,
    collapsed: &'a [String],
    projects: bool,
    query: &'a str,
    unread: bool,
    columns: usize,
    unfolded: Option<&'a str>,
}

impl<'a> Panel<'a> {
    fn of(view: &'a View) -> Panel<'a> {
        Panel { view, filter: PanelFilter::default(), collapsed: &[], projects: true, query: "", unread: false, columns: 0, unfolded: None }
    }

    fn items<T>(&self, read: impl FnOnce(&[PanelItem]) -> T) -> T {
        let of = by_bot(self.view);
        let input = PanelInput {
            view: self.view,
            of: &of,
            filter: &self.filter,
            collapsed: self.collapsed,
            projects: self.projects,
            query: self.query,
            unread: self.unread,
            hidden: &HashSet::new(),
            columns: self.columns,
            unfolded: self.unfolded,
        };
        read(&panel_items(&input))
    }

    fn keys(&self) -> Vec<String> {
        self.items(|items| items.iter().map(PanelItem::key).collect())
    }
}

#[test]
fn the_panel_lists_the_bots_without_a_project_captains_first_then_by_group() {
    assert_eq!(Panel::of(&team()).keys(), ["cap", "lone", "group:Backend", "api", "group:Site", "web"]);
}

#[test]
fn a_projects_bots_stand_in_its_folder_and_sorted_by_attention_the_panel_gives_them_a_heading() {
    let team = team();
    let all: Vec<&Bot> = team.bots.iter().collect();
    let ids = |query| project_bots(&all, query).into_iter().map(|(project, bots)| (project, bots.iter().map(|one| one.id.as_str()).collect::<Vec<_>>())).collect::<Vec<_>>();
    assert_eq!(ids(""), [("/work/api", vec!["lead", "deploy", "docs"])]);
    assert_eq!(ids("DOC"), [("/work/api", vec!["docs"])]);
    let keys = Panel { projects: false, ..Panel::of(&team) }.keys();
    assert_eq!(keys[keys.len() - 4..], ["project:/work/api", "lead", "deploy", "docs"]);
}

#[test]
fn a_search_keeps_the_bots_it_names() {
    let team = team();
    assert_eq!(Panel { query: " WEB ", ..Panel::of(&team) }.keys(), ["group:Site", "web"]);
    assert!(Panel { query: "nobody", ..Panel::of(&team) }.keys().is_empty(), "the list under it says that nothing was found");
}

#[test]
fn a_drop_changes_the_bots_place_and_nothing_where_it_already_is() {
    let team = team();
    let docs = team.bots.iter().find(|one| one.id == "docs").unwrap();
    let place = |to| dropped(docs, to).map(|bot| (bot.project, bot.group));
    assert_eq!(place("project:/work/api"), None);
    assert_eq!(place("project:/work/web"), Some(("/work/web".into(), "Site".into())));
    assert_eq!(place("group:Site"), Some((String::new(), "Site".into())), "a group is for bots without a project");
    assert_eq!(place("group:"), Some((String::new(), String::new())), "out of the project");
    assert_eq!(place("elsewhere"), None);
}

#[test]
fn a_folded_group_keeps_its_row_and_its_bots_for_the_miniatures() {
    let folded = ["group:Site".to_string()];
    Panel { collapsed: &folded, ..Panel::of(&team()) }.items(|items| {
        assert!(items.iter().all(|item| item.key() != "web"));
        let site = items.iter().find(|item| item.key() == "group:Site");
        assert!(matches!(site, Some(PanelItem::Group { collapsed: true, bots, .. }) if bots.len() == 1 && bots[0].id == "web"));
    });
}

#[test]
fn the_panel_filters_by_role_group_project_and_status() {
    let team = team();
    let shown = |filter: PanelFilter| {
        Panel { projects: false, filter, ..Panel::of(&team) }
            .items(|items| items.iter().filter_map(|item| if let PanelItem::Bot(bot) = item { Some(bot.id.clone()) } else { None }).collect::<Vec<_>>())
    };
    let none = PanelFilter::default;
    assert_eq!(shown(PanelFilter { role: "performers".into(), ..none() }), ["lone", "api", "web", "deploy", "docs"]);
    assert_eq!(shown(PanelFilter { group: "Site".into(), ..none() }), ["web", "docs"]);
    assert_eq!(shown(PanelFilter { project: "/work/api".into(), ..none() }), ["lead", "deploy", "docs"]);
    assert!(shown(PanelFilter { status: "working".into(), ..none() }).is_empty());
    assert_eq!(shown(PanelFilter { status: "archived".into(), ..none() }), ["old"], "an archived bot can be found and restored");
    assert_eq!(Panel { filter: PanelFilter { status: "working".into(), ..none() }, ..Panel::of(&team) }.keys(), ["note:bots"]);
}

#[test]
fn unread_keeps_the_bots_with_a_question_an_error_or_a_new_result_and_says_when_there_is_none() {
    let quiet = team();
    assert_eq!(Panel { unread: true, ..Panel::of(&quiet) }.keys(), ["note:bots"]);
    let busy = View { jobs: vec![unread(job("a", "web", JobState::Done)), job("b", "lone", JobState::Working)], ..quiet };
    assert_eq!(Panel { unread: true, ..Panel::of(&busy) }.keys(), ["group:Site", "web"]);
}

#[test]
fn as_faces_the_bots_stand_side_by_side_in_their_groups_and_one_unfolds_under_its_own_line() {
    let mut talks: Vec<BotSession> = (0..7).map(|at| BotSession { updated: NOW + at, ..session(&format!("s{at}"), "cap") }).collect();
    talks.push(BotSession { asks: true, updated: 1, ..session("asks", "cap") });
    talks.push(BotSession { archived: true, ..session("gone", "cap") });
    let all = View { bots: vec![bot("one"), bot("two"), Bot { captain: true, ..bot("cap") }, Bot { group: "Site".into(), ..bot("web") }], sessions: talks, ..view() };
    let lines = |unfolded| {
        Panel { columns: 2, unfolded, ..Panel::of(&all) }
            .items(|items| items.iter().map(|item| if matches!(item, PanelItem::Faces(_)) { item.stops().join(",") } else { item.key() }).collect::<Vec<_>>())
    };
    assert_eq!(lines(None), ["cap,one", "two", "group:Site", "web"]);
    let expected = ["cap,one", "order:cap", "talk:asks", "talk:s6", "talk:s5", "talk:s4", "talk:s3", "talks:cap", "two", "group:Site", "web"];
    assert_eq!(lines(Some("cap")), expected, "what asks first, then the newest, up to five");
    Panel { columns: 2, unfolded: Some("cap"), ..Panel::of(&all) }.items(|items| assert!(items.iter().any(|item| matches!(item, PanelItem::Talks { count: 8, .. }))));
    assert_eq!([256., 120., 2000.].map(columns_in), [3, 2, 8]);

    Panel { columns: 3, unfolded: Some("two"), ..Panel::of(&all) }.items(|items| {
        let rows: Vec<Vec<String>> = items.iter().map(PanelItem::stops).collect();
        let rows: Vec<&[String]> = rows.iter().map(Vec::as_slice).collect();
        let go = |key: &str, to| step_in(&rows, key, to);
        assert_eq!(go("cap", Step::Right).as_deref(), Some("one"));
        assert_eq!(go("cap", Step::Left), None);
        assert_eq!(go("two", Step::Down).as_deref(), Some("order:two"));
        assert_eq!(go("order:two", Step::Down).as_deref(), Some("group:Site"));
        assert_eq!(go("web", Step::Down), None);
        assert_eq!(go("web", Step::Up).as_deref(), Some("group:Site"));
        assert_eq!(go("nobody", Step::Up), None);
    });
}

#[test]
fn a_long_list_of_teams_makes_one_row_for_each_bot_and_group() {
    let all = View { bots: (0..300).map(|at| Bot { group: format!("Team {}", at % 60), ..bot(&format!("b{at}")) }).collect(), ..view() };
    let keys = Panel::of(&all).keys();
    assert_eq!(keys.len(), 360);
    assert_eq!(keys.iter().collect::<HashSet<_>>().len(), 360);
}

#[test]
fn group_conversations_come_newest_first_and_are_found_by_a_members_name() {
    let room = |id: &str, members: &[&str], created| Room { id: id.into(), name: format!("Room {id}"), members: members.iter().map(|one| one.to_string()).collect(), messages: vec![], created };
    let all = View { bots: vec![bot("ada"), bot("lin")], rooms: vec![room("1", &["ada"], 1), room("2", &["ada", "lin"], 2)], ..view() };
    let ids = |search| rooms_of(&all, search).into_iter().map(|one| one.id.as_str()).collect::<Vec<_>>();
    assert_eq!((ids(""), ids("LIN"), ids("room 1")), (vec!["2", "1"], vec!["2"], vec!["1"]));
}

#[test]
fn the_inbox_holds_one_entry_for_each_thing_that_waits_the_newest_first() {
    let at = |ahead: u64, job: Job| Job { updated: NOW + ahead, ..job };
    let all = View {
        bots: vec![bot("ada")],
        jobs: vec![
            at(4, Job { session: "b-ask-ada".into(), ..job("ask", "ada", JobState::Waiting) }),
            at(3, job("idea", "ada", JobState::Suggested)),
            at(2, unread(job("bad", "ada", JobState::Failed))),
            at(1, unread(job("good", "ada", JobState::Done))),
            job("read", "ada", JobState::Done),
            Job { parent: "good".into(), ..unread(job("part", "ada", JobState::Done)) },
        ],
        // The session of the waiting job must not show a second time.
        sessions: vec![BotSession { asks: true, ..session("b-ask-ada", "ada") }, BotSession { unread: true, ..session("b1", "ada") }],
        approvals: vec![Approval { at: NOW + 9, ..approval("a", "ada", Verdict::Open) }, approval("b", "ada", Verdict::Refused)],
        memories: vec![rule("m", "ada", "Write short")],
        ..view()
    };
    let entries: Vec<(String, InboxKind)> = inbox(&all).into_iter().map(|entry| (entry.key, entry.kind)).collect();
    let expected = [
        ("approval:a", InboxKind::Approval),
        ("job:ask", InboxKind::Question),
        ("job:idea", InboxKind::Suggestion),
        ("job:bad", InboxKind::Error),
        ("job:good", InboxKind::Result),
        ("memory:m", InboxKind::Rule),
        ("session:b1", InboxKind::Message),
    ];
    assert_eq!(entries, expected.map(|(key, kind)| (key.to_string(), kind)));
}

fn busy() -> View {
    let part = |id: &str, bot: &str, state, ahead: u64| Job { parent: "root".into(), created: NOW + ahead, ..job(id, bot, state) };
    View {
        jobs: vec![
            Job { tokens: 100, ..job("root", "cap", JobState::Working) },
            Job { tokens: 40, ..part("one", "web", JobState::Done, 1) },
            Job { after: vec!["three".into()], ..part("two", "deploy", JobState::Queued, 2) },
            Job { tokens: 5, ..part("three", "web", JobState::Working, 3) },
            job("idea", "web", JobState::Suggested),
        ],
        sessions: vec![BotSession { running: true, ..session("b1", "lone") }, session("b2", "lone")],
        ..team()
    }
}

#[test]
fn active_work_puts_a_captains_parts_under_it_with_their_progress_and_tokens() {
    let all = busy();
    let entries = active_work(&all, &WorkFilter::default(), NOW);
    assert_eq!(entries.iter().map(|entry| (entry.key.as_str(), entry.depth)).collect::<Vec<_>>(), [("job:root", 0), ("job:two", 1), ("job:three", 1), ("session:b1", 0)]);
    assert_eq!((entries[0].tokens, entries[0].parts), (145, (1, 3)));
    assert_eq!((entries[1].why.as_str(), entries[1].project), ("Waits for Job three.", "/work/api"));
}

#[test]
fn active_work_filters_by_bot_state_and_project() {
    let all = busy();
    let shown = |bot: &str, state: &str, project: &str| {
        active_work(&all, &WorkFilter { bot: bot.into(), state: state.into(), project: project.into() }, NOW).into_iter().map(|entry| entry.key).collect::<Vec<_>>()
    };
    assert_eq!(shown("web", "", ""), ["job:three"]);
    assert_eq!(shown("", "queued", ""), ["job:two"]);
    assert_eq!(shown("", "", "/work/api"), ["job:two"]);
    assert!(shown("nobody", "", "").is_empty());
}

#[test]
fn a_job_about_a_session_belongs_to_that_sessions_project() {
    let all = View {
        bots: vec![Bot { project: "/work/api".into(), ..bot("ada") }],
        jobs: vec![Job { session: "s".into(), about: "x".into(), ..job("1", "ada", JobState::Working) }, job("2", "ada", JobState::Queued)],
        sessions: vec![BotSession { project: "/work/site".into(), ..session("s", "ada") }],
        ..view()
    };
    let places: Vec<(String, &str)> = active_work(&all, &WorkFilter::default(), NOW).into_iter().map(|entry| (entry.key, entry.project)).collect();
    assert_eq!(places, [("job:1".to_string(), "/work/site"), ("job:2".to_string(), "/work/api")]);
}

#[test]
fn a_session_that_waits_in_a_job_is_one_entry() {
    let all =
        View { bots: vec![bot("ada")], jobs: vec![Job { session: "s".into(), ..job("1", "ada", JobState::Waiting) }], sessions: vec![BotSession { asks: true, ..session("s", "ada") }], ..view() };
    assert_eq!(active_work(&all, &WorkFilter::default(), NOW).len(), 1);
}

#[test]
fn an_issues_number_means_nothing_without_its_repository() {
    let on = |id: &str, repo: &str| Job { links: vec![Link { repo: repo.into(), kind: "issue".into(), number: 12 }], ..job(id, "ada", JobState::Queued) };
    let all = View { jobs: vec![on("a", "github.com/acme/site"), on("b", "github.com/acme/api")], ..view() };
    assert_eq!(jobs_on(&all, "github.com/Acme/Site", "issue", 12).iter().map(|one| one.id.as_str()).collect::<Vec<_>>(), ["a"]);
    assert!(jobs_on(&all, "github.com/acme/site", "pr", 12).is_empty());
}

#[test]
fn a_mention_starts_at_an_at_sign_that_is_not_in_a_word() {
    assert_eq!(mention_at("ask @ad", 7), Some((4, "ad")));
    assert_eq!(mention_at("@", 1), Some((0, "")));
    assert_eq!(mention_at("me@home", 7), None);
    assert_eq!(mention_at("@ada\nnext", 9), None);
}

fn at(text: &str) -> u64 {
    text.parse::<Timestamp>().unwrap().as_millisecond() as u64
}

#[test]
fn the_week_and_its_days_follow_the_zone_over_a_clock_change_too() {
    // Warsaw leaves summer time on 2026-10-25, so that day has 25 hours.
    let from = at("2026-10-23T22:30:00Z");
    let days = |zone_name, from, ahead| week(from, &zone(zone_name), ahead).map(|day| day.to_string());
    assert_eq!(days("Europe/Warsaw", from, 0), ["2026-10-24", "2026-10-25", "2026-10-26", "2026-10-27", "2026-10-28", "2026-10-29", "2026-10-30"]);
    assert_eq!(days("UTC", from, 0)[0], "2026-10-23");
    // Seven days of 24 hours from 23:30 on March 7 in New York are 00:30 on March 15.
    let late = at("2026-03-08T04:30:00Z");
    assert_eq!([0, 1].map(|ahead| days("America/New_York", late, ahead)[0].clone()), ["2026-03-07", "2026-03-14"]);
    assert_eq!(day_in(from, &zone("America/New_York")).to_string(), "2026-10-23");
    // 09:00 in Warsaw before and after the change.
    for time in ["2026-10-24T07:00:00Z", "2026-10-26T08:00:00Z"] {
        assert_eq!(["en-US", "en-GB", "pl"].map(|tag| time_in(at(time), &zone("Europe/Warsaw"), tag)), ["09:00 AM", "09:00", "09:00"]);
    }
}

#[test]
fn ages_and_token_counts_are_short() {
    assert_eq!([0, 9, 20 * 60, 3 * 1440, 40 * 1440].map(|minutes| age(NOW - minutes * MINUTE, NOW)), ["now", "9m", "20h", "3d", "5w"]);
    assert_eq!(age(0, NOW), "");
    assert_eq!([999, 1234, 45_600, 999_960, 1_250_000].map(amount), ["999", "1.2k", "46k", "1M", "1.3M"]);
    assert_eq!([0.002, 1.236].map(dollars), ["under $0.01", "$1.24"]);
}

#[test]
fn an_imports_progress_counts_the_pass_that_runs() {
    use ade_core::bots::analysis::{Analysis, Phase};
    let read = |of: &[(&str, usize)]| of.iter().map(|(id, count)| (id.to_string(), (0..*count).map(|at| (at.to_string(), 5)).collect())).collect();
    let one = |phase, seen: &[(&str, usize)], partial: &[&str]| {
        let partial = partial.iter().map(|id| (id.to_string(), HashSet::from(["1".to_string()]))).collect();
        read_in_pass(&Import { analysis: Analysis { phase, read: read(seen), partial, ..Analysis::default() }, conversations: vec![Found { messages: 3, ..Found::default() }], ..Import::default() })
    };
    assert_eq!(one(Phase::Reading, &[("a", 1)], &[]), (1, 3));
    assert_eq!(one(Phase::Checking, &[("a", 3), ("check:a", 2)], &[]), (2, 3));
    assert_eq!(one(Phase::Reading, &[("a", 3)], &["a"]), (2, 3), "one is read in part");
    assert_eq!(one(Phase::Summing, &[("a", 3)], &[]), (3, 3));
}

#[test]
fn a_hidden_project_takes_its_bots_with_it() {
    let all = View { bots: vec![Bot { project: "/work/old".into(), ..bot("a") }, Bot { project: "/work/new".into(), ..bot("b") }, bot("c")], ..view() };
    let shown = shown_bots(&all, &PanelFilter::default(), &by_bot(&all), false, &HashSet::from(["/work/old".to_string()]));
    assert_eq!(shown.iter().map(|one| one.id.as_str()).collect::<Vec<_>>(), ["b", "c"]);
}

#[test]
fn a_message_that_starts_with_a_bots_name_goes_to_that_bot_the_longest_name_first() {
    let bots = ["Ana", "Ana QA", "Żuk"].map(|name| Bot { name: name.into(), ..bot(name) });
    let bots: Vec<&Bot> = bots.iter().collect();
    let asked = |text| asked_bot(text, &bots).map(|(bot, text)| (bot.name.clone(), text));
    assert_eq!(asked("@ana check this"), Some(("Ana".into(), "check this")));
    assert_eq!(asked("  @Ana QA: test it\nall"), Some(("Ana QA".into(), "test it\nall")));
    assert_eq!(asked("@żuk"), Some(("Żuk".into(), "")));
    for text in ["@ana.md is wrong", "@anabel", "ask @ana", "ana, look", "@ ana"] {
        assert_eq!(asked(text), None, "a file, another word and a name later in the message stay with the session");
    }
}

#[test]
fn what_was_asked_about_a_session_shows_until_its_answer_is_put_away() {
    let about = |id: &str, state, of: &str, ahead: u64| Job { about: of.into(), created: NOW + ahead, ..job(id, "a", state) };
    let all = View {
        jobs: vec![
            unread(about("3", JobState::Done, "s", 2)),
            about("1", JobState::Working, "s", 1),
            about("2", JobState::Done, "s", 0),
            about("4", JobState::Working, "other", 0),
            about("5", JobState::Working, "", 0),
        ],
        ..view()
    };
    assert_eq!(asked_about(&all, "s").iter().map(|one| one.id.as_str()).collect::<Vec<_>>(), ["1", "3"]);
}

#[test]
fn a_queued_job_says_why_its_bots_limits_hold_it_back() {
    let why = |bot: Bot, held: Job| {
        let all = View { bots: vec![bot], jobs: vec![held, job("q", "a", JobState::Queued)], ..view() };
        active_work(&all, &WorkFilter::default(), NOW).into_iter().find(|entry| entry.key == "job:q").unwrap().why
    };
    let running = || Job { session: "s1".into(), ..job("1", "a", JobState::Working) };
    assert_eq!(why(Bot { at_once: 1, ..bot("a") }, running()), "a does one job at once.");
    assert_eq!(why(Bot { at_once: 2, ..bot("a") }, running()), "Starts when the bot is free.");
    let used = |updated| Job { tokens: 5_000, updated, ..job("1", "a", JobState::Done) };
    let spare = || Bot { daily_tokens: 5_000, ..bot("a") };
    assert!(why(spare(), used(NOW - 1)).contains("used its 5k tokens for 24 hours"));
    assert_eq!(why(spare(), used(NOW - 25 * 60 * MINUTE)), "Starts when the bot is free.");
}

#[test]
fn the_roles_offered_have_names_a_bot_may_have_and_grant_nothing() {
    let templates = templates();
    assert_eq!(templates.iter().map(|one| one.name.clone()).collect::<HashSet<_>>().len(), templates.len());
    let new = crate::ui::bots::new_bot();
    for one in templates {
        assert!(one.name.chars().count() <= 60);
        assert_eq!((one.access, &one.mode), (new.access, &new.mode));
    }
}
