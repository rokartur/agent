use super::*;
use std::fs;

fn files(window: &mut Window, cwd: &Path, path: Option<&str>, large: bool) -> Value {
    let mut request = json!({"id":33,"method":"workspace_files","operation":"list","cwd":cwd});
    if let Some(path) = path {
        request["operation"] = json!("read");
        request["path"] = json!(path);
        request["allow_large"] = json!(large);
    }
    let frames = window.control(request);
    let response = frames.last().unwrap();
    assert!(response.get("seq").is_none());
    response["control"].clone()
}

fn save(window: &mut Window, cwd: &Path, path: &str, revision: &str, text: &str) -> Value {
    let response = window.control(json!({"id":44,"method":"workspace_files","operation":"write","cwd":cwd,"path":path,"revision":revision,"text":text}));
    assert!(response.last().unwrap().get("seq").is_none());
    response.last().unwrap()["control"].clone()
}

#[test]
fn remote_edits_require_the_hosts_current_consent_and_the_exact_file_version() {
    use std::os::unix::fs::PermissionsExt;
    let home = temporary_repository("write");
    let api = fake_api(vec![]);
    let cwd = home.project().canonicalize().unwrap();
    let settings = home.dir.join(".agents/settings.json");
    let mut rules = json!({"trusted_projects":[cwd],"permissions":{"deny":["Edit(denied.txt)"],"ask":["Write(ask.txt)"]},"before_tool":[{"match":"Edit(hook.txt)","command":"touch ran-hook"}]});
    fs::write(&settings, rules.to_string()).unwrap();
    let file = cwd.join("tracked.txt");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
    for path in ["denied.txt", "ask.txt", "hook.txt", ".gitignore", ".env.local", "data.pem"] {
        fs::write(cwd.join(path), "private").unwrap();
    }
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, first) = Window::extended(&server.socket, "workspace_write");
    let id = first[1]["session"].as_str().unwrap();
    let pid = server.child.id().to_string();
    let access = |action: &str, code| capture(local_agent(&home, &api).args(["connect", "--workspace-write", action, "--session", id, "--server", &pid]), "", code);
    let read = |window: &mut Window| files(window, &cwd, Some("tracked.txt"), false)["result"]["workspace_files"].clone();
    assert!(read(&mut owner).get("revision").is_none());
    assert!(save(&mut owner, &cwd, "tracked.txt", "invalid", "blocked")["error"].as_str().unwrap().contains("filesystem:write"));
    let grant = access("grant", 0);
    assert!(grant.0.contains("filesystem:write") && grant.0.contains("entire session") && grant.0.contains("revoke"));
    assert_eq!(files(&mut owner, &cwd, None, false)["result"]["workspace_files"]["permissions"], json!(["filesystem:write"]));
    let opened = read(&mut owner);
    assert_eq!(opened["permissions"], json!(["filesystem:write"]));
    let first = opened["revision"].as_str().unwrap();
    assert_eq!(first.len(), 64);
    let (mut other, _) = Window::extended(&server.socket, "workspace_write");
    let (mut limited, _) = Window::extended_with_limit(&server.socket, "workspace_write", Some("ask"));
    let (mut legacy, _) = Window::extended(&server.socket, "workspace_files");
    for client in [&mut limited, &mut legacy] {
        assert!(read(client).get("revision").is_none());
        assert!(save(client, &cwd, "tracked.txt", first, "blocked")["error"].is_string());
    }
    assert!(read(&mut other)["revision"].is_string());
    assert!(save(&mut other, &cwd, "tracked.txt", first, "cross-client")["error"].is_string());
    let injected = owner.control(json!({"id":44,"method":"workspace_files","operation":"write","path":"tracked.txt","cwd":cwd,"text":"not applied","revision":first,"allow_large":true}));
    assert!(injected.last().unwrap()["control"]["error"].is_string());
    for path in ["denied.txt", "ask.txt", "hook.txt", ".gitignore", ".env.local", "data.pem", "../outside", "a/../tracked.txt", "new-file"] {
        let view = files(&mut owner, &cwd, Some(path), false);
        assert!(view["result"]["workspace_files"].get("revision").is_none(), "{path}");
        assert!(save(&mut owner, &cwd, path, first, "blocked")["error"].is_string());
    }
    assert!(!cwd.join("ran-hook").exists() && !cwd.join("new-file").exists());
    assert!(save(&mut owner, &home.dir, "tracked.txt", first, "blocked")["error"].is_string());
    for content in ["api_key=keep-private", "binary\0test", &"a".repeat(1024 * 1024 + 1)] {
        let denied = save(&mut owner, &cwd, "tracked.txt", first, content);
        assert!(denied["error"].is_string() && !denied.to_string().contains("keep-private"));
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), "before\n");
    let saved = save(&mut owner, &cwd, "tracked.txt", first, "changed ✓\r\n");
    assert_eq!(fs::read_to_string(&file).unwrap(), "changed ✓\r\n", "{saved}");
    assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o640);
    let second = saved["result"]["workspace_files"]["revision"].as_str().unwrap();
    assert_ne!(second, first);
    assert_eq!(second, read(&mut owner)["revision"]);
    assert!(!saved.to_string().contains("changed ✓"));
    assert!(save(&mut owner, &cwd, "tracked.txt", first, "stale")["error"].as_str().unwrap().contains("changed on the host"));
    fs::write(&file, "outside editor").unwrap();
    assert!(save(&mut owner, &cwd, "tracked.txt", second, "stale")["error"].as_str().unwrap().contains("changed on the host"));
    assert_eq!(fs::read_to_string(&file).unwrap(), "outside editor");
    let opened = read(&mut owner);
    let version = opened["revision"].as_str().unwrap();
    rules["permissions"]["deny"] = json!(["Edit(tracked.txt)"]);
    fs::write(&settings, rules.to_string()).unwrap();
    assert!(save(&mut owner, &cwd, "tracked.txt", version, "blocked by new settings")["error"].is_string());
    rules["permissions"]["deny"] = json!([]);
    fs::write(&settings, rules.to_string()).unwrap();
    access("revoke", 0);
    assert!(read(&mut owner).get("revision").is_none());
    assert!(save(&mut owner, &cwd, "tracked.txt", version, "revoked")["error"].is_string());
    access("grant", 0);
    assert!(save(&mut owner, &cwd, "tracked.txt", version, "older grant")["error"].is_string());
    owner.command("/plan");
    assert!(read(&mut owner).get("revision").is_none());
    owner.command("/plan");
    assert!(read(&mut owner).get("revision").is_none());
    access("grant", 0);
    let opened = read(&mut owner);
    let version = opened["revision"].as_str().unwrap();
    rules["trusted_projects"] = json!([]);
    fs::write(&settings, rules.to_string()).unwrap();
    assert!(save(&mut owner, &cwd, "tracked.txt", version, "untrusted")["error"].is_string());
    assert_eq!(fs::read_to_string(&file).unwrap(), "outside editor");
    assert!(api.requests.try_recv().is_err());
    drop((owner, other, limited, legacy, server));
    let server = start(&home, &api, &["--trust", "--ask", "--resume", id]);
    let (mut owner, _) = Window::extended(&server.socket, "workspace_write");
    assert!(read(&mut owner).get("revision").is_none());
}

