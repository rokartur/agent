//! Directory completion and worktree actions run where the CLI session lives. A client sees
//! labels and opaque selections. Only the server supplies a path to git worktree remove.
use super::*;
use sessions::Pending;

pub(in crate::tui) enum Operation {
    List { client: u64, allow_remove: bool },
    Open(String),
    Cd(String),
    Select(Box<WorktreesPanel>),
    Remove(Box<Removal>),
}

pub(in crate::tui) struct Removal {
    listing: Box<WorktreesPanel>,
    identity: Identity,
}

/// Replacing a checkout with another one of the same name must invalidate the second key.
#[derive(PartialEq)]
struct Identity {
    #[cfg(unix)]
    file: (u64, u64),
    created: Option<SystemTime>,
    modified: Option<SystemTime>,
}

const EXPIRED: &str = "The worktree selection changed or expired. Open /worktree again.";

fn checkout_identity(path: &Path) -> Result<Identity, String> {
    let meta = std::fs::symlink_metadata(path).map_err(|_| EXPIRED)?;
    if !meta.is_dir() || crate::process::canonicalize(path).ok().as_deref() != Some(path) {
        return Err(EXPIRED.into());
    }
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    Ok(Identity {
        #[cfg(unix)]
        file: (meta.dev(), meta.ino()),
        created: meta.created().ok(),
        modified: meta.modified().ok(),
    })
}

impl App {
    pub(super) fn workspace_paths(&self, client: u64, text: &str) -> Result<Action, String> {
        self.check_window_mode(client)?;
        if !self.stream.watcher(client).is_some_and(|watcher| watcher.workspace_paths) {
            return Err("Reconnect with workspace_paths to complete host directories.".into());
        }
        if let Some(query) = text.strip_prefix('@') {
            self.check_file_request(client, self.cwd.to_str())?;
            if query.len() > 4096 || query.contains(char::is_control) || privacy::sensitive(query) {
                return Err("Use a short file name without private values or control characters.".into());
            }
            let query = query.to_string();
            let (home, cwd, added) = (self.home.clone(), self.cwd.clone(), self.extra_dirs.clone());
            let settings = self.settings.clone();
            let trusted = self.trust_for_run.clone();
            return Ok(Action::Background(Box::new(move || {
                let trust = trusted.as_ref() == Some(&crate::agent::prompt::trust_root(&cwd));
                let fresh = settings::load_in(&home, &cwd, trust).map_err(|_| "Cannot check workspace access.")?;
                if !trust && !fresh.trusts(&cwd) {
                    return Err("Review the project on its host before granting trust.".into());
                }
                Ok(mention_choices(&cwd, &added, &query, [&settings, &fresh]))
            })));
        }
        let Some((prefix, query)) = ["/workspace add ", "/workspace remove "].into_iter().find_map(|prefix| text.strip_prefix(prefix).map(|query| (prefix, query.to_string()))) else {
            return Err("Complete a path after /workspace add or /workspace remove.".into());
        };
        if query.contains(char::is_control) || privacy::sensitive(&query) {
            return Err("Enter a directory path without private values or control characters.".into());
        }
        let cwd = self.cwd.clone();
        let added = self.extra_dirs.clone();
        Ok(Action::Background(Box::new(move || {
            let entries =
                if prefix == "/workspace remove " { complete::added_directories(&added, &query) } else { complete::matching_directories(&cwd, &query, complete::matching_paths(&cwd, &query)) };
            let choices = entries.into_iter().filter(|(path, _)| !path.contains(char::is_control) && !privacy::sensitive(path)).map(|(path, _)| choice(&path, format!("{prefix}{path}"))).collect();
            Ok(panel("Workspace directories", choices))
        })))
    }

