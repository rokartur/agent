//! What the Agent CLI does on this device in its new sessions: its terminal, alerts, compaction, style, search and
//! memory (`settings-session-behavior.tsx`). The agent's defaults show one area of it on each page.

use std::rc::Rc;

use ade_host::tool_settings::RoutingEdit;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, SharedString, Window};
use serde_json::Value;

use super::forms::{Draft, Line, line};
use super::layout::{Group, Row, Section, note};
use super::limits::{removable, save, saving};
use crate::i18n::{tr, tr_with};
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::switch::Switch;
use gpui_kit::px;

const PART: &str = "behavior";

struct Page<'a> {
    values: &'a Value,
    locked: Vec<String>,
    disabled: bool,
}

fn apply(key: &str, value: String, cx: &mut App) {
    // Another source has other skills.
    let skills = key == "context_source";
    let done = move |cx: &mut App| {
        if skills {
            crate::query::invalidate("tool-settings", cx);
        }
    };
    save(PART, RoutingEdit::Behavior { key: key.into(), value }, done, cx).detach();
}

impl Page<'_> {
    fn blocked(&self, field: &str) -> bool {
        self.disabled || self.locked.iter().any(|key| key == field)
    }

    fn toggle(&self, field: &'static str, title: &str, words: &str, unavailable: bool, cx: &App) -> AnyElement {
        let title = tr(title, cx);
        let on = !unavailable && self.values[field] == true;
        let switch = Switch::new("switch", on).name(title.clone()).disabled(unavailable || self.blocked(field)).on_change(move |on, _, cx| apply(field, on.to_string(), cx));
        Row::new(title).description(tr(words, cx)).control(switch).into_any_element()
    }

    /// `translate` for words; a theme's name reads the same in every language.
    fn choice(&self, field: &'static str, title: &str, words: &str, options: &[&str], translate: bool, cx: &App) -> AnyElement {
        let title = tr(title, cx);
        let label = |value: &str| if translate { tr(value, cx) } else { SharedString::from(value.to_string()) };
        let options = options.iter().map(|value| Choice::new(value.to_string(), label(value)));
        let now = self.values[field].as_str().unwrap_or_default().to_string();
        let select = Select::new("select", title.clone(), now).options(options).disabled(self.blocked(field)).min_w(px(160.)).on_change(move |value, _, cx| apply(field, value.to_string(), cx));
        Row::new(title).description(tr(words, cx)).control(select).into_any_element()
    }

    fn list(&self, field: &str) -> Vec<&str> {
        self.values[field].as_array().into_iter().flatten().filter_map(Value::as_str).collect()
    }

    fn limit(&self, field: &'static str, title: &str, words: &str, window: &mut Window, cx: &mut App) -> AnyElement {
        let title = tr(title, cx);
        let stored = self.values[field].as_str().unwrap_or_default().to_string();
        let now = stored.clone();
        let form = Line {
            id: field.into(),
            name: title.clone(),
            stored: stored.into(),
            placeholder: if field == "web_search_max_uses" { tr("Provider default", cx) } else { SharedString::default() },
            button: tr("Save", cx),
            says: tr_with("Save {setting}", &[("setting", &title)], cx),
            disabled: self.blocked(field),
        };
        let valid = move |typed: &str| within(field, typed.trim());
        let form = line(form, valid, move |typed| valid(typed) && typed.trim() != now, move |typed, _, _, cx| apply(field, typed.trim().into(), cx), window, cx);
        Row::new(title).description(tr(words, cx)).child(form).into_any_element()
    }

    fn patterns(&self, field: &'static str, values: &str, title: &str, window: &mut Window, cx: &mut App) -> AnyElement {
        let title = tr(title, cx);
        let patterns: Vec<String> = self.list(values).into_iter().map(Into::into).collect();
        let form = Line {
            id: field.into(),
            name: title.clone(),
            stored: SharedString::default(),
            placeholder: "docs/**".into(),
            button: tr("Add", cx),
            says: tr_with("Add to {list}", &[("list", &title)], cx),
            disabled: self.blocked(field),
        };
        let known = Rc::new(patterns.clone());
        let add = move |typed: String, draft: &gpui_kit::Entity<Draft>, window: &mut Window, cx: &mut App| {
            let change = RoutingEdit::Exclusion { key: field.into(), pattern: typed.trim().into(), remove: false };
            let (kept, draft) = (save(PART, change, |_| {}, cx), draft.clone());
            window
                .spawn(cx, async move |cx| {
                    if kept.await.is_ok() {
                        let _ = cx.update(|window, cx| Draft::clear(&draft, window, cx));
                    }
                })
                .detach();
        };
        let form = line(form, |_| true, move |typed| !typed.trim().is_empty() && !known.iter().any(|known| known == typed.trim()), add, window, cx);
        let rows: Vec<_> = patterns
            .into_iter()
            .map(|pattern| {
                let says = tr_with("Remove {pattern} from {list}", &[("pattern", &pattern), ("list", &title)], cx);
                let taken = pattern.clone();
                removable(
                    pattern,
                    tr("Remove", cx),
                    says,
                    self.blocked(field),
                    move |_, cx| save(PART, RoutingEdit::Exclusion { key: field.into(), pattern: taken.clone(), remove: true }, |_| {}, cx).detach(),
                    cx,
                )
            })
            .collect();
        Row::new(title).description(tr("Add one absolute or project-relative glob at a time. Imports are included.", cx)).child(form).children(rows).into_any_element()
    }
}

