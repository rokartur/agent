//! `agent crew <coordinator> task <name> [--after <name>]... <prompt>` and `agent crew <coordinator> gate <question>`:
//! the commands an ADE coordinator's agent runs to give a crew session a task and to ask the user to decide.

use serde_json::{Value, json};

use crate::agent::peers;

const USAGE: &str = "Usage: agent crew <coordinator> task <name> [--after <name>]... <prompt>\n       agent crew <coordinator> gate <question>";

pub fn command(args: &[String]) -> Result<(), String> {
    let (Some(coordinator), Some(kind)) = (args.first(), args.get(1)) else { return Err(USAGE.into()) };
    let message = message(coordinator, kind, &args[2..])?;
    let home = std::env::home_dir().ok_or("No home folder to find the sessions in.")?;
    let peer = peers::find(&home, coordinator)?.ok_or_else(|| format!("No session {coordinator} runs here."))?;
    peers::request(&peer, &message)?;
    println!("{}", if kind == "task" { "Task recorded." } else { "The user is asked." });
    Ok(())
}

fn message(coordinator: &str, kind: &str, args: &[String]) -> Result<Value, String> {
    match kind {
        "task" => {
            let [name, rest @ ..] = args else { return Err(USAGE.into()) };
            let mut rest = rest;
            let mut after = Vec::new();
            while let [flag, task, tail @ ..] = rest
                && flag == "--after"
            {
                after.push(task.clone());
                rest = tail;
            }
            let prompt = rest.join(" ");
            if prompt.trim().is_empty() {
                return Err(USAGE.into());
            }
            Ok(json!({"kind": "task", "to": coordinator, "task": name, "after": after, "text": prompt}))
        }
        "gate" if !args.join(" ").trim().is_empty() => Ok(json!({"kind": "gate", "to": coordinator, "text": args.join(" ")})),
        _ => Err(USAGE.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split(' ').map(String::from).collect()
    }

    #[test]
    fn a_task_takes_its_dependencies_before_the_prompt() {
        // The fields ADE's `terminal::post_message` reads; change both together.
        let task = message("c1", "task", &args("api --after schema --after auth write the endpoint")).unwrap();
        assert_eq!(task, json!({"kind": "task", "to": "c1", "task": "api", "after": ["schema", "auth"], "text": "write the endpoint"}));
        assert_eq!(message("c1", "gate", &args("ship it?")).unwrap(), json!({"kind": "gate", "to": "c1", "text": "ship it?"}));
        assert!(message("c1", "task", &args("api --after schema")).is_err());
        assert!(message("c1", "stop", &args("x")).is_err());
    }
}
