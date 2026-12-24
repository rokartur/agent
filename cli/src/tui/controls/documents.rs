//! Memory panels stay on the requesting connection. Text is submitted through save_memory, never
//! through the command parser, terminal editor, prompt history or shared stream.
use super::*;
use crate::agent::prompt::Source;
use crate::tui::memory::window::{Edit, Entry, MAX_BYTES, Opened, allows};
use std::io::Read;

pub(super) enum View {
    List { entries: Vec<Entry>, imports: Vec<Source> },
    Edit(Box<Edit>),
}

/// An external import is a link between two particular instruction files. No bytes of the
/// target are read for a review, and the window never receives the target's contents.
pub(super) struct Import {
    source: Source,
    versions: [Version; 2],
}

#[derive(PartialEq)]
struct Version {
    len: u64,
    modified: SystemTime,
    #[cfg(unix)]
    identity: (u64, u64),
}

const EXPIRED_IMPORT: &str = "The instruction files or their permissions changed. Review the import again in /memory.";
const UNSAVED: &str = "This session is not saved. Keep it open and start a separate saved conversation to edit memory or approve imports.";

fn displayable(path: &str) -> bool {
    !path.contains(char::is_control) && !privacy::sensitive(path)
}

fn import_versions(app: &App, source: &Source) -> Option<[Version; 2]> {
    let version = |path: &Path| {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        if !displayable(path.to_str()?) || crate::process::canonicalize(path).ok()? != path || !allows(app, path, "Read") {
            return None;
        }
        let meta = std::fs::symlink_metadata(path).ok()?;
        if !meta.is_file() || meta.len() > MAX_BYTES {
            return None;
        }
        #[cfg(unix)]
        if meta.nlink() != 1 {
            return None;
        }
        Some(Version {
            len: meta.len(),
            modified: meta.modified().ok()?,
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino()),
        })
    };
    let (parent, target) = source.pending_import()?;
    Some([version(parent)?, version(target)?])
}

impl App {
    fn can_edit_documents(&self, client: u64) -> bool {
        self.session_path.is_some() && self.stream.accepts_documents(client) && self.can_trust_extensions(client) && *self.plan.lock().unwrap() == Plan::Off
    }

    fn can_edit_memory(&self, client: u64) -> bool {
        self.can_edit_documents(client) && self.settings.trusts(&self.cwd)
    }

    fn memory_choices(&mut self, client: u64, rows: Vec<(String, Entry)>, imports: Vec<Source>) -> Vec<Value> {
        let (labels, entries): (Vec<_>, Vec<_>) = rows
            .into_iter()
            .filter_map(|(name, item)| {
                let path = item.path().to_string_lossy();
                if !displayable(&path) || !displayable(&name) {
                    return None;
                }
                let label = if name.ends_with(".md") || name.ends_with('/') { name } else { format!("{name} · {path}") };
                Some((label, item))
            })
            .unzip();
        let reviews = imports.iter().map(|source| format!("Review import of {}", source.path.display())).collect::<Vec<_>>();
        let ticket = self.window_sessions.remember_document(client, View::List { entries, imports });
        let files = labels.into_iter().enumerate().map(|(index, name)| choice(name, format!("/memory open {ticket} {index}")));
        files.chain(reviews.into_iter().enumerate().map(|(index, name)| choice(name, format!("/memory review {ticket} {index}")))).collect()
    }

