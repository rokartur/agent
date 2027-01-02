use super::*;
use compaction::serialize;

const NAMING_SYSTEM: &str =
    "Name a coding session from the user's first message. Reply with the name only: 4 or 5 words naming the concrete task, in the language of the message, one line, no quotes, no markdown.";
const NAMING_PROMPT_CHARS: usize = 2000;
const NAMING_MAX_TOKENS: u64 = 1000;
const TITLE_CHARS: usize = 80;

#[derive(Clone)]
pub struct Session {
    pub id: String,
    pub path: Option<PathBuf>,
    /// The session this one copies because another process had it open.
    pub forked_from: Option<String>,
    /// Held while the session is open, so a second process copies the session instead of interleaving its entries.
    lock: Option<Arc<SessionLock>>,
}

struct SessionLock(File);

impl Drop for SessionLock {
    fn drop(&mut self) {
        // A child between fork and exec can briefly own a duplicate of this descriptor. Closing
        // our handle alone leaves the journal busy and an immediate resume would fork a copy.
        let _ = self.0.unlock();
    }
}

impl Agent {
    pub fn save_spent(&mut self, spent: Spent) -> Result<(), String> {
        self.spent.add(spent);
        self.session.append(&spent.entry())
    }

    pub fn save_goal(&mut self) -> Result<(), String> {
        let entry = Goal::entry(self.goal.lock().unwrap().as_ref());
        self.session.append(&entry)
    }

    pub fn save_plan(&mut self) -> Result<(), String> {
        let entry = self.plan.lock().unwrap().entry();
        self.session.append(&entry)
    }

    /// Names a fresh session from its first prompt on a background thread; `prompt` emits the title once it is ready.
    pub fn start_naming(&mut self, text: &str) {
        let text = self.prompt_display.as_ref().map_or(text, PromptDisplay::label);
        let request = self.naming_request(text);
        let (client, session, cwd) = (self.client.clone(), self.session.clone(), self.cwd.clone());
        let publish = Arc::new(Mutex::new(true));
        let permission = publish.clone();
        let job = std::thread::spawn(move || {
            let title = name_session(&client, &cwd, &request)?;
            // Hold the lock only for the append. A rename never waits for the model.
            let permitted = permission.lock().unwrap();
            if *permitted {
                session.rename(&title)?;
            }
            Ok(title)
        });
        self.pending_title = Some(PendingTitle { session: self.session.id.clone(), publish, job });
    }

    pub fn naming(&self) -> bool {
        self.pending_title.is_some()
    }

    /// A slow title can arrive after the first turn. Consume it once: after a model reply, at the end
    /// of a turn or when the interactive worker is idle. A manual rename already retired its job.
    pub fn finished_title(&mut self) -> Option<String> {
        let pending = self.pending_title.take_if(|naming| naming.job.is_finished())?;
        let title = pending.job.join().ok()?.ok()?;
        if pending.session != self.session.id {
            // /clone and /worktree retain the conversation but fork the journal.
            self.session.rename(&title).ok()?;
        }
        self.title = title.clone();
        Some(title)
    }

    /// Both pickers read the live card until the session closes, then the saved name.
    pub fn rename_session(&mut self, name: Option<String>) -> Result<String, String> {
        let title = match name {
            Some(title) => title,
            None => self.suggest_title()?()?,
        };
        if let Some(naming) = &self.pending_title {
            let mut publish = naming.publish.lock().unwrap();
            self.session.rename(&title)?;
            *publish = false;
        } else {
            self.session.rename(&title)?;
        }
        self.pending_title = None;
        self.title = title.clone();
        self.describe_to_peers(false);
        Ok(title)
    }

