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

#[cfg(test)]
mod tests {
    use super::*;

    // Built at run time, so no scanner takes the source for a leaked key.
    fn key(prefix: &str) -> String {
        format!("{prefix}{}", "aB3dE6GH9jK2mN5pQ8sT")
    }

    fn names(text: &str) -> Vec<String> {
        split_keys(text).0.into_iter().map(|key| key.name).collect()
    }

    #[test]
    fn a_key_is_known_by_its_format_and_takes_the_name_it_is_assigned_to() {
        assert_eq!(names(&key("sk-ant-api03-")), ["ANTHROPIC_API_KEY"]);
        assert_eq!(names(&key("sk-or-v1-")), ["OPENROUTER_API_KEY"]);
        assert_eq!(names(&key("sk-proj-")), ["OPENAI_API_KEY"]);
        assert_eq!(names(&key("ghp_")), ["GITHUB_TOKEN"]);
        assert_eq!(names(&format!("export MY_KEY=\"{}\" # mine", key("sk-proj-"))), ["MY_KEY"]);
    }

    #[test]
    fn the_other_lines_stay_as_they_were() {
        let secret = key("gsk_live");
        let (keys, plain) = split_keys(&format!("before\r\n  {secret}\r\nafter"));
        assert!(keys[0].value == secret && keys[0].original == format!("  {secret}"));
        assert_eq!(plain, "before\nafter");
    }

    #[test]
    fn a_short_text_a_public_variable_and_prose_are_no_keys() {
        for text in ["sk-short".to_string(), format!("NEXT_PUBLIC_KEY={}", key("sk-proj-")), format!("use {} please", key("sk-proj-")), "ghp_alllowercaseletters1234".into()] {
            assert!(names(&text).is_empty(), "{text}");
        }
    }

    #[test]
    fn a_saved_key_is_a_file_of_the_store() {
        let id = "0123456789abcdef0123456789abcdef";
        assert!(names_saved_key(&format!("read /home/x/.agents/secrets/files/{id} now")));
        assert!(!names_saved_key(&format!("read /secrets/files/{id}f")) && !names_saved_key("secrets/files"));
    }
}
