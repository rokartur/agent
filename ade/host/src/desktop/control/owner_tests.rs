//! `thread …`, `project …` and `environment …` through the socket of an app without a window, on every platform.

use ade_core::store::Store;
use ade_core::workspace::test_support;

use super::*;
use crate::host_cli::{self, Failure, Said, Tools};
use crate::shell::AppHandle;

/// Answers every message with `Done.`; its one choice is the model.
const AGENT: &str = r#"n=0
model=one
choices() { echo '"configOptions":[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"'$model'","options":[{"value":"one","name":"One"},{"value":"two","name":"Two"}]}]'; }
while read -r line; do
  case "$line" in *'"id"'*) n=$((n+1)) ;; *) continue ;; esac
  case "$line" in
    *'"initialize"'*) echo '{"jsonrpc":"2.0","id":'$n',"result":{"protocolVersion":1,"agentCapabilities":{}}}' ;;
    *'"session/new"'*) echo '{"jsonrpc":"2.0","id":'$n',"result":{"sessionId":"s",'$(choices)'}}' ;;
    *'"session/set_config_option"'*) model=two; echo '{"jsonrpc":"2.0","id":'$n',"result":{'$(choices)'}}' ;;
    *'"session/prompt"'*)
      echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Done."}}}}'
      echo '{"jsonrpc":"2.0","id":'$n',"result":{"stopReason":"end_turn"}}' ;;
    *) echo '{"jsonrpc":"2.0","id":'$n',"result":{}}' ;;
  esac
done"#;

struct Cli {
    address: Address,
    _server: Server,
    _temp: tempfile::TempDir,
}

impl Tools for Cli {
    fn call(&self, name: &str, arguments: Value) -> Result<Value, Failure> {
        tool_answer(owner::ask(&self.address, user_id(), owner::Command::Tool { name: name.into(), arguments }))
    }
}

