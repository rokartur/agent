//! Moves a thread to a new worktree when its agent asks (`external_mcp::worktree`). The thread belongs to the worktree
//! as soon as the call answers. Its agent, which still runs in the old folder, ends with the turn, and the next one
//! starts in the worktree with the conversation so far. Git only adds a worktree: the old folder's files stay as they are.
use super::*;
use crate::worktrees::handoff::{self, Handoff};
use ade_core::workspace::job::WorktreeInfo;

const CONTINUE: &str = "Handoff succeeded. You're in the new worktree. If work remains, continue here. Otherwise, confirm the move and stop.";
const UNDONE: &str = "The setup of the new worktree was cancelled and the worktree was removed. This thread stays in its project folder.";
const LOOK: Duration = Duration::from_millis(50);

pub(crate) struct Moved {
    pub worktree: WorktreeInfo,
    pub base: String,
    pub from_origin: bool,
    pub setup: &'static str,
}

/// Keeps a second move of the thread out until this one is over, however it ends.
struct Moving(AppHandle, Arc<Live>);

impl Moving {
    fn begin(app: &AppHandle, live: &Arc<Live>) -> Result<Self, String> {
        let mut moving = live.moving.lock().unwrap();
        if moving.is_some() {
            return Err("This thread already moves to a worktree. End your turn.".into());
        }
        *moving = Some(0);
        drop(moving);
        waits::refresh(app);
        Ok(Self(app.clone(), live.clone()))
    }
}

impl Drop for Moving {
    fn drop(&mut self) {
        *self.1.moving.lock().unwrap() = None;
        waits::refresh(&self.0);
    }
}

/// Makes the worktree and moves thread `from` to it. Blocks until the worktree is there.
pub(crate) fn hand_off(app: &AppHandle, from: &SessionMeta, asked: Handoff) -> Result<Moved, String> {
    let live = app.state::<Sessions>().live.lock().unwrap().get(&from.id).cloned().ok_or("This thread has no running agent.")?;
    if agents::attaches(&from.command) {
        return Err("This agent moves itself: call EnterWorktree. The thread follows it to the new worktree and its branch.".into());
    }
    let moving = Moving::begin(app, &live)?;
    let planned = handoff::prepare_handoff(app, from.project(), &from.id, asked)?;
    let (forward, steps) = async_channel::unbounded();
    planned.prepared.start(app, from.project(), &from.id, Some(forward))?;
    let (made, answer) = async_channel::bounded(1);
    let (handle, from) = (app.clone(), from.clone());
    std::thread::spawn(move || follow(&handle, &from, moving, &steps, &made));
    let worktree = answer.recv_blocking().map_err(|_| "The worktree job stopped unexpectedly. This thread did not move.")??;
    Ok(Moved { worktree, base: planned.base, from_origin: planned.from_origin, setup: planned.setup })
}

/// Waits while session `id` is between its turn and its worktree, so a prompt never reaches the agent it leaves.
pub(super) async fn settled(app: &AppHandle, id: &str) -> Result<(), String> {
    let live = app.state::<Sessions>().live.lock().unwrap().get(id).cloned();
    let Some(live) = live.filter(|live| live.cancel.lock().unwrap().is_none()) else { return Ok(()) };
    match &mut *live.moving.lock().unwrap() {
        Some(waiting) => *waiting += 1,
        None => return Ok(()),
    }
    crate::shell::task::spawn_blocking(move || {
        while live.moving.lock().unwrap().is_some() {
            std::thread::sleep(LOOK);
        }
    })
    .await
    .map_err(|error| error.to_string())
}

