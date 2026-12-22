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

/// Fixed destination only, so the webview cannot request any other local file.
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn cli_custom_summary_omits_urls_keys_and_invalid_providers() {
        let rows = read(&json!({"custom_providers":[
            {"name":"openai"},
            {"name":"local","base_url":"https://private.example.test","api_key_env":"PRIVATE_KEY","models":[{"id":"small"}]},
            {"name":"messages","base_url":"http://127.0.0.1","api":"anthropic","models":[{"id":"large","max_tokens":9000,"context_window":100000}]},
            {"name":"anthropic","base_url":"http://local"},
            {"name":"openai-codex","base_url":"http://local"},
            {"name":"openrouter","base_url":"http://local"},
            {"name":"bad/name","base_url":"http://local"},
            {"name":"no-url"}
        ]}));
        assert!(rows.hidden);
        assert_eq!(rows.providers.len(), 3);
        assert!(rows.providers[0].discover);
        assert_eq!(rows.providers[0].api, "responses");
        assert_eq!(rows.providers[1].api, "openai");
        assert_eq!(rows.providers[2].api, "anthropic");
        let small = &rows.providers[1].models[0];
        let large = &rows.providers[2].models[0];
        assert_eq!((&*small.context_window, &*small.max_tokens), ("32768", "16384"));
        assert_eq!((&*large.context_window, &*large.max_tokens), ("100000", "9000"));
        assert!(!serde_json::to_string(&rows).unwrap().to_lowercase().contains("private"));
    }

    #[test]
    fn cli_custom_editor_creates_a_missing_file_and_preserves_every_existing_byte() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let path = editable_path(home).unwrap();
        assert_eq!(path, home.join(".agents/settings.json"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}\n");
        std::fs::write(&path, "{ broken").unwrap();
        assert_eq!(std::fs::read_to_string(editable_path(home).unwrap()).unwrap(), "{ broken");
        #[cfg(unix)]
        {
            std::fs::remove_file(&path).unwrap();
            std::os::unix::fs::symlink("elsewhere", &path).unwrap();
            assert!(editable_path(home).is_err());
        }
    }
}