    /// /rename-title-ai: the call that asks the model for a name from the first prompt, to run on any thread.
    pub fn suggest_title(&self) -> Result<impl FnOnce() -> Result<String, String> + Send + 'static, String> {
        let first = self.history.messages.iter().enumerate().find_map(|(i, m)| {
            if m["role"] != "user" || self.history.steering.contains_key(&i) {
                return None;
            }
            self.history.prompt_displays.get(&i).map(PromptDisplay::label).or_else(|| m["content"][0]["text"].as_str())
        });
        let Some(text) = first else { return Err("Nothing to name yet.".into()) };
        let (client, cwd, request) = (self.client.clone(), self.cwd.clone(), self.naming_request(text));
        Ok(move || name_session(&client, &cwd, &request))
    }

    fn naming_request(&self, text: &str) -> Value {
        let prompt: String = text.chars().take(NAMING_PROMPT_CHARS).collect();
        api::plain_request(&self.cheap_model, NAMING_SYSTEM, &prompt, NAMING_MAX_TOKENS)
    }

    /// Starts an empty session (unsaved if the current one is unsaved).
    pub fn new_session(&mut self) -> Result<(), String> {
        self.session = Session::start(&self.sessions_dir, self.session.path.is_some(), &self.cwd, &self.model)?;
        let running = self.workflows.lock().unwrap().iter().any(|w| w.is_running());
        if self.parent.is_none() && !running && self.subagents.lock().unwrap().running() == 0 {
            self.searches.switch(self.session.id.clone());
        }
        self.load(Saved::default());
        self.announce_session();
        Ok(())
    }

    /// Switches to the saved session `id`.
    pub fn open_session(&mut self, id: &str) -> Result<Opened, String> {
        let (session, mut saved) = Session::resume(&self.sessions_dir, id)?;
        if let Some(path) = session.path.as_deref()
            && crate::move_thread::constrained(path)?
        {
            return Err(format!("This transferred session has its own access rules. Open it separately with agent --resume {} or in the window.", session.id));
        }
        self.session = session;
        if self.parent.is_none() {
            self.searches.switch(self.session.id.clone());
        }
        let messages = saved.history.messages.clone();
        let accounts = std::mem::take(&mut saved.accounts);
        let config = saved.config.take();
        self.load(saved);
        self.announce_session();
        Ok(Opened { messages, accounts, config })
    }

    /// --add-dir and /workspace add: `path` is relative to cwd or starts with `~`; saved so a resume restores it. Returns the notice to show.
    pub fn add_dir(&mut self, path: &str) -> Result<String, String> {
        let dir = crate::process::canonicalize(tools::hashline::resolve(&self.cwd, path)).map_err(|e| format!("Cannot open {path}: {e}"))?;
        if !dir.is_dir() {
            return Err(format!("{} is not a directory.", dir.display()));
        }
        let cwd = crate::process::canonicalize(&self.cwd).map_err(|e| format!("Cannot open {}: {e}", self.cwd.display()))?;
        // Not an error, so `agent -c --add-dir ../api` on a session that has it still starts.
        if dir.starts_with(&cwd) {
            return Ok(format!("{} is inside the working directory, so it is already in the workspace.", dir.display()));
        }
        if let Some(known) = self.extra_dirs.iter().find(|known| dir.starts_with(known)) {
            return Ok(format!("{} is already added as {}.", dir.display(), known.display()));
        }
        self.extra_dirs.push(dir.clone());
        self.save_extra_dirs()?;
        Ok(format!("Added {}.", dir.display()))
    }

    /// /workspace remove: takes the path as listed or as typed relative to cwd. Returns the notice to show.
    pub fn remove_dir(&mut self, path: &str) -> Result<String, String> {
        let typed = tools::hashline::resolve(&self.cwd, path);
        let dir = crate::process::canonicalize(&typed).unwrap_or(typed);
        let index = self.extra_dirs.iter().position(|known| *known == dir).ok_or(format!("{} is not an extra directory.", dir.display()))?;
        let dir = self.extra_dirs.remove(index);
        self.save_extra_dirs()?;
        Ok(format!("Removed {}.", dir.display()))
    }

    fn save_extra_dirs(&self) -> Result<(), String> {
        self.session.append(&json!({"type": "extra_dirs", "dirs": self.extra_dirs}))
    }

    /// Saves the mode, model and effort, so `open_session` returns them as a `SessionConfig`.
    pub fn save_session_config(&self) -> Result<(), String> {
        let mode = *self.permission_mode.lock().unwrap();
        self.session.save_options(mode, &self.model, &self.effort, None)
    }

    /// `cd DIR` typed after `!` or sent as the model's whole Bash command: the session moves to DIR, like /worktree.
    pub(super) fn cd(&mut self, dir: &str, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        let typed = match dir.strip_prefix('~') {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => self.home.join(rest.trim_start_matches('/')),
            _ => self.cwd.join(dir),
        };
        let dir = crate::process::canonicalize(&typed).map_err(|e| format!("Cannot open {dir}: {e}"))?;
        if !dir.is_dir() {
            return Err(format!("{} is not a directory.", dir.display()));
        }
        if dir == self.cwd {
            return Ok(format!("Already in {}.", dir.display()));
        }
        self.move_to(dir.clone(), emit)?;
        Ok(format!("Session moved to {}; later commands and relative paths start there.", dir.display()))
    }

    /// /worktree and `cd`: pi pins a session to its cwd, so the history moves to a new session started in `cwd`.
    pub fn move_to(&mut self, cwd: PathBuf, emit: &mut dyn FnMut(Event)) -> Result<(), String> {
        // Everything that can fail runs before the agent changes, so an error leaves it in the old checkout.
        let settings = crate::settings::load_in(&self.home, &cwd, false)?;
        let session = self.copy_session(&cwd)?;
        // Earlier snapshots belong to the old checkout's snapshot repo.
        session.append(&json!({"type": "checkpoints_reset"}))?;
        *self.grants.lock().unwrap() = Grants::default();
        self.shell_context.push(format!("Session moved from {} to {}. Paths and git state from earlier messages refer to the old checkout.", self.cwd.display(), cwd.display()));
        self.trusted_projects = settings.trusted_projects.clone();
        self.context_source = settings.context_source;
        self.permission_rules = settings.permissions.clone();
        self.before_tool = settings.before_tool.clone();
        {
            let mut trace = self.instructions.lock().unwrap();
            trace.reset_workspace();
            self.system = trace.build(&self.agent_dir, &cwd, &settings);
        }
        let editor = self.anchors.editor.take();
        self.anchors = Anchors::new(&session.id);
        self.anchors.editor = editor;
        self.nested_instructions.clear();
        self.forget_memory();
        self.history.apply(json!({"type": "checkpoints_reset"}))?;
        if self.snapshots.is_some() {
            self.snapshots = Snapshots::open(&self.home, &cwd);
        }
        self.cwd = cwd.clone();
        answer_files::relocate(&mut self.history.messages, self.session.path.as_deref(), session.path.as_deref());
        self.session = session;
        self.announce_session();
        emit(Event::Moved { id: self.session.id.clone(), path: self.session.display_path(), cwd });
        Ok(())
    }

    /// /clone: continues in a copy of this session, so the original stays as it was.
    pub fn clone_session(&mut self) -> Result<(), String> {
        let session = self.copy_session(&self.cwd)?;
        answer_files::relocate(&mut self.history.messages, self.session.path.as_deref(), session.path.as_deref());
        self.session = session;
        // An answer of "don't ask again" was for the session it was given in.
        *self.grants.lock().unwrap() = Grants::default();
        self.announce_session();
        Ok(())
    }

    /// /import: copies an exported session into the sessions dir and resumes it.
    pub fn import_session(&mut self, file: &Path) -> Result<Opened, String> {
        let id = Session::import(&self.sessions_dir, file)?;
        let target = self.sessions_dir.join(format!("{id}.jsonl"));
        self.open_session(&id).inspect_err(|_| {
            let _ = std::fs::remove_file(&target);
        })
    }

    /// A new session in `cwd` holding this session's entries.
    fn copy_session(&self, cwd: &Path) -> Result<Session, String> {
        match &self.session.path {
            Some(path) => Session::copy(&self.sessions_dir, path, cwd, &self.model),
            None => Session::start(&self.sessions_dir, false, cwd, &self.model),
        }
    }

    /// /export: the session file as is, or for a `.md` path the conversation as plain text.
    pub fn export_session(&self, out: &Path) -> Result<(), String> {
        let text = if out.extension().is_some_and(|ext| ext == "md") {
            serialize(&self.history.messages)
        } else {
            let path = self.session.path.as_ref().ok_or("This session is not saved (--no-session); export to a .md path.")?;
            std::fs::read_to_string(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?
        };
        // create_new: `/export README.md` must not replace a project file that no snapshot covers. 0600 like the session file it copies.
        write_new_private(out, &text).map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => format!("{} exists.", out.display()),
            _ => format!("Cannot write {}: {e}", out.display()),
        })
    }

    /// Replaces the conversation state with a saved (or empty) session's.
    pub fn load(&mut self, saved: Saved) {
        *self.grants.lock().unwrap() = Grants::default();
        self.title = saved.name;
        self.history = saved.history;
        self.stop_precompute();
        self.cleared_through = None;
        self.last_reply_at = saved.last_reply_ms.and_then(|ms| Instant::now().checked_sub(Duration::from_millis(now_ms().saturating_sub(ms))));
        // A resumed session gets `cold_resume_notice` instead: compacting it unasked would hold up the user's first prompt.
        self.idle_compacted_for = self.last_reply_at;
        crate::image::fit_history(&mut self.history.messages);
        *self.todos.lock().unwrap() = saved.todos;
        *self.goal.lock().unwrap() = saved.goal;
        *self.plan.lock().unwrap() = saved.plan;
        self.tools = self.tool_schemas();
        self.spent = saved.spent;
        self.pending_title = None;
        self.nested_instructions.clear();
        self.forget_memory();
        self.instructions.lock().unwrap().restore(saved.nested_sources);
        self.extra_dirs = saved.extra_dirs;
        self.message_thread = api::MessageThread::default();
        self.estimate_context_tokens();
    }

    /// Tells plugins the session started; needs the settled model for the context's provider.
    pub fn announce_session(&self) {
        // `agent attach` and `agent -r` find a running session by the id on its card.
        self.describe_to_peers(false);
        self.plugins.event(json!({"type": "session_start", "context": self.plugin_context()}));
    }
}

