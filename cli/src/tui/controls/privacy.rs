use super::*;

/// A tool result and the accompanying internal notes are not a user message.
/// A steer attached to that result is visible, but only its authored words.
pub(crate) fn conversation_text(message: &Value) -> Option<(&str, String)> {
    let role @ ("user" | "assistant") = message["role"].as_str()? else { return None };
    let blocks = message["content"].as_array();
    let text = if let Some(steered) = message["steered"].as_array() {
        steered.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n")
    } else if role == "user" && blocks.into_iter().flatten().any(|block| block["type"] == "tool_result") {
        return None;
    } else if let Some(text) = message["content"].as_str() {
        text.to_owned()
    } else {
        blocks.into_iter().flatten().filter(|block| block["type"] == "text").filter_map(|block| block["text"].as_str()).collect::<Vec<_>>().join("\n")
    };
    Some((role, text))
}

/// A plugin command has no schema for its free-form arguments. Reject credential inputs before
/// invoking the plugin, even if an old client did not know to open the account UI instead.
pub(super) fn plugin_input(name: &str, description: &str, args: &str) -> Result<(), String> {
    if !args.is_empty() && (name == "usagefleet" || credential_field(name) || mentions_credential(description) || mentions_credential(args) || sensitive(args)) {
        return Err("Do not enter credentials in a command. Use the account settings or the plugin's terminal prompt.".into());
    }
    Ok(())
}

/// Plugins can show short values separated from their labels by spaces, with no "=" or ":".
pub(super) fn mentions_credential(text: &str) -> bool {
    let mut previous = "";
    for word in text.split_whitespace() {
        let label = word.split([':', '=']).next().unwrap_or_default().trim_matches(|c: char| !c.is_ascii_alphanumeric());
        if credential_field(label) || previous.eq_ignore_ascii_case("api") && label.eq_ignore_ascii_case("key") {
            return true;
        }
        previous = label;
    }
    false
}

pub(super) fn credential_field(name: &str) -> bool {
    let name = name.trim_matches(|c: char| !c.is_ascii_alphanumeric()).to_ascii_lowercase();
    [
        "apikey",
        "api_key",
        "api-key",
        "accesskey",
        "access_key",
        "access-key",
        "token",
        "password",
        "passwd",
        "passphrase",
        "secret",
        "secretkey",
        "secret_key",
        "secret-key",
        "signature",
        "credential",
        "credentials",
        "authorization",
        "cookie",
        "privatekey",
        "private_key",
        "private-key",
    ]
    .iter()
    .any(|key| name.ends_with(key))
        || matches!(name.as_str(), "auth" | "pwd" | "sig" | "bearer" | "login")
}

fn credential_word(word: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "sk-",
        "sk_live_",
        "sk_test_",
        "rk_live_",
        "rk_test_",
        "whsec_",
        "github_pat_",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "xoxa-",
        "xoxr-",
        "xoxs-",
        "xapp-",
        "AIza",
        "npm_",
        "hf_",
        "uf_",
    ];
    (word.len() > 5 && PREFIXES.iter().any(|prefix| word.starts_with(prefix)))
        || (word.len() == 20 && (word.starts_with("AKIA") || word.starts_with("ASIA")) && word.bytes().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit()))
        || (word.len() > 12 && word.starts_with("eyJ"))
        || (word.len() >= 32 && word.bytes().all(|c| c.is_ascii_alphanumeric()) && word.bytes().any(|c| c.is_ascii_digit()) && word.bytes().any(|c| c.is_ascii_alphabetic()))
}

/// No account files or environment variables are read to decide what may be shown.
pub(super) fn sensitive(text: &str) -> bool {
    if text.contains("PRIVATE KEY-----") || text.contains("ya29.") || text.chars().any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n')) {
        return true;
    }
    let mut previous = "";
    for word in text.split_whitespace() {
        if word.split_once("://").is_some_and(|(_, rest)| rest.split('/').next().is_some_and(|authority| authority.contains('@'))) {
            return true;
        }
        if word.split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-')).any(credential_word) {
            return true;
        }
        if word.split(['&', '?', '{', ',']).any(|pair| pair.split_once([':', '=']).is_some_and(|(key, _)| credential_field(key))) {
            return true;
        }
        if credential_field(previous) && (previous.starts_with('-') || previous.eq_ignore_ascii_case("bearer") || word.len() >= 8 && word.contains(|c: char| !c.is_alphabetic())) {
            return true;
        }
        previous = word;
    }
    false
}

