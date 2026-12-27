//! `/goal` of the agents that are not Agent's own (`provider-goals.ts`): Codex takes it through its server, an ACP agent
//! as its own command, and one too old for it says so.

use ade_core::event::Command;

pub const HINT: &str = "objective | pause | resume | clear";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adapter {
    Codex,
    Acp,
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Status,
    Resume,
    Pause,
    Clear,
    Set,
}

impl Action {
    /// Its name for `codex_goal`.
    pub fn id(self) -> &'static str {
        match self {
            Action::Status => "status",
            Action::Resume => "resume",
            Action::Pause => "pause",
            Action::Clear => "clear",
            Action::Set => "set",
        }
    }

    /// It has the agent work.
    pub fn starts(self) -> bool {
        matches!(self, Action::Set | Action::Resume)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Goal {
    pub action: Action,
    pub objective: String,
}

fn program(argument: &str) -> String {
    let name = argument.rsplit(['/', '\\']).next().unwrap_or_default().to_lowercase();
    [".exe", ".cmd", ".cjs", ".js"].iter().find_map(|extension| name.strip_suffix(extension)).unwrap_or(&name).to_string()
}

fn at_least(version: &str, least: [u64; 3]) -> bool {
    let version = version.strip_prefix('v').unwrap_or(version);
    let version = version.split('+').next().unwrap_or_default();
    let parts: Vec<Option<u64>> = version.split('.').map(|part| part.parse().ok()).collect();
    matches!(parts[..], [Some(a), Some(b), Some(c)] if [a, b, c] >= least)
}

/// How the session's agent takes a goal; None when it is none of these.
pub fn adapter(command: &[String], served: bool, version: Option<&str>, commands: &[Command]) -> Option<Adapter> {
    if served || command.first().is_some_and(|program| program == "terminal") {
        return None;
    }
    if command.iter().any(|argument| argument == "app-server") {
        return Some(Adapter::Codex);
    }
    let names: Vec<String> = command.iter().map(|argument| program(argument)).collect();
    let opencode = names.iter().any(|name| name == "opencode" || name == "opencode-ai");
    if !opencode && !names.iter().any(|name| matches!(name.as_str(), "claude-agent-acp" | "claude-code-acp" | "antigravity" | "antigravity-acp" | "agy")) {
        return None;
    }
    if opencode && !version.is_some_and(|version| at_least(version, [2, 2, 5])) {
        return Some(Adapter::Unsupported);
    }
    Some(if commands.iter().any(|command| command.name == "goal") { Adapter::Acp } else { Adapter::Unsupported })
}

pub fn parse(text: &str) -> Option<Goal> {
    let rest = text.trim().strip_prefix("/goal")?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let objective = rest.trim();
    let action = match objective {
        "" => Action::Status,
        "resume" => Action::Resume,
        "pause" => Action::Pause,
        "clear" => Action::Clear,
        _ => return Some(Goal { action: Action::Set, objective: objective.into() }),
    };
    Some(Goal { action, objective: String::new() })
}

/// The commands with `/goal` as its adapter takes it.
pub fn menu(adapter: Option<Adapter>, commands: &[Command]) -> Vec<Command> {
    let mut commands = commands.to_vec();
    match adapter {
        None => {}
        Some(Adapter::Unsupported) => commands.retain(|command| command.name != "goal"),
        Some(_) => {
            let at = commands.iter().position(|command| command.name == "goal").unwrap_or_else(|| {
                commands.push(Command { name: "goal".into(), ..Default::default() });
                commands.len() - 1
            });
            let goal = &mut commands[at];
            if goal.description.is_empty() {
                goal.description = "Set, check or manage a thread goal".into();
            }
            goal.hint = HINT.into();
            goal.wait_for_turn = Some(false);
        }
    }
    commands
}

/// The goal of a message for this agent, or why it cannot have one.
pub fn of(adapter: Option<Adapter>, agent: &[String], message: &str, files: usize) -> Result<Option<Goal>, String> {
    let Some(adapter) = adapter.filter(|_| files == 0) else { return Ok(None) };
    let goal = parse(message);
    if let Some(goal) = &goal {
        if goal.action != Action::Set && agent.first().is_some_and(|program| program == "agy") && agent.get(1).is_some_and(|mode| mode == "acp") {
            return Err("Antigravity needs a goal objective. Use Stop to interrupt, then ask it to stop pursuing the goal.".into());
        }
        if adapter == Adapter::Unsupported {
            return Err("This adapter does not advertise goals. OpenCode requires version 2.2.5 or later.".into());
        }
    }
    Ok(goal)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    fn goal() -> Vec<Command> {
        vec![Command { name: "goal".into(), ..Default::default() }]
    }

    #[test]
    fn each_agent_takes_goals_its_own_way() {
        assert_eq!(adapter(&command(&["codex", "app-server"]), false, None, &[]), Some(Adapter::Codex));
        assert_eq!(adapter(&command(&["codex", "app-server"]), true, None, &[]), None);
        assert_eq!(adapter(&command(&["terminal"]), false, None, &goal()), None);
        assert_eq!(adapter(&command(&["gemini"]), false, None, &goal()), None);
        assert_eq!(adapter(&command(&["/opt/bin/claude-agent-acp.js"]), false, None, &goal()), Some(Adapter::Acp));
        assert_eq!(adapter(&command(&["claude-code-acp"]), false, None, &[]), Some(Adapter::Unsupported));
        for (version, expected) in
            [(None, Adapter::Unsupported), (Some("2.2.4"), Adapter::Unsupported), (Some("v2.2.5"), Adapter::Acp), (Some("3.0.0+build"), Adapter::Acp), (Some("2.3.0-beta"), Adapter::Unsupported)]
        {
            assert_eq!(adapter(&command(&["opencode", "acp"]), false, version, &goal()), Some(expected), "{version:?}");
        }
    }

    #[test]
    fn a_goal_is_an_objective_or_one_of_three_words() {
        assert_eq!(parse(" /goal ").unwrap().action, Action::Status);
        assert_eq!(parse("/goal pause").unwrap().action, Action::Pause);
        assert_eq!(parse("/goal ship\nit").unwrap(), Goal { action: Action::Set, objective: "ship\nit".into() });
        assert_eq!(parse("/goals"), None);
        assert_eq!(parse("a /goal"), None);
    }

    #[test]
    fn an_agent_without_goals_says_so_and_leaves_other_messages_alone() {
        let agy = command(&["agy", "acp"]);
        assert!(of(Some(Adapter::Acp), &agy, "/goal pause", 0).unwrap_err().starts_with("Antigravity needs"));
        assert!(of(Some(Adapter::Unsupported), &agy, "/goal ship it", 0).unwrap_err().contains("2.2.5"));
        assert_eq!(of(Some(Adapter::Unsupported), &agy, "hello", 0), Ok(None));
        assert_eq!(of(Some(Adapter::Unsupported), &agy, "/goal ship it", 1), Ok(None));
    }

    #[test]
    fn the_menu_has_one_goal() {
        let shown = menu(Some(Adapter::Codex), &[]);
        assert_eq!((shown.len(), shown[0].hint.as_str(), shown[0].wait_for_turn), (1, HINT, Some(false)));
        assert_eq!(menu(Some(Adapter::Acp), &goal()).len(), 1);
        assert!(menu(Some(Adapter::Unsupported), &goal()).is_empty());
        assert_eq!(menu(None, &goal()), goal());
    }
}
