use super::*;
use crate::agent::{memory::Directories, prompt};
use crate::settings::ContextSource;
use std::{fs, io};

pub(super) mod window;

enum Target {
    Toggle,
    Sources,
    Source(prompt::Source),
    File(PathBuf),
    Folder(PathBuf),
}

struct Page {
    title: String,
    entries: Vec<(String, Target)>,
    index: usize,
}

impl Page {
    fn root(home: &Path, project: &Path, source: ContextSource, external_imports: bool) -> Self {
        let mut entries = vec![("Auto-memory".into(), Target::Toggle)];
        for (label, dir, global) in [("User instructions", home.join(".agents"), true), ("Project instructions", project.to_owned(), false)] {
            if source.agents() {
                let path = prompt::CONTEXT_FILES.iter().map(|name| dir.join(name)).find(|path| path.is_file()).unwrap_or_else(|| dir.join("AGENTS.md"));
                push_instructions(&mut entries, label, path, if global { home } else { project }, global || external_imports);
                if global {
                    let append = dir.join("APPEND_SYSTEM.md");
                    if append.is_file() {
                        entries.push(("User append prompt".into(), Target::File(append)));
                    }
                } else {
                    let override_file = dir.join("AGENTS.override.md");
                    if override_file.is_file() && !entries.iter().any(|(_, t)| matches!(t, Target::File(p) if p == &override_file)) {
                        push_instructions(&mut entries, "Project override", override_file, project, external_imports);
                    }
                }
            }
            if source.claude() {
                if global {
                    push_instructions(&mut entries, label, home.join(".claude/CLAUDE.md"), home, true);
                    for rule in prompt::rules::files(&home.join(".claude/rules")) {
                        push_instructions(&mut entries, "User rule", rule, home, true);
                    }
                } else {
                    let root = project.join("CLAUDE.md");
                    let nested = project.join(".claude/CLAUDE.md");
                    if root.is_file() || !nested.is_file() {
                        push_instructions(&mut entries, label, root, project, external_imports);
                    }
                    if nested.is_file() {
                        push_instructions(&mut entries, label, nested, project, external_imports);
                    }
                    for rule in prompt::rules::files(&project.join(".claude/rules")) {
                        push_instructions(&mut entries, "Project rule", rule, project, external_imports);
                    }
                    let local = project.join("CLAUDE.local.md");
                    if local.is_file() {
                        push_instructions(&mut entries, "Local instructions", local, project, external_imports);
                    }
                }
            }
        }
        let dirs = Directories::new(home, project);
        let mut seen = HashSet::new();
        for (scope, path) in dirs.active(source) {
            if seen.insert(path) {
                entries.push((format!("{scope} memory folder"), Target::Folder(path.to_owned())));
            }
        }
        entries.push(("Instruction sources".into(), Target::Sources));
        Self { title: "Memory".into(), entries, index: 0 }
    }

    fn folder(path: &Path, memory_root: bool) -> io::Result<Self> {
        let mut entries = Vec::new();
        match fs::read_dir(path) {
            Ok(dir) => {
                for entry in dir {
                    let entry = entry?;
                    let kind = entry.file_type()?;
                    let path = entry.path();
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if kind.is_dir() {
                        entries.push((format!("{name}/"), Target::Folder(path)));
                    } else if kind.is_file() && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("md")) {
                        entries.push((name, Target::File(path)));
                    }
                }
            }
            Err(e) if memory_root && e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        if memory_root && !entries.iter().any(|(name, _)| name == "MEMORY.md") && !path.join("MEMORY.md").exists() {
            entries.push(("MEMORY.md".into(), Target::File(path.join("MEMORY.md"))));
        }
        entries.sort_by(|(a, _), (b, _)| (a != "MEMORY.md", a).cmp(&(b != "MEMORY.md", b)));
        Ok(Self { title: path.display().to_string(), entries, index: 0 })
    }
}

fn push_instructions(entries: &mut Vec<(String, Target)>, label: &str, path: PathBuf, scope: &Path, any_file: bool) {
    let imported = prompt::imported(&path, scope, any_file);
    entries.push((label.into(), Target::File(path)));
    for (i, (path, depth, token)) in imported.iter().enumerate() {
        let mut branch = String::new();
        for level in 1..=*depth {
            let more = has_later_sibling(&imported[i + 1..], level);
            branch.push_str(match (level == *depth, more) {
                (true, true) => "├─ ",
                (true, false) => "└─ ",
                (false, true) => "│  ",
                (false, false) => "   ",
            });
        }
        entries.push((format!("{branch}{token}"), Target::File(path.clone())));
    }
}