/// Keep the same credential vocabulary for transfers. Ordinary Git object
/// names and checksums are not secret values on their own. Labels such as
/// "token=" must still prevent a transfer even for a hex-only value.
pub(crate) fn transfer_secret(text: &str) -> bool {
    if !sensitive(text) {
        return false;
    }
    let mut cleaned = String::new();
    for word in text.split_inclusive(|c: char| !c.is_ascii_alphanumeric()) {
        let value = word.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
        if matches!(value.len(), 32 | 40 | 64 | 96 | 128) && value.bytes().all(|b| b.is_ascii_hexdigit()) {
            cleaned.push_str("00000000");
            cleaned.push_str(&word[value.len()..]);
        } else {
            cleaned.push_str(word);
        }
    }
    sensitive(&cleaned)
}

/// An opaque or multiline credential may not be safe even in part. Keep unaffected lines of a report.
pub(super) fn masked(text: &str) -> String {
    mask(text, mentions_credential)
}

/// `masked` for sentences the conversation already shows, such as a goal and its evidence: "No deploy credentials here"
/// names a credential and holds none. What `sensitive` knows for a value still hides; "The password is hunter2222" does not.
pub(super) fn masked_prose(text: &str) -> String {
    mask(text, |line| line.trim_end().ends_with([':', '=', '|', '>']) && mentions_credential(line))
}

fn mask(text: &str, named: impl Fn(&str) -> bool) -> String {
    if text.contains("PRIVATE KEY-----") {
        return "[secret]".into();
    }
    // A label at the end of its line names the value on the next one.
    let mut labelled = false;
    let line = |line| {
        if str::trim(line).is_empty() {
            return line;
        }
        let named = sensitive(line) || named(line);
        let hidden = named || labelled;
        labelled = named && line.trim_end().ends_with([':', '=', '|', '>']);
        if hidden { "[secret]" } else { line }
    };
    text.lines().map(line).collect::<Vec<_>>().join("\n")
}

impl App {
    /// Historical versions saved plugin commands and side questions. Only redisplay known commands,
    /// so disabling or removing a plugin cannot make an earlier credential visible in /history.
    pub(in crate::tui) fn history_allowed(&self, text: &str) -> bool {
        if sensitive(text) {
            return false;
        }
        let Some(name) = text.trim().strip_prefix('/').and_then(|line| line.split_whitespace().next()) else { return true };
        if matches!(name, "login" | "logout" | "btw" | "usagefleet") {
            return false;
        }
        name.contains('/')
            || BUILTIN_COMMANDS.iter().any(|(command, _, _)| *command == name)
            || ["skill:", "prompt:", "profile:"].iter().any(|prefix| name.starts_with(prefix))
            || self.saved_workflows.iter().any(|saved| saved.meta.name == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_at_the_end_of_a_line_hides_the_value_on_the_next_one() {
        assert_eq!(masked("Host: a\nPassword:\n\nshort-pass\nDone"), "Host: a\n[secret]\n\n[secret]\nDone");
        assert_eq!(masked("password=short-pass\nDone"), "[secret]\nDone");
    }

    #[test]
    fn prose_may_name_a_credential_but_not_show_one() {
        let reason = "Goal (impossible): Rotate the API token\nEvidence: No deploy credentials on this computer.";
        assert_eq!(masked_prose(reason), reason);
        assert_eq!(masked(reason), "[secret]\n[secret]");
        for value in ["Evidence: token=abc", "Evidence: password hunter2222", "Evidence: ghp_1234567890", "Password:\nshort"] {
            assert!(!masked_prose(value).contains(value.rsplit([' ', '=', '\n']).next().unwrap()), "{value}");
        }
    }
}
