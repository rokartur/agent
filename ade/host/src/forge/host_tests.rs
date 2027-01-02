//! What each host is asked for by the pull request page: the calls and their bodies, against recorded answers. No
//! host, account or profile is touched.

use serde_json::{Value, json};

use super::host::Provider;
use super::pr::ForgeQuery;
use super::settings::{ForgeHostSetting, ForgeSettings};
use super::tests::Lab;
use super::{ForgeKind, Reach};

const PULL: ForgeKind = ForgeKind::PullRequests;
const PATCH: &str = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -10,4 +10,5 @@ fn main() {\n keep\n-old\n+new\n+more\n tail\n end\n";

fn reach(lab: &Lab, provider: Provider, repo: &str) -> Reach {
    let mut settings = ForgeSettings::default();
    if provider == Provider::Bitbucket {
        settings.hosts.push(ForgeHostSetting { host: "bitbucket.org".into(), provider, email: "ann@example.com".into(), api_token: "keychain:bb".into(), ..ForgeHostSetting::default() });
    }
    Reach { cli: lab.cli(), provider, settings, repo: repo.into() }
}

// --- Bitbucket ---

const BITBUCKET: &str = "https://api.bitbucket.org/2.0/repositories/me/api/pullrequests/7";

fn bitbucket_pull(state: &str) -> Value {
    let side = |branch: &str, hash: &str| json!({"branch": {"name": branch}, "commit": {"hash": hash}, "repository": {"full_name": "me/api"}});
    json!({"id": 7, "title": "Add API", "description": "Body", "state": state, "draft": false, "author": {"nickname": "ann", "uuid": "{a}"}, "source": side("topic", "abc123"), "destination": side("main", "def456"),
        "created_on": "2026-01-01T00:00:00.123456+00:00", "updated_on": "2026-01-02T00:00:00.123456+00:00", "reviewers": [{"nickname": "bob", "uuid": "{b}"}],
        "participants": [{"user": {"nickname": "bob"}, "approved": true, "state": "approved", "participated_on": "2026-01-02T00:00:00.000000+00:00"}], "links": {"html": {"href": "https://bitbucket.org/me/api/pull-requests/7"}}})
}

fn bitbucket(lab: &Lab, state: &str, more: &[(&str, &str, i32)]) -> Reach {
    lab.fake("security", &[("find-generic-password -s bb -w", "bb_token_secret\n", 0)]);
    let pull = bitbucket_pull(state).to_string();
    let show = format!("GET {BITBUCKET}");
    lab.curl(&[more, &[(show.as_str(), pull.as_str(), 0)]].concat());
    reach(lab, Provider::Bitbucket, "bitbucket.org/me/api")
}

#[test]
fn a_failed_read_of_bitbuckets_builds_leaves_the_pull_request_and_says_why() {
    let lab = Lab::new();
    let asked = ["diff", "comments", "commits", "statuses", "conflicts"].map(|part| format!("GET {BITBUCKET}/{part}"));
    let empty = r#"{"values":[]}"#;
    let host = bitbucket(
        &lab,
        "OPEN",
        &[(&asked[0], PATCH, 0), (&asked[1], empty, 0), (&asked[2], empty, 0), (&asked[3], "{}", 22), (&asked[4], empty, 0), ("GET https://api.bitbucket.org/2.0/user", "{}", 0)],
    );
    let (item, patch) = host.read(&lab.repo, PULL, 7).unwrap();
    assert_eq!((&item["number"], &item["statusCheckRollup"], patch.as_str()), (&json!(7), &json!([]), PATCH));
    assert!(item["checksError"].as_str().unwrap().starts_with("The checks could not be read: "), "{}", item["checksError"]);
    assert!(host.checks(&lab.repo, 7).is_err(), "who waits for the checks does not take them for none");
}

#[test]
fn a_bitbucket_pull_request_reads_as_the_fields_gh_prints() {
    let lab = Lab::new();
    let comments = json!({"values": [
        {"id": 1, "content": {"raw": "Nice"}, "user": {"nickname": "ann", "uuid": "{a}"}, "created_on": "2026-01-02T00:00:00.5+00:00"},
        {"id": 2, "content": {"raw": "Why?"}, "user": {"nickname": "bob", "uuid": "{b}"}, "created_on": "2026-01-02T00:00:00.5+00:00", "inline": {"path": "src/a.rs", "to": 12}, "resolution": {"type": "x"}},
        {"id": 3, "content": {"raw": "Because"}, "user": {"nickname": "ann", "uuid": "{a}"}, "created_on": "2026-01-02T00:00:01.5+00:00", "parent": {"id": 2}, "inline": {"path": "src/a.rs", "to": 12}},
        {"id": 4, "deleted": true, "content": {"raw": ""}, "user": {"nickname": "ann"}, "created_on": "2026-01-02T00:00:01.5+00:00"}
    ]});
    let (diff, asked) = (format!("GET {BITBUCKET}/diff"), ["comments", "commits", "statuses", "conflicts"].map(|part| format!("GET {BITBUCKET}/{part}")));
    let list = format!("GET {}?state=OPEN&pagelen=50", BITBUCKET.trim_end_matches("/7"));
    let listed = json!({"values": [bitbucket_pull("OPEN")]}).to_string();
    let host = bitbucket(
        &lab,
        "OPEN",
        &[
            (&list, &listed, 0),
            (&diff, PATCH, 0),
            (&asked[0], &comments.to_string(), 0),
            (&asked[1], r#"{"values":[{"hash":"abc123","message":"Add\n\nBody","date":"2026-01-01T00:00:00+00:00","author":{"user":{"nickname":"ann"}}}]}"#, 0),
            (&asked[2], r#"{"values":[{"key":"build","state":"INPROGRESS","url":"https://ci.example.com/1"}]}"#, 0),
            (&asked[3], r#"{"values":[]}"#, 0),
            ("GET https://api.bitbucket.org/2.0/user", r#"{"uuid":"{a}"}"#, 0),
        ],
    );
    let rows = host.list(&lab.repo, PULL, &ForgeQuery { search: "api".into(), ..ForgeQuery::default() }).unwrap();
    assert_eq!((rows.len(), &rows[0]["number"], &rows[0]["reviewDecision"]), (1, &json!(7), &json!("APPROVED")));
    assert!(host.list(&lab.repo, PULL, &ForgeQuery { search: "nothing".into(), ..ForgeQuery::default() }).unwrap().is_empty());
    let (item, patch) = host.read(&lab.repo, PULL, 7).unwrap();
    assert_eq!(patch, PATCH);
    assert_eq!((&item["headRefOid"], &item["createdAt"], &item["isCrossRepository"]), (&json!("abc123"), &json!("2026-01-01T00:00:00Z"), &json!(false)));
    assert_eq!(ade_core::forge::blocked_reason(&item), None);
    assert_eq!(item["comments"].as_array().unwrap().len(), 1);
    assert_eq!((&item["threads"][0]["id"], &item["threads"][0]["isResolved"], &item["threads"][0]["comments"]["nodes"][1]["body"]), (&json!("2"), &json!(true), &json!("Because")));
    assert_eq!((&item["comments"][0]["viewerCanUpdate"], &item["threads"][0]["comments"]["nodes"][0]["viewerCanUpdate"]), (&json!(true), &json!(false)));
    assert_eq!(item["statusCheckRollup"], json!([{"name": "build", "state": "PENDING", "targetUrl": "https://ci.example.com/1"}]));
    let config = lab.stdin("curl");
    assert!(config.contains("Authorization: Basic ") && !config.contains("bb_token_secret"), "the token is in the header only, encoded");
    assert!(host.list(&lab.repo, ForgeKind::Issues, &ForgeQuery::default()).unwrap_err().contains("Bitbucket issues"));
}
