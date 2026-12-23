//! `agent message <session> <text>`: sends `text` to another session, an agent's or an ADE thread, the way
//! SendMessage does, for agents without that tool.

use std::path::Path;

use crate::agent::peers;

pub fn command(args: &[String]) -> Result<(), String> {
    let (Some(to), text) = (args.first(), args.get(1..).unwrap_or_default().join(" ")) else {
        return Err("Usage: agent message <session> <text>".into());
    };
    if text.trim().is_empty() {
        return Err("Usage: agent message <session> <text>".into());
    }
    let home = std::env::home_dir().ok_or("No home folder to find the sessions in.")?;
    let cwd = std::env::current_dir().map_err(|error| format!("Cannot read the current folder: {error}"))?;
    println!("{}", send(&home, &cwd, to, &text)?);
    Ok(())
}

fn send(home: &Path, cwd: &Path, to: &str, text: &str) -> Result<String, String> {
    let peer = peers::find(home, to)?.ok_or_else(|| peers::not_running(home, to).unwrap_or_else(|| format!("No session {to} runs here.")))?;
    peers::send(&peer, "agent message", cwd, text, None)
}
