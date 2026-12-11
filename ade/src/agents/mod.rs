//! `enum Agent` and its functions; each adapter turns its process's output into `Event`s.

pub mod acp;
pub mod attach;
pub mod codex;
pub mod rpc;
pub mod terminal;

use serde_json::Value;

use crate::event::{Choice, ConfigOption, Event, Tokens};

/// The agents ADE knows by name, each with the command line that starts it: ACP agents, Codex, and agent CLIs that
/// run in their own TUI through the `terminal` adapter.
pub const KNOWN: [(&str, &[&str]); 8] = [
    ("agent", &["agent", "acp"]),
    ("agent serve", &["agent", "serve"]),
    ("Codex", &["codex", "app-server"]),
    ("Gemini CLI", &["gemini", "--experimental-acp"]),
    ("OpenCode", &["opencode", "acp"]),
    ("Claude Code", &["claude-agent-acp"]),
    ("Claude Code in a terminal", &["terminal", "claude"]),
    ("Codex in a terminal", &["terminal", "codex"]),
];

/// What an agent can do, read from its command line alone: no process starts.
#[derive(Clone, Debug, PartialEq)]
pub struct Abilities {
    /// It replies in a terminal of its own, not in the thread.
    pub in_terminal: bool,
    /// A start can load its session and replay the conversation into the thread (ACP's `session/load`).
    pub replays: bool,
    /// A second process of it can answer a side turn: a title, a branch name, a commit message.
    pub side_turns: bool,
    /// The chat command that resumes a terminal agent's session, when it has one.
    pub chat: Option<Vec<String>>,
}

pub fn abilities(command: &[String]) -> Abilities {
    let tui = tui_of(command);
    // A session server replays on every start, and a second one for a side turn would be a whole new session.
    let served = attaches(command);
    Abilities { in_terminal: tui.is_some(), replays: tui.is_none() && !speaks_codex(command) && !served, side_turns: tui.is_none() && !served, chat: tui.and_then(terminal::chat_command) }
}

/// The name of the agent's program, as the sidebar shows and filters it.
pub fn name(command: &[String]) -> &str {
    command.first().map_or("agent", |program| program.rsplit('/').next().unwrap_or(program))
}

/// The known agents whose program is on `PATH`: name and command line.
pub fn on_path() -> Vec<(&'static str, &'static [&'static str])> {
    KNOWN.into_iter().filter(|(_, command)| program_on_path(command.iter().find(|program| **program != "terminal").expect("a program"))).collect()
}

pub fn program_on_path(program: &str) -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|dir| dir.join(program).is_file())
}

/// Claude Code's own CLI is on `PATH`, which ADE runs only through its ACP bridge or a terminal.
pub fn claude_on_path() -> bool {
    program_on_path("claude")
}

/// The TUI command after `terminal`, when `command` picks the `terminal` adapter.
fn tui_of(command: &[String]) -> Option<&[String]> {
    command.split_first().filter(|(first, _)| *first == "terminal").map(|(_, tui)| tui)
}

pub enum Agent {
    Acp(acp::Acp),
    Attach(attach::Attach),
    Codex(codex::Codex),
    Terminal(terminal::Tui),
}

/// Starts `command` in `cwd`, resuming the agent's own session `resume` when it is not empty.
pub async fn start(command: &[String], cwd: &str, resume: &str, events: async_channel::Sender<Event>) -> Result<Agent, String> {
    if let Some(tui) = tui_of(command) {
        return terminal::start(tui, cwd, resume, events).map(Agent::Terminal);
    }
    if speaks_codex(command) {
        return codex::start(command, cwd, resume, events).await.map(Agent::Codex);
    }
    if attaches(command) {
        return attach::start(command, cwd, resume, events).map(Agent::Attach);
    }
    acp::start(command, cwd, resume, events).await.map(Agent::Acp)
}

/// Starts `command` on its agent session `resume`, replaying the conversation into the thread when the agent can.
pub async fn load(command: &[String], cwd: &str, resume: &str, events: async_channel::Sender<Event>) -> Result<Agent, String> {
    if !abilities(command).replays {
        return start(command, cwd, resume, events).await;
    }
    acp::load(command, cwd, resume, events).await.map(Agent::Acp)
}