pub struct SessionInfo {
    pub id: String,
    pub cwd: String,
    pub name: Option<String>,
    /// First line of the first prompt.
    pub title: String,
    pub model: String,
    pub branch: String,
    pub turns: usize,
    pub modified: std::time::SystemTime,
    /// The session whose subagent this is.
    pub parent: Option<String>,
}

impl SessionInfo {
    /// None for an unstarted session without a window destination.
    fn from_summary(id: &str, summary: &Value, modified: std::time::SystemTime) -> Option<SessionInfo> {
        Some(SessionInfo {
            id: id.to_string(),
            cwd: summary["cwd"].as_str()?.to_string(),
            name: summary["name"].as_str().map(String::from),
            title: summary["title"].as_str()?.to_string(),
            model: summary["model"].as_str().unwrap_or_default().to_string(),
            branch: summary["branch"].as_str().unwrap_or_default().to_string(),
            turns: summary["turns"].as_u64()? as usize,
            modified,
            parent: summary["parent"].as_str().map(String::from),
        })
    }
}

impl Session {
    /// The session file for display; `None` when the session is not saved.
    pub fn display_path(&self) -> Option<String> {
        self.path.as_ref().map(|p| p.display().to_string())
    }

    pub fn start(dir: &Path, save: bool, cwd: &Path, model: &str) -> Result<Session, String> {
        // 8 hex chars from the clock and pid: short enough to type after `--resume`.
        let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() ^ ((std::process::id() as u128) << 64);
        // A colliding id would append this session's header to another session's file.
        let id = loop {
            let id = format!("{:08x}", (seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 64) as u32);
            if !save || !dir.join(format!("{id}.jsonl")).exists() {
                break id;
            }
            seed += 1;
        };
        let mut session = Session { path: save.then(|| dir.join(format!("{id}.jsonl"))), id, forked_from: None, lock: None };
        if save {
            std::fs::create_dir_all(dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
            mark_store(dir)?;
        }
        let branch = current_git_branch(cwd);
        session.append(&json!({"type": "session", "id": session.id, "cwd": cwd, "model": model, "branch": branch, "timestamp": now_ms()}))?;
        if let Some(path) = &session.path {
            let file = lock_file(path).map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
            file.try_lock().map_err(|e| format!("Cannot lock {}: {e}", path.display()))?;
            session.lock = Some(Arc::new(SessionLock(file)));
        }
        Ok(session)
    }

    /// Opens session `id`, or the one saved session whose id starts with `id`.
    /// When another process has it open, continues in a copy so the two conversations do not interleave in one file.
    pub fn resume(dir: &Path, id: &str) -> Result<(Session, Saved), String> {
        let id = resolve_id(dir, id)?;
        let path = dir.join(format!("{id}.jsonl"));
        let file = lock_file(&path).map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
        let mut locked = file.try_lock();
        // `closed` in another process holds the lock for a moment to see whether a session is open. After a reload, a child
        // the old server forked right before its exec holds it until its own exec. A copy here would move the windows to
        // another session.
        let deadline = Instant::now() + if crate::handover::pending() { Duration::from_secs(5) } else { Duration::from_millis(200) };
        while matches!(locked, Err(TryLockError::WouldBlock)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
            locked = file.try_lock();
        }
        match locked {
            Ok(()) => {
                // Read under the journal lock. A stale message count could
                // remove a file accepted just before the old process closed.
                let text = std::fs::read_to_string(&path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
                let mut saved = Session::decode_history(&path, &text)?;
                saved.journal = crate::process::hash(&text);
                mark_store(dir)?;
                answer_files::clean(&path, saved.history.messages.len());
                Ok((Session { id, path: Some(path), forked_from: None, lock: Some(Arc::new(SessionLock(file))) }, saved))
            }
            Err(TryLockError::WouldBlock) if crate::move_thread::constrained(&path)? => Err(format!("This transferred thread is already open. Use agent attach {id} to see it.")),
            Err(TryLockError::WouldBlock) => {
                let copy = Session::fork(dir, &path, id)?;
                let saved = Session::history(copy.path.as_deref().expect("a saved fork"))?;
                Ok((copy, saved))
            }
            Err(TryLockError::Error(e)) => Err(format!("Cannot lock {}: {e}", path.display())),
        }
    }

    pub fn fork_notice(&self, home: &Path) -> Option<String> {
        let from = self.forked_from.as_ref()?;
        let (holder, back) = match crate::serve::live(home).into_iter().find(|peer| peer.session == *from) {
            Some(peer) => (format!("another terminal session (pid {})", peer.pid), format!(" Go back to it with `agent attach {from}`.")),
            // Only terminal sessions have a card under the session's own id.
            None => ("ADE, an editor or an `agent -p` run".into(), String::new()),
        };
        Some(format!("Session {from} is open in {holder}, so this is a copy, {}: neither sees what the other does from here on.{back}", self.id))
    }

    fn fork(dir: &Path, path: &Path, id: String) -> Result<Session, String> {
        let cannot_read = |e: std::io::Error| format!("Cannot read {}: {e}", path.display());
        let first_line = BufReader::new(File::open(path).map_err(cannot_read)?).lines().next().transpose().map_err(cannot_read)?;
        let header: Value = serde_json::from_str(&first_line.unwrap_or_default()).map_err(|e| format!("{}:1: {e}", path.display()))?;
        let (Some(cwd), Some(model)) = (header["cwd"].as_str(), header["model"].as_str()) else {
            return Err(format!("{}:1: session header without cwd or model", path.display()));
        };
        let mut copy = Session::copy(dir, path, Path::new(cwd), model)?;
        copy.forked_from = Some(id);
        Ok(copy)
    }

    /// A new saved session holding every entry of `from` after its header, and the pages it published.
    pub(crate) fn copy(dir: &Path, from: &Path, cwd: &Path, model: &str) -> Result<Session, String> {
        if crate::move_thread::constrained(from)? {
            return Err("A moved or limited session cannot be cloned. Open the destination thread and review /move normal first.".into());
        }
        let text = std::fs::read_to_string(from).map_err(|e| format!("Cannot read {}: {e}", from.display()))?;
        let session = Session::start(dir, true, cwd, model)?;
        // A transfer uses its own staging directory. Its projection contains
        // neither tool results nor any of their private file contents.
        let local = from.parent() == Some(dir);
        session.copy_entries(from, &text, local).inspect_err(|_| {
            let to = session.path.as_deref().expect("saved above");
            answer_files::clean(to, 0);
            let _ = std::fs::remove_dir(to.with_extension("").join("answers"));
            let _ = std::fs::remove_dir(to.with_extension(""));
            let _ = std::fs::remove_file(to);
        })?;
        Ok(session)
    }

    fn copy_entries(&self, from: &Path, text: &str, local: bool) -> Result<(), String> {
        let to = self.path.as_deref().expect("a saved destination");
        let mut answers = answer_files::Snapshot::default();
        let mut lines = String::with_capacity(text.len());
        for (number, line) in complete_lines(text).lines().enumerate().skip(1) {
            let mut entry: Value = serde_json::from_str(line).map_err(|e| format!("{}:{}: {e}", from.display(), number + 1))?;
            let mut names = Vec::new();
            if local
                && entry["type"] == "message"
                && let Some(message) = entry.get_mut("message")
            {
                names = answer_files::relocate(std::slice::from_mut(message), Some(from), Some(to));
            }
            lines += &format!("{entry}\n");
            if local {
                answers.record(entry, names).map_err(|e| format!("{}:{}: {e}", from.display(), number + 1))?;
            }
        }
        // One write, not a BufWriter: a rename from another process would cut off the half line between two of its writes.
        File::options().append(true).open(to).and_then(|mut file| file.write_all(lines.as_bytes())).map_err(|e| format!("Cannot write {}: {e}", to.display()))?;
        answers.copy(from, to)?;
        let pages = from.with_extension("").join("pages");
        if let Ok(files) = std::fs::read_dir(&pages) {
            let copied = to.with_extension("").join("pages");
            std::fs::create_dir_all(copied.parent().expect("a session file has a folder")).map_err(|e| format!("Cannot create {}: {e}", copied.display()))?;
            crate::process::private_dir(&copied)?;
            for file in files.flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file())) {
                // std::fs::copy keeps the 0600 of the page.
                std::fs::copy(file.path(), copied.join(file.file_name())).map_err(|e| format!("Cannot copy {}: {e}", file.path().display()))?;
            }
        }
        Ok(())
    }

