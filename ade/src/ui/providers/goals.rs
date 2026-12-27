//! `/goal` in the composer: which agents keep a goal for a thread, and what is typed after it (`provider-goals.ts`).

use ade_core::event::Command;

pub const GOAL_HINT: &str = "objective | pause | resume | clear";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoalAdapter {
    Codex,
    Acp,
    /// The agent could keep one, and this version of it does not.
    Unsupported,
}

/// None for an agent that knows nothing of goals; its commands stay as they are.
pub fn goal_adapter(command: &[String], served: bool, version: Option<&str>, commands: &[Command]) -> Option<GoalAdapter> {
    if served || command.first().is_some_and(|name| name == "terminal") {
        return None;
    }
    if command.iter().any(|name| name == "app-server") {
        return Some(GoalAdapter::Codex);
    }
    let names: Vec<String> = command
        .iter()
        .map(|name| {
            let name = name.rsplit(['\\', '/']).next().unwrap_or_default().to_lowercase();
            [".exe", ".cmd", ".cjs", ".js"].iter().find_map(|end| name.strip_suffix(end)).map(str::to_string).unwrap_or(name)
        })
        .collect();
    let has = |known: &[&str]| names.iter().any(|name| known.contains(&name.as_str()));
    let opencode = has(&["opencode", "opencode-ai"]);
    if !opencode && !has(&["claude-agent-acp", "claude-code-acp", "antigravity", "antigravity-acp", "agy"]) {
        return None;
    }
    let kept = commands.iter().any(|command| command.name == "goal") && (!opencode || version.and_then(release).is_some_and(|version| version >= [2, 2, 5]));
    Some(if kept { GoalAdapter::Acp } else { GoalAdapter::Unsupported })
}

/// The three numbers of a release; a prerelease is none.
fn release(version: &str) -> Option<[u64; 3]> {
    let version = version.strip_prefix('v').unwrap_or(version);
    let numbers: Vec<u64> = version.split('+').next()?.split('.').map(|part| part.parse().ok()).collect::<Option<_>>()?;
    numbers.try_into().ok()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Goal {
    Status,
    Pause,
    Resume,
    Clear,
    Set(String),
}

/// What `/goal …` asks for; none for any other text.
pub fn parse_goal(text: &str) -> Option<Goal> {
    let rest = text.trim().strip_prefix("/goal")?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some(match rest.trim() {
        "" => Goal::Status,
        "pause" => Goal::Pause,
        "resume" => Goal::Resume,
        "clear" => Goal::Clear,
        objective => Goal::Set(objective.into()),
    })
}

/// The agent's commands with `/goal` as this agent keeps it.
pub fn goal_menu(adapter: Option<GoalAdapter>, mut commands: Vec<Command>) -> Vec<Command> {
    let place = commands.iter().position(|command| command.name == "goal");
    match adapter {
        None => {}
        Some(GoalAdapter::Unsupported) => commands.retain(|command| command.name != "goal"),
        Some(_) => {
            let described = place.map(|at| commands[at].description.clone()).filter(|words| !words.is_empty());
            let goal = Command { name: "goal".into(), description: described.unwrap_or_else(|| "Set, check or manage a thread goal".into()), hint: GOAL_HINT.into(), wait_for_turn: Some(false) };
            match place {
                Some(at) => commands[at] = goal,
                None => commands.push(goal),
            }
        }
    }
    commands
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    fn goal() -> Vec<Command> {
        goal_menu(Some(GoalAdapter::Codex), Vec::new())
    }

    #[test]
    fn goals_need_a_protocol_of_their_own_or_the_agents_command_and_version() {
        for name in ["antigravity", "agy", "claude-agent-acp", "C:\\Tools\\claude-code-acp.exe"] {
            assert_eq!(goal_adapter(&command(&[name]), false, None, &goal()), Some(GoalAdapter::Acp));
            assert_eq!(goal_adapter(&command(&[name]), false, None, &[]), Some(GoalAdapter::Unsupported));
        }
        let opencode = command(&["opencode", "acp"]);
        for version in [Some("2.2.4"), Some("2.1.40"), None, Some("2.2.5-preview")] {
            assert_eq!(goal_adapter(&opencode, false, version, &goal()), Some(GoalAdapter::Unsupported));
        }
        for version in ["2.2.5", "2.12.0", "3.0.0", "v2.2.5+build"] {
            assert_eq!(goal_adapter(&opencode, false, Some(version), &goal()), Some(GoalAdapter::Acp));
        }
        assert_eq!(goal_adapter(&command(&["codex", "app-server"]), false, None, &[]), Some(GoalAdapter::Codex));
        assert_eq!(goal_adapter(&command(&["agent", "serve"]), true, None, &goal()), None);
        assert_eq!(goal_adapter(&command(&["terminal", "codex"]), false, None, &goal()), None);
    }

    #[test]
    fn an_objective_keeps_its_lines_and_only_a_named_action_alone_controls() {
        assert_eq!(parse_goal("/goals"), None);
        assert_eq!(parse_goal("/goal "), Some(Goal::Status));
        assert_eq!(parse_goal("/goal pause "), Some(Goal::Pause));
        assert_eq!(parse_goal("/goal pause the queue\nthen check"), Some(Goal::Set("pause the queue\nthen check".into())));
    }

    #[test]
    fn the_menu_has_the_goal_once_and_only_where_it_works() {
        assert_eq!(goal().iter().map(|command| command.hint.as_str()).collect::<Vec<_>>(), [GOAL_HINT]);
        assert_eq!(goal_menu(Some(GoalAdapter::Acp), goal()).len(), 1);
        assert!(goal_menu(Some(GoalAdapter::Unsupported), goal()).is_empty());
        assert_eq!(goal_menu(None, goal()).len(), 1);
    }
}