/// The models `command` offers in `cwd`: it starts on a new session, lists its pickers, and closes.
pub async fn models(command: &[String], cwd: &str) -> Result<Vec<Choice>, String> {
    let (events, received) = async_channel::unbounded();
    // Each adapter sends its pickers before its start returns; dropping the agent closes it.
    drop(start(command, cwd, "", events).await?);
    let options = std::iter::from_fn(|| received.try_recv().ok()).find_map(|event| if let Event::Config { options } = event { Some(options) } else { None });
    Ok(options.into_iter().flatten().filter(|option| option.category == "model").flat_map(|option| option.choices).collect())
}

impl Agent {
    pub async fn prompt(&self, blocks: Vec<Value>) -> Result<(String, Option<Tokens>), String> {
        match self {
            Agent::Acp(acp) => acp.prompt(blocks).await,
            Agent::Attach(attach) => attach.prompt(blocks).await,
            Agent::Codex(codex) => codex.prompt(blocks).await,
            Agent::Terminal(tui) => tui.prompt(&blocks),
        }
    }

    pub fn cancel(&self) -> Result<(), String> {
        match self {
            Agent::Acp(acp) => acp.cancel(),
            Agent::Attach(attach) => attach.cancel(),
            Agent::Codex(codex) => codex.cancel(),
            Agent::Terminal(tui) => {
                tui.cancel();
                Ok(())
            }
        }
    }

    /// Answers the agent's permission request or question `request` with `answer`, shaped as ACP's result; an
    /// adapter of another protocol translates it.
    pub fn answer(&self, request: &Value, answer: Value) -> Result<(), String> {
        match self {
            Agent::Acp(acp) => acp.answer(request, answer),
            Agent::Attach(attach) => attach.answer(request, answer),
            Agent::Codex(codex) => codex.answer(request, answer),
            Agent::Terminal(_) => Err("This agent asks and answers in its terminal.".into()),
        }
    }

    pub async fn set_option(&self, option: &ConfigOption, value: &str) -> Result<Vec<ConfigOption>, String> {
        match self {
            Agent::Acp(acp) => acp.set_option(option, value).await,
            Agent::Codex(codex) => codex.set_option(option, value),
            Agent::Attach(_) | Agent::Terminal(_) => Ok(Vec::new()),
        }
    }

    pub fn close(&self) -> std::thread::JoinHandle<()> {
        match self {
            Agent::Acp(acp) => acp.close(),
            Agent::Attach(attach) => attach.close(),
            Agent::Codex(codex) => codex.close(),
            Agent::Terminal(tui) => tui.close(),
        }
    }

    /// Whether the agent runs in its own TUI, and whether that TUI works now, from its hooks or its title.
    pub fn tui_working(&self) -> Option<bool> {
        match self {
            Agent::Acp(_) | Agent::Attach(_) | Agent::Codex(_) => None,
            Agent::Terminal(tui) => Some(tui.working()),
        }
    }

    /// Whether the agent runs in its own TUI and that TUI has exited.
    pub fn tui_exited(&self) -> bool {
        matches!(self, Agent::Terminal(tui) if tui.exited())
    }

    #[cfg(test)]
    pub fn pid(&self) -> u32 {
        match self {
            Agent::Acp(acp) => acp.pid(),
            Agent::Codex(codex) => codex.pid(),
            Agent::Attach(_) | Agent::Terminal(_) => unimplemented!("tests read the pid of ACP and Codex agents only"),
        }
    }
}

