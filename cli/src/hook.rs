//! `agent hook <agent> <event>`: a hook of an agent that runs in an ADE terminal tells ADE whether the agent works or
//! waits. ADE gives each terminal `AGENT_TERMINAL_ID`, `AGENT_ACTIVITY_TOKEN` and `AGENT_SOCKET`; outside ADE they are
//! unset and the hook does nothing. It never fails, so a hook can never block the agent that runs it.

use std::io::Write;
use std::path::Path;

use crate::local_socket;

pub fn command(args: &[String]) -> Result<(), String> {
    run(args, |name| std::env::var(name).ok());
    Ok(())
}

/// Sends the state the event means to ADE; `env` reads a variable of the agent's environment.
fn run(args: &[String], env: impl Fn(&str) -> Option<String>) {
    let (Some(event), Some(terminal), Some(token), Some(socket)) = (args.get(1), env("AGENT_TERMINAL_ID"), env("AGENT_ACTIVITY_TOKEN"), env("AGENT_SOCKET")) else { return };
    let Some(state) = state(event) else { return };
    let line = serde_json::json!({"terminal": terminal, "token": token, "state": state}).to_string() + "\n";
    if let Ok(mut stream) = local_socket::connect(Path::new(&socket)) {
        let _ = stream.write_all(line.as_bytes());
    }
}

/// `working` or `idle` for a hook event of Claude Code, Codex or Gemini CLI. Codex's `notify` passes its event as JSON
/// in place of a name.
fn state(event: &str) -> Option<&'static str> {
    let name = match serde_json::from_str::<serde_json::Value>(event) {
        Ok(json) => json["type"].as_str().unwrap_or_default().to_ascii_lowercase(),
        Err(_) => event.to_ascii_lowercase(),
    };
    match name.as_str() {
        "userpromptsubmit" | "pretooluse" | "posttooluse" | "beforeagent" | "beforetool" | "aftertool" => Some("working"),
        "stop" | "notification" | "sessionend" | "afteragent" | "agent-turn-complete" => Some("idle"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    #[test]
    fn claude_stop_reaches_the_socket_as_idle() {
        let dir = std::env::temp_dir().join(format!("agent-hook-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("ade.sock");
        let _ = std::fs::remove_file(&socket);
        let listener = local_socket::bind(&socket).unwrap();
        let env = |name: &str| match name {
            "AGENT_TERMINAL_ID" => Some("t1".to_string()),
            "AGENT_ACTIVITY_TOKEN" => Some("secret".to_string()),
            "AGENT_SOCKET" => Some(socket.to_string_lossy().into_owned()),
            _ => None,
        };
        run(&["claude".into(), "Stop".into()], env);
        let mut stream = listener.incoming().next().unwrap().unwrap();
        let mut line = String::new();
        stream.read_to_string(&mut line).unwrap();
        // The wire format ADE's `terminal::read_hooks` test sends; change both together.
        assert_eq!(line, "{\"state\":\"idle\",\"terminal\":\"t1\",\"token\":\"secret\"}\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn events_map_to_working_or_idle() {
        assert_eq!(state("UserPromptSubmit"), Some("working"));
        assert_eq!(state("Stop"), Some("idle"));
        assert_eq!(state(r#"{"type":"agent-turn-complete","turn-id":"1"}"#), Some("idle"));
        assert_eq!(state("SessionStart"), None);
    }

    #[test]
    fn outside_ade_the_hook_does_nothing() {
        run(&["claude".into(), "Stop".into()], |_| None);
    }
}
