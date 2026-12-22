//! A plugin can change its status outside any turn. Publish only bounded
//! display text and the local names of accounts this CLI actually knows.
use super::privacy;
use crate::api::AccountView;
use crate::plugins::Plugins;
use serde_json::{Value, json};

const MAX_PLUGINS: usize = 32;
const MAX_FIELDS: usize = 16;
const MAX_TEXT: usize = 128;

fn identifier(text: &str) -> bool {
    text.as_bytes().windows(36).any(|bytes| bytes.iter().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { *b == b'-' } else { b.is_ascii_hexdigit() }))
        || text.as_bytes().windows(32).any(|bytes| bytes.iter().all(u8::is_ascii_hexdigit))
}

pub(super) fn snapshot(plugins: &Plugins, accounts: &[AccountView]) -> Vec<Value> {
    let allowed = |text: &str| {
        !text.chars().any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
            && !identifier(text)
            && !accounts.iter().filter_map(|a| a.account_id.as_deref()).any(|id| !id.is_empty() && text.contains(id))
            && !privacy::sensitive(text)
            && !privacy::mentions_credential(text)
    };
    let field = |text: &str| text.len() <= MAX_TEXT && !text.trim().is_empty() && allowed(text);
    let mut rows = Vec::new();
    plugins.visit_statuses(|plugin, status, by_id| {
        if rows.len() == MAX_PLUGINS || !field(plugin) {
            return;
        }
        let mut parts = Vec::new();
        if status.len() <= MAX_FIELDS && status.iter().all(|(text, _)| text.len() <= MAX_TEXT && allowed(text)) {
            // A word or UUID split at a style boundary is still private.
            let words: Vec<_> = status.iter().map(|(text, _)| text.as_str()).collect();
            if allowed(&words.concat()) && allowed(&words.join(" ")) {
                for (text, tone) in status {
                    let tone = tone.as_deref().filter(|t| matches!(*t, "ok" | "warn" | "error")).unwrap_or_default();
                    parts.push(json!({"text":text,"tone":tone}));
                }
            }
        }
        let mut labels = Vec::new();
        for account in accounts {
            if labels.len() == MAX_FIELDS {
                break;
            }
            let Some(label) = account.account_id.as_ref().and_then(|id| by_id.get(id)) else { continue };
            if field(&account.name) && field(&account.provider) {
                // A bundled UsageFleet label contains a shortened token. Only
                // indicate its presence, never forward even a short prefix.
                let label = if label.starts_with("uf_") && label.ends_with('…') {
                    "••••"
                } else if field(label) {
                    label
                } else {
                    continue;
                };
                labels.push(json!({"provider":&account.provider,"account":&account.name,"label":label}));
            }
        }
        if !parts.is_empty() || !labels.is_empty() {
            rows.push(json!({"plugin":plugin,"parts":parts,"labels":labels}));
        }
    });
    rows
}