fn follow(app: &AppHandle, from: &SessionMeta, moving: Moving, steps: &async_channel::Receiver<JobEvent>, made: &async_channel::Sender<Result<WorktreeInfo, String>>) {
    let live = moving.1.clone();
    let mut lines = SetupLog::default();
    let (worktree, wait_for_setup) = loop {
        let failed = match steps.recv_blocking() {
            Ok(JobEvent::Ready { worktree, wait_for_setup }) => break (worktree, wait_for_setup),
            Ok(JobEvent::Done { outcome: Outcome::Failed { failure } }) => failure.message,
            Ok(JobEvent::Done { outcome: Outcome::Cancelled { cancelled, .. } }) => cancelled.note,
            Ok(JobEvent::Step { text } | JobEvent::Warning { text, .. }) => {
                lines.push(&text);
                continue;
            }
            Ok(_) => continue,
            Err(_) => "The worktree job stopped unexpectedly.".into(),
        };
        drop(moving);
        let _ = made.send_blocking(Err(format!("{failed} This thread did not move.")));
        return;
    };
    if let Err(error) = bind(app, from, &live, &worktree) {
        drop(moving);
        let _ = made.send_blocking(Err(format!("{error} The worktree stays at {} on {}.", worktree.path, worktree.branch)));
        return;
    }
    let _ = made.send_blocking(Ok(worktree.clone()));
    let (ready, gate) = async_channel::bounded::<()>(1);
    let (handle, source) = (app.clone(), from.clone());
    let arriving = std::thread::spawn(move || {
        over(&live);
        if wait_for_setup {
            let _ = gate.recv_blocking();
        }
        said(&live, arrive(&handle, &source, moving));
    });
    let status = setup(steps, &mut lines);
    save_setup(app, from, &worktree, status, lines.into_lines());
    drop(ready);
    let _ = arriving.join();
    come_back(app, from);
}

fn said(live: &Live, arrived: Result<(), String>) {
    if let Err(error) = arrived {
        let text = format!("The thread did not continue after its move: {}", ade_core::log::redact(&error));
        let _ = live.events.try_send(Event::Error { text });
    }
}

/// The setup ran in the background and was cancelled after the thread had arrived: the worktree is gone from under it.
fn come_back(app: &AppHandle, from: &SessionMeta) {
    let live = {
        let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        let Some(mut meta) = store.session(&from.id).filter(removed) else { return };
        let live = app.state::<Sessions>().live.lock().unwrap().get(&from.id).cloned();
        let Some(live) = live else {
            leave_agent(&mut meta);
            meta.extra.insert("setup_status".into(), Value::Null);
            if let Err(error) = store.save_session(meta) {
                eprintln!("ade: a thread did not go back to its project folder: {}", ade_core::log::redact(&error));
            }
            return;
        };
        live
    };
    let back = || {
        let moving = Moving::begin(app, &live)?;
        let paused = live.inbox.lock().unwrap().paused();
        let _ = cancel_one(&app.state::<Sessions>(), &from.id);
        over(&live);
        // The turn was not stopped by the user, whose stop holds messages back.
        if !paused {
            live.inbox.lock().unwrap().unpause();
        }
        arrive(app, from, moving)
    };
    said(&live, back());
}

/// Whether the worktree of the thread was taken away with its cancelled setup.
fn removed(meta: &SessionMeta) -> bool {
    meta.extra.get("setup_status").and_then(Value::as_str) == Some("missing")
}

/// The thread is the worktree's from here on. A restart of the app in the middle starts a new agent there too.
fn bind(app: &AppHandle, from: &SessionMeta, live: &Arc<Live>, worktree: &WorktreeInfo) -> Result<(), String> {
    let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
    let current = app.state::<Sessions>().live.lock().unwrap().get(&from.id).is_some_and(|active| Arc::ptr_eq(active, live));
    let mut meta = store.session(&from.id).filter(|meta| current && !meta.archived && meta.cwd == from.cwd && meta.project == from.project).ok_or("This thread changed meanwhile and did not move.")?;
    meta.project = from.project().to_owned();
    meta.cwd.clone_from(&worktree.path);
    leave_agent(&mut meta);
    meta.worktree_setup.clear();
    meta.extra.insert("setup_status".into(), json!("preparing"));
    store.save_session(meta)?;
    drop(store);
    let _ = live.events.try_send(Event::WorkspaceChanged { cwd: worktree.path.clone() });
    crate::sidebar::listed(app);
    Ok(())
}

/// The agent's own session stays tied to the folder it began in, so the next one gets the conversation instead.
fn leave_agent(meta: &mut SessionMeta) {
    meta.handoff = true;
    meta.agent_session.clear();
}