    pub(super) fn window_worktree(&mut self, client: u64, args: &str) -> Result<Action, String> {
        self.ready_for_change()?;
        let allow_remove = self.stream.watcher(client).is_some_and(|watcher| watcher.workspace_paths);
        let saved = self.window_sessions.worktrees.remove(&client);
        let action = match args.split_once(' ') {
            _ if args.is_empty() => Operation::List { client, allow_remove },
            Some((action @ ("confirm" | "cancel"), token)) => {
                let Pending::RemoveWorktree(pending) = self.confirmed(client, "worktree", token)? else {
                    return Err(EXPIRED.into());
                };
                if action == "cancel" {
                    return Ok(Reply(json!({"text":"Kept the worktree."})));
                }
                if !allow_remove {
                    return Err(EXPIRED.into());
                }
                Operation::Remove(pending)
            }
            Some((action @ ("select" | "remove"), selection)) => {
                let (ticket, index) = selection.split_once(' ').ok_or(EXPIRED)?;
                let mut listing = saved.filter(|(id, _)| Some(*id) == ticket.parse::<u64>().ok()).ok_or(EXPIRED)?.1;
                let index = index.parse::<usize>().map_err(|_| EXPIRED)?;
                if index >= listing.worktrees.len() + listing.branches.len() {
                    return Err(EXPIRED.into());
                }
                listing.index = index;
                if action == "remove" {
                    if !allow_remove {
                        return Err(EXPIRED.into());
                    }
                    match listing.key(KeyCode::Char('d')) {
                        WorktreesKey::Warn(why) => return Err(why.into()),
                        WorktreesKey::Stay if listing.confirm => {}
                        _ => return Err(EXPIRED.into()),
                    }
                    let tree = &listing.worktrees[index];
                    let identity = checkout_identity(&tree.path)?;
                    let title = privacy::masked(&format!("Remove worktree {} at {}? Its ignored files go with it. The branch stays.", tree.branch, tree.path.display()));
                    let pending = Pending::RemoveWorktree(Box::new(Removal { listing, identity }));
                    return Ok(Reply(self.confirmation(client, "worktree", title, "Remove worktree", pending)));
                }
                Operation::Select(listing)
            }
            _ if args.starts_with('-') || args.contains(char::is_control) || privacy::sensitive(args) => return Err("Choose a worktree name or local branch.".into()),
            _ => Operation::Open(args.into()),
        };
        Ok(Worker(Work::Worktree(action)))
    }
}

/// A mention may complete a file name, never read it. Only a granted root may
/// supply an absolute prefix. Do not follow links or descend into Git metadata.
fn mention_choices(cwd: &Path, added: &[PathBuf], query: &str, settings: [&Settings; 2]) -> Value {
    let mut choices = Vec::new();
    let mut nested = 0;
    let mut bytes = 0;
    for root in std::iter::once(cwd).chain(added.iter().map(PathBuf::as_path)) {
        let prefix = if root == cwd { String::new() } else { format!("{}/", root.display().to_string().replace('\\', "/").trim_end_matches('/')) };
        let Some(query) = query.strip_prefix(&prefix).or_else(|| (!query.contains('/')).then_some(query)) else { continue };
        let dir = query.rsplit_once('/').map_or("", |(dir, _)| dir);
        if query.starts_with(['/', '~']) || query.contains([':', '\\']) || !dir.is_empty() && !files::safe_name(dir) {
            continue;
        }
        let Ok(visible) = files::mention_paths(root, settings) else { continue };
        // The list is sorted. A directory can be completed only when it contains
        // a visible entry, including when a user types its name explicitly.
        let listed = |path: &str| {
            let at = visible.partition_point(|entry| entry.as_str() < path);
            visible.get(at).is_some_and(|entry| entry == path || path.ends_with('/') && entry.starts_with(path))
        };
        if !dir.is_empty() && !listed(&format!("{dir}/")) {
            continue;
        }
        let folder = root.join(dir);
        if crate::process::canonicalize(&folder).ok().as_deref() != Some(&folder) {
            continue;
        }
        for (path, _) in complete::matching_paths(root, query) {
            let name = path.trim_end_matches('/');
            let git_marker = path == ".git/" && query.starts_with('.');
            if !git_marker && !listed(&path) {
                continue;
            }
            let absolute = root.join(name);
            if crate::process::canonicalize(&absolute).ok().as_deref() != Some(&absolute) || !settings.iter().all(|rules| files::allowed(rules, cwd, &absolute.to_string_lossy())) {
                continue;
            }
            if dir.is_empty() && name.contains('/') {
                if nested >= 50 {
                    continue;
                }
                nested += 1;
            }
            let label = format!("{prefix}{path}");
            if label.chars().any(char::is_control) || privacy::sensitive(&label) {
                continue;
            }
            bytes += label.len();
            if choices.len() >= 500 || bytes > 128 * 1024 {
                return panel("Workspace mentions", choices);
            }
            choices.push(choice(&label, format!("@{label}")));
        }
    }
    panel("Workspace mentions", choices)
}

