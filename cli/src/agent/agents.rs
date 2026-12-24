//! Custom subagent definitions loaded from Markdown files in `.agents/agents/*.md`,
//! `~/.agents/agents/*.md`, `.claude/agents/*.md`, and `~/.claude/agents/*.md`.

use std::path::{Path, PathBuf};

use crate::api::models::Model;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomAgent {
    pub name: String,
    pub description: String,
    pub tools: Option<Vec<String>>,
    pub model: Option<String>,
    pub color: Option<String>,
    pub prompt: String,
    pub source: &'static str,
    pub path: PathBuf,
    pub skipped_untrusted: bool,
}

/// Loads custom subagent definitions from global and project `.agents/agents` and `.claude/agents`.
/// Untrusted project definitions are returned with `skipped_untrusted = true` so `/agents` can list them.
pub fn load(home: &Path, cwd: &Path, trusted: bool, conflict_priority: &str) -> Vec<CustomAgent> {
    let project = super::prompt::project_root(cwd);
    let dirs: Vec<(PathBuf, &'static str, bool)> = if conflict_priority == "claude" {
        vec![
            (home.join(".agents/agents"), "global", false),
            (home.join(".claude/agents"), "claude-global", false),
            (project.join(".agents/agents"), "project", !trusted),
            (project.join(".claude/agents"), "claude-project", !trusted),
        ]
    } else {
        vec![
            (home.join(".claude/agents"), "claude-global", false),
            (home.join(".agents/agents"), "global", false),
            (project.join(".claude/agents"), "claude-project", !trusted),
            (project.join(".agents/agents"), "project", !trusted),
        ]
    };

    let mut agents: Vec<CustomAgent> = Vec::new();
    for (dir, source, skipped_untrusted) in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut paths: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("md"))).collect();
        paths.sort();
        for path in paths {
            let Ok(raw) = std::fs::read_to_string(&path) else { continue };
            let fallback_name = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
            let Some(agent) = parse_definition(&raw, &fallback_name, source, path, skipped_untrusted) else { continue };
            if !skipped_untrusted {
                // Later sources win on case-insensitive name clashes.
                if let Some(pos) = agents.iter().position(|existing| !existing.skipped_untrusted && existing.name.eq_ignore_ascii_case(&agent.name)) {
                    agents[pos] = agent;
                    continue;
                }
            }
            agents.push(agent);
        }
    }
    agents.sort_by_key(|a| a.name.to_ascii_lowercase());
    agents
}