#[test]
fn only_the_local_owner_can_grant_writes_to_a_saved_session_in_the_current_directory() {
    let home = temporary_repository("write-owner");
    let api = fake_api(vec![]);
    let server = start(&home, &api, &["--trust", "--ask"]);
    let (mut owner, first) = Window::extended(&server.socket, "workspace_write");
    let id = first[1]["session"].as_str().unwrap();
    let pid = server.child.id().to_string();
    let cwd = home.project().canonicalize().unwrap();
    for args in [
        vec!["grant", "--session", id],
        vec!["grant", "--session", id, "--server", &pid, "--on", "local"],
        vec!["grant", "--session", id, "--server", &pid, "--session", id],
        vec!["grant", "--session", id, "--server", "1"],
        vec!["grant", "--session", &id[..3], "--server", &pid],
        vec!["allow", "--session", id, "--server", &pid],
    ] {
        capture(local_agent(&home, &api).args(["connect", "--workspace-write"]).args(args), "", 1);
    }
    let grant = ["connect", "--workspace-write", "grant", "--session", id, "--server", &pid];
    capture(local_agent(&home, &api).args(grant).current_dir(&home.dir), "", 1);
    let refused = owner.control(json!({"id":44,"method":"workspace_files","operation":"grant","cwd":cwd}));
    assert!(refused.last().unwrap()["control"]["error"].is_string());
    assert!(files(&mut owner, &cwd, None, false)["result"]["workspace_files"].get("permissions").is_none());
    capture(local_agent(&home, &api).args(grant), "", 0);
    let read = files(&mut owner, &cwd, Some("tracked.txt"), false);
    let version = read["result"]["workspace_files"]["revision"].as_str().unwrap();
    let outside = home.dir.join("outside.txt");
    fs::write(&outside, "before\n").unwrap();
    let file = cwd.join("tracked.txt");
    fs::remove_file(&file).unwrap();
    std::os::unix::fs::symlink(&outside, &file).unwrap();
    assert!(save(&mut owner, &cwd, "tracked.txt", version, "blocked")["error"].is_string());
    assert!(file.is_symlink());
    assert_eq!(fs::read_to_string(outside).unwrap(), "before\n");
    drop((owner, server));
    let server = start(&home, &api, &["--trust", "--ask", "--no-session"]);
    let (_, first) = Window::extended(&server.socket, "workspace_write");
    capture(local_agent(&home, &api).args(["connect", "--workspace-write", "grant", "--session", first[1]["session"].as_str().unwrap(), "--server", &server.child.id().to_string()]), "", 1);
}

