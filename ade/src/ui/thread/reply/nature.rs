//! What kind of answer a command got, which decides what its dialog shows and which keys it takes (`session-reply.tsx`).
//! Everything is read from the command and from the commands the agent offers, never from the words of the answer.

use std::collections::HashMap;

use ade_host::ipc::SessionReply;

/// A row to choose: a command the agent offered.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    pub detail: String,
    pub command: String,
    pub remove: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Nature {
    pub skills: bool,
    pub servers: bool,
    /// The servers of another app to take over; its rows carry the ticket of this one review.
    pub importing: bool,
    /// The level that is on, and whether Ultracode is.
    pub effort: Option<(usize, bool)>,
    pub models: bool,
    pub tasks: bool,
    pub shell: bool,
    pub todo: bool,
    pub diff: bool,
    pub plugins: bool,
    pub setting: bool,
    pub worktrees: bool,
    pub memory: bool,
    /// The arrow keys walk the rows.
    pub navigable: bool,
    /// Accepts what the letter D stands for: the removal of a worktree, or of a plugin.
    pub confirmed: Option<String>,
    pub removal: Option<String>,
    /// Loads the project's files.
    pub trust: Option<String>,
    /// Takes over a reviewed document.
    pub approval: Option<String>,
}

/// Whether `command` is `name`, alone or with arguments.
pub fn is(command: &str, name: &str) -> bool {
    command.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

fn number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// The ticket of `/mcp import <ticket> <what>` and what comes after it.
fn import(command: &str) -> Option<(&str, &str)> {
    let (ticket, what) = command.strip_prefix("/mcp import ")?.split_once(' ')?;
    number(ticket).then_some((ticket, what))
}

/// The skill a row turns on or off.
pub fn skill(command: &str) -> Option<&str> {
    command.strip_prefix("/skills enable ").or_else(|| command.strip_prefix("/skills disable ")).filter(|name| !name.is_empty())
}

/// What `/plugins <action> <plugin>` does, and to which.
pub fn plugin(command: &str) -> Option<(&str, &str)> {
    let (action, name) = command.strip_prefix("/plugins ")?.split_once(' ')?;
    (["enable", "disable", "install", "update", "remove", "settings"].contains(&action) && !name.is_empty()).then_some((action, name))
}

/// The server a row of `/mcp` acts on.
pub fn server(command: &str) -> Option<&str> {
    let (action, name) = command.strip_prefix("/mcp ")?.split_once(' ')?;
    (["enable", "disable", "reconnect", "login", "review"].contains(&action) && !name.is_empty()).then_some(name)
}

/// The repositories skills come from: each name in a command, and how it is called.
pub fn repositories(reply: &SessionReply) -> HashMap<String, String> {
    reply.choices.iter().filter_map(|choice| Some((choice.command.strip_prefix("/skills repo ")?.to_string(), choice.label.clone()))).collect()
}

/// The accounts of `/account`, by the command that picks each: `["provider","name"]`.
pub fn accounts(reply: &SessionReply) -> Vec<(String, String, String)> {
    let account = |command: &String| {
        let [provider, name]: [String; 2] = serde_json::from_str(command.strip_prefix("/account ")?).ok()?;
        Some((command.clone(), provider, name))
    };
    reply.choices.iter().filter_map(|choice| account(&choice.command)).collect()
}

/// The rows of an answer; a repository of skills shows on its skills' rows instead.
pub fn rows(reply: &SessionReply, skills: bool) -> Vec<Row> {
    if let Some(panel) = &reply.panel {
        return panel.rows.iter().map(|row| Row { label: row.label.clone(), detail: row.detail.clone(), command: row.command.clone(), remove: None }).collect();
    }
    let rows = reply.choices.iter().filter(|choice| !skills || !choice.command.starts_with("/skills repo "));
    rows.map(|choice| Row { label: choice.label.clone(), detail: String::new(), command: choice.command.clone(), remove: choice.remove.clone() }).collect()
}

impl Nature {
    pub fn of(command: &str, reply: &SessionReply) -> Nature {
        // A plugin's panel is only its rows.
        if reply.panel.is_some() {
            return Nature::default();
        }
        let choices = &reply.choices;
        let offers = |command: &str| choices.iter().any(|choice| choice.command == command);
        let accepts = |prefix: &str| choices.iter().find(|choice| choice.command.strip_prefix(prefix).is_some_and(number)).map(|choice| choice.command.clone());
        let ticket = choices.first().and_then(|choice| import(&choice.command)).filter(|(_, what)| number(what)).map(|(ticket, _)| ticket);
        let importing = command.starts_with("/mcp import ")
            && ticket.is_some()
            && choices.iter().all(|choice| import(&choice.command).is_some_and(|(of, what)| Some(of) == ticket && (number(what) || ["all", "save", "cancel"].contains(&what))));
        let on = reply.text.rsplit_once(" · Ultracode: ").and_then(|(_, state)| match state {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        });
        // Older agents only offer single levels and take no staged change.
        let level = |command: &str| command.strip_prefix("/effort ").is_some_and(|level| !level.is_empty() && level.bytes().all(|byte| byte.is_ascii_lowercase()));
        let effort = on.filter(|_| ["/effort", "/thinking"].contains(&command.trim()) && choices.iter().all(|choice| level(&choice.command)));
        let effort = effort.and_then(|on| Some((choices.iter().position(|choice| choice.label.starts_with("✓ "))?, on)));
        let (skills, servers) = (is(command, "/skills"), is(command, "/mcp") && !command.starts_with("/mcp import "));
        let (todo, plugins) = (is(command, "/todos"), is(command, "/plugins"));
        let setting = choices.iter().any(|choice| choice.command.starts_with("/config set ")) && choices.last().is_some_and(|choice| choice.command == "/settings");
        let review = command.strip_prefix("/memory review ").and_then(|rest| rest.split_once(' ')).is_some_and(|(ticket, slot)| number(ticket) && number(slot));
        Nature {
            skills,
            servers,
            importing,
            effort,
            models: command.split_whitespace().next() == Some("/model") && reply.model_options.as_ref().is_some_and(|models| !models.is_empty()),
            tasks: is(command, "/tasks") && reply.tasks.as_ref().is_some_and(|tasks| !tasks.is_empty()),
            shell: command.starts_with("/tasks show shell ") && offers("/tasks"),
            todo,
            diff: command.starts_with("/changes ") && offers("/changes"),
            plugins,
            setting,
            worktrees: command == "/worktree",
            memory: command == "/memory" || command.starts_with("/memory open "),
            navigable: skills || servers || setting || plugins || todo || ["/worktree", "/changes", "/memory"].contains(&command),
            confirmed: command.starts_with("/worktree remove ").then(|| accepts("/worktree confirm ")).flatten(),
            removal: command.starts_with("/plugins remove ").then(|| accepts("/plugins confirm ")).flatten(),
            trust: (command.trim() == "/trust").then(|| choices.iter().find(|choice| choice.command.starts_with("/trust confirm ")).map(|choice| choice.command.clone())).flatten(),
            approval: review.then(|| accepts("/memory confirm ")).flatten(),
        }
    }
}

/// Why the letter D does not remove the worktree of `row`.
pub fn kept(row: &Row, first: bool) -> &'static str {
    if first {
        "The main worktree cannot be removed."
    } else if row.label.starts_with("✓ ") {
        "This session runs in that worktree; move it first."
    } else if row.label.ends_with(" · branch, switch here") {
        "Only a worktree is removed here; the branch stays."
    } else {
        "This worktree cannot be removed."
    }
}

