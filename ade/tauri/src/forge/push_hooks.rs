//! A PR push can execute local code even if the remote accepts no changes.
//! Recompute the files and configuration on confirmation. The page never shows command values; the card of an agent's
//! push does, as there the person approves what somebody else set going.
use super::confirm::{ForgeOutcome, ask};
use super::git::ForgeGitStatus;
use super::run::{Cli, Program, READ, git};
use ring::digest::{SHA256, digest};
use std::io::Read;
use std::path::Path;

/// What a push would run: the branch, the hook files, those of the checkout by their path in it, and the commands of
/// the hooks Git's configuration defines.
pub(super) fn named(cli: &Cli, dir: &Path, branch: &str) -> Result<serde_json::Value, String> {
    let root = git(cli, dir, &["rev-parse", "--show-toplevel"])?;
    let mut files = Vec::new();
    for event in ["pre-push", "reference-transaction"] {
        let path = dir.join(git(cli, dir, &["rev-parse", "--path-format=absolute", "--git-path", &format!("hooks/{event}")])?);
        if runs(&path) {
            files.push(path.strip_prefix(&root).unwrap_or(&path).display().to_string());
        }
    }
    let config = cli.run(Program::Git, dir, &["config", "--null", "--get-regexp", r"^hook\..*\.command$"], None, READ)?;
    let commands: Vec<_> = String::from_utf8_lossy(&config.stdout)
        .split_terminator('\0')
        .filter_map(|field| field.split_once('\n'))
        .map(|(key, command)| serde_json::json!({"name": key.strip_prefix("hook.").and_then(|key| key.strip_suffix(".command")), "command": ade_core::log::redact(&cli.redact(command))}))
        .collect();
    Ok(serde_json::json!({"branch": branch, "files": files, "commands": commands}))
}

/// The arguments that make a push run no hook: neither the files nor what Git's configuration names. For when nobody can
/// be asked about them.
pub(super) fn off(cli: &Cli, dir: &Path) -> Result<Vec<String>, String> {
    let config = cli.run(Program::Git, dir, &["config", "--null", "--name-only", "--get-regexp", r"^hook\..*\.command$"], None, READ)?;
    if !config.status.success() && config.status.code() != Some(1) {
        return Err("Cannot inspect Git hook configuration. Nothing was pushed.".into());
    }
    let keys = std::str::from_utf8(&config.stdout).map_err(|_| "Cannot read Git hook configuration. Nothing was pushed.")?;
    let mut args = vec!["-c".to_string(), "core.hooksPath=/dev/null".to_string()];
    for key in keys.split_terminator('\0') {
        let hook = key.strip_suffix(".command").unwrap_or(key);
        // `-c` ends the key at the first `=`, so this hook would still run.
        if hook.contains('=') {
            return Err(format!("Git cannot turn off {hook} for one push. Nothing was pushed."));
        }
        args.extend(["-c".to_string(), format!("{hook}.enabled=false")]);
    }
    Ok(args)
}

fn runs(path: &Path) -> bool {
    path.metadata().is_ok_and(|meta| {
        #[cfg(unix)]
        return meta.is_file() && std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o111 != 0;
        #[cfg(not(unix))]
        meta.is_file()
    })
}

pub(super) fn review(cli: &Cli, dir: &Path, now: &ForgeGitStatus, confirm: Option<&str>) -> Result<Option<ForgeOutcome>, String> {
    if ade_core::workspace::pull_request::of(dir).is_some() {
        return Ok(None); // No hook runs there.
    }
    let mut names = Vec::new();
    let mut versions = Vec::new();
    for event in ["pre-push", "reference-transaction"] {
        // Git resolves core.hooksPath and the common directory of linked worktrees.
        let path = dir.join(git(cli, dir, &["rev-parse", "--path-format=absolute", "--git-path", &format!("hooks/{event}")])?);
        let meta = match path.metadata() {
            Ok(meta) => meta,
            Err(error) if matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => continue,
            Err(error) => return Err(format!("Cannot inspect {}: {error}", path.display())),
        };
        #[cfg(unix)]
        if std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o111 == 0 {
            continue;
        }
        const LIMIT: u64 = 8 * 1024 * 1024;
        if !meta.is_file() || meta.len() > LIMIT {
            return Err(format!("Cannot review {}. Expected a regular hook of at most 8 MiB.", path.display()));
        }
        let mut bytes = Vec::new();
        std::fs::File::open(&path).and_then(|file| file.take(LIMIT + 1).read_to_end(&mut bytes)).map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
        if bytes.len() as u64 > LIMIT {
            return Err("The hook changed during review. Try again.".into());
        }
        names.push(path.display().to_string());
        versions.push(format!("{:?}", digest(&SHA256, &bytes)));
    }
    // Read through Git so includes, worktree config and global settings have the same meaning as on push.
    let config = cli.run(Program::Git, dir, &["config", "--null", "--show-origin", "--get-regexp", r"^hook\..*\.(command|event|enabled)$"], None, READ)?;
    if !config.status.success() && config.status.code() != Some(1) {
        return Err("Cannot inspect Git hook configuration. Nothing was pushed.".into());
    }
    let raw = std::str::from_utf8(&config.stdout).map_err(|_| "Cannot read Git hook configuration.")?;
    let mut entries = raw.split_terminator('\0');
    while let Some(origin) = entries.next() {
        let field = entries.next().ok_or("Incomplete Git hook configuration.")?;
        let key = field.split_once('\n').map_or(field, |(key, _)| key);
        if key.ends_with(".command") {
            names.push(format!("{origin} ({key})"));
        }
    }
    if names.is_empty() {
        return Ok(None);
    }
    let files = names.join("\n");
    let destination = git(cli, dir, &["remote", "get-url", "--push", "--all", "origin"])?;
    Ok(ask(
        confirm,
        &["pr-push-hooks", &dir.to_string_lossy(), &now.branch, &now.head, &destination, &files, &versions.join("\n"), raw],
        format!("Run local Git hooks when pushing {}?", now.branch),
        format!("Git may run code from these files before opening the pull request. Cancel to leave the branch unpublished.\n{files}"),
    ))
}