/// Use the same listing, branch selection and two-key removal rules as the terminal. Re-list
/// before running a selection, since another terminal or git process may have changed it.
fn recheck(cwd: &Path, listing: &WorktreesPanel) -> Result<(), String> {
    let mut current = WorktreesPanel::read(cwd)?;
    current.index = listing.index;
    current.confirm = listing.confirm;
    if current != *listing {
        return Err(EXPIRED.into());
    }
    Ok(())
}

impl Operation {
    pub(super) fn run(self, agent: &mut Agent, events: &Sender<Msg>) -> Result<Value, String> {
        let cwd = &agent.cwd;
        let target = match self {
            Operation::List { client, allow_remove } => {
                let ticket = sessions::new_ticket();
                let mut listing = Box::new(WorktreesPanel::read(cwd)?);
                let mut rows = Vec::new();
                for (index, tree) in listing.worktrees.iter().enumerate() {
                    let mark = if tree.path == listing.current { "✓ " } else { "" };
                    let label = privacy::masked(&format!("{mark}{} · {}", tree.branch, tree.path.display()));
                    let mut row = choice(label, format!("/worktree select {ticket} {index}"));
                    listing.index = index;
                    if allow_remove && listing.remove_warning().is_none() {
                        row["remove"] = json!(format!("/worktree remove {ticket} {index}"));
                    }
                    rows.push(row);
                }
                for (offset, branch) in listing.branches.iter().enumerate() {
                    let index = listing.worktrees.len() + offset;
                    rows.push(choice(privacy::masked(&format!("{branch} · branch, switch here")), format!("/worktree select {ticket} {index}")));
                }
                listing.index = 0;
                let _ = events.send(Msg::WindowWorktrees { client, ticket, listing });
                return Ok(panel("Worktrees and branches", rows));
            }
            Operation::Open(name) => {
                let (trees, _) = worktree::list(cwd)?;
                worktree::open(cwd, &trees, &name)?
            }
            Operation::Cd(path) => {
                let target = cd_target(cwd, &path)?;
                if target == *cwd {
                    return Ok(json!({"text":"This session already works in that directory."}));
                }
                target
            }
            Operation::Select(mut listing) => {
                recheck(cwd, &listing)?;
                match listing.key(KeyCode::Enter) {
                    WorktreesKey::Close => return Ok(json!({"text":"This session is already in that worktree."})),
                    WorktreesKey::Move(path) => path,
                    WorktreesKey::Switch(branch) => {
                        worktree::switch(cwd, &branch)?;
                        let _ = events.send(Msg::CheckoutChanged);
                        return Ok(json!({"text":privacy::masked(&format!("Switched to {branch}"))}));
                    }
                    _ => return Err(EXPIRED.into()),
                }
            }
            Operation::Remove(mut pending) => {
                recheck(cwd, &pending.listing)?;
                let WorktreesKey::Remove(path) = pending.listing.key(KeyCode::Char('d')) else { return Err(EXPIRED.into()) };
                if checkout_identity(&path)? != pending.identity {
                    return Err(EXPIRED.into());
                }
                if crate::serve::live(&agent.home).iter().any(|peer| Path::new(&peer.cwd).starts_with(&path)) {
                    return Err("A running session uses this worktree. Move or stop that session before removing it.".into());
                }
                worktree::remove(cwd, &path)?;
                let _ = events.send(Msg::CheckoutChanged);
                return Ok(json!({"text":privacy::masked(&format!("Removed {}",path.display()))}));
            }
        };
        if target == *cwd {
            return Ok(json!({"text":"This session is already in that worktree."}));
        }
        agent.move_to(target, &mut |event| {
            let _ = events.send(Msg::Agent(event));
        })?;
        Ok(json!({"text":privacy::masked(&format!("Session moved to {}",agent.cwd.display())),"cwd":agent.cwd.to_str()}))
    }
}