/// Follows the setup script to its end, and says how it went as `setup_status` does.
fn setup(steps: &async_channel::Receiver<JobEvent>, lines: &mut SetupLog) -> &'static str {
    while let Ok(progress) = steps.recv_blocking() {
        match progress {
            JobEvent::Output { line } => lines.push(&line),
            JobEvent::Step { text } | JobEvent::Warning { text, .. } => lines.push(&text),
            JobEvent::SetupFailed { failure } => lines.push(&failure.message),
            // The agent reads that it failed, and goes on.
            JobEvent::Done { outcome: Outcome::Created { setup_failure, .. } } => return if setup_failure.is_some() { "continued" } else { "ready" },
            JobEvent::Done { outcome: Outcome::Cancelled { cancelled, .. } } => {
                lines.push(&cancelled.note);
                return if cancelled.rolled_back { "missing" } else { "continued" };
            }
            JobEvent::Done { .. } | JobEvent::Ready { .. } => {}
        }
    }
    "continued"
}

fn save_setup(app: &AppHandle, from: &SessionMeta, worktree: &WorktreeInfo, status: &str, lines: Vec<String>) {
    let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
    let Some(mut meta) = store.session(&from.id).filter(|meta| meta.cwd == worktree.path) else { return };
    meta.worktree_setup = lines;
    meta.extra.insert("setup_status".into(), json!(status));
    if status == "missing" {
        meta.cwd.clone_from(&from.cwd);
        meta.project.clone_from(&from.project);
    }
    if let Err(error) = store.save_session(meta) {
        eprintln!("ade: a worktree's setup was not saved: {}", ade_core::log::redact(&error));
    }
}

/// Waits until the turn that asked for the move is over and in the log, or the thread closed.
fn over(live: &Live) {
    while !live.events.is_closed() && (live.cancel.lock().unwrap().is_some() || live.state.lock().unwrap().turn.open || live.ends.waiting() || !live.events.is_empty()) {
        std::thread::sleep(LOOK);
    }
}

/// Ends the agent of the old folder and has the next one go on in the thread's folder, unless the user stopped the
/// turn or has a message of their own on the way.
fn arrive(app: &AppHandle, from: &SessionMeta, moving: Moving) -> Result<(), String> {
    let live = moving.1.clone();
    let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
    let sessions = app.state::<Sessions>();
    if !sessions.live.lock().unwrap().get(&from.id).is_some_and(|active| Arc::ptr_eq(active, &live)) {
        return Ok(());
    }
    let mut meta = store.session(&from.id).ok_or("The thread was deleted.")?;
    let undone = removed(&meta);
    leave_agent(&mut meta);
    if undone {
        // An omitted key would keep its saved value.
        meta.extra.insert("setup_status".into(), Value::Null);
        *live.refused.lock().unwrap() = None;
    }
    store.save_session(meta)?;
    sessions.recovery.cancel(&from.id);
    let shown = picked(&live.state.lock().unwrap().options);
    {
        let mut kept = live.kept.lock().unwrap();
        // One that waits is what the thread ran with. An agent that did not take it shows its own default.
        let new: Vec<_> = shown.into_iter().filter(|option| !kept.iter().any(|waiting| waiting.category == option.category)).collect();
        kept.extend(new);
    }
    live.waits.lock().unwrap().clear();
    let agent = live.agent.lock().unwrap().take();
    drop(store);
    drop(agent);
    if undone {
        let _ = live.events.try_send(Event::WorkspaceChanged { cwd: from.cwd.clone() });
    }
    let prompts = live.moving.lock().unwrap().unwrap_or_default();
    let mut inbox = live.inbox.lock().unwrap();
    // The agent could not start in a worktree that was gone by then.
    inbox.remove(CONTINUE);
    if !inbox.paused() && prompts == 0 {
        inbox.put_first(if undone { UNDONE } else { CONTINUE }.into());
    }
    drop(inbox);
    drop(moving);
    peers::resume(app, &from.id, &live);
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use ade_core::workspace::test_support;
    use std::path::PathBuf;

    /// Writes each prompt to `prompt.txt` in its own folder, and answers it once the file `$1` is there.
    const AGENT: &str = r#"n=0
while read -r line; do
  case "$line" in *'"id"'*) n=$((n+1)) ;; *) continue ;; esac
  case "$line" in
    *'"initialize"'*) echo '{"jsonrpc":"2.0","id":'$n',"result":{"protocolVersion":1,"agentCapabilities":{}}}' ;;
    *'"session/new"'*) echo '{"jsonrpc":"2.0","id":'$n',"result":{"sessionId":"s"}}' ;;
    *'"session/prompt"'*)
      printf '%s\n' "$line" > prompt.tmp && mv prompt.tmp prompt.txt
      until [ -e "$1" ]; do sleep 0.05; done
      echo '{"jsonrpc":"2.0","id":'$n',"result":{"stopReason":"end_turn"}}' ;;
    *) echo '{"jsonrpc":"2.0","id":'$n',"result":{}}' ;;
  esac
