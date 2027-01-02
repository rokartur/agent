//! Bitbucket Data Center against a server of the test's own on 127.0.0.1, asked by the real `curl`: what is sent where
//! is the point here. The token comes from a fake `security`.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::bitbucket_data_center::{address, git_prefixes, page, remote};
use super::confirm::ForgeOutcome;
use super::git::NewPull;
use super::host::{self, Provider};
use super::pr::{ForgeLineComment, ForgeQuery};
use super::settings::{self, ForgeHostSetting, ForgeSettings};
use super::tests::Lab;
use super::{ForgeAction, ForgeKind, Reach, WatchTarget, bitbucket_data_center};

const PULL: ForgeKind = ForgeKind::PullRequests;
const TOKEN: &str = "bbdc_token_secret";
const API: &str = "/bitbucket/rest/api/latest/projects/WEB/repos/shop";
const PATCH: &str = "diff --git src://src/a.rs dst://src/a.rs\n--- src://src/a.rs\n+++ dst://src/a.rs\n@@ -10,3 +10,4 @@\n keep\n-old\n+new\n+more\n tail\n";

#[derive(Clone, Debug)]
struct Sent {
    line: String,
    head: String,
    body: String,
}

/// Answers by "METHOD /path": the answers of one route in turn, the last of them from then on.
struct Server {
    port: u16,
    sent: Arc<Mutex<Vec<Sent>>>,
}

type Answer = (u16, String);

impl Server {
    fn new(routes: &[(&str, Answer)]) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let sent = Arc::new(Mutex::new(Vec::new()));
        let mut answers: HashMap<String, Vec<Answer>> = HashMap::new();
        for (route, answer) in routes {
            answers.entry(route.to_string()).or_default().push(answer.clone());
        }
        let (log, answers) = (sent.clone(), Arc::new(Mutex::new(answers)));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (log, answers) = (log.clone(), answers.clone());
                std::thread::spawn(move || answer(stream, &log, &answers));
            }
        });
        Server { port, sent }
    }

    fn sent(&self) -> Vec<Sent> {
        self.sent.lock().unwrap().clone()
    }

    fn bodies(&self, line: &str) -> Vec<Value> {
        self.sent().iter().filter(|sent| sent.line == line).map(|sent| serde_json::from_str(&sent.body).unwrap()).collect()
    }
}

