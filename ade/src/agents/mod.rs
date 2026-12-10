//! `enum Agent` and its functions; each adapter turns its process's output into `Event`s.

pub mod acp;
pub mod codex;
pub mod rpc;
pub mod terminal;

use serde_json::Value;

use crate::event::{Choice, ConfigOption, Event, Tokens};

pub enum Agent {
    Acp(acp::Acp),
    Codex(codex::Codex),
    Terminal(terminal::Tui),
}

/// Starts `command` in `cwd`, resuming the agent's own session `resume` when it is not empty.
pub async fn start(command: &[String], cwd: &str, resume: &str, events: async_channel::Sender<Event>) -> Result<Agent, String> {
    if let Some(("terminal", tui)) = command.split_first().map(|(first, rest)| (first.as_str(), rest)) {
        return terminal::start(tui, cwd, resume, events).map(Agent::Terminal);
    }
    if speaks_codex(command) {
        return codex::start(command, cwd, resume, events).await.map(Agent::Codex);
    }
    acp::start(command, cwd, resume, events).await.map(Agent::Acp)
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
            Agent::Codex(codex) => codex.prompt(blocks).await,
            Agent::Terminal(tui) => tui.prompt(&blocks),
        }
    }

    pub fn cancel(&self) -> Result<(), String> {
        match self {
            Agent::Acp(acp) => acp.cancel(),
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
            Agent::Codex(codex) => codex.answer(request, answer),
            Agent::Terminal(_) => Err("This agent asks and answers in its terminal.".into()),
        }
    }

    pub async fn set_option(&self, option: &ConfigOption, value: &str) -> Result<Vec<ConfigOption>, String> {
        match self {
            Agent::Acp(acp) => acp.set_option(option, value).await,
            Agent::Codex(codex) => codex.set_option(option, value),
            Agent::Terminal(_) => Ok(Vec::new()),
        }
    }

    pub fn close(&self) -> std::thread::JoinHandle<()> {
        match self {
            Agent::Acp(acp) => acp.close(),
            Agent::Codex(codex) => codex.close(),
            Agent::Terminal(tui) => tui.close(),
        }
    }

    /// Whether the agent runs in its own TUI, and whether that TUI works now, from its hooks or its title.
    pub fn tui_working(&self) -> Option<bool> {
        match self {
            Agent::Acp(_) | Agent::Codex(_) => None,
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
            Agent::Terminal(_) => unimplemented!("tests read the pid of ACP and Codex agents only"),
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
