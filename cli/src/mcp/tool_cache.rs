//! The tool list of each command server's last start, so a session can offer the tools without starting the server.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use super::client::Launch;
use super::config::Server;

/// T3 Code's limit, the default of Claude Code's `MCP_DISCOVERY_CACHE_MAX_STALE_S`.
const MAX_AGE: Duration = Duration::from_secs(4 * 60 * 60);

pub fn read(home: &Path, server: &Server) -> Option<Vec<Value>> {
    let file = path(home, server)?;
    if !fresh(&file) {
        return None;
    }
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

pub fn save(home: &Path, server: &Server, tools: &[Value]) {
    // Without a tool to call, nothing would start the server again and find the ones it gained.
    if tools.is_empty() {
        return forget(home, server);
    }
    let Some(file) = path(home, server) else { return };
    let folder = folder(home);
    let _ = std::fs::create_dir_all(folder.parent().expect("the cache is under ~/.agents"));
    if crate::process::private_dir(&folder).is_err() {
        return;
    }
    // Every project, worktree and changed entry leaves a list of its own.
    for old in std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| !fresh(path)) {
        let _ = std::fs::remove_file(old);
    }
    let _ = crate::api::accounts::write_private(&file, &Value::from(tools).to_string());
}

pub fn forget(home: &Path, server: &Server) {
    if let Some(file) = path(home, server) {
        let _ = std::fs::remove_file(file);
    }
}

fn folder(home: &Path) -> PathBuf {
    home.join(".agents/cache/mcp-tools")
}

/// A digest of all that decides which program runs and how, so a changed entry never gets the list of the old one.
fn path(home: &Path, server: &Server) -> Option<PathBuf> {
    let Launch::Stdio { command, args, env, cwd } = &server.launch else { return None };
    let key = crate::process::hash(&json!([server.name, command, args, env, cwd.to_string_lossy()]).to_string());
    Some(folder(home).join(format!("{}.json", key.trim_start_matches("sha256:"))))
}

fn fresh(file: &Path) -> bool {
    let changed = file.metadata().and_then(|metadata| metadata.modified());
    changed.is_ok_and(|at| at.elapsed().is_ok_and(|age| age < MAX_AGE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    fn server(args: &[&str]) -> Server {
        let launch = Launch::Stdio { command: "node".into(), args: args.iter().map(|arg| arg.to_string()).collect(), env: vec![("TOKEN".into(), "s3cret".into())], cwd: "/repo".into() };
        Server { name: "db".into(), launch, origins: Vec::new(), enabled: true, eager: false, approval: None, trusted_hints: false, raw: String::new() }
    }

    #[test]
    fn a_list_belongs_to_one_launch_and_ends_after_four_hours() {
        let home = std::env::temp_dir().join(format!("agent-mcp-tool-cache-{}", std::process::id()));
        let tools = [json!({"name": "query"})];
        let (one, other) = (server(&["a.js"]), server(&["b.js"]));
        assert_eq!(read(&home, &one), None);
        save(&home, &one, &tools);
        assert_eq!(read(&home, &one).as_deref(), Some(&tools[..]));
        assert_eq!(read(&home, &other), None);
        let file = path(&home, &one).unwrap();
        assert!(!file.to_string_lossy().contains("s3cret") && !std::fs::read_to_string(&file).unwrap().contains("s3cret"));

        let age = |age: Duration| std::fs::File::options().write(true).open(&file).unwrap().set_modified(SystemTime::now() - age).unwrap();
        age(MAX_AGE - Duration::from_secs(60));
        assert!(read(&home, &one).is_some());
        age(MAX_AGE);
        assert_eq!(read(&home, &one), None);
        save(&home, &other, &tools);
        assert!(!file.exists(), "a save deletes the lists too old to use");

        save(&home, &other, &[]);
        assert_eq!(read(&home, &other), None, "an empty list is not kept");
        std::fs::remove_dir_all(&home).unwrap();
    }
}