fn answer(mut stream: TcpStream, log: &Mutex<Vec<Sent>>, answers: &Mutex<HashMap<String, Vec<Answer>>>) {
    let (mut bytes, mut part) = (Vec::new(), [0; 4096]);
    let end = loop {
        if let Some(end) = bytes.windows(4).position(|four| four == b"\r\n\r\n") {
            break end + 4;
        }
        match stream.read(&mut part) {
            Ok(read) if read > 0 => bytes.extend_from_slice(&part[..read]),
            _ => return,
        }
    };
    let head = String::from_utf8_lossy(&bytes[..end]).into_owned();
    let length = head.lines().find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:").map(|length| length.trim().parse::<usize>().unwrap())).unwrap_or(0);
    while bytes.len() < end + length {
        let read = stream.read(&mut part).unwrap();
        bytes.extend_from_slice(&part[..read]);
    }
    let line = head.lines().next().unwrap().trim_end_matches(" HTTP/1.1").to_string();
    log.lock().unwrap().push(Sent { line: line.clone(), head, body: String::from_utf8_lossy(&bytes[end..]).into_owned() });
    let route = line.split('?').next().unwrap();
    let (status, body) = match answers.lock().unwrap().get_mut(route) {
        Some(left) if left.len() > 1 => left.remove(0),
        Some(left) => left[0].clone(),
        None => (404, json!({"errors": [{"message": format!("no answer for {route}")}]}).to_string()),
    };
    let moved = if (300..400).contains(&status) { format!("Location: {body}\r\n") } else { String::new() };
    _ = write!(stream, "HTTP/1.1 {status} X\r\nX-AUSERNAME: ann%40acme\r\n{moved}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
}

fn ok(body: Value) -> Answer {
    (200, body.to_string())
}

fn list(values: Value) -> Answer {
    ok(json!({"values": values, "isLastPage": true}))
}

fn refused(status: u16, exception: &str, more: Value) -> Answer {
    let mut error = json!({"message": "Refused.", "exceptionName": format!("com.atlassian.bitbucket.{exception}")});
    for (field, value) in more.as_object().unwrap() {
        error[field] = value.clone();
    }
    (status, json!({"errors": [error]}).to_string())
}

fn user(name: &str) -> Value {
    json!({"name": name, "displayName": name.to_uppercase(), "slug": name.replace('@', "_"), "avatarUrl": format!("/bitbucket/users/{name}/avatar.png"), "type": "NORMAL"})
}

fn pull(version: u64, head: &str) -> Value {
    let repository = json!({"id": 5, "slug": "shop", "name": "shop", "project": {"key": "WEB"}});
    let side = |branch: &str, commit: &str| json!({"id": format!("refs/heads/{branch}"), "displayId": branch, "latestCommit": commit, "repository": repository});
    json!({"id": 7, "version": version, "title": "Add cart", "description": "Body", "state": "OPEN", "draft": false, "createdDate": 1767225600000u64, "updatedDate": 1767312000000u64,
        "fromRef": side("cart", head), "toRef": side("main", "def456def456"), "author": {"user": user("bob")}, "reviewers": [{"user": user("eve"), "status": "APPROVED"}, {"user": user("dan"), "status": "UNAPPROVED"}],
        "links": {"self": [{"href": "https://elsewhere.test/pull-requests/7"}]}})
}

const HEAD: &str = "abc123abc123";

fn lab() -> Lab {
    let lab = Lab::new();
    lab.fake("security", &[("find-generic-password -s bbdc -w", &format!("{TOKEN}\n"), 0)]);
    let curl = std::env::split_paths(&std::env::var_os("PATH").unwrap()).map(|dir| dir.join("curl")).find(|path| path.is_file()).unwrap();
    // `curl` behind a script that notes its arguments, where the token must not be.
    let log = lab.root.join("curl.args");
    lab.script(&lab.cli().bin.unwrap().join("curl"), &format!("printf '%s\\n' \"$*\" >> '{}'\nexec '{}' \"$@\"", log.display(), curl.display()));
    lab
}

fn setting(url: &str) -> ForgeHostSetting {
    ForgeHostSetting { host: "127.0.0.1".into(), provider: Provider::BitbucketDataCenter, token: "keychain:bbdc".into(), url: url.into(), ..ForgeHostSetting::default() }
}

fn reach(lab: &Lab, server: &Server) -> Reach {
    let settings = ForgeSettings { hosts: vec![setting(&format!("http://127.0.0.1:{}/bitbucket", server.port))], ..ForgeSettings::default() };
    Reach { cli: lab.cli(), provider: Provider::BitbucketDataCenter, settings, repo: "127.0.0.1/web/shop".into() }
}

fn confirmed(host: &Reach, lab: &Lab, action: impl Fn() -> ForgeAction) -> ForgeOutcome {
    let asked = host.act(&lab.repo, PULL, 7, action(), None).unwrap();
    assert!(!asked.done);
    host.act(&lab.repo, PULL, 7, action(), Some(&asked.confirm.unwrap().token)).unwrap()
}

fn strategies(ids: &[&str]) -> Answer {
    ok(json!({"mergeConfig": {"strategies": ids.iter().map(|id| json!({"id": id, "enabled": true})).chain([json!({"id": "squash-ff-only", "enabled": false})]).collect::<Vec<_>>()}}))
}

#[test]
fn a_pull_request_on_a_server_under_a_path_is_listed_and_read() {
    let lab = lab();
    let reply = json!({"id": 12, "version": 0, "text": "Because", "author": user("bob"), "createdDate": 1767312002000u64});
    let line = json!({"id": 11, "version": 1, "text": "Why?", "author": user("ann@acme"), "createdDate": 1767312001000u64, "threadResolved": true, "comments": [reply], "permittedOperations": {"editable": true},
        "properties": {"reactions": [{"emoticon": {"shortcut": "thumbsup"}, "users": [user("ann@acme"), user("bob")]}]}});
    let task = json!({"id": 13, "version": 0, "text": "Add a test", "author": user("eve"), "createdDate": 1767312003000u64, "severity": "BLOCKER", "state": "OPEN"});
    let talk = json!({"id": 14, "version": 0, "text": "Nice", "author": user("eve"), "createdDate": 1767312004000u64});
    let did = |id: u64, action: &str, who: &str| json!({"id": id, "action": action, "user": user(who), "createdDate": 1767312000000u64 + id});
    let said = |id: u64, comment: &Value| json!({"id": id, "action": "COMMENTED", "commentAction": "ADDED", "user": user("eve"), "createdDate": 1767312000000u64, "comment": comment});
    let mut anchored = said(4, &line);
    anchored["commentAnchor"] = json!({"path": "src/a.rs", "line": 11, "fileType": "TO"});
    let activities = json!([did(9, "UNAPPROVED", "dan"), did(8, "APPROVED", "eve"), did(7, "REVIEWED", "dan"), said(6, &talk), said(5, &task), anchored.clone(), anchored]);
    let at = |rest: &str| format!("GET {API}/pull-requests{rest}");
    let builds = format!("GET /bitbucket/rest/build-status/latest/commits/{HEAD}");
    let server = Server::new(&[
        (&at(""), (200, json!({"values": [pull(3, HEAD)], "isLastPage": false, "nextPageStart": 1}).to_string())),
        (&at(""), list(json!([pull(3, HEAD)]))),
        (&at("/7"), ok(pull(3, HEAD))),
        (&at("/7/diff"), (200, PATCH.into())),
        (&at("/7/activities"), list(activities)),
        (&at("/7/commits"), list(json!([{"id": HEAD, "message": "Add cart\n\nBody", "author": {"name": "Bob"}, "authorTimestamp": 1767225600000u64}]))),
        (&at("/7/merge"), ok(json!({"canMerge": false, "conflicted": false, "vetoes": [{"summaryMessage": "Open tasks"}]}))),
        (&at("/7/auto-merge"), (404, String::new())),
        (&builds, list(json!([{"key": "ci", "name": "CI", "state": "SUCCESSFUL", "url": "https://ci.acme.test/1"}, {"key": "old", "state": "UNKNOWN", "url": "https://ci.acme.test/2"}]))),
        (&format!("GET {API}/settings/pull-requests"), strategies(&["no-ff", "squash"])),
        (&format!("GET {API}/settings/auto-merge"), ok(json!({"enabled": true}))),
        ("GET /bitbucket/rest/api/latest/repos", list(json!([{"id": 5}]))),
    ]);
    let host = reach(&lab, &server);
    let rows = host.list(&lab.repo, PULL, &ForgeQuery { search: "cart & co".into(), author: "bob".into(), limit: 101, ..ForgeQuery::default() }).unwrap();
    assert_eq!((rows.len(), &rows[0]["number"], &rows[0]["reviewDecision"]), (2, &json!(7), &json!("REVIEW_REQUIRED")));
    let asked = server.sent();
    assert!(
        asked[0].line.contains("state=OPEN") && asked[0].line.contains("role.1=AUTHOR&username.1=bob") && asked[0].line.contains("filterText=cart%20%26%20co&start=0&limit=100"),
        "{}",
        asked[0].line
    );
    assert!(asked[1].line.contains("&start=1&limit=100"), "{}", asked[1].line);

    let (item, patch) = host.read(&lab.repo, PULL, 7).unwrap();
    assert_eq!(item["url"], format!("http://127.0.0.1:{}/bitbucket/projects/WEB/repos/shop/pull-requests/7", server.port));
    assert_eq!((&item["headRefOid"], &item["createdAt"], &item["isCrossRepository"], &item["mergeStateStatus"]), (&json!(HEAD), &json!("2026-01-01T00:00:00Z"), &json!(false), &json!("BLOCKED")));
    assert_eq!(item["reviewRequests"].as_array().unwrap().iter().map(|who| &who["login"]).collect::<Vec<_>>(), ["dan"]);
    assert!(patch.starts_with("diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n"));
    assert_eq!(item["files"], json!([{"path": "src/a.rs", "additions": 2, "deletions": 1}]));
    assert_eq!(item["statusCheckRollup"].as_array().unwrap().iter().map(|check| &check["state"]).collect::<Vec<_>>(), ["SUCCESS", "NEUTRAL"]);
    assert_eq!(item["comments"].as_array().unwrap().iter().map(|said| &said["body"]).collect::<Vec<_>>(), ["Nice"]);
    let threads = item["threads"].as_array().unwrap();
    assert_eq!(threads.len(), 2, "one thread for a comment the activities hold twice");
    assert_eq!((&threads[0]["path"], &threads[0]["line"], &threads[0]["isResolved"], threads[0]["comments"]["nodes"].as_array().unwrap().len()), (&json!("src/a.rs"), &json!(11), &json!(true), 2));
    let first = &threads[0]["comments"]["nodes"][0];
    assert_eq!((&first["viewerCanUpdate"], &first["reactionGroups"]), (&json!(true), &json!([{"content": "THUMBS_UP", "users": {"totalCount": 2}, "viewerHasReacted": true}])));
    assert_eq!((&threads[1]["path"], &threads[1]["isResolved"]), (&json!(""), &json!(false)), "a task is a thread, as it can be resolved");
    // What dan asked for is withdrawn.
    assert_eq!(item["reviews"].as_array().unwrap().iter().map(|review| (&review["author"]["login"], &review["state"])).collect::<Vec<_>>(), [(&json!("eve"), &json!("APPROVED"))]);
    assert_eq!(item["cannot"], json!(["rebase"]), "the repository allows no rebase");
    assert!(host.list(&lab.repo, ForgeKind::Issues, &ForgeQuery::default()).unwrap_err().contains("no issues"));
    assert!(server.sent().iter().all(|sent| sent.head.contains(&format!("Authorization: Bearer {TOKEN}\r\n"))));
    assert!(!std::fs::read_to_string(lab.root.join("curl.args")).unwrap().contains(TOKEN), "the token is on no command line");
}

#[test]
fn a_function_the_server_or_the_account_lacks_is_named() {
    let lab = lab();
    let mut old = pull(3, HEAD);
    old.as_object_mut().unwrap().remove("draft");
    let of = format!("{API}/pull-requests/7");
    let empty = list(json!([]));
    let server = Server::new(&[
        (&format!("GET {of}"), ok(old)),
        (&format!("GET {of}/diff"), (200, PATCH.into())),
        (&format!("GET {of}/activities"), empty.clone()),
        (&format!("GET {of}/commits"), empty.clone()),
        (&format!("GET /bitbucket/rest/build-status/latest/commits/{HEAD}"), empty.clone()),
        (&format!("GET {of}/merge"), ok(json!({"canMerge": true, "conflicted": false}))),
        (&format!("GET {API}/settings/pull-requests"), strategies(&["ff-only", "squash", "rebase-no-ff"])),
        ("GET /bitbucket/rest/api/latest/repos", list(json!([{"id": 5}]))),
        ("GET /bitbucket/rest/api/latest/repos", empty),
    ]);
    let host = reach(&lab, &server);
    let (item, _) = host.read(&lab.repo, PULL, 7).unwrap();
    assert_eq!(item["cannot"], json!(["auto_merge", "draft"]), "a server from before drafts and auto-merge");
    assert_eq!(item["mergeStateStatus"], "CLEAN");
    assert!(host.act(&lab.repo, PULL, 7, ForgeAction::Draft, None).unwrap_err().contains("no draft pull requests"));
    let (item, _) = host.read(&lab.repo, PULL, 7).unwrap();
    assert_eq!(item["cannot"], json!(["merge", "merge_commit", "squash", "rebase", "auto_merge", "update_branch", "delete_branch", "draft", "edit", "reviewers"]), "an account that only reads");
    assert!(server.sent().iter().all(|sent| sent.line.starts_with("GET ")));
}

#[test]
fn a_failed_read_of_the_builds_leaves_the_pull_request_and_says_why() {
    let lab = lab();
    let of = format!("{API}/pull-requests/7");
    let empty = list(json!([]));
    let server = Server::new(&[
        (&format!("GET {of}"), ok(pull(3, HEAD))),
        (&format!("GET {of}/diff"), (200, PATCH.into())),
        (&format!("GET {of}/activities"), empty.clone()),
        (&format!("GET {of}/commits"), empty),
        (&format!("GET /bitbucket/rest/build-status/latest/commits/{HEAD}"), (403, "{}".into())),
        (&format!("GET {of}/merge"), ok(json!({"canMerge": true, "conflicted": false}))),
        (&format!("GET {API}/settings/pull-requests"), strategies(&["ff-only"])),
    ]);
    let host = reach(&lab, &server);
    let (item, patch) = host.read(&lab.repo, PULL, 7).unwrap();
    assert_eq!((&item["number"], &item["statusCheckRollup"]), (&json!(7), &json!([])));
    assert!(patch.contains("+more"));
    assert!(item["checksError"].as_str().unwrap().starts_with("The checks could not be read: "), "{}", item["checksError"]);
    assert!(host.checks(&lab.repo, 7).is_err(), "who waits for the checks does not take them for none");
}

#[test]
fn the_token_goes_to_the_saved_address_alone() {
    let lab = lab();
    let elsewhere = Server::new(&[("GET /taken", ok(pull(3, HEAD)))]);
    let taken = format!("http://127.0.0.1:{}/taken", elsewhere.port);
    let of = format!("{API}/pull-requests/7");
    let server = Server::new(&[(&format!("GET {of}"), (302, taken.clone())), (&format!("POST {of}/comments"), (307, taken))]);
    let host = reach(&lab, &server);
    let errors = [host.one(&lab.repo, PULL, 7).unwrap_err(), host.act(&lab.repo, PULL, 7, ForgeAction::Comment { body: "Hi".into() }, None).unwrap_err()];
    assert!(errors.iter().all(|error| error.contains("redirected the request") && !error.contains(TOKEN)), "{errors:?}");
    assert_eq!(server.sent().len(), 2);
    assert!(elsewhere.sent().is_empty(), "a redirect is not followed");

    // A remote on another host, one that only looks like a Bitbucket included, gets neither the token nor a request.
    for repo in ["bitbucket.evil.test/web/shop", "127.0.0.2/web/shop"] {
        let other = Reach { repo: repo.into(), ..reach(&lab, &server) };
        assert!(other.one(&lab.repo, PULL, 7).unwrap_err().contains("isn't connected"));
    }
    for repo in ["127.0.0.1/web", "127.0.0.1/gitlab/web/shop", "127.0.0.1/web/.."] {
        let other = Reach { repo: repo.into(), ..reach(&lab, &server) };
        assert!(other.one(&lab.repo, PULL, 7).unwrap_err().contains("names no Bitbucket repository"));
    }
    assert_eq!(server.sent().len(), 2);
}

#[test]
fn a_refusal_says_why_and_never_the_token() {
    let lab = lab();
    let of = format!("{API}/pull-requests/7");
    let vetoes = json!({"vetoes": [{"detailedMessage": "Needs 1\n approval."}, {"summaryMessage": "Open tasks"}]});
    let server = Server::new(&[
        (&format!("GET {of}"), refused(401, "AuthenticationException", json!({}))),
        (&format!("GET {of}"), refused(401, "AuthorisationException", json!({"message": format!("Not yours, {TOKEN}.")}))),
        (&format!("GET {of}"), (200, "<html>Sign in</html>".into())),
        (&format!("GET {of}"), refused(429, "X", json!({}))),
        (&format!("GET {of}"), ok(pull(3, HEAD))),
        (&format!("GET {API}/settings/pull-requests"), strategies(&["squash"])),
        (&format!("POST {of}/merge"), refused(409, "pull.PullRequestMergeVetoedException", vetoes)),
    ]);
    let host = reach(&lab, &server);
    let said: Vec<String> = (0..4).map(|_| host.one(&lab.repo, PULL, 7).unwrap_err()).collect();
    assert!(said[0].contains("rejected the HTTP access token"), "{said:?}");
    assert_eq!(said[1], "Not yours, [secret].");
    assert!(said[2].contains("could not read") && said[3].contains("rate limit"), "{said:?}");
    let merge = |method: &str| ForgeAction::Merge { method: method.into(), auto: false, head: HEAD.into() };
    let token = |method: &str| host.act(&lab.repo, PULL, 7, merge(method), None).unwrap().confirm.unwrap().token;
    let not_allowed = host.act(&lab.repo, PULL, 7, merge("rebase"), Some(&token("rebase"))).unwrap_err();
    assert_eq!(not_allowed, "This repository does not allow that merge method. Bitbucket offers: squash.");
    assert_eq!(host.act(&lab.repo, PULL, 7, merge("squash"), Some(&token("squash"))).unwrap_err(), "Needs 1 approval. Open tasks");
    drop(server);
    let gone = Server { port: 1, sent: Arc::default() };
    assert_eq!(reach(&lab, &gone).one(&lab.repo, PULL, 7).unwrap_err(), "Could not reach Bitbucket at 127.0.0.1:1.");
}

#[test]
fn a_merge_names_the_version_it_read_and_is_tried_again_only_on_the_same_commits() {
    let lab = lab();
    let of = format!("{API}/pull-requests/7");
    let merge = format!("POST {of}/merge");
    let stale = refused(409, "pull.PullRequestOutOfDateException", json!({}));
    let mut merged = pull(5, HEAD);
    merged["state"] = json!("MERGED");
    let show = format!("GET {of}");
    let settings = format!("GET {API}/settings/pull-requests");
    let server = Server::new(&[
        (&show, ok(pull(3, HEAD))),
        (&show, ok(pull(3, HEAD))),
        (&show, ok(pull(3, HEAD))),
        (&show, ok(pull(4, HEAD))),
        (&settings, strategies(&["no-ff", "squash"])),
        (&merge, stale.clone()),
        (&merge, ok(merged)),
    ]);
    let done = confirmed(&reach(&lab, &server), &lab, || ForgeAction::Merge { method: "merge".into(), auto: false, head: HEAD.into() });
    assert_eq!(done.message, "Merged #7.");
    assert_eq!(server.bodies(&merge), [json!({"strategyId": "no-ff", "version": 3}), json!({"strategyId": "no-ff", "version": 4})]);

    let server =
        Server::new(&[(&show, ok(pull(3, HEAD))), (&show, ok(pull(3, HEAD))), (&show, ok(pull(3, HEAD))), (&show, ok(pull(4, "fffffffffff1"))), (&settings, strategies(&["squash"])), (&merge, stale)]);
    let host = reach(&lab, &server);
    let squash = || ForgeAction::Merge { method: "squash".into(), auto: true, head: HEAD.into() };
    let token = host.act(&lab.repo, PULL, 7, squash(), None).unwrap().confirm.unwrap().token;
    assert!(host.act(&lab.repo, PULL, 7, squash(), Some(&token)).unwrap_err().contains("New commits were pushed"));
    assert_eq!(server.bodies(&merge), [json!({"strategyId": "squash", "autoMerge": true, "version": 3})]);
}

#[test]
fn a_review_posts_its_lines_first_and_the_verdict_last() {
    let lab = lab();
    let of = format!("{API}/pull-requests/7");
    let verdict = format!("PUT {of}/participants/ann_acme");
    let comments = format!("POST {of}/comments");
    let server = Server::new(&[
        (&format!("GET {of}"), ok(pull(3, HEAD))),
        (&format!("GET {of}/diff"), (200, PATCH.into())),
        (&comments, ok(json!({"id": 1}))),
        ("GET /bitbucket/rest/api/latest/application-properties", ok(json!({"version": "8.19.1"}))),
        ("GET /bitbucket/rest/api/latest/users", list(json!([user("annabel"), user("ann@acme")]))),
        (&verdict, ok(json!({}))),
    ]);
    let host = reach(&lab, &server);
    let line = |line: u32, side: &str| ForgeLineComment { path: "src/a.rs".into(), line, start_line: None, side: side.into(), body: format!("{side}{line}") };
    let review = |verdict: &str, comments: Vec<ForgeLineComment>| ForgeAction::Review { verdict: verdict.into(), body: "All good".into(), comments, head: HEAD.into() };
    host.act(&lab.repo, PULL, 7, review("approve", vec![line(11, "new"), line(11, "old"), line(13, "new")]), None).unwrap();
    let at = |line: u32, kind: &str, file: &str| json!({"path": "src/a.rs", "line": line, "lineType": kind, "fileType": file, "diffType": "EFFECTIVE"});
    assert_eq!(
        server.bodies(&comments),
        [
            json!({"text": "new11", "anchor": at(11, "ADDED", "TO")}),
            json!({"text": "old11", "anchor": at(11, "REMOVED", "FROM")}),
            json!({"text": "new13", "anchor": at(13, "CONTEXT", "TO")}),
            json!({"text": "All good"})
        ]
    );
    assert_eq!(server.bodies(&verdict), [json!({"status": "APPROVED", "lastReviewedCommit": HEAD})]);
    assert!(server.sent().last().unwrap().line.starts_with("PUT "));
    let before = server.sent().len();
    assert!(host.act(&lab.repo, PULL, 7, review("comment", vec![line(99, "new")]), None).unwrap_err().contains("is not in the diff"));
    assert!(server.sent()[before..].iter().all(|sent| sent.line.starts_with("GET ")), "nothing is posted of a review that cannot be whole");
}

#[test]
fn an_edit_keeps_the_reviewers_and_what_it_does_not_change() {
    let lab = lab();
    let of = format!("{API}/pull-requests/7");
    let server = Server::new(&[
        (&format!("GET {of}"), ok(pull(3, HEAD))),
        (&format!("PUT {of}"), ok(pull(4, HEAD))),
        (&format!("GET {of}/comments/11"), ok(json!({"id": 11, "version": 2, "severity": "NORMAL"}))),
        (&format!("PUT {of}/comments/11"), ok(json!({}))),
        (&format!("GET {of}/comments/13"), ok(json!({"id": 13, "version": 0, "severity": "BLOCKER"}))),
        (&format!("PUT {of}/comments/13"), ok(json!({}))),
        (&format!("POST {of}/comments"), ok(json!({}))),
        (&format!("POST {of}/decline"), ok(json!({}))),
        ("PUT /bitbucket/rest/comment-likes/latest/projects/WEB/repos/shop/pull-requests/7/comments/11/reactions/tada", (204, String::new())),
        ("POST /bitbucket/rest/git/latest/projects/WEB/repos/shop/pull-requests/7/rebase", ok(json!({}))),
    ]);
    let host = reach(&lab, &server);
    let act = |action: ForgeAction| host.act(&lab.repo, PULL, 7, action, None).unwrap();
    act(ForgeAction::Rename { title: "New".into() });
    act(ForgeAction::RemoveReviewer { login: "Dan".into() });
    act(ForgeAction::Draft);
    let named = |names: &[&str]| names.iter().map(|name| json!({"user": {"name": name}})).collect::<Vec<_>>();
    let sent = |title: &str, draft: bool, names: &[&str]| json!({"version": 3, "title": title, "description": "Body", "draft": draft, "reviewers": named(names)});
    assert_eq!(server.bodies(&format!("PUT {of}")), [sent("New", false, &["eve", "dan"]), sent("Add cart", false, &["eve"]), sent("Add cart", true, &["eve", "dan"])]);

    act(ForgeAction::EditComment { comment: "11".into(), body: "Better".into(), inline: true });
    act(ForgeAction::Resolve { thread: "11".into() });
    act(ForgeAction::Resolve { thread: "13".into() });
    act(ForgeAction::Reply { thread: "11".into(), body: "Done".into() });
    act(ForgeAction::React { comment: "11".into(), content: "hooray".into(), remove: false });
    act(ForgeAction::UpdateBranch);
    assert_eq!(server.bodies(&format!("PUT {of}/comments/11")), [json!({"version": 2, "text": "Better"}), json!({"version": 2, "threadResolved": true})]);
    assert_eq!(server.bodies(&format!("PUT {of}/comments/13")), [json!({"version": 0, "state": "RESOLVED"})], "a task has a state of its own");
    assert_eq!(server.bodies(&format!("POST {of}/comments")), [json!({"text": "Done", "parent": {"id": 11}})]);
    assert!(host.act(&lab.repo, PULL, 7, ForgeAction::Resolve { thread: "11/../../8".into() }, None).unwrap_err().contains("no such comment"));
    assert_eq!(confirmed(&host, &lab, || ForgeAction::Close { reason: String::new() }).message, "Declined #7.");
}

#[test]
fn a_new_pull_request_asks_the_default_reviewers() {
    let lab = lab();
    let create = format!("POST {API}/pull-requests");
    let server = Server::new(&[
        ("GET /bitbucket/rest/api/latest/application-properties", ok(json!({"version": "8.17.0"}))),
        (&format!("GET {API}"), ok(json!({"id": 5, "slug": "shop", "project": {"key": "WEB"}, "public": false}))),
        ("GET /bitbucket/rest/default-reviewers/latest/projects/WEB/repos/shop/reviewers", ok(json!([user("eve"), user("ann@acme")]))),
        (&create, (201, pull(0, HEAD).to_string())),
    ]);
    let host = reach(&lab, &server);
    let new = |draft: bool| NewPull { title: "Add cart", body: "Body", draft, head: "feat/cart", base: "main" };
    assert_eq!(bitbucket_data_center::create_pull(&host, &new(true)).unwrap_err(), "Bitbucket 8.17.0 has no draft pull requests.");
    assert!(server.bodies(&create).is_empty());
    let made = bitbucket_data_center::create_pull(&host, &new(false)).unwrap();
    assert_eq!(made, format!("http://127.0.0.1:{}/bitbucket/projects/WEB/repos/shop/pull-requests/7", server.port));
    let side = |branch: &str| json!({"id": format!("refs/heads/{branch}"), "repository": {"slug": "shop", "project": {"key": "WEB"}}});
    assert_eq!(server.bodies(&create), [json!({"title": "Add cart", "description": "Body", "fromRef": side("feat/cart"), "toRef": side("main"), "reviewers": [{"user": {"name": "eve"}}]})]);
    assert!(server.sent().iter().any(|sent| sent.line.contains("sourceRepoId=5&targetRepoId=5&sourceRefId=refs%2Fheads%2Ffeat%2Fcart&targetRefId=refs%2Fheads%2Fmain")));
    assert_eq!(host.me(&lab.repo).unwrap(), "ann@acme");
    assert!(bitbucket_data_center::private(&host).unwrap());
}

#[test]
fn cloud_and_data_center_are_told_apart_by_their_hosts() {
    let lab = Lab::new();
    lab.init();
    let cloud = ForgeHostSetting { host: "bitbucket.org".into(), provider: Provider::Bitbucket, token: "keychain:cloud".into(), ..ForgeHostSetting::default() };
    let server = ForgeHostSetting { host: "acme.test".into(), ..setting("https://acme.test:8443/bitbucket/") };
    let ssh = ForgeHostSetting { host: "ssh.acme.test".into(), token: String::new(), ..setting("") };
    let settings = ForgeSettings { hosts: vec![cloud, server, ssh], ..ForgeSettings::default() };
    settings::check(&settings).unwrap();
    lab.git(&["remote", "add", "origin", "x"]);
    let at = |url: &str| {
        lab.git(&["remote", "set-url", "origin", url]);
        let repo = host::repo(&lab.cli(), &lab.repo, &settings);
        assert_eq!(repo.blocked, "", "{url}");
        (repo.provider.unwrap(), repo.remote.unwrap().slug(), repo.page)
    };
    let shop = || (Provider::BitbucketDataCenter, "web/shop".to_string(), "https://acme.test:8443/bitbucket/projects/WEB/repos/shop".to_string());
    assert_eq!(at("https://acme.test:8443/bitbucket/scm/web/shop.git"), shop());
    assert_eq!(at("ssh://git@acme.test:7999/web/shop.git"), shop());
    assert_eq!(at("ssh://git@ssh.acme.test:7999/web/shop.git"), shop());
    assert_eq!(at("https://acme.test/bitbucket/scm/~ann/shop.git").2, "https://acme.test:8443/bitbucket/users/ann/repos/shop");
    assert_eq!(at("git@bitbucket.org:me/api.git"), (Provider::Bitbucket, "me/api".into(), String::new()));
    let none = ForgeSettings::default();
    assert_eq!(host::provider_of("bitbucket.acme.test", &none), Some(Provider::BitbucketDataCenter));
    assert_eq!(host::provider_of("bitbucket.org", &none), Some(Provider::Bitbucket));
    assert!(page(&none, "bitbucket.acme.test/web/shop").unwrap_err().contains("isn't connected"));
    let plain = host::parse_remote("ssh://git@acme.test/scm/shop.git").unwrap();
    assert_eq!(remote(plain.clone()), plain, "a project may be called scm");

    let host = Reach { cli: lab.cli(), provider: Provider::BitbucketDataCenter, settings, repo: "acme.test/web/shop".into() };
    let url = |url: &str| WatchTarget { url: Some(url.into()), ..WatchTarget::default() }.resolve("", &host).map(|(number, _)| number);
    assert_eq!(url("https://acme.test:8443/bitbucket/projects/WEB/repos/shop/pull-requests/7/overview"), Ok(7));
    assert!(url("https://acme.test:8443/bitbucket/projects/WEB/repos/other/pull-requests/7").is_err());
    assert!(url("https://acme.test/web/shop/pull-requests/7").is_err());
}

#[test]
fn a_server_address_is_of_the_host_it_is_saved_for() {
    let saved = |url: &str| ForgeHostSetting { host: "acme.test".into(), ..setting(url) };
    assert_eq!(address(&saved("https://ACME.test/bitbucket//")).unwrap(), "https://acme.test/bitbucket");
    for url in ["https://evil.test/", "https://acme.test@evil.test/", "https://ann:pw@acme.test/", "ftp://acme.test/", "https://acme.test/?a=b", "https://acme.test/#a", "acme.test"] {
        assert!(address(&saved(url)).is_err(), "{url}");
        let error = settings::check(&ForgeSettings { hosts: vec![saved(url)], ..ForgeSettings::default() }).unwrap_err();
        assert!(error.ends_with("Nothing was saved."), "{error}");
    }
}

#[test]
fn only_the_headers_of_a_patch_take_gits_names() {
    let patch = "diff --git \"src://a b.txt\" \"dst://a b.txt\"\n--- \"src://a b.txt\"\n+++ /dev/null\n@@ -1,2 +1 @@\n--- src://kept\n same\n\\ No newline at end of file\ndiff --git src://x dst://x\nBinary files src://x and dst://x differ\n";
    let git = "diff --git \"a/a b.txt\" \"b/a b.txt\"\n--- \"a/a b.txt\"\n+++ /dev/null\n@@ -1,2 +1 @@\n--- src://kept\n same\n\\ No newline at end of file\ndiff --git a/x b/x\nBinary files a/x and b/x differ\n";
    assert_eq!(git_prefixes(patch), git);
}