    /// Replays a session file without opening the session, e.g. to show a subagent's transcript.
    pub fn history(path: &Path) -> Result<Saved, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
        Self::decode_history(path, &text)
    }

    /// Also used for the immutable prefix linked by a saved /clear. Never open
    /// a live session or publish a stale prefix back into its journal.
    pub(crate) fn decode_history(path: &Path, text: &str) -> Result<Saved, String> {
        let mut saved = Saved::default();
        for (number, line) in complete_lines(text).lines().enumerate() {
            let at = format!("{}:{}", path.display(), number + 1);
            let entry: Value = serde_json::from_str(line).map_err(|e| format!("{at}: {e}"))?;
            let missing = |field: &str| format!("{at}: {} without {field}", entry["type"].as_str().unwrap_or_default());
            match entry["type"].as_str() {
                Some("session_info") => saved.name = entry["name"].as_str().unwrap_or_default().into(),
                Some("goal") => saved.goal = Goal::from_entry(&entry),
                Some("plan") => saved.plan = Plan::from_entry(&entry),
                Some("todo") => saved.todos = Todos::from_entry(&entry),
                Some("spent") => saved.spent.add(Spent::from_entry(&entry)),
                Some("message") => {
                    let index = saved.history.messages.len();
                    saved.nested_sources.extend(entry["instruction_sources"].as_array().into_iter().flatten().filter_map(prompt::Source::from_entry).map(|row| (index, row)));
                    saved.history.apply(entry).map_err(|e| format!("{at}: {e}"))?;
                }
                Some("rewind" | "checkpoints_reset") => {
                    let entry_type_reset = entry["type"] == "checkpoints_reset";
                    saved.history.apply(entry).map_err(|e| format!("{at}: {e}"))?;
                    if entry_type_reset {
                        saved.nested_sources.clear();
                    } else {
                        saved.nested_sources.retain(|(index, _)| *index < saved.history.messages.len());
                    }
                }
                Some("extra_dirs") => saved.extra_dirs = serde_json::from_value(entry["dirs"].clone()).map_err(|_| missing("dirs"))?,
                Some("config") => {
                    let text = |field: &str| entry[field].as_str().map(String::from).ok_or_else(|| missing(field));
                    let mode = entry["mode"].as_str().and_then(Mode::parse).ok_or_else(|| missing("mode"))?;
                    saved.config = Some(SessionConfig { mode, model: text("model")?, effort: text("effort")? });
                }
                Some("usage") => {
                    saved.last_reply_ms = entry["timestamp"].as_u64().or(saved.last_reply_ms);
                    if let (Some(provider), Some(account)) = (entry["provider"].as_str(), entry["account"].as_str()) {
                        saved.accounts.insert(provider.to_string(), account.to_string());
                    }
                }
                _ => saved.history.apply(entry).map_err(|e| format!("{at}: {e}"))?,
            }
        }
        Ok(saved)
    }

    /// Saved sessions in `dir`, newest first, without subagents' sessions. Unreadable files are skipped.
    pub fn list(dir: &Path) -> Vec<SessionInfo> {
        Session::list_all(dir).into_iter().filter(|s| s.parent.is_none()).collect()
    }

    /// Saved sessions in `dir` with subagents' sessions, newest first.
    pub fn list_all(dir: &Path) -> Vec<SessionInfo> {
        Self::indexed(dir).into_iter().filter(|s| s.turns > 0).collect()
    }

    /// The window verifies a new tab against the index before it sends its first prompt. Keep
    /// explicit destinations visible there without changing what /resume and -c consider a thread.
    pub fn window_list(dir: &Path) -> Vec<SessionInfo> {
        Self::indexed(dir).into_iter().filter(|s| s.parent.is_none()).collect()
    }

    /// Reads only the files changed since the last list; `dir/index.json` keeps the summary of the rest by size and mtime.
    fn indexed(dir: &Path) -> Vec<SessionInfo> {
        let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
        let index_path = dir.join("index.json");
        let old_index = read_session_index(&index_path);
        let read = |path: &PathBuf| {
            let id = path.file_name()?.to_str()?.strip_suffix(".jsonl")?;
            // Stat before reading: a file that grows in between is read again next time instead of kept stale.
            let metadata = path.metadata().ok()?;
            let modified = metadata.modified().ok()?;
            let stamp = json!([metadata.len(), modified.duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos() as u64)]);
            let summary = match old_index.get(id) {
                Some(cached) if cached["stamp"] == stamp => cached["summary"].clone(),
                _ => summarize(&std::fs::read_to_string(path).ok()?),
            };
            Some((id.to_string(), stamp, summary, modified))
        };
        let paths: Vec<PathBuf> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
        // Without an index every file is read: one thread per core cut 670 sessions from 6.5 s.
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
        let read_files: Vec<_> = std::thread::scope(|scope| {
            let workers: Vec<_> = paths.chunks(paths.len().div_ceil(threads).max(1)).map(|chunk| scope.spawn(|| chunk.iter().filter_map(read).collect::<Vec<_>>())).collect();
            workers.into_iter().flat_map(|worker| worker.join().unwrap()).collect()
        });
        let mut index = serde_json::Map::new();
        let mut sessions = Vec::new();
        for (id, stamp, summary, modified) in read_files {
            if let Some(info) = SessionInfo::from_summary(&id, &summary, modified) {
                sessions.push(info);
            }
            index.insert(id, json!({"stamp": stamp, "summary": summary}));
        }
        if index != old_index {
            // Only a cache: when it cannot be written, the next list reads the files again.
            let _ = write_session_index(&index_path, index);
        }
        sessions.sort_by_key(|s| std::cmp::Reverse(s.modified));
        sessions
    }

    /// Whether `id` is the whole id of a saved session.
    pub fn saved(dir: &Path, id: &str) -> bool {
        !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric()) && dir.join(format!("{id}.jsonl")).is_file()
    }

    /// The saved sessions that `to` names by a prefix of their id or their name and that no process has open; a whole id names one.
    pub fn closed(dir: &Path, to: &str) -> Vec<SessionInfo> {
        // A shorter prefix is as likely a word: "db" and "fe" are hex too.
        const MIN_PREFIX: usize = 4;
        let free = |id: &str| lock_file(&dir.join(format!("{id}.jsonl"))).is_ok_and(|file| file.try_lock().is_ok() && file.unlock().is_ok());
        let mut named = Session::list(dir);
        named.retain(|s| s.id == to || to.len() >= MIN_PREFIX && s.id.starts_with(to) || s.name.as_deref() == Some(to));
        if named.iter().any(|s| s.id == to) {
            named.retain(|s| s.id == to);
        }
        named.retain(|s| free(&s.id));
        named
    }

    /// One saved session file; None when unreadable, a subagent's, or without a prompt yet.
    pub fn info(path: &Path) -> Option<SessionInfo> {
        let id = path.file_name()?.to_str()?.strip_suffix(".jsonl")?;
        let text = std::fs::read_to_string(path).ok()?;
        let modified = path.metadata().and_then(|m| m.modified()).ok()?;
        SessionInfo::from_summary(id, &summarize(&text), modified).filter(|s| s.parent.is_none() && s.turns > 0)
    }

    /// Deletes saved sessions untouched for longer than `max_age`. A session open in any process, this one included, holds its lock and stays.
    pub fn prune(dir: &Path, max_age: Duration) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let cutoff = std::time::SystemTime::now() - max_age;
        for path in entries.filter_map(|e| e.ok()).map(|e| e.path()) {
            if path.extension().is_none_or(|extension| extension != "jsonl") {
                continue;
            }
            let Ok(modified) = path.metadata().and_then(|m| m.modified()) else { continue };
            if modified >= cutoff {
                continue;
            }
            let Ok(file) = lock_file(&path) else { continue };
            if file.try_lock().is_ok() {
                crate::move_thread::keep_receipt(&path);
                // A file that cannot be removed now is tried again at the next start.
                if std::fs::remove_file(&path).is_err() {
                    continue;
                }
                // Only discard the session's answers, pages and workflows
                // once its journal really has been removed.
                let _ = std::fs::remove_dir_all(path.with_extension(""));
                // Removed while still locked, so no resume can lock a session whose transcript is gone.
                #[cfg(windows)]
                let _ = std::fs::remove_file(path.with_extension("lock"));
                drop(file);
            }
        }
    }

    /// Id of the newest saved session started in `cwd`.
    pub fn latest(dir: &Path, cwd: &Path) -> Result<String, String> {
        let cwd = cwd.display().to_string();
        let newest = Session::list(dir).into_iter().find(|s| s.cwd == cwd);
        newest.map(|s| s.id).ok_or_else(|| format!("No session for {cwd} yet."))
    }

    pub fn rename(&self, name: &str) -> Result<(), String> {
        self.append(&json!({"type": "session_info", "name": name}))
    }

    /// Names the saved session at `path`. One appended line, like every entry, so also while another process has it open.
    pub fn rename_at(path: PathBuf, name: &str) -> Result<(), String> {
        Self::existing(path)?.rename(name)
    }

    /// Like a rename, a manual edit is saved immediately, even while the worker is waiting for input.
    pub(crate) fn save_todos_at(path: PathBuf, todos: &Todos) -> Result<(), String> {
        Self::existing(path)?.append(&todos.entry())
    }

    /// The file keeps its time, by which `agent -c` and /resume find the session used last.
    pub(crate) fn save_config_at(path: &Path, mode: Mode, model: &str, effort: &str) -> Result<(), String> {
        let session = Self::existing(path.to_path_buf())?;
        let used = path.metadata().and_then(|file| file.modified()).map_err(|e| e.to_string())?;
        session.save_options(mode, model, effort, None)?;
        std::fs::File::options().append(true).open(path).and_then(|file| file.set_modified(used)).map_err(|e| e.to_string())
    }

    fn existing(path: PathBuf) -> Result<Self, String> {
        if !path.is_file() {
            return Err(format!("No saved session {}.", path.display()));
        }
        Ok(Session { id: String::new(), path: Some(path), forked_from: None, lock: None })
    }

    /// Deletes a saved session if no process holds its lock; refuses open sessions cleanly.
    pub fn delete(dir: &Path, id: &str) -> Result<(), String> {
        let id = resolve_id(dir, id)?;
        let path = dir.join(format!("{id}.jsonl"));
        let file = lock_file(&path).map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
        match file.try_lock() {
            Ok(()) => {
                crate::move_thread::keep_receipt(&path);
                std::fs::remove_file(&path).map_err(|e| format!("Cannot delete {}: {e}", path.display()))?;
                let _ = std::fs::remove_dir_all(path.with_extension(""));
                #[cfg(windows)]
                let _ = std::fs::remove_file(path.with_extension("lock"));
                drop(file);
                Ok(())
            }
            Err(TryLockError::WouldBlock) => Err(format!("Session {id} is open in another process and cannot be deleted.")),
            Err(TryLockError::Error(e)) => Err(format!("Cannot lock {}: {e}", path.display())),
        }
    }

    /// Reads the last `limit` user/assistant text snippets from a saved session for `/resume` preview.
    pub fn preview(dir: &Path, id: &str, limit: usize) -> Vec<(String, String)> {
        let path = dir.join(format!("{id}.jsonl"));
        let Ok(text) = std::fs::read_to_string(&path) else { return Vec::new() };
        let mut messages = Vec::new();
        for line in text.lines() {
            if !line.contains(r#""type":"message""#) {
                continue;
            }
            let Ok(entry) = serde_json::from_str::<Value>(line) else { continue };
            let Some(role) = entry["message"]["role"].as_str() else { continue };
            let snippet = entry["message"]["content"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|block| block["type"] == "text" && !is_image_path(block))
                .and_then(|block| block["text"].as_str())
                .and_then(|t| t.lines().find(|l| !l.trim().is_empty()))
                .map(|l| l.trim().chars().take(120).collect::<String>());
            if let Some(snippet) = snippet {
                messages.push((role.to_string(), snippet));
            }
        }
        let start = messages.len().saturating_sub(limit);
        messages.split_off(start)
    }

    pub fn append(&self, entry: &Value) -> Result<(), String> {
        self.append_after(entry, None)
    }

    /// Keep the existing plan and config records together, before the worker applies the change in memory.
    pub(crate) fn save_options(&self, mode: Mode, model: &str, effort: &str, plan: Option<&Plan>) -> Result<(), String> {
        let entry = json!({"type":"config", "mode":mode.label(), "model":model, "effort":effort});
        // A torn final line is ignored on resume. Enter a read-only plan first, but persist
        // the new permissions before leaving it so an earlier grant cannot become active.
        match plan {
            Some(Plan::Off) => self.append_after(&Plan::Off.entry(), Some(&entry)),
            _ => self.append_after(&entry, plan.map(Plan::entry).as_ref()),
        }
    }

    pub(super) fn check_writable(&self) -> Result<(), String> {
        let Some(path) = &self.path else { return Ok(()) };
        if path.with_extension("move").try_exists().map_err(|error| error.to_string())? {
            let status = crate::move_thread::state(path)?;
            if status["moved"].is_object() || status["pending"].is_object() {
                return Err("This transferred conversation is read-only. Open its destination to continue.".into());
            }
        }
        Ok(())
    }

    pub(super) fn append_after(&self, entry: &Value, before: Option<&Value>) -> Result<(), String> {
        let Some(path) = &self.path else { return Ok(()) };
        self.check_writable()?;
        let mut file = crate::process::private_file().create(true).read(true).append(true).open(path).map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
        drop_torn_tail(&mut file, path)?;
        // One write call, so a signal exit on another thread cannot leave half a line; writeln! on a File writes piecewise.
        let lines = match before {
            Some(before) => format!("{before}\n{entry}\n"),
            None => format!("{entry}\n"),
        };
        file.write_all(lines.as_bytes()).map_err(|e| format!("Cannot write {}: {e}", path.display()))
    }

    /// /import: copies an exported session file into `dir` and returns its id for `resume`. A refused file leaves `dir` as it was.
    pub fn import(dir: &Path, file: &Path) -> Result<String, String> {
        let text = std::fs::read_to_string(file).map_err(|e| format!("Cannot read {}: {e}", file.display()))?;
        let refuse =
            |why: String| format!("{} is not a session agent's /export wrote: {why}. /import takes that .jsonl file, whose first line is {{\"type\":\"session\",\"id\":...}}.", file.display());
        let Ok(header) = serde_json::from_str::<Value>(text.lines().next().unwrap_or_default()) else {
            return Err(refuse("its first line is not JSON, so it looks like a plain-text transcript, which cannot be resumed".into()));
        };
        if header["type"] != "session" {
            let why = if header["sessionId"].is_string() { "it is a Claude Code session log".into() } else { format!("its first line has type {}, not \"session\"", header["type"]) };
            return Err(refuse(why));
        }
        let id = header["id"].as_str().unwrap_or_default();
        // The id becomes a file name, so it must not carry a path.
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(refuse(format!("its session id {} is not letters and digits", header["id"])));
        }
        let target = dir.join(format!("{id}.jsonl"));
        std::fs::create_dir_all(dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
        // 0600 like `append`: a transcript holds file contents and command output.
        write_new_private(&target, &text).map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => format!("Session {id} is already here; /resume {id}."),
            _ => format!("Cannot write {}: {e}", target.display()),
        })?;
        Ok(id.to_string())
    }
}

