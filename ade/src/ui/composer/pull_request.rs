//! A pull request picked from the `#` menu goes to the agent as a text file: its title, description and diff
//! (`composer-pull-request.ts`). The agent reads it as it reads any attached file, whatever runs it.

use serde_json::Value;

use super::limits::{grouped, units};

/// A diff longer than this is cut, and the file says so.
const DIFF_LIMIT: usize = 256 * 1024;

pub fn file_name(number: u64) -> String {
    format!("pull-request-{number}.md")
}

/// The fence that can hold `text`: one backtick longer than the longest run in it.
fn fence_for(text: &str) -> String {
    "`".repeat(text.split(|char| char != '`').map(str::len).max().unwrap_or(0).max(2) + 1)
}

/// The Markdown of the file for `item`, the pull request as the host answered it. Parts it does not have are left out.
pub fn document(number: u64, item: &Value, patch: &str, state: Option<&str>) -> String {
    let text = |key: &str| item.get(key).and_then(Value::as_str).filter(|text| !text.is_empty());
    let author = item.get("author").and_then(|author| author.get("login").unwrap_or(author).as_str()).filter(|author| !author.is_empty());
    let mut lines = vec![format!("# Pull request #{number}{}", text("title").map(|title| format!(": {title}")).unwrap_or_default()), String::new()];
    let branch = text("headRefName").zip(text("baseRefName")).map(|(head, base)| format!("Branch: {head} into {base}"));
    let facts: Vec<String> =
        [text("url").map(|url| format!("URL: {url}")), author.map(|author| format!("Author: {author}")), state.map(|state| format!("State: {state}")), branch].into_iter().flatten().collect();
    if !facts.is_empty() {
        lines.extend(facts);
        lines.push(String::new());
    }
    if let Some(body) = text("body").map(str::trim).filter(|body| !body.is_empty()) {
        lines.extend(["## Description", "", body, ""].map(str::to_string));
    }
    let patch = patch.trim_end();
    if !patch.is_empty() {
        let shown = crate::ui::voice::first_units(patch, DIFF_LIMIT);
        let fence = fence_for(shown);
        lines.extend(["## Diff".to_string(), String::new(), format!("{fence}diff"), shown.to_string(), fence, String::new()]);
        if shown.len() < patch.len() {
            lines.extend([format!("The diff is cut after {} of {} characters.", grouped(DIFF_LIMIT), grouped(units(patch))), String::new()]);
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_file_holds_what_the_host_knows_and_no_empty_parts() {
        let item = json!({ "title": "Fix it", "url": "https://x/1", "author": { "login": "ann" }, "headRefName": "fix", "baseRefName": "main", "body": " Why. " });
        assert_eq!(
            document(7, &item, "+a ``` b\n", Some("open")),
            "# Pull request #7: Fix it\n\nURL: https://x/1\nAuthor: ann\nState: open\nBranch: fix into main\n\n## Description\n\nWhy.\n\n## Diff\n\n````diff\n+a ``` b\n````\n"
        );
        assert_eq!(document(7, &json!({}), "", None), "# Pull request #7\n");
    }

    #[test]
    fn a_long_diff_is_cut_and_says_so() {
        let file = document(1, &json!(null), &"x".repeat(DIFF_LIMIT + 1), None);
        assert!(file.contains("The diff is cut after 262,144 of 262,145 characters."));
    }
}