done"#;

    /// Opens on the mode `$2` and the model `small`. Keeps what it is sent in `$1/<its folder>.log`, and answers a prompt
    /// once `$1/<its folder>.go` is there. Refuses another mode once `$1/<its folder>.stuck` is there.
    const PICKY: &str = r#"dir=$1 mode=$2 model=small effort=low n=0 here=$(basename "$PWD")
say() { printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$1" "$2"; }
options() { printf '"configOptions":[{"id":"mode","name":"Mode","category":"mode","type":"select","currentValue":"%s","options":[{"value":"default","name":"Ask"},{"value":"bypassPermissions","name":"Bypass"}]},{"id":"model","name":"Model","category":"model","type":"select","currentValue":"%s","options":[{"value":"small","name":"Small"},{"value":"big","name":"Big"}]},{"id":"effort","name":"Effort","category":"thought_level","type":"select","currentValue":"%s","options":[{"value":"low","name":"Low"},{"value":"high","name":"High"}]}]' "$mode" "$model" "$effort"; }
while read -r line; do
  printf '%s\n' "$line" >> "$dir/$here.log"
  case "$line" in *'"session/cancel"'*) kill "$turn"; say "$asked" '{"stopReason":"cancelled"}'; continue ;; esac
  case "$line" in *'"id"'*) n=$((n+1)) ;; *) continue ;; esac
  value=${line#*'"value":"'} value=${value%%'"'*}
  case "$line" in
    *'"configId":"mode"'*) [ -e "$dir/$here.stuck" ] && printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32603,"message":"stuck"}}\n' "$n" && continue ;;
  esac
  case "$line" in
    *'"initialize"'*) say "$n" '{"protocolVersion":1,"agentCapabilities":{}}' ;;
    *'"session/new"'*) say "$n" '{"sessionId":"s",'"$(options)"'}' ;;
    *'"configId":"mode"'*) mode=$value; say "$n" "{$(options)}" ;;
    *'"configId":"model"'*) model=$value; say "$n" "{$(options)}" ;;
    *'"configId":"effort"'*) effort=$value; say "$n" "{$(options)}" ;;
    *'"session/prompt"'*) asked=$n; (until [ -e "$dir/$here.go" ]; do sleep 0.05; kill -0 $$ || exit; done; say "$n" '{"stopReason":"end_turn"}') & turn=$! ;;
    *) say "$n" '{}' ;;
  esac