/// `dir` is `~/.agents/sessions`; the mark sits beside it.
fn mark_store(dir: &Path) -> Result<(), String> {
    dir.parent().map_or(Ok(()), crate::update::mark_store)
}

/// Writes `text` to a new 0600 file; a failed write removes it, since a partial file would pass as "already here" on the next import.
fn write_new_private(path: &Path, text: &str) -> std::io::Result<()> {
    let mut file = crate::process::private_file().write(true).create_new(true).open(path)?;
    file.write_all(text.as_bytes()).inspect_err(|_| {
        let _ = std::fs::remove_file(path);
    })
}

/// Bump when `summarize` changes what it keeps, so `Session::list` reads every file again instead of trusting an older index.
const SESSION_INDEX_VERSION: u64 = 7;

/// Reads the current git branch from `.git/HEAD` without spawning a subprocess; empty outside git or detached.
fn current_git_branch(cwd: &Path) -> String {
    let mut dir = Some(cwd);
    while let Some(here) = dir {
        let dot_git = here.join(".git");
        let head_path = if dot_git.is_dir() {
            Some(dot_git.join("HEAD"))
        } else if dot_git.is_file() {
            std::fs::read_to_string(&dot_git).ok().and_then(|text| text.trim().strip_prefix("gitdir:").map(|p| p.trim().to_string())).map(|gitdir| {
                let p = PathBuf::from(gitdir);
                if p.is_absolute() { p.join("HEAD") } else { here.join(p).join("HEAD") }
            })
        } else {
            None
        };
        if let Some(head_path) = head_path {
            return std::fs::read_to_string(head_path).ok().and_then(|head| head.trim().strip_prefix("ref: refs/heads/").map(String::from)).unwrap_or_default();
        }
        dir = here.parent();
    }
    String::new()
}