#[test]
fn files_belong_only_to_the_requester_and_the_current_trusted_root() {
    let home = temporary_repository("files");
    let cwd = home.project().canonicalize().unwrap();
    let settings = home.dir.join(".agents/settings.json");
    let mut rules = json!({"trusted_projects":[cwd],"permissions":{"deny":["Read(denied.txt)"],"ask":["Read(ask.txt)"]},"before_tool":[{"match":"Read(hook.txt)","command":"touch ran-hook"}]});
    fs::write(&settings, rules.to_string()).unwrap();
    fs::create_dir(cwd.join("notes")).unwrap();
    fs::write(cwd.join("tracked.txt"), "after\n").unwrap();
    let secret = "sk-private-file-contents-never-disclose";
    for (name, data) in [
        ("notes/café.md", "private preview\n"),
        (".gitignore", "excluded.txt\n"),
        ("denied.txt", "deny"),
        ("ask.txt", "ask"),
        ("hook.txt", "hook"),
        ("excluded.txt", "ignored"),
        (".env.local", "unlabelled"),
        ("id_rsa", "raw"),
        ("key.PEM", "raw"),
        ("binary", "test\0test"),
        ("token.txt", secret),
    ] {
        fs::write(cwd.join(name), data).unwrap();
    }
    fs::write(cwd.join("not-utf8"), [0xff]).unwrap();
    fs::write(home.dir.join("outside"), "outside").unwrap();
    fs::hard_link(home.dir.join("outside"), cwd.join("hard")).unwrap();
    std::os::unix::fs::symlink(&home.dir, cwd.join("escape")).unwrap();
    std::os::unix::fs::symlink("tracked.txt", cwd.join("alias")).unwrap();
    let api = fake_api(vec![]);
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, first) = Window::extended(&server.socket, "workspace_files");
    assert_eq!(first[1]["cwd"], json!(cwd));
    let (mut observer, _) = Window::managed(&server.socket, None);
    assert!(files(&mut observer, &cwd, None, false)["error"].is_string());
    let list = files(&mut owner, &cwd, None, false);
    let list = &list["result"]["workspace_files"];
    let paths = list["paths"].as_array().unwrap_or_else(|| panic!("{list}"));
    assert_eq!(list["cwd"], json!(cwd));
    assert_eq!(list["changes"]["tracked.txt"], " M");
    assert_eq!(list["changes"]["notes/café.md"], "??");
    assert!(paths.contains(&json!("notes/café.md")));
    let doc = files(&mut owner, &cwd, Some("notes/café.md"), false);
    assert_eq!(doc["result"]["workspace_files"], json!({"cwd":cwd,"path":"notes/café.md","size":16,"text":"private preview\n"}));
    for name in [
        "",
        "notes/../tracked.txt",
        "notes//café.md",
        "./tracked.txt",
        "../outside",
        "escape/outside",
        "alias",
        "hard",
        ".git/config",
        ".env.local",
        "id_rsa",
        "key.PEM",
        "excluded.txt",
        "denied.txt",
        "ask.txt",
        "hook.txt",
        "C:\\outside",
        cwd.join("tracked.txt").to_str().unwrap(),
    ] {
        assert!(!paths.contains(&json!(name)), "{name} in {list}");
        let denied = files(&mut owner, &cwd, Some(name), true);
        assert!(denied["error"].is_string() && denied.get("result").is_none(), "{name}: {denied}");
    }
    for name in ["binary", "not-utf8", "token.txt"] {
        let denied = files(&mut owner, &cwd, Some(name), true);
        assert!(denied["error"].is_string() && !denied.to_string().contains(secret), "{name}");
    }
    assert!(files(&mut owner, &cwd.join("notes"), None, false)["error"].is_string());
    assert!(!cwd.join("ran-hook").exists());
    let observed = observer.control(json!({"id":32,"method":"command","text":"/session"}));
    let (_, replay) = Window::extended(&server.socket, "workspace_files");
    for event in observed.iter().chain(&replay) {
        assert!(event["control"]["id"] != 33 && !event.to_string().contains("private preview"));
    }
    rules["permissions"]["deny"] = json!(["Read(tracked.txt)"]);
    fs::write(&settings, rules.to_string()).unwrap();
    assert!(files(&mut owner, &cwd, Some("tracked.txt"), false)["error"].is_string());
    rules["trusted_projects"] = json!([]);
    fs::write(&settings, rules.to_string()).unwrap();
    assert!(files(&mut owner, &cwd, None, false)["error"].is_string());
    assert!(files(&mut owner, &cwd, Some("notes/café.md"), false)["error"].is_string());
    assert!(api.requests.try_recv().is_err());
}

