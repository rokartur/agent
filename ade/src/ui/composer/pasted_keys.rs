//! API keys in a paste, by their formats: the composer offers to save them instead of sending them
//! (`pasted-keys.ts`, `pasted_keys.rs` of the host).

use std::sync::LazyLock;

use onig::Regex;

use super::tokens::regex;

static PUBLIC: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\A(?:(?:NEXT|NUXT|EXPO)_PUBLIC|PUBLIC|VITE|REACT_APP|VUE_APP|GATSBY|STORYBOOK)_"));
static ASSIGNMENT: LazyLock<Regex> = LazyLock::new(|| regex(r#"\A(?:export\s+)?([A-Za-z_][A-Za-z0-9_]{0,63})\s*=\s*(["']?)([^\s"'#]+)\2(?:\s*#.*)?\z"#));
static VALUE: LazyLock<Regex> = LazyLock::new(|| regex(r"\A[A-Za-z0-9_.\-]{24,512}\z"));
static SAVED: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)[\\/]secrets[\\/]files[\\/][a-f0-9]{32}(?![a-z0-9])"));
static FORMATS: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
    [
        ("sk-or-v1-", "OPENROUTER_API_KEY"),
        ("sk-ant-oat", "CLAUDE_CODE_OAUTH_TOKEN"),
        ("sk-ant-", "ANTHROPIC_API_KEY"),
        ("sk-", "OPENAI_API_KEY"),
        ("(?:gh[pousr]_|github_pat_)(?=.*[a-z])(?=.*[A-Z]{2})(?=.*[0-9])", "GITHUB_TOKEN"),
        ("AIza", "GOOGLE_API_KEY"),
        ("gsk_", "GROQ_API_KEY"),
        ("xai-", "XAI_API_KEY"),
        ("hf_", "HF_TOKEN"),
        ("pplx-", "PERPLEXITY_API_KEY"),
        ("r8_", "REPLICATE_API_TOKEN"),
        ("[sr]k_(?:test|live)_", "STRIPE_SECRET_KEY"),
        ("npm_", "NPM_TOKEN"),
        ("lin_api_", "LINEAR_API_KEY"),
        (r"SG\.", "SENDGRID_API_KEY"),
        ("xox[baprs]-", "SLACK_TOKEN"),
    ]
    .map(|(format, name)| (regex(&format!(r"\A{format}")), name))
    .into()
});

/// No `Debug`: the value must never reach a log.
#[derive(Clone, PartialEq)]
pub struct PastedKey {
    pub name: String,
    pub value: String,
    /// The line it was pasted as.
    pub original: String,
}

/// The keys of a paste, and the rest of its lines.
pub fn split_keys(text: &str) -> (Vec<PastedKey>, String) {
    let (mut keys, mut plain) = (Vec::new(), Vec::new());
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    for original in text.split('\n') {
        let line = original.trim();
        let assigned = if line.len() <= 512 { ASSIGNMENT.captures(line) } else { None };
        let name = assigned.as_ref().and_then(|line| line.at(1));
        let value = assigned.as_ref().and_then(|line| line.at(3)).unwrap_or(line);
        let secret = VALUE.find(value).is_some() && name.is_none_or(|name| PUBLIC.find(name).is_none());
        match FORMATS.iter().find(|(format, _)| secret && format.find(value).is_some()) {
            Some((_, own)) => keys.push(PastedKey { name: name.unwrap_or(own).into(), value: value.into(), original: original.into() }),
            None => plain.push(original),
        }
    }
    (keys, plain.join("\n"))
}

/// Whether `text` points at a file of the host's saved keys, which only the computer that saved the key has.
pub fn names_saved_key(text: &str) -> bool {
    SAVED.find(text).is_some()
}