/// Whether another import at `level` follows before the tree climbs above it.
fn has_later_sibling(rest: &[(PathBuf, usize, String)], level: usize) -> bool {
    for (_, depth, _) in rest {
        if *depth < level {
            return false;
        }
        if *depth == level {
            return true;
        }
    }
    false
}

struct Document {
    path: PathBuf,
    original: Option<String>,
    crlf: bool,
    input: Editor,
}

impl Document {
    fn read(path: &Path) -> io::Result<Option<String>> {
        match fs::metadata(path) {
            Ok(meta) if meta.is_file() => fs::read_to_string(path).map(Some),
            Ok(_) => Err(io::Error::other("Expected a text file")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn open(path: &Path) -> io::Result<Self> {
        let original = Self::read(path)?;
        let text = original.as_deref().unwrap_or_default();
        let crlf = text.contains("\r\n") && text.split_inclusive('\n').all(|line| !line.ends_with('\n') || line.ends_with("\r\n"));
        let input = if crlf { Editor::document(&text.replace("\r\n", "\n")) } else { Editor::document(text) };
        Ok(Self { path: path.into(), original, crlf, input })
    }

    fn save(&self) -> Result<(), String> {
        if Self::read(&self.path).map_err(|e| e.to_string())? != self.original {
            return Err("File changed on disk. Reopen it before saving.".into());
        }
        let mut content = self.input.text();
        if self.crlf {
            content = content.replace('\n', "\r\n");
        }
        if self.original.as_deref() == Some(&content) {
            return Ok(());
        }
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        crate::tools::hashline::replace_file(&self.path, content.as_bytes())
    }

    fn render(&self, width: usize, height: usize) -> Vec<Line> {
        let mut lines = vec![vec![span(self.path.display().to_string(), BRIGHT.bold())]];
        lines.extend(self.input.document_rows(width, height.saturating_sub(6).clamp(1, PANEL_ROWS)));
        lines.extend(list::hints("ctrl+s save     esc cancel", width));
        lines
    }
}

pub(super) struct MemoryPanel {
    pages: Vec<Page>,
    document: Option<Document>,
    error: Option<String>,
}

impl MemoryPanel {
    pub(super) fn paste(&mut self, text: &str) {
        if let Some(doc) = &mut self.document {
            doc.input.insert(text);
        }
    }

    pub(super) fn render(&self, enabled: bool, home: &Path, project: &Path, width: usize, height: usize) -> Vec<Line> {
        let mut lines = match &self.document {
            Some(doc) => doc.render(width, height),
            None => self.menu(enabled, home, project, width),
        };
        if let Some(error) = &self.error {
            lines.extend(wrap(&[span(error, BRIGHT)], width, &Vec::new()));
        }
        lines
    }

    fn menu(&self, enabled: bool, home: &Path, project: &Path, width: usize) -> Vec<Line> {
        let page = self.pages.last().unwrap();
        let rows: Vec<_> = page
            .entries
            .iter()
            .map(|(label, target)| {
                let right = match target {
                    Target::Toggle => vec![span(if enabled { "on" } else { "off" }, BRIGHT)],
                    Target::File(path) | Target::Folder(path) if self.pages.len() == 1 => {
                        let shown = display_memory_path(path, home, project);
                        let size =
                            matches!(target, Target::File(_)).then(|| fs::metadata(path).ok().filter(|m| m.is_file()).map(|m| format!("  {}", format_bytes(m.len())))).flatten().unwrap_or_default();
                        vec![span(format!("{shown}{size}"), MUTED)]
                    }
                    Target::File(path) => {
                        let size = fs::metadata(path).ok().filter(|m| m.is_file()).map(|m| format_bytes(m.len())).unwrap_or_default();
                        if size.is_empty() { Vec::new() } else { vec![span(size, MUTED)] }
                    }
                    _ => Vec::new(),
                };
                list::Row { left: label.clone(), right }
            })
            .collect();
        let sources = matches!(page.entries.first(), Some((_, Target::Source(_))));
        let hint = if sources { "↑↓ inspect     esc back" } else { "↑↓ navigate     enter open     e edit in $EDITOR     esc back" };
        let mut lines = list::List { title: page.title.clone(), tabs: &[], tab: 0, search: None, rows: &rows, selected: page.index, empty: "No files", hint }.render(width, PANEL_ROWS);
        if let Some((_, Target::Source(row))) = page.entries.get(page.index) {
            let detail = if let Some(parent) = &row.parent { format!("{} → {}", parent.display(), row.path.display()) } else { row.path.display().to_string() };
            lines.extend(wrap(&[span(detail, PLAIN)], width, &Vec::new()));
            if row.status == prompt::SourceStatus::Pending {
                lines.push(vec![span("a  allow this import in this workspace until exit", WARN)]);
            }
        }
        lines
    }
}

fn display_memory_path(path: &Path, home: &Path, project: &Path) -> String {
    if let Ok(local) = path.strip_prefix(project) {
        return Path::new(".").join(local).display().to_string();
    }
    if let Ok(local) = path.strip_prefix(home) {
        let prefix = if cfg!(windows) { "%USERPROFILE%" } else { "~" };
        return Path::new(prefix).join(local).display().to_string();
    }
    path.display().to_string()
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 { format!("{:.1} KB", bytes as f64 / 1024.0) } else { format!("{bytes} B") }
}

impl App {
    pub(super) fn open_memory(&mut self) {
        let page = Page::root(&self.home, &prompt::project_root(&self.cwd), self.settings.context_source, self.settings.imports_external(&self.cwd));
        self.panel = Some(Panel::Memory(Box::new(MemoryPanel { pages: vec![page], document: None, error: None })));
    }

    pub(super) fn memory_key(&mut self, key: KeyEvent) {
        let Some(Panel::Memory(panel)) = &mut self.panel else { return };
        panel.error = None;
        if let Some(doc) = &mut panel.document {
            match key.code {
                KeyCode::Esc => panel.document = None,
                KeyCode::Char('s') if key.modifiers.contains(KeyModifiers::CONTROL) => match doc.save() {
                    Ok(()) => {
                        panel.document = None;
                        let _ = self.commands.send(Command::ReloadInstructions(Box::new(self.settings.clone())));
                    }
                    Err(e) => panel.error = Some(e),
                },
                KeyCode::Up => doc.input.up(self.layout.width),
                KeyCode::Down => doc.input.down(self.layout.width),
                KeyCode::Enter => doc.input.newline(),
                _ => {
                    doc.input.edit_key(key);
                }
            }
            return;
        }
        let root = panel.pages.len() == 1;
        let page = panel.pages.last_mut().unwrap();
        match key.code {
            KeyCode::Esc if root => self.panel = None,
            KeyCode::Esc => {
                panel.pages.pop();
            }
            KeyCode::Up => page.index = page.index.saturating_sub(1),
            KeyCode::Down => page.index = (page.index + 1).min(page.entries.len().saturating_sub(1)),
            KeyCode::Char('e') | KeyCode::Char('g') if key.code == KeyCode::Char('e') || key.modifiers.contains(KeyModifiers::CONTROL) => {
                if let Some(Target::File(path)) = page.entries.get(page.index).map(|(_, target)| target) {
                    let path = path.display().to_string();
                    self.ask_terminal(json!({"edit": {"path": path}}));
                }
            }
            KeyCode::Char('a') => {
                if let Some((_, Target::Source(row))) = page.entries.get(page.index)
                    && self.instructions.lock().unwrap().approve(row)
                {
                    let _ = self.commands.send(Command::ReloadInstructions(Box::new(self.settings.clone())));
                    self.panel = None;
                }
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                match page.entries.get(page.index).map(|(_, target)| target) {
                    Some(Target::Sources) => {
                        let trace = self.instructions.lock().unwrap();
                        let mut entries: Vec<_> = trace
                            .sources
                            .iter()
                            .chain(&trace.nested)
                            .map(|row| {
                                let name = row.path.file_name().unwrap_or_default().to_string_lossy();
                                (format!("{}{}  {name}", "  ".repeat(row.depth), row.status.label()), Target::Source(row.clone()))
                            })
                            .collect();
                        entries.extend(trace.available.iter().map(|(name, path)| {
                            (format!("available  {name}"), Target::Source(prompt::Source { path: path.clone(), parent: None, depth: 0, status: prompt::SourceStatus::Available }))
                        }));
                        panel.pages.push(Page { title: "Instruction sources".into(), entries, index: 0 });
                    }
                    Some(Target::Toggle) => self.update_settings(|s| s.memory_mode = !s.memory_mode),
                    Some(Target::File(path)) if key.code == KeyCode::Enter => match Document::open(path) {
                        Ok(doc) => panel.document = Some(doc),
                        Err(e) => {
                            panel.error = Some(format!("Cannot open {}: {e}", path.display()));
                        }
                    },
                    Some(Target::Folder(path)) if key.code == KeyCode::Enter => match Page::folder(path, root) {
                        Ok(page) => panel.pages.push(page),
                        Err(e) => {
                            panel.error = Some(format!("Cannot open {}: {e}", path.display()));
                        }
                    },
                    _ => {}
                }
            }
            _ => {}
        }
    }
}
