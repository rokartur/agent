//! A summary only. The editor on this device owns the URL, credentials and environment variables.
use super::{MODELS, files, settings_path, visible};
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

// cli/src/api/models.rs PRESETS. Only names are needed to distinguish a preset from a missing URL.
const PRESETS: &[&str] = &[
    "openai",
    "groq",
    "cerebras",
    "mistral",
    "xai",
    "meta",
    "deepseek",
    "together",
    "fireworks",
    "deepinfra",
    "novita",
    "perplexity",
    "huggingface",
    "nvidia",
    "baseten",
    "nebius",
    "scaleway",
    "stackit",
    "chutes",
    "cortecs",
    "fpt",
    "firmware",
    "302ai",
    "conifer",
    "celeris",
    "orcarouter",
    "vercel-ai-gateway",
    "opencode",
    "opencode-go",
    "moonshotai",
    "moonshotai-cn",
    "kimi-coding",
    "zai",
    "zai-coding-cn",
    "minimax",
    "minimax-cn",
    "alibaba-coding-plan",
    "qwen-token-plan",
    "xiaomi",
    "ant-ling",
    "ollama",
    "lmstudio",
];

#[derive(Serialize, specta::Type)]
pub(super) struct CliCustomProviders {
    providers: Vec<CliCustomProvider>,
    hidden: bool,
}

#[derive(Serialize, specta::Type)]
struct CliCustomProvider {
    name: String,
    api: String,
    discover: bool,
    models: Vec<CliCustomModel>,
}

#[derive(Serialize, specta::Type)]
struct CliCustomModel {
    id: String,
    context_window: String,
    max_tokens: String,
}

pub(super) fn read(settings: &Value) -> CliCustomProviders {
    let mut hidden = false;
    let mut providers = Vec::new();
    for row in settings["custom_providers"].as_array().into_iter().flatten() {
        let name = row["name"].as_str().unwrap_or_default();
        let missing = match row["base_url"].as_str() {
            Some(url) => url.is_empty(),
            None => !PRESETS.contains(&name),
        };
        if name.trim().is_empty() || name.contains('/') || MODELS.contains(&name) || !visible(name) || missing {
            hidden = true;
            continue;
        }
        let api = match row["api"].as_str() {
            Some("anthropic") => "anthropic",
            Some("responses") => "responses",
            None if matches!(name, "openai" | "meta") => "responses",
            _ => "openai",
        };
        let mut models = Vec::new();
        let mut discover = true;
        for model in row["models"].as_array().into_iter().flatten() {
            let Some(id) = model["id"].as_str() else {
                hidden = true;
                continue;
            };
            discover = false;
            if id.trim().is_empty() || !visible(id) {
                hidden = true;
                continue;
            }
            models.push(CliCustomModel {
                id: id.into(),
                context_window: model["context_window"].as_u64().unwrap_or(32768).to_string(),
                max_tokens: model["max_tokens"].as_u64().unwrap_or(16384).to_string(),
            });
        }
        providers.push(CliCustomProvider { name: name.into(), api: api.into(), models, discover });
    }
    CliCustomProviders { providers, hidden }
}

/// Fixed destination only, so the window cannot request any other local file.
pub(super) fn editable_path(home: &Path) -> Result<PathBuf, String> {
    let path = settings_path(home);
    files::locked(&path, || match std::fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() => Ok(()),
        Ok(_) => Err("Open the CLI settings in your editor. The settings path is not a regular file.".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => files::write(&path, files::Kind::Private, "{}\n"),
        Err(e) => Err(e.to_string()),
    })?;
    Ok(path)
}