impl Cli {
    fn run(&self, args: &[&str]) -> Result<Said, Failure> {
        let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
        host_cli::run(self, &args, Path::new(if cfg!(windows) { r"C:\" } else { "/" }), &mut std::io::empty(), &mut |_| {})
    }

    fn said(&self, args: &[&str]) -> String {
        let said = self.run(args).unwrap_or_else(|failure| panic!("{args:?}: {failure:?}"));
        assert_eq!(said.code, 0, "{args:?}: {said:?}");
        said.out
    }
}

/// Puts a `goose` on the PATH, as only an installed agent is started by its name. The settings say what runs for it.
fn install_agent(folder: &Path) {
    let program = folder.join(if cfg!(windows) { "goose.cmd" } else { "goose" });
    std::fs::write(&program, "").unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let path = ade_core::agents::path();
    // SAFETY: the standard library locks the environment, and no C code here reads the PATH.
    unsafe { std::env::set_var("PATH", std::env::join_paths(std::env::split_paths(&path).chain([folder.to_path_buf()])).unwrap()) };
}

/// The app on a store at `root`, and its command line.
fn start(root: &Path) -> (AppHandle, Cli) {
    std::fs::create_dir_all(root).unwrap();
    std::fs::write(root.join("settings.json"), json!({"agents": {"goose": {"command": ["sh", "-c", AGENT]}}}).to_string()).unwrap();
    let store = Store::open(root).unwrap();
    let (app, _requests) = crate::shell::app();
    app.manage(crate::linked_hosts::LinkedHosts::open(root, &store.policy));
    app.manage(crate::external_mcp::ExternalMcp::open(root));
    app.manage(crate::client_access::ClientAccess::open(root));
    app.manage(crate::sidebar::Missing(ade_core::sidebar::missing(&store)));
    app.manage(Mutex::new(store));
    app.manage(crate::Launch { bench: false, served: false });
    app.manage(crate::ipc::Sessions::default());
    app.manage(crate::term::Terminals::default());
    app.manage(crate::worktrees::Worktrees::default());
    app.manage(crate::browser::Browsers::default());
    app.manage(crate::providers::Probes::default());
    app.manage(crate::diagnostics::init(&app, root, false));
    crate::external_mcp::start(&app);
    crate::client_access::start(&app).unwrap();

    let broker = Arc::new(Broker::default());
    broker.attach_owner(app.clone());
    // Short, as in `tests::scratch`: a longer path would move the socket to the one folder every app shares.
    let temp = tempfile::Builder::new().prefix("ade-owner-").tempdir_in(if cfg!(windows) { std::env::temp_dir() } else { "/tmp".into() }).unwrap();
    let address = address(root, temp.path(), user_id());
    let server = Server::start(address.clone(), user_id(), broker, Arc::new(|| {})).unwrap();
    (app, Cli { address, _server: server, _temp: temp })
}

#[test]
fn projects_and_threads_are_worked_with_from_a_terminal() {
    let repo = test_support::repo("owner-cli");
    std::fs::create_dir(repo.join("Sub")).unwrap();
    let (app, cli) = start(&test_support::app_root(&repo));
    install_agent(&test_support::app_root(&repo));
    let folder = repo.to_str().unwrap();
    // Another way to write the same folder: Windows reads either slash, and any case of the drive and the names.
    let (again, inside) = if cfg!(windows) { (folder.to_lowercase().replace('\\', "/"), format!(r"{}\sub", folder.to_uppercase())) } else { (format!("{folder}/Sub/.."), format!("{folder}/Sub")) };

    assert_eq!(cli.said(&["project", "add", folder, "--title", "Shop"]), folder);
    assert!(cli.run(&["project", "add", &again]).unwrap_err().message.contains("already a project"));
    assert_eq!(cli.said(&["project", "rename", &again, "Store"]), "Renamed Shop to Store.");

    let started: Value = serde_json::from_str(&cli.said(&["thread", "start", &inside, "Build it", "--provider", "goose", "--local", "--wait", "--json"])).unwrap();
    let thread = started["threadId"].as_str().unwrap();
    let happened = cli.call("agent_thread_read", json!({"threadId": thread, "view": "activity"})).unwrap();
    assert_eq!((&started["status"], &started["reply"]), (&json!("completed"), &json!("Done.")), "{happened}");
    assert_eq!(app.state::<Mutex<Store>>().lock().unwrap().session(thread).unwrap().cwd, folder, "the thread works in the project");
    assert_eq!(cli.said(&["thread", "send", thread, "Once more", "--wait"]), "Done.");
    let shown = cli.said(&["thread", "show", thread]);
    assert!(shown.contains("You:\nBuild it") && shown.contains("You:\nOnce more") && shown.ends_with("Agent:\nDone."), "{shown}");
    assert!(cli.said(&["thread", "configure", thread]).ends_with("/one"));
    assert!(cli.said(&["thread", "configure", thread, "--model", "two"]).ends_with("/two"));
    for project in [folder, &again, &inside] {
        let listed = cli.said(&["thread", "list", "--project", project]);
        assert!(listed.starts_with(thread) && listed.ends_with("Build it"), "{listed}");
    }

    assert!(cli.run(&["project", "remove", &again]).unwrap_err().message.contains("1 thread"));
    assert_eq!(cli.said(&["project", "remove", &again, "--force"]), "Removed Store. Its folder and its threads stay.");
    assert!(cli.run(&["thread", "start", folder, "Build it"]).unwrap_err().message.contains("No project matches"));
}

#[test]
fn environment_commands_reach_the_linked_environments() {
    use crate::linked_hosts::owner::Command;
    let temp = tempfile::tempdir().unwrap();
    let (_app, cli) = start(&temp.path().join("app"));
    let ask = |command| owner::ask(&cli.address, user_id(), owner::Command::Environment { command }).unwrap_err();
    assert!(ask(Command::List).contains("Linked environments are off"));
    assert!(ask(Command::Unlink { environment: "studio".into() }).contains("No linked environment has that id or name"));
}

/// Another account gets neither a request in nor an answer out: the folder lets in this one alone, and a folder that
/// is somebody else's gets no request.
#[test]
fn a_folder_open_to_other_accounts_gets_no_request() {
    let temp = tempfile::tempdir().unwrap();
    let (_app, cli) = start(&temp.path().join("app"));
    assert!(is_private(&cli.address.directory, user_id()).unwrap());
    #[cfg(unix)]
    let other = {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&cli.address.directory, std::fs::Permissions::from_mode(0o755)).unwrap();
        cli.address.clone()
    };
    #[cfg(windows)]
    let other = {
        let folder = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap();
        Address { socket: folder.join("app.sock"), directory: folder }
    };
    let asked = owner::ask(&other, user_id(), owner::Command::Tool { name: "agent_project_list".into(), arguments: json!({}) });
    assert_eq!(asked, Err(client::NOT_PRIVATE.into()));
}