/// The session drops its agent when a turn fails or the session closes; its process goes with it.
impl Drop for Agent {
    fn drop(&mut self) {
        self.close();
    }
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

/// `agent serve`: the session runs in a session server the window attaches to.
pub fn attaches(command: &[String]) -> bool {
    command.get(1).is_some_and(|arg| arg == "serve")
}

/// `codex app-server` however it is launched: directly, through `npx` or `env`.
pub fn speaks_codex(command: &[String]) -> bool {
    command.iter().any(|arg| arg == "app-server")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A shell named `name` that writes its pid to `pid`, runs `script`, and then sleeps whatever its input does.
    fn fake_agent(pid: &std::path::Path, name: &str, script: &str) -> Vec<String> {
        let script = format!(r#"echo $$ > "$1"; {script} exec sleep 60"#);
        let _ = std::fs::remove_file(pid);
        ["sh", "-c", script.as_str(), name, pid.to_str().unwrap()].map(String::from).into()
    }

    fn alive(pid: &std::path::Path) -> bool {
        let written = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !std::fs::read_to_string(pid).is_ok_and(|written| written.ends_with('\n')) {
            assert!(std::time::Instant::now() < written, "{} was never written", pid.display());
            std::thread::yield_now();
        }
        let pid = std::fs::read_to_string(pid).unwrap();
        std::process::Command::new("kill").args(["-0", pid.trim()]).output().unwrap().status.success()
    }

    /// The process `pid` names ends within 5 s: `Rpc::kill` ends the group on a thread of its own.
    fn ends(pid: &std::path::Path) -> bool {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while alive(pid) {
            if std::time::Instant::now() > deadline {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        true
    }

    #[test]
    fn a_dropped_agent_takes_its_process_with_it() {
        let pid = std::env::temp_dir().join(format!("ade-agent-drop-{}", std::process::id()));
        let agent = Agent::Codex(codex::idle(&fake_agent(&pid, "app-server", "")));
        assert!(alive(&pid));
        drop(agent);
        assert!(ends(&pid));
        let _ = std::fs::remove_file(&pid);
    }

    #[test]
    fn a_closed_agent_takes_what_it_started_with_it() {
        let pid = std::env::temp_dir().join(format!("ade-agent-group-{}", std::process::id()));
        let grandchild = pid.with_extension("grandchild");
        let _ = std::fs::remove_file(&grandchild);
        // Both ignore SIGTERM, so only the SIGKILL 300 ms later ends them, after close returned.
        let agent = Agent::Codex(codex::idle(&fake_agent(&pid, "app-server", r#"trap '' TERM; sleep 60 & echo $! > "$1.grandchild";"#)));
        assert!(alive(&pid) && alive(&grandchild));
        let closed = std::time::Instant::now();
        agent.close();
        assert!(closed.elapsed() < std::time::Duration::from_millis(100), "close waited {:?} for the agent", closed.elapsed());
        assert!(ends(&pid));
        assert!(ends(&grandchild), "the agent's child outlives it");
        let _ = std::fs::remove_file(&pid);
        let _ = std::fs::remove_file(&grandchild);
    }

    #[test]
    fn a_start_that_fails_after_spawn_kills_the_process() {
        for name in ["app-server", "acp"] {
            let pid = std::env::temp_dir().join(format!("ade-agent-failed-{name}-{}", std::process::id()));
            let (events, _) = async_channel::unbounded();
            let refuse = r#"read line; echo '{"id":1,"error":{"code":-1,"message":"no"}}';"#;
            let started = block_on(start(&fake_agent(&pid, name, refuse), ".", "", events));
            assert!(started.is_err(), "{name}");
            assert!(ends(&pid), "{name} still runs");
            let _ = std::fs::remove_file(&pid);
        }
    }

    #[test]
    fn a_command_tells_what_its_agent_can_do() {
        let command = |line: &str| line.split(' ').map(String::from).collect::<Vec<_>>();
        let abilities = |line: &str| {
            let Abilities { in_terminal, replays, side_turns, chat } = abilities(&command(line));
            (in_terminal, replays, side_turns, chat.map(|chat| chat.join(" ")))
        };
        assert_eq!(abilities("agent acp"), (false, true, true, None));
        assert_eq!(abilities("agent serve"), (false, false, false, None));
        assert_eq!(abilities("codex app-server"), (false, false, true, None));
        assert_eq!(abilities("terminal /usr/local/bin/claude"), (true, false, false, Some("claude-agent-acp".into())));
        assert_eq!(abilities("terminal codex"), (true, false, false, None));
        assert_eq!((name(&command("/opt/bin/codex app-server")), name(&[])), ("codex", "agent"));
    }

    #[test]
    fn codex_is_routed_by_its_app_server_argument() {
        let command = |line: &str| line.split(' ').map(String::from).collect::<Vec<_>>();
        assert!(speaks_codex(&command("npx @openai/codex app-server")) && speaks_codex(&command("/opt/bin/codex app-server")));
        assert!(!speaks_codex(&command("agent acp")) && !speaks_codex(&command("codex exec")));
    }

    pub(crate) fn block_on<F: std::future::Future>(future: F) -> F::Output {
        struct Unpark(std::thread::Thread);
        impl std::task::Wake for Unpark {
            fn wake(self: std::sync::Arc<Self>) {
                self.0.unpark();
            }
        }
        let waker = std::sync::Arc::new(Unpark(std::thread::current())).into();
        let mut context = std::task::Context::from_waker(&waker);
        let mut future = std::pin::pin!(future);
        loop {
            if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut context) {
                return output;
            }
            std::thread::park();
        }
    }
}