/// What a picker shows of one session file. A header left behind by a failed prompt is not a thread.
fn summarize(text: &str) -> Value {
    let (mut cwd, mut name, mut title, mut model, mut branch, mut turns) = (String::new(), None, String::new(), String::new(), String::new(), 0);
    let mut parent = None;
    let mut window_target = false;
    // Tool results and replies are about 95% of the bytes and never count here: skipped before parsing, the first list of 1.3 GB took 13 s.
    let kept = text.lines().filter(|line| !line.contains(r#""type":"tool_result""#) && !line.contains(r#""role":"assistant""#));
    for entry in kept.filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        match entry["type"].as_str() {
            Some("session") => {
                cwd = entry["cwd"].as_str().unwrap_or_default().to_string();
                model = entry["model"].as_str().unwrap_or_default().to_string();
                branch = entry["branch"].as_str().unwrap_or_default().to_string();
            }
            Some("config") if entry["window_target"] == true => window_target = true,
            Some("session_info") => name = entry["name"].as_str().map(String::from),
            // `Session::list` leaves subagent sessions out of /resume and --continue; /tasks opens them.
            Some("parent") => parent = Some(entry["session"].as_str().unwrap_or_default().to_string()),
            Some("message") if entry["message"]["role"] == "user" && !entry["steered"].is_array() && (entry["display"]["text"].is_string() || entry["message"]["content"][0]["type"] == "text") => {
                turns += 1;
                if turns == 1 {
                    let text = entry["display"]["text"].as_str().or_else(|| entry["message"]["content"][0]["text"].as_str()).unwrap_or_default();
                    title = if text.trim().is_empty() && entry["display"].is_object() {
                        entry["display"]["attachments"][0].as_str().and_then(PromptDisplay::filename).unwrap_or_else(|| "Attachment".into())
                    } else {
                        text.lines().next().unwrap_or_default().to_string()
                    };
                }
            }
            _ => {}
        }
    }
    if turns == 0 && !window_target {
        return Value::Null;
    }
    json!({"cwd": cwd, "name": name, "title": title, "model": model, "branch": branch, "turns": turns, "parent": parent})
}

/// The summaries `Session::list` saved by session id; empty when missing, unreadable or from another index version.
fn read_session_index(path: &Path) -> serde_json::Map<String, Value> {
    let Ok(text) = std::fs::read_to_string(path) else { return serde_json::Map::new() };
    let Ok(mut index) = serde_json::from_str::<Value>(&text) else { return serde_json::Map::new() };
    match index["sessions"].take() {
        Value::Object(sessions) if index["version"] == SESSION_INDEX_VERSION => sessions,
        _ => serde_json::Map::new(),
    }
}

fn write_session_index(path: &Path, sessions: serde_json::Map<String, Value>) -> std::io::Result<()> {
    // Titles are prompt lines, so 0600 like the sessions; the rename keeps another process from reading half a file.
    let temporary = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let mut file = crate::process::private_file().create(true).write(true).truncate(true).open(&temporary)?;
    file.write_all(json!({"version": SESSION_INDEX_VERSION, "sessions": sessions}).to_string().as_bytes())?;
    std::fs::rename(&temporary, path)
}

/// The file whose lock marks a session as open in a process.
#[cfg(unix)]
fn lock_file(session: &Path) -> std::io::Result<File> {
    File::open(session)
}

/// Windows locks are mandatory: a lock on the session itself would block its own appends and every reader, so it sits beside it.
#[cfg(windows)]
fn lock_file(session: &Path) -> std::io::Result<File> {
    // NotFound for a pruned session, as the Unix open gives, so a resume does not lock a fresh sidecar.
    File::open(session)?;
    File::options().create(true).write(true).truncate(false).open(session.with_extension("lock"))
}

/// The full id for an exact id or a unique prefix of a saved session's id.
fn resolve_id(dir: &Path, prefix: &str) -> Result<String, String> {
    // Ids are ascii alphanumeric (see `import`); anything else could name a file outside `dir`.
    if prefix.is_empty() || !prefix.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(format!("{prefix:?} is not a session id."));
    }
    if dir.join(format!("{prefix}.jsonl")).is_file() {
        return Ok(prefix.to_string());
    }
    let entries = std::fs::read_dir(dir).map_err(|e| format!("Cannot read {}: {e}", dir.display()))?;
    let ids: Vec<String> = entries.filter_map(|e| e.ok()).filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".jsonl")).map(String::from)).filter(|id| id.starts_with(prefix)).collect();
    match ids.as_slice() {
        [id] => Ok(id.clone()),
        [] => Err(format!("No saved session {prefix}.")),
        _ => Err(format!("{prefix} matches {} sessions; use more characters.", ids.len())),
    }
}

