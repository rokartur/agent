//! Host-selected entries for the window's private memory editor. A client chooses by ticket, never by
//! path. Resolve the same roots as the terminal again before each read or write. `/agents` opens the user's
//! subagent definitions through the same checks.

use super::*;
use crate::agent::permissions::{self, Verdict};
use std::path::Component;

pub(in crate::tui) const MAX_BYTES: u64 = 1024 * 1024;
const UNSAFE_PATH: &str = "This file is unavailable. Reopen /memory or /agents and choose a regular file.";

#[derive(Clone)]
pub(in crate::tui) struct Entry {
    root: PathBuf,
    path: PathBuf,
    folder: bool,
    /// A subagent definition from `/agents`, not a memory entry.
    agent: bool,
}

pub(in crate::tui) struct Edit {
    entry: Entry,
    document: Document,
}

pub(in crate::tui) enum Opened {
    Folder(Vec<(String, Entry)>),
    File(Box<Edit>),
}

pub(in crate::tui) fn allows(app: &App, path: &Path, tool: &str) -> bool {
    let subjects = permissions::subjects(tool, &json!({"file_path":path.to_string_lossy()}), &[path.to_path_buf()], &app.cwd);
    !matches!(permissions::verdict(&app.settings.permissions, tool, &subjects, &app.cwd), Some(Verdict::Deny(_)))
}

impl Entry {
    fn entries(page: Page, root: Option<&Path>) -> Vec<(String, Self)> {
        page.entries
            .into_iter()
            .filter_map(|(name, target)| {
                let (path, folder) = match target {
                    Target::File(path) => (path, false),
                    Target::Folder(path) => (path, true),
                    _ => return None,
                };
                path.to_str()?;
                let root = root.unwrap_or(&path).to_path_buf();
                Some((name, Self { root, path, folder, agent: false }))
            })
            .collect()
    }

    pub(in crate::tui) fn roots(app: &App) -> Vec<(String, Self)> {
        // An `external_imports` answer lets the model read those files, not a window open or edit them.
        Self::entries(Page::root(&app.home, &prompt::project_root(&app.cwd), app.settings.context_source, false), None)
    }

    pub(in crate::tui) fn agent(path: &Path) -> Self {
        let path = crate::process::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        Self { root: path.clone(), path, folder: false, agent: true }
    }

    pub(in crate::tui) fn path(&self) -> &Path {
        &self.path
    }

    /// Whether `/agents` still lists this file. A project's own definitions need its trust, the global ones do not.
    fn offered_agent(&self, app: &App) -> Result<(), String> {
        match app.custom_agents().iter().find(|agent| crate::process::canonicalize(&agent.path).is_ok_and(|path| path == self.path)) {
            Some(agent) if agent.skipped_untrusted => Err("The project is not trusted. Review /trust first.".into()),
            Some(_) => Ok(()),
            None => Err("This subagent is unavailable. Reopen /agents and choose it again.".into()),
        }
    }

    fn offered_memory(&self, app: &App) -> Result<(), String> {
        if !app.settings.trusts(&app.cwd) {
            return Err("The project is not trusted. Review /trust first.".into());
        }
        let offered =
            Self::roots(app).into_iter().any(|(_, entry)| entry.path == self.root && (if entry.folder { self.path.starts_with(&entry.path) } else { self.path == entry.path && !self.folder }));
        if offered { Ok(()) } else { Err(UNSAFE_PATH.into()) }
    }

    fn check(&self, app: &App) -> Result<(), String> {
        if self.agent {
            self.offered_agent(app)?
        } else {
            self.offered_memory(app)?
        }
        let home = crate::process::canonicalize(&app.home).map_err(|_| UNSAFE_PATH)?;
        let project = prompt::project_root(&app.cwd);
        // The user can keep the global configuration outside HOME and link it in.
        let config = [".agents", ".claude"].map(|name| crate::process::canonicalize(home.join(name)).unwrap_or_else(|_| home.join(name)));
        let base = [&project, &home, &app.home, &config[0], &config[1]].into_iter().find(|base| self.path.starts_with(base)).ok_or(UNSAFE_PATH)?;
        let mut current = base.clone();
        for component in self.path.strip_prefix(base).map_err(|_| UNSAFE_PATH)?.components() {
            let Component::Normal(name) = component else { return Err(UNSAFE_PATH.into()) };
            if name.to_string_lossy().contains('\\') {
                return Err(UNSAFE_PATH.into());
            }
            current.push(name);
            let meta = match fs::symlink_metadata(&current) {
                Ok(meta) => meta,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(_) => return Err(UNSAFE_PATH.into()),
            };
            if current != self.path || self.folder {
                if !meta.is_dir() {
                    return Err(UNSAFE_PATH.into());
                }
            } else {
                if !meta.is_file() || meta.len() > MAX_BYTES {
                    return Err("Choose a regular file of at most 1 MiB.".into());
                }
                #[cfg(unix)]
                if std::os::unix::fs::MetadataExt::nlink(&meta) != 1 {
                    return Err(UNSAFE_PATH.into());
                }
            }
        }
        if !self.folder && self.path != self.root && !Directories::new(&app.home, &app.cwd).allows(std::slice::from_ref(&self.path), app.settings.context_source) {
            return Err(UNSAFE_PATH.into());
        }
        if !allows(app, &self.path, "Read") {
            return Err("The session's permission rules forbid reading this entry.".into());
        }
        Ok(())
    }

    pub(in crate::tui) fn open(self, app: &App) -> Result<Opened, String> {
        self.check(app)?;
        if self.folder {
            let page = Page::folder(&self.path, self.path == self.root).map_err(|e| e.to_string())?;
            return Ok(Opened::Folder(Self::entries(page, Some(&self.root))));
        }
        let document = Document::open(&self.path).map_err(|e| e.to_string())?;
        self.check(app)?;
        Ok(Opened::File(Box::new(Edit { entry: self, document })))
    }
}

impl Edit {
    pub(in crate::tui) fn writable(&self, app: &App) -> bool {
        allows(app, &self.entry.path, "Write") && allows(app, &self.entry.path, "Edit") && !fs::symlink_metadata(&self.entry.path).is_ok_and(|meta| meta.permissions().readonly())
    }

    pub(in crate::tui) fn path(&self) -> &Path {
        &self.entry.path
    }

    pub(in crate::tui) fn is_agent(&self) -> bool {
        self.entry.agent
    }

    pub(in crate::tui) fn content(&self) -> String {
        self.document.input.text()
    }

    pub(in crate::tui) fn save(mut self, app: &App, text: &str) -> Result<(), String> {
        let text = text.replace("\r\n", "\n");
        let added = if self.document.crlf { text.bytes().filter(|byte| *byte == b'\n').count() } else { 0 };
        if (text.len() + added) as u64 > MAX_BYTES {
            return Err("Documents are limited to 1 MiB.".into());
        }
        self.entry.check(app)?;
        if !self.writable(app) {
            return Err("This document is read-only.".into());
        }
        self.document.input = Editor::document(&text);
        self.document.save()
    }
}