#[test]
fn file_preview_respects_byte_limits_without_git_or_permanent_trust() {
    let home = temporary_repository("no-git");
    let cwd = home.project().canonicalize().unwrap();
    fs::remove_dir_all(cwd.join(".git")).unwrap();
    let api = fake_api(vec![]);
    let server = start(&home, &api, &["--ask"]);
    let (mut window, _) = Window::extended(&server.socket, "workspace_files");
    assert!(files(&mut window, &cwd, None, false)["error"].is_string());
    drop(server);
    let server = start(&home, &api, &["--ask", "--trust"]);
    let (mut window, _) = Window::extended(&server.socket, "workspace_files");
    assert_eq!(files(&mut window, &cwd, None, false)["result"]["workspace_files"]["paths"], json!(["tracked.txt"]));
    for n in [256 * 1024, 256 * 1024 + 1, 1024 * 1024, 1024 * 1024 + 1] {
        fs::write(cwd.join("big"), ".".repeat(n)).unwrap();
        for allow in [false, true] {
            let frame = files(&mut window, &cwd, Some("big"), allow);
            let doc = &frame["result"]["workspace_files"];
            if n > 1024 * 1024 {
                assert!(frame["error"].is_string());
            } else if n > 256 * 1024 && !allow {
                assert_eq!(doc, &json!({"cwd":cwd,"path":"big","size":n,"large":true}));
            } else {
                assert_eq!(doc["text"].as_str().map(str::len), Some(n), "{}", frame["error"]);
            }
        }
    }
}