/// The complete entries of a session file. Every entry ends with a newline, so a tail without one is a write that was cut short.
fn complete_lines(text: &str) -> &str {
    if text.ends_with('\n') { text } else { text.rsplit_once('\n').map_or("", |(complete, _)| complete) }
}

/// Cuts off a last line without a newline, the half entry `complete_lines` skips, so the next entry is not glued onto it.
fn drop_torn_tail(file: &mut File, path: &Path) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("Cannot repair {}: {e}", path.display());
    let mut last = *b"\n";
    if file.metadata().map_err(failed)?.len() > 0 {
        file.seek(SeekFrom::End(-1)).map_err(failed)?;
        file.read_exact(&mut last).map_err(failed)?;
    }
    if last == *b"\n" {
        return Ok(());
    }
    let bytes = std::fs::read(path).map_err(failed)?;
    let complete = bytes.iter().rposition(|&byte| byte == b'\n').map_or(0, |at| at + 1);
    // A second handle: Windows refuses set_len on one opened only for append.
    std::fs::OpenOptions::new().write(true).open(path).and_then(|file| file.set_len(complete as u64)).map_err(failed)
}

/// Asks `request`'s model for a topic and returns the `project｜topic` session name.
fn name_session(client: &Client, cwd: &Path, request: &Value) -> Result<String, String> {
    let reply = client.send_quiet(request, &AtomicBool::new(false))?;
    let text = text_of(&reply.message);
    let topic = text.lines().next().unwrap_or_default().trim().trim_matches('"');
    if topic.is_empty() {
        return Err("The model gave no title.".into());
    }
    Ok(session_title(cwd, topic))
}