/// The dialog's key: another one starts a new dialog, the same one keeps what was typed and chosen in it.
pub fn key(command: &str) -> &str {
    for name in ["/changes", "/todos", "/tasks"] {
        if command.strip_prefix(name).is_some_and(|rest| !rest.starts_with(|char: char| char.is_alphanumeric() || char == '_')) {
            return name;
        }
    }
    command
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn reply(text: &str, choices: &[(&str, &str)]) -> SessionReply {
        let choices: Vec<Value> = choices.iter().map(|(label, command)| json!({"label": label, "command": command})).collect();
        serde_json::from_value(json!({"text": text, "choices": choices})).unwrap()
    }

    #[test]
    fn a_ticket_of_an_import_is_never_carried_to_another_review() {
        let rows = [("[x] one", "/mcp import 4 0"), ("All", "/mcp import 4 all"), ("Save", "/mcp import 4 save")];
        assert!(Nature::of("/mcp import claude", &reply("", &rows)).importing);
        assert!(!Nature::of("/mcp", &reply("", &rows)).importing);
        let mixed = [("[x] one", "/mcp import 4 0"), ("Save", "/mcp import 5 save")];
        assert!(!Nature::of("/mcp import claude", &reply("", &mixed)).importing);
        assert!(!Nature::of("/mcp import claude", &reply("", &[("Save", "/mcp import 4 save")])).importing);
    }

    #[test]
    fn effort_is_staged_only_where_the_agent_says_how_ultracode_stands() {
        let levels = [("low", "/effort low"), ("✓ high", "/effort high")];
        assert_eq!(Nature::of("/effort", &reply("Effort · Ultracode: on", &levels)).effort, Some((1, true)));
        assert_eq!(Nature::of("/effort", &reply("Effort", &levels)).effort, None);
        assert_eq!(Nature::of("/effort high", &reply("Effort · Ultracode: on", &levels)).effort, None);
        assert_eq!(Nature::of("/effort", &reply("Effort · Ultracode: off", &[("✓ high", "/effort high now")])).effort, None);
    }

    #[test]
    fn a_plugins_panel_is_only_its_rows() {
        let mut answer = reply("", &[("Accept", "/worktree confirm 1")]);
        assert_eq!(Nature::of("/worktree remove 1 2", &answer).confirmed.as_deref(), Some("/worktree confirm 1"));
        answer.panel = serde_json::from_value(json!({"title": "Notes", "hint": "", "plugin": "notes", "rows": [{"label": "One", "detail": "1", "command": "/notes 1"}]})).unwrap();
        assert_eq!(Nature::of("/worktree remove 1 2", &answer), Nature::default());
        assert_eq!(rows(&answer, false), [Row { label: "One".into(), detail: "1".into(), command: "/notes 1".into(), remove: None }]);
    }

    #[test]
    fn the_rows_say_what_they_act_on() {
        assert_eq!((skill("/skills enable a b"), skill("/skills repo a")), (Some("a b"), None));
        assert_eq!((plugin("/plugins remove p"), plugin("/plugins confirm 1")), (Some(("remove", "p")), None));
        assert_eq!((server("/mcp login s"), server("/mcp import 1 2")), (Some("s"), None));
        let list = reply("", &[("work", "/skills repo review"), ("✓ review", "/skills disable review")]);
        assert_eq!(repositories(&list)["review"], "work");
        assert_eq!(rows(&list, true).len(), 1);
        assert_eq!(
            accounts(&reply("", &[("✓ openai · work", r#"/account ["openai","work"]"#), ("x", "/account add")])),
            [(r#"/account ["openai","work"]"#.to_string(), "openai".to_string(), "work".to_string())]
        );
    }

    #[test]
    fn lists_that_are_gone_through_keep_their_dialog() {
        assert_eq!(["/changes", "/changes src/a.rs", "/todos cycle 1", "/tasks show shell 1", "/model a", "/tasksx"].map(key), ["/changes", "/changes", "/todos", "/tasks", "/model a", "/tasksx"]);
    }
}