    fn approve_window_import(&mut self, client: u64, token: &str) -> Result<Value, String> {
        let sessions::Pending::Instruction(review) = self.confirmed(client, "memory", token)? else { return Err(EXPIRED_IMPORT.into()) };
        self.ready_for_change()?;
        if !self.can_edit_memory(client) || import_versions(self, &review.source).as_ref() != Some(&review.versions) {
            return Err(EXPIRED_IMPORT.into());
        }
        let mut text = String::new();
        let mut options = std::fs::OpenOptions::new();
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NOFOLLOW);
        options.read(true).open(&review.source.path).and_then(|file| file.take(MAX_BYTES + 1).read_to_string(&mut text)).map_err(|_| EXPIRED_IMPORT)?;
        if text.len() as u64 > MAX_BYTES || privacy::sensitive(&text) || privacy::mentions_credential(&text) {
            return Err("This import may contain credentials or exceed the size limit. Review the file in the terminal.".into());
        }
        if import_versions(self, &review.source).as_ref() != Some(&review.versions) || !self.instructions.lock().unwrap().approve(&review.source) {
            return Err(EXPIRED_IMPORT.into());
        }
        self.commands.send(Command::ReloadInstructions(Box::new(self.settings.clone()))).map_err(|_| "The session ended before instructions could be reloaded.")?;
        Ok(panel("Import allowed for this workspace until the session process exits.", vec![choice("Back to memory", "/memory")]))
    }

    pub(super) fn memory_list(&mut self, client: u64, args: &str) -> Result<Value, String> {
        if args.is_empty() {
            let active = if self.settings.memory_mode { "on" } else { "off" };
            let mut lines = vec![format!("Memory {active} · instruction sources")];
            if self.session_path.is_none() {
                lines.push(UNSAVED.into());
            }
            let mut pending = Vec::new();
            {
                let instructions = self.instructions.lock().unwrap();
                for source in instructions.sources.iter().chain(&instructions.nested) {
                    lines.push(privacy::masked(&format!("{} · {}", source.path.display(), source.status.label())));
                    if source.pending_import().is_some() {
                        pending.push(source.clone());
                    }
                }
                for (name, path) in &instructions.available {
                    lines.push(privacy::masked(&format!("{} · {name} · available", path.display())));
                }
            }
            let mut choices = vec![choice("Enable memory", "/memory on"), choice("Disable memory", "/memory off")];
            if self.settings.trusts(&self.cwd) {
                if self.can_edit_memory(client) {
                    pending.retain(|source| import_versions(self, source).is_some());
                } else {
                    pending.clear();
                }
                choices.extend(self.memory_choices(client, Entry::roots(self), pending));
            } else {
                self.window_sessions.documents.remove(&client);
                lines.push("Review project trust before opening memory documents.".into());
                if self.can_trust_extensions(client) {
                    choices.push(choice("Review project trust", "/trust"));
                }
            }
            return Ok(panel(lines.join("\n"), choices));
        }
        if let Some(token) = args.strip_prefix("confirm ") {
            return self.approve_window_import(client, token);
        }
        let expired = "That memory selection expired. Reopen /memory.";
        let (action, selected) = args.split_once(' ').ok_or(expired)?;
        let (ticket, slot) = selected.split_once(' ').ok_or(expired)?;
        let (_, View::List { entries, imports }) = self.window_sessions.documents.get(&client).filter(|(id, _)| ticket.parse::<u64>().ok() == Some(*id)).ok_or(expired)? else {
            return Err(expired.into());
        };
        let index = slot.parse::<usize>().map_err(|_| expired)?;
        if action == "review" && self.can_edit_memory(client) {
            self.ready_for_change()?;
            let source = imports.get(index).cloned().ok_or(expired)?;
            let versions = import_versions(self, &source).ok_or(EXPIRED_IMPORT)?;
            let (parent, target) = source.pending_import().ok_or(EXPIRED_IMPORT)?;
            let title = format!("Allow {} to import {}? Its contents can be sent to the model for this workspace until the session process exits.", parent.display(), target.display());
            self.window_sessions.documents.remove(&client);
            return Ok(self.confirmation(client, "memory", title, "Allow this external import", sessions::Pending::Instruction(Box::new(Import { source, versions }))));
        }
        if action != "open" {
            return Err(expired.into());
        }
        let entry = entries.get(index).cloned().ok_or(expired)?;
        let path = entry.path().display().to_string();
        self.window_sessions.documents.remove(&client);
        let back = choice("Back to memory", "/memory");
        match entry.open(self)? {
            Opened::Folder(items) => {
                let mut choices = self.memory_choices(client, items, Vec::new());
                choices.push(back);
                Ok(panel(path, choices))
            }
            Opened::File(edit) => Ok(self.edit_document(client, edit, back)),
        }
    }

    /// The editor for a window that may write the file, otherwise its text to read.
    fn edit_document(&mut self, client: u64, edit: Box<Edit>, back: Value) -> Value {
        let (path, content) = (edit.path().display().to_string(), edit.content());
        if privacy::sensitive(&content) || privacy::mentions_credential(&content) {
            return panel(format!("{path}\n[secret]\nPrivate documents are hidden."), vec![back]);
        }
        if self.session_path.is_none() {
            return panel(format!("{path}\n{UNSAVED}\n{content}"), vec![back]);
        }
        if !self.can_edit_documents(client) || !edit.writable(self) {
            return panel(format!("{path}\n{content}"), vec![back]);
        }
        let agent = edit.is_agent();
        let id = self.window_sessions.remember_document(client, View::Edit(edit));
        // Older windows know memory documents only, so the title names what else opens in their editor.
        let title = agent.then_some("Edit subagent");
        json!({"text":title.unwrap_or("Edit memory document"),"document":{"ticket":id,"path":path,"content":content,"title":title}})
    }

    /// The terminal opens a definition in the user's editor, a window in its private document dialog.
    pub(super) fn window_agents(&mut self, client: u64, args: &str) -> Result<Value, String> {
        let agents = self.custom_agents();
        let (action, name) = args.split_once(' ').map_or((args, ""), |(action, name)| (action, name.trim()));
        let entry = match action {
            "" => {
                let editable = agents.iter().filter(|agent| !agent.skipped_untrusted && displayable(&agent.name));
                let mut choices: Vec<_> = editable.map(|agent| choice(format!("Edit {} · {}", agent.name, agent.source), format!("/agents edit {}", agent.name))).collect();
                if self.can_edit_documents(client) {
                    choices.push(choice("Create a subagent", "/agents new"));
                }
                if agents.iter().any(|agent| agent.skipped_untrusted) && self.can_trust_extensions(client) {
                    choices.push(choice("Review project trust", "/trust"));
                }
                return Ok(panel(privacy::masked(&agents_report(&agents)), choices));
            }
            "new" if name.is_empty() => return Ok(json!({"text":"Type the subagent's name after /agents new.","draft":"/agents new "})),
            "new" if self.session_path.is_none() => return Err(UNSAVED.into()),
            "new" if !self.can_edit_documents(client) => return Err("Creating subagents is unavailable for this window or permission mode.".into()),
            "new" => {
                // A name another folder already defines opens that definition: a new file would never load.
                let clean = crate::agent::agents::clean_name(name);
                match agents.iter().find(|agent| !agent.skipped_untrusted && agent.name.eq_ignore_ascii_case(&clean)) {
                    Some(agent) => Entry::agent(&agent.path),
                    None => Entry::agent(&crate::agent::agents::create_template(&self.home, name)?),
                }
            }
            "edit" => {
                let agent = agents.iter().filter(|agent| agent.name.eq_ignore_ascii_case(name)).min_by_key(|agent| agent.skipped_untrusted);
                Entry::agent(&agent.ok_or_else(|| format!("No custom agent named `{}`.", privacy::masked(name)))?.path)
            }
            _ => return Err("Usage: /agents [new <name> | edit <name>]".into()),
        };
        let back = choice("Back to subagents", "/agents");
        match entry.open(self)? {
            Opened::File(edit) => Ok(self.edit_document(client, edit, back)),
            Opened::Folder(_) => Err("Choose a subagent from /agents.".into()),
        }
    }

    pub(super) fn save_window_memory(&mut self, client: u64, control: &Value) -> Result<Value, String> {
        let expired = "That document expired. Reopen it before saving.";
        let ticket = control["ticket"].as_u64().ok_or(expired)?;
        if !self.window_sessions.documents.get(&client).is_some_and(|(id, _)| *id == ticket) {
            return Err(expired.into());
        }
        let Some((_, View::Edit(edit))) = self.window_sessions.documents.remove(&client) else { return Err(expired.into()) };
        self.check_window_mode(client)?;
        self.ready_for_change()?;
        if !self.can_edit_documents(client) {
            return Err("Editing documents is unavailable for this window or permission mode.".into());
        }
        let text = control["text"].as_str().ok_or("Expected the document text.")?;
        if privacy::sensitive(text) || privacy::mentions_credential(text) {
            return Err("The document may contain credentials. It was not saved.".into());
        }
        let agent = edit.is_agent();
        edit.save(self, text)?;
        if agent {
            // The Agent tool reads the definitions from disk when it starts a subagent.
            return Ok(json!({"text":"Saved the subagent."}));
        }
        self.commands.send(Command::ReloadInstructions(Box::new(self.settings.clone()))).map_err(|_| "Saved, but the session ended before instructions could be reloaded.")?;
        Ok(json!({"text":"Saved the memory document."}))
    }
}