pub(super) fn session_title(cwd: &Path, topic: &str) -> String {
    let project = cwd.file_name().unwrap_or_default().to_string_lossy();
    format!("{project}｜{topic}").chars().take(TITLE_CHARS).collect()
}

#[test]
fn a_lookup_that_holds_the_lock_for_a_moment_does_not_make_a_resume_copy_the_session() {
    let dir = std::env::temp_dir().join(format!("agent-session-lookup-{}", std::process::id()));
    let session = Session::start(&dir, true, &dir, "m").unwrap();
    let (id, path) = (session.id.clone(), session.path.clone().unwrap());
    drop(session);
    let lookup = lock_file(&path).unwrap();
    lookup.try_lock().unwrap();
    let resumed = std::thread::scope(|scope| {
        let resume = scope.spawn(|| Session::resume(&dir, &id).unwrap().0);
        std::thread::sleep(Duration::from_millis(30));
        lookup.unlock().unwrap();
        resume.join().unwrap()
    });
    assert_eq!((&resumed.id, &resumed.forked_from), (&id, &None));
    drop(resumed);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_copy_holds_every_entry_and_writes_none_before_the_last_one_is_read() {
    let dir = std::env::temp_dir().join(format!("agent-session-copy-{}", std::process::id()));
    let from = Session::start(&dir, true, &dir, "m").unwrap();
    for text in ["hi", "line\nbreak", &"x".repeat(100_000)] {
        from.append(&json!({"type": "message", "message": {"role": "user", "content": [{"type": "text", "text": text}]}})).unwrap();
    }
    let path = from.path.as_deref().unwrap();
    let saved = std::fs::read_to_string(path).unwrap();
    let entries = |text: &str| text.split_once('\n').unwrap().1.to_string();
    std::fs::write(path, format!("{saved}{{\"type\":\"mess")).unwrap();
    let copy = Session::copy(&dir, path, &dir, "m").unwrap();
    let copied = std::fs::read_to_string(copy.path.as_deref().unwrap()).unwrap();
    let to = Session::start(&dir, true, &dir, "m").unwrap();
    let broken = to.copy_entries(path, &format!("{saved}not JSON\n"), true).unwrap_err();
    let partial = std::fs::read_to_string(to.path.as_deref().unwrap()).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    assert!(entries(&copied) == entries(&saved), "the copy keeps every whole entry as it was and drops the torn one");
    assert!(broken.contains(":5: "), "{broken}");
    assert_eq!(entries(&partial).len(), 0, "another process sees no half-made copy");
}

#[test]
#[cfg(unix)]
fn an_inherited_descriptor_never_keeps_a_closed_session_locked() {
    let dir = std::env::temp_dir().join(format!("agent-session-inherited-{}", std::process::id()));
    let session = Session::start(&dir, true, &dir, "m").unwrap();
    let id = session.id.clone();
    let owner = session.clone();
    // dup holds the same open-file description as a child between fork and exec.
    let inherited = session.lock.as_ref().unwrap().0.try_clone().unwrap();
    let other = lock_file(session.path.as_deref().unwrap()).unwrap();
    drop(session);
    assert!(matches!(other.try_lock(), Err(TryLockError::WouldBlock)));
    drop(owner);
    let (active, _) = Session::resume(&dir, &id).unwrap();
    assert_eq!(active.id, id, "the only remaining reference is a pending exec");
    drop(inherited);
    assert!(matches!(other.try_lock(), Err(TryLockError::WouldBlock)));
    drop(active);
    std::fs::remove_dir_all(dir).unwrap();
}