/// Whether `typed` may stand in a number field of the CLI; an empty one is the provider's default.
fn within(field: &str, typed: &str) -> bool {
    if field == "web_search_max_uses" && typed.is_empty() {
        return true;
    }
    let least = if field == "reserve_tokens" { 4096 } else { 1 };
    typed.bytes().all(|byte| byte.is_ascii_digit()) && typed.parse::<u64>().is_ok_and(|number| number >= least)
}

fn section(id: &str, title: &str, rows: Vec<AnyElement>, cx: &App) -> AnyElement {
    Section::new(tr(title, cx)).id(id.to_string()).description(tr("Applies to new Agent CLI sessions on this device.", cx)).child(Group::new().children(rows)).into_any_element()
}

/// The sections of `area` (appearance, general, chat, labs, tools) from `data`, what [`super::limits::routing`] holds.
pub fn sections(area: &str, data: &Value, disabled: bool, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let values = &data["behavior"];
    if !values.is_object() {
        return Vec::new();
    }
    let locked = data["locked"].as_array().into_iter().flatten().filter_map(|key| Some(key.as_str()?.to_string())).collect();
    let page = Page { values, locked, disabled: disabled || saving(PART, cx).read(cx).busy };
    let mut body = match area {
        "appearance" => {
            let mut rows = vec!["4", "6", "8", "10", "12"];
            rows.extend(values["menu_rows"].as_str().filter(|own| !["4", "6", "8", "10", "12"].contains(own)));
            let palette = "Auto follows the terminal background. Daltonized palettes use blue and orange. NO_COLOR disables colors.";
            let colors = "Auto adapts OneHalfDark to the terminal palette. Named themes keep their own colors.";
            let groups = "Group consecutive calls (run) or all calls before the answer (turn). Press Ctrl+O for details.";
            let rows = vec![
                page.choice("theme", "Terminal palette", palette, &page.list("themes"), false, cx),
                page.choice("syntax_theme", "Terminal code colors", colors, &page.list("syntax_themes"), false, cx),
                page.choice("working_animation", "Activity symbol", "Shown while working and beside the completed turn.", &page.list("animations"), false, cx),
                page.choice("menu_rows", "Visible slash commands", "Scroll to see the rest of the menu.", &rows, false, cx),
                page.choice("group_tools", "Group completed tools", groups, &["run", "turn"], false, cx),
                page.toggle("footer_cost", "Session cost in the corner", "Use the OpenRouter charge or estimate the cost at catalog prices.", false, cx),
                page.toggle("footer_account", "Account beside the model", "Show the name of the active account.", false, cx),
            ];
            vec![section("agent-terminal-display", "Agent CLI terminal", rows, cx)]
        }
        "general" => {
            let notify = "Notify when a background terminal finishes a turn, requests approval or receives a PushNotification.";
            let alerts = vec![
                page.toggle("notifications", "Terminal notifications", notify, false, cx),
                page.toggle("progress_bar", "Terminal progress indicator", "Report activity to terminals that support OSC 9;4.", false, cx),
            ];
            let shell = if values["windows"] == true {
                let words = "Auto tries Git Bash, PowerShell 7 and Windows PowerShell 5.1 in order. Restart the CLI to change the shell for tools and ! commands.";
                page.choice("shell", "Windows command shell", words, &["auto", "bash", "pwsh", "powershell", "cmd"], false, cx)
            } else {
                page.toggle("shell_snapshot", "Load login shell environment", "On Unix, use the login shell environment for Bash and ! at startup and after /reload.", false, cx)
            };
            vec![section("agent-terminal-alerts", "Agent CLI activity", alerts, cx), section("agent-shell", "Shell environment", vec![shell], cx)]
        }
        "labs" => {
            let row = page.toggle("rtk", "Reduce Bash output with rtk", "Requires rtk on this device. Use /rtk to see token savings.", false, cx);
            vec![section("agent-rtk", "Command output", vec![row], cx)]
        }
        "chat" => {
            let early = "Requires automatic compaction. Background summaries cost tokens even when unused.";
            let context = vec![
                page.toggle("auto_compact", "Automatic compaction", "Summarize near the context limit or after an idle hour above 100,000 tokens.", false, cx),
                page.toggle("precompute_compaction", "Prepare summaries in advance", early, values["auto_compact"] != true, cx),
                page.limit("reserve_tokens", "Reserved tokens", "Keep at least 4096 tokens available for the reply.", window, cx),
                page.toggle("condense", "Condense old tool results", "Replace older results with notes. The agent can call the tool again.", false, cx),
            ];
            let vim = "Vim keys in the message field of Agent CLI conversations and in the terminal. /vim switches them too.";
            let editor = vec![page.choice("editor_mode", "Editing keys", vim, &["normal", "vim"], true, cx)];
            let styles = ["default", "Proactive", "Concise", "Explanatory", "Learning"];
            let style = vec![
                page.choice("ponytail", "Ponytail", "Keep answers brief and avoid unnecessary work.", &["off", "lite", "full", "ultra"], true, cx),
                page.choice("caveman", "Caveman", "Use caveman, ultracave or megacave instructions for shorter replies.", &["off", "full", "ultra", "wenyan"], true, cx),
                page.choice("output_style", "Output style", "Include a built-in Claude Code style in the system prompt.", &styles, true, cx),
            ];
            vec![section("agent-compaction", "Context management", context, cx), section("agent-editor", "Message editing", editor, cx), section("agent-style", "Response style", style, cx)]
        }
        "tools" => {
            let searches = "Limit paid Anthropic searches to a positive whole number. Leave empty for the provider default.";
            let search = vec![page.limit("web_search_max_uses", "Searches per request", searches, window, cx)];
            let memory = "Read MEMORY.md indexes and update global and project notes. Use /memory to check loaded files.";
            let mut rows = vec![
                page.choice("context_source", "Context source", "Load skills, instructions and memory from the selected directories.", &["both", ".agents", ".claude"], true, cx),
                page.toggle("memory_mode", "Memory mode", memory, false, cx),
                page.patterns("instruction_excludes", "instruction_excludes", "Instruction exclusions", window, cx),
                page.patterns("claudeMdExcludes", "claude_md_excludes", "CLAUDE.md exclusions", window, cx),
            ];
            if values["hidden_exclusions"] == true {
                rows.push(note(tr("Some patterns are hidden. Edit them in settings.json.", cx), window, cx).into_any_element());
            }
            vec![section("agent-search", "Web search", search, cx), section("agent-memory", "Instructions and memory", rows, cx)]
        }
        _ => Vec::new(),
    };
    let error = saving(PART, cx).read(cx).error.clone();
    if !body.is_empty() && !error.is_empty() {
        body.push(super::layout::problem(error, cx).into_any_element());
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_fields_keep_the_cli_s_bounds() {
        assert!(within("web_search_max_uses", "") && within("web_search_max_uses", "1") && !within("web_search_max_uses", "0"));
        assert!(within("reserve_tokens", "4096") && !within("reserve_tokens", "4095") && !within("reserve_tokens", "") && !within("reserve_tokens", "+5000"));
    }
}