done"#;

    /// An app with the thread `s` in `repo`, whose agent is `PICKY` and opens on `mode`.
    fn app_with_thread(repo: &Path, mode: &str) -> AppHandle {
        let root = test_support::app_root(repo);
        let mut store = Store::open(&root).unwrap();
        let command = ["sh", "-c", PICKY, "sh", repo.parent().unwrap().to_str().unwrap(), mode].map(String::from).to_vec();
        store.save_session(SessionMeta { id: "s".into(), cwd: repo.to_string_lossy().into_owned(), command, ..Default::default() }).unwrap();
        let (app, _requests) = crate::shell::app();
        app.manage(Mutex::new(store));
        app.manage(Sessions::default());
        app.manage(crate::worktrees::Worktrees::default());
        app.manage(crate::browser::Browsers::default());
        app.manage(crate::diagnostics::init(&app, &root, false));
        app
    }

    fn saved(app: &AppHandle) -> SessionMeta {
        app.state::<Mutex<Store>>().lock().unwrap().session("s").unwrap()
    }

    fn finish(app: &AppHandle, repo: &Path) {
        app.state::<Sessions>().forget("s");
        let _ = std::fs::remove_dir_all(repo.parent().unwrap());
    }

    fn live_of(app: &AppHandle) -> Arc<Live> {
        app.state::<Sessions>().live.lock().unwrap()["s"].clone()
    }

    fn hand_off_to_x(app: &AppHandle) -> (PathBuf, String) {
        let moved = crate::external_mcp::worktree::call(app, &saved(app), "agent_worktree_handoff", json!({"branch": "feat/x"}), "full-access").unwrap();
        let path = PathBuf::from(moved["worktreePath"].as_str().unwrap());
        let folder = path.file_name().unwrap().to_str().unwrap().to_owned();
        (path, folder)
    }

    /// What the agent in `folder` was sent, a line each.
    fn sent(repo: &Path, folder: &str) -> Vec<String> {
        std::fs::read_to_string(repo.with_file_name(format!("{folder}.log"))).unwrap_or_default().lines().map(String::from).collect()
    }

    fn prompts(repo: &Path, folder: &str) -> Vec<String> {
        sent(repo, folder).into_iter().filter(|line| line.contains("session/prompt")).collect()
    }

    fn let_end(repo: &Path, folder: &str) {
        std::fs::write(repo.with_file_name(format!("{folder}.go")), "").unwrap();
    }

    #[test]
    fn the_agent_in_the_worktree_and_in_another_project_goes_on_in_the_threads_mode_model_and_effort() {
        for (opens_on, picked_mode) in [("bypassPermissions", "default"), ("default", "bypassPermissions")] {
            let repo = test_support::repo(&format!("worktree-move-{picked_mode}"));
            let app = app_with_thread(&repo, opens_on);
            for (id, category, was, value) in [("mode", "mode", opens_on, picked_mode), ("model", "model", "small", "big"), ("effort", "thought_level", "low", "high")] {
                let shown = ConfigOption { id: id.into(), category: category.into(), current: was.into(), ..Default::default() };
                // The agent's pickers reach the thread a moment after it started.
                test_support::wait_for(id, || crate::shell::task::block_on(set_option(app.clone(), "s".into(), shown.clone(), value.into(), Some(true))).is_ok());
            }
            crate::shell::task::spawn(send_prompt(app.clone(), "s".into(), "Build it".into(), Vec::new()));
            test_support::wait_for("the first prompt", || !prompts(&repo, "repo").is_empty());
            let (_, worktree) = hand_off_to_x(&app);
            let_end(&repo, "repo");
            test_support::wait_for("the next prompt", || !prompts(&repo, &worktree).is_empty());
            let_end(&repo, &worktree);

            let other = repo.with_file_name("other");
            std::fs::create_dir(&other).unwrap();
            test_support::wait_for("the move to another project", || move_thread::run(&app, "s", other.to_str().unwrap()).is_ok());
            crate::shell::task::spawn(send_prompt(app.clone(), "s".into(), "Now here".into(), Vec::new()));
            test_support::wait_for("the prompt in the other project", || !prompts(&repo, "other").is_empty());
            for folder in [worktree.as_str(), "other"] {
                let sent = sent(&repo, folder);
                let before = &sent[..sent.iter().position(|line| line.contains("session/prompt")).unwrap()];
                for value in [picked_mode, "big", "high"] {
                    assert!(before.iter().any(|line| line.contains("session/set_") && line.contains(&format!(r#""{value}""#))), "{folder} {value}: {before:?}");
                }
            }
            finish(&app, &repo);
        }
    }

    /// A project whose setup runs beside the thread that arrived in its worktree, until it is cancelled.
    fn repo_with_long_setup(name: &str) -> PathBuf {
        let repo = test_support::repo(name);
        std::fs::write(repo.join("t3.json"), json!({"scripts": [{"id": "setup", "name": "Setup", "command": "sleep 60", "runOnWorktreeCreate": true}]}).to_string()).unwrap();
        workspace::approve(&test_support::app_root(&repo), &repo, "sleep 60").unwrap();
        repo
    }

    fn cancel_setup(app: &AppHandle) {
        let worktrees = app.state::<crate::worktrees::Worktrees>();
        let job = crate::worktrees::worktree_jobs(worktrees)[0].job.clone();
        assert!(crate::worktrees::worktree_job_cancel(worktrees, job).unwrap(), "the setup still runs");
    }

    #[test]
    fn a_thread_in_ask_comes_back_in_ask_when_the_agent_in_the_worktree_did_not_take_that_mode() {
        let repo = repo_with_long_setup("worktree-mode");
        let app = app_with_thread(&repo, "bypassPermissions");
        let shown = ConfigOption { id: "mode".into(), category: "mode".into(), current: "bypassPermissions".into(), ..Default::default() };
        test_support::wait_for("the mode", || crate::shell::task::block_on(set_option(app.clone(), "s".into(), shown.clone(), "default".into(), Some(true))).is_ok());
        crate::shell::task::spawn(send_prompt(app.clone(), "s".into(), "Build it".into(), Vec::new()));
        test_support::wait_for("the first prompt", || !prompts(&repo, "repo").is_empty());
        let (_, worktree) = hand_off_to_x(&app);
        std::fs::write(repo.with_file_name(format!("{worktree}.stuck")), "").unwrap();
        let before = sent(&repo, "repo").len();
        let_end(&repo, "repo");
        let live = live_of(&app);
        let mode = || live.state.lock().unwrap().options.iter().find(|option| option.category == "mode").map(|option| option.current.clone());
        test_support::wait_for("the failed start in the worktree", || {
            let idle = live.cancel.lock().unwrap().is_none() && live.starting.lock().unwrap().is_none() && live.moving.lock().unwrap().is_none();
            idle && mode().as_deref() == Some("bypassPermissions") && !live.inbox.lock().unwrap().sending()
        });
        assert!(prompts(&repo, &worktree).is_empty());

        cancel_setup(&app);
        test_support::wait_for("the prompt in the project folder", || prompts(&repo, "repo").len() == 2);
        let back = &sent(&repo, "repo")[before..];
        let asked = back.iter().position(|line| line.contains("session/prompt")).unwrap();
        assert!(back[..asked].iter().any(|line| line.contains(r#""configId":"mode""#) && line.contains(r#""default""#)), "{back:?}");
        finish(&app, &repo);
    }

    #[test]
    fn a_setup_that_is_cancelled_after_the_thread_arrived_brings_it_back() {
        let repo = repo_with_long_setup("worktree-back");
        let app = app_with_thread(&repo, "default");
        crate::shell::task::spawn(send_prompt(app.clone(), "s".into(), "Build it".into(), Vec::new()));
        test_support::wait_for("the first prompt", || !prompts(&repo, "repo").is_empty());
        let (path, worktree) = hand_off_to_x(&app);
        let_end(&repo, "repo");
        test_support::wait_for("the turn in the worktree", || !prompts(&repo, &worktree).is_empty());

        cancel_setup(&app);
        test_support::wait_for("the prompt in the project folder", || prompts(&repo, "repo").len() == 2);
        assert!(prompts(&repo, "repo")[1].contains(UNDONE));
        let meta = saved(&app);
        assert_eq!((Path::new(&meta.cwd), meta.extra["setup_status"].clone()), (repo.as_path(), Value::Null));
        assert!(!path.exists());
        finish(&app, &repo);
    }

    #[test]
    fn a_message_sent_while_the_thread_moves_is_refused_as_busy_and_one_that_cannot_arrive_waits() {
        let repo = test_support::repo("worktree-busy");
        let gate = repo.with_file_name("ready");
        let setup = format!("until [ -e '{}' ]; do sleep 0.05; done", gate.display());
        std::fs::write(repo.join("agent.json"), json!({"scripts": {"setup": setup}}).to_string()).unwrap();
        workspace::approve(&test_support::app_root(&repo), &repo, &setup).unwrap();
        let app = app_with_thread(&repo, "default");
        crate::shell::task::spawn(send_prompt(app.clone(), "s".into(), "Build it".into(), Vec::new()));
        test_support::wait_for("the first prompt", || !prompts(&repo, "repo").is_empty());
        let (path, worktree) = hand_off_to_x(&app);
        let live = live_of(&app);
        let_end(&repo, "repo");
        let working = || app.state::<Mutex<Store>>().lock().unwrap().running().contains("s");
        test_support::wait_for("the end of the turn", || !working());
        use crate::client_access::backend::{App, Backend, Failure};
        let refused = App::new(&app).send_prompt("s".into(), "And this".into(), Vec::new(), None, Box::new(|_| {}));
        assert!(matches!(&refused, Err(Failure::Moving(_))), "{refused:?}");
        assert!(app.state::<Mutex<Store>>().lock().unwrap().is_busy("s"));

        live.inbox.lock().unwrap().put_first("Message from another thread".into());
        let worktrees = app.state::<crate::worktrees::Worktrees>();
        let held = crate::worktrees::finish::reserve_name(&worktrees, &path).unwrap();
        std::fs::write(&gate, "").unwrap();
        let meta = saved(&app);
        let told = || app.state::<Sessions>().records(&app.state::<Mutex<Store>>().lock().unwrap(), &meta).unwrap();
        test_support::wait_for("the error in the thread", || told().iter().any(|record| matches!(&record.event, Event::Error { text } if text.contains("Could not deliver"))));
        assert!(prompts(&repo, &worktree).is_empty());
        drop(held);
        let_end(&repo, &worktree);
        peers::resume(&app, "s", &live_of(&app));
        test_support::wait_for("both messages", || prompts(&repo, &worktree).len() == 2);
        let prompts = prompts(&repo, &worktree);
        assert!(prompts[0].contains("Handoff succeeded") && prompts[1].contains("Message from another thread"), "{prompts:?}");
        finish(&app, &repo);
    }

    #[test]
    fn the_thread_shows_its_new_branch_at_once_and_its_next_turn_runs_in_the_worktree() {
        let repo = test_support::repo("worktree-move");
        let root = test_support::app_root(&repo);
        let answer = repo.parent().unwrap().join("answer");
        let mut store = Store::open(&root).unwrap();
        let command = ["sh", "-c", AGENT, "sh", answer.to_str().unwrap()].map(String::from).to_vec();
        store.save_session(SessionMeta { id: "s".into(), cwd: repo.to_string_lossy().into_owned(), command, ..Default::default() }).unwrap();
        let (app, _requests) = crate::shell::app();
        app.manage(Mutex::new(store));
        app.manage(Sessions::default());
        app.manage(crate::worktrees::Worktrees::default());
        app.manage(crate::browser::Browsers::default());
        app.manage(crate::diagnostics::init(&app, &root, false));
        let meta = || app.state::<Mutex<Store>>().lock().unwrap().session("s").unwrap();
        let hand_off = || crate::external_mcp::worktree::call(&app, &meta(), "agent_worktree_handoff", json!({"branch": "feat/x"}), "full-access");

        crate::shell::task::spawn(send_prompt(app.clone(), "s".into(), "Build it".into(), Vec::new()));
        test_support::wait_for("the first prompt", || repo.join("prompt.txt").exists());
        let moved = hand_off().unwrap();
        let worktree = PathBuf::from(moved["worktreePath"].as_str().unwrap());
        assert_eq!((moved["branch"].as_str(), Path::new(&meta().cwd), Path::new(meta().project())), (Some("feat/x"), worktree.as_path(), repo.as_path()));
        assert_eq!(ade_core::workspace::branch(&worktree).as_deref(), Some("feat/x"));
        assert!(hand_off().unwrap_err().contains("already in the worktree"));
        assert!(!worktree.join("prompt.txt").exists(), "the turn that asked is still open");

        std::fs::write(&answer, "").unwrap();
        test_support::wait_for("the next prompt", || worktree.join("prompt.txt").exists());
        let prompt = std::fs::read_to_string(worktree.join("prompt.txt")).unwrap();
        assert!(prompt.contains("Handoff succeeded") && prompt.contains("Build it"), "{prompt}");
        assert!(std::fs::read_to_string(repo.join("prompt.txt")).unwrap().contains("Build it"), "the old folder keeps its files");
        test_support::wait_for("the end of the move", || app.state::<Sessions>().live.lock().unwrap()["s"].moving.lock().unwrap().is_none());
    }
}