/// Parses a Markdown agent file with optional `---` YAML frontmatter (LF or CRLF).
pub fn parse_definition(raw: &str, fallback_name: &str, source: &'static str, path: PathBuf, skipped_untrusted: bool) -> Option<CustomAgent> {
    let text = raw.replace("\r\n", "\n");
    let (frontmatter, body) = split_frontmatter(&text);
    let mut name = fallback_name.to_string();
    let mut description = String::new();
    let mut tools: Option<Vec<String>> = None;
    let mut model: Option<String> = None;
    let mut color: Option<String> = None;

    if let Some(fm) = frontmatter {
        let mut in_tools_list = false;
        for line in fm.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if in_tools_list {
                if let Some(item) = trimmed.strip_prefix("- ") {
                    tools.get_or_insert_with(Vec::new).push(unquote(item));
                    continue;
                }
                in_tools_list = false;
            }
            let Some((k, v)) = trimmed.split_once(':') else { continue };
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            match key.as_str() {
                "name" if !val.is_empty() => name = unquote(val),
                "description" => description = unquote(val),
                "model" if !val.is_empty() => model = Some(unquote(val)),
                "color" if !val.is_empty() => color = Some(unquote(val)),
                "tools" => {
                    if val.is_empty() {
                        in_tools_list = true;
                    } else {
                        let list: Vec<String> = val.trim_matches(['[', ']']).split(',').map(unquote).filter(|s| !s.is_empty()).collect();
                        if !list.is_empty() {
                            tools = Some(list);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if name.trim().is_empty() {
        return None;
    }
    Some(CustomAgent { name, description, tools, model, color, prompt: body.trim().to_string(), source, path, skipped_untrusted })
}

fn split_frontmatter(text: &str) -> (Option<&str>, &str) {
    let Some(after_open) = text.strip_prefix("---\n") else { return (None, text) };
    if let Some(end) = after_open.find("\n---\n") {
        (Some(&after_open[..end]), &after_open[end + 5..])
    } else if let Some(fm) = after_open.strip_suffix("\n---") {
        (Some(fm), "")
    } else {
        (None, text)
    }
}

fn unquote(val: &str) -> String {
    val.trim().trim_matches(['"', '\'']).to_string()
}

/// Resolves `inherit`, exact model ids, or Claude-style aliases (`haiku`, `sonnet`, `opus`) against `catalog`.
pub fn resolve_model_alias(spec: &str, catalog: &[Model], default_model: &str) -> Option<String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("inherit") {
        return Some(default_model.to_string());
    }
    if catalog.iter().any(|m| m.id == trimmed) {
        return Some(trimmed.to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    if matches!(lower.as_str(), "haiku" | "sonnet" | "opus") {
        // Prefer Anthropic models first, then any provider containing the alias.
        if let Some(m) = catalog.iter().find(|m| m.provider == "anthropic" && m.id.to_ascii_lowercase().contains(&lower)) {
            return Some(m.id.clone());
        }
        if let Some(m) = catalog.iter().find(|m| m.id.to_ascii_lowercase().contains(&lower)) {
            return Some(m.id.clone());
        }
    }
    None
}

/// The file name a new definition gets.
pub fn clean_name(name: &str) -> String {
    name.trim().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect()
}

/// Creates a starter `~/.agents/agents/<name>.md` definition file.
pub fn create_template(home: &Path, name: &str) -> Result<PathBuf, String> {
    let clean = clean_name(name);
    if clean.is_empty() {
        return Err("Agent name must contain letters, digits, '-' or '_'.".into());
    }
    let dir = home.join(".agents/agents");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    let path = dir.join(format!("{clean}.md"));
    if !path.exists() {
        let content = format!("---\nname: {clean}\ndescription: Describe when the main agent should delegate to {clean}\ntools: Read, Grep\nmodel: inherit\n---\n\nYou are the {clean} subagent.\n");
        std::fs::write(&path, content).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_claude_and_agents_definitions_with_crlf_and_trust_rules() {
        let dir = std::env::temp_dir().join(format!("agent-custom-subagents-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let home = dir.join("home");
        let repo = dir.join("repo");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(repo.join(".claude/agents")).unwrap();
        std::fs::create_dir_all(home.join(".agents/agents")).unwrap();

        std::fs::write(
            repo.join(".claude/agents/reviewer.md"),
            "---\r\nname: reviewer\r\ndescription: Code review specialist\r\ntools: Read, Grep\r\nmodel: haiku\r\n---\r\n\r\nReview diffs carefully.\r\n",
        )
        .unwrap();
        std::fs::write(home.join(".agents/agents/helper.md"), "---\nname: helper\ndescription: General helper\nmodel: inherit\n---\nHelp out.\n").unwrap();

        // Untrusted project: reviewer is listed as skipped_untrusted, helper is active.
        let untrusted = load(&home, &repo, false, "agents");
        assert_eq!(untrusted.len(), 2);
        let rev = untrusted.iter().find(|a| a.name == "reviewer").unwrap();
        assert!(rev.skipped_untrusted);
        assert_eq!(rev.tools.as_deref(), Some(&["Read".to_string(), "Grep".to_string()][..]));
        assert_eq!(rev.model.as_deref(), Some("haiku"));
        assert_eq!(rev.prompt, "Review diffs carefully.");

        // Trusted project: reviewer is active.
        let trusted = load(&home, &repo, true, "agents");
        assert!(!trusted.iter().find(|a| a.name == "reviewer").unwrap().skipped_untrusted);

        // Model alias resolution.
        let make_model = |id: &str, name: &str| Model {
            id: id.into(),
            name: name.into(),
            provider: "anthropic".into(),
            context_window: 200_000,
            max_tokens: 8192,
            accounts: Vec::new(),
            price: None,
            async_tools: false,
            efforts: Vec::new(),
            default_effort: None,
        };
        let catalog = vec![make_model("anthropic/claude-haiku-4-5", "Haiku"), make_model("anthropic/claude-sonnet-4-6", "Sonnet")];
        assert_eq!(resolve_model_alias("haiku", &catalog, "anthropic/claude-sonnet-4-6").as_deref(), Some("anthropic/claude-haiku-4-5"));
        assert_eq!(resolve_model_alias("inherit", &catalog, "anthropic/claude-sonnet-4-6").as_deref(), Some("anthropic/claude-sonnet-4-6"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
