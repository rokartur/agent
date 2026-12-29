//! What is left of the limit a model draws on, in one line under the models: "5h ▬▬ 62% left ↺ 2h 14m". A window that
//! ran out takes the place of the shorter one, and a model without known limits has no line.

use ade_host::providers::{SessionLimits, session_limits};
use gpui_kit::relative;

use super::*;
use crate::i18n::tr_with;
use crate::ui::kit::tabular;
use crate::ui::kit::tooltip::tip;
use crate::ui::providers::{AccountUsage, account_usages};
use crate::ui::usage::{model::resets_in, rows::now};

/// Below this many percent left the line turns amber.
const LOW: f64 = 20.;
const ANTIGRAVITY: &str = "antigravity";

/// A window of an account's allowance.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Span {
    /// "5h", "Week" or "Month", as the interface says it in English.
    length: String,
    /// The family of models it is of, "fable" in "7d fable"; empty for all.
    scope: String,
    /// Percent used.
    used: f64,
    /// Unix milliseconds.
    resets_at: Option<i64>,
}

impl Span {
    /// From a window as an agent names it: "5h", "7d", "week" or "7d fable".
    fn new(window: &str, used: f64, resets_at: Option<i64>) -> Span {
        let (length, scope) = window.trim().split_once(' ').unwrap_or((window.trim(), ""));
        let length = match length {
            "7d" | "week" | "weekly" => "Week",
            "30d" | "month" | "monthly" => "Month",
            other => other,
        };
        Span { length: length.into(), scope: scope.trim().to_lowercase(), used: used.clamp(0., 100.), resets_at: resets_at.filter(|at| *at > 0) }
    }

    /// Whole percent left; what is not quite used up has a percent left.
    fn left(&self) -> i64 {
        let left = 100. - self.used;
        if left > 0. { (left.round() as i64).max(1) } else { 0 }
    }
}

/// Who was asked: the built-in agent has an account for each provider, another agent tells of the one it runs on.
pub(super) enum Asked {
    Accounts(Held<Vec<AccountUsage>>),
    Session(String, Held<SessionLimits>),
}

/// The windows a model draws on, and the account they are of, when it has a name.
#[derive(Clone, Debug, Default, PartialEq)]
struct Allowance {
    account: String,
    spans: Vec<Span>,
}

/// The window the line is about: one that ran out, the last of them to come back, else the shortest.
fn shown(spans: &[Span], now: i64) -> Option<&Span> {
    let live = || spans.iter().filter(|span| span.resets_at.is_none_or(|at| at > now));
    live().filter(|span| span.left() == 0).max_by_key(|span| span.resets_at.unwrap_or(i64::MAX)).or_else(|| live().find(|span| span.length == "5h")).or_else(|| live().next())
}

/// Of the accounts that have the model, the one the next message goes to.
fn account_of<'a>(usages: &'a [AccountUsage], choice: &Choice) -> Option<&'a AccountUsage> {
    let provider = models::provider_of(choice);
    // A pool tells only what is left of its Claude subscriptions.
    if provider == "usagefleet" && models::maker_of(choice) != Some("anthropic") {
        return None;
    }
    // "anthropic · work, home · 200k context"
    let named = |usage: &&AccountUsage| choice.description.split(" · ").nth(1).is_some_and(|names| names.split(", ").any(|name| name == usage.name));
    let of = || usages.iter().filter(|usage| usage.provider == provider);
    of().filter(named).find(|usage| usage.next).or_else(|| of().find(named)).or_else(|| of().find(|usage| usage.next))
}

impl Pickers {
    fn built_in(&self) -> bool {
        matches!(models::program_of(&self.session.agent), "" | "agent")
    }

    /// Asks again for the limits when the models open.
    pub(super) fn ask_limits(&mut self, cx: &mut Context<Self>) {
        self.limits = Some(if self.built_in() {
            let held = account_usages(cx);
            query::reopened(&held, cx);
            let heard = query::watch(&held, cx);
            (Asked::Accounts(held), heard)
        } else {
            let id = self.session.id.clone();
            let of = id.clone();
            let held = query::blocking(format!("session-limits/{id}"), move |app| session_limits(app, of.clone()), cx);
            query::reopened(&held, cx);
            let heard = query::watch(&held, cx);
            (Asked::Session(id, held), heard)
        });
    }

    /// Antigravity's limits come from its own CLI, which asks Google: only at the user's word.
    fn check_antigravity(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.checking, true) {
            return;
        }
        self.error = SharedString::default();
        cx.notify();
        let asked = host::call(|app| async move { ade_host::providers::antigravity_auth::usage::default_usage(app.state()).await }, cx);
        cx.spawn(async move |this, cx| {
            let answer = asked.await;
            let _ = this.update(cx, |this, cx| {
                this.checking = false;
                match answer {
                    Ok(windows) => this.antigravity = Some(antigravity_spans(&windows)),
                    Err(error) => this.error = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn allowance(&self, choice: &Choice, cx: &App) -> Option<Allowance> {
        if self.built_in() && models::provider_of(choice) == ANTIGRAVITY {
            let family = if models::maker_of(choice) == Some("google") { "gemini" } else { "claude and gpt" };
            let spans = self.antigravity.iter().flatten().filter(|span| span.scope == family || span.scope == ANTIGRAVITY).cloned().collect();
            return Some(Allowance { account: String::new(), spans });
        }
        match &self.limits.as_ref()?.0 {
            Asked::Accounts(held) if self.built_in() => {
                let usage = account_of(held.data(cx)?, choice)?;
                let spans = usage.windows.iter().map(|window| Span::new(&window.window, window.used, window.resets_at.map(|at| at as i64))).collect();
                Some(Allowance { account: usage.name.clone(), spans })
            }
            Asked::Session(id, held) if *id == self.session.id && !self.built_in() => {
                let name = format!("{} {}", choice.name, choice.value).to_lowercase();
                let told = held.data(cx)?;
                let windows = told.limits.iter().flat_map(|limits| &limits.windows);
                let spans = windows.map(|limit| Span::new(&limit.window, limit.used, Some(limit.resets_at as i64 * 1000))).filter(|span| span.scope.is_empty() || name.contains(&span.scope)).collect();
                Some(Allowance { account: told.account.clone(), spans })
            }
            _ => None,
        }
    }

    /// Whether a line can show for one of the models, so that the place under them stays while the pointer goes over them.
    pub(super) fn has_limits(&self, cx: &App) -> bool {
        self.rows(cx).iter().any(|choice| self.built_in() && models::provider_of(choice) == ANTIGRAVITY || self.allowance(choice, cx).is_some_and(|allowance| shown(&allowance.spans, now()).is_some()))
    }

    pub(super) fn limit_line(this: &Entity<Self>, choice: &Choice, cx: &mut App) -> Option<AnyElement> {
        let pickers = this.read(cx);
        let allowance = pickers.allowance(choice, cx).unwrap_or_default();
        let (at, show_used) = (now(), crate::prefs::get(cx).usage_limits_show_used);
        let line = || text(div(), 400, 12., 16.).id("limit").flex().flex_none().items_center().gap(px(6.));
        let look = look(cx);
        let Some(span) = shown(&allowance.spans, at) else {
            let asks = pickers.built_in() && models::provider_of(choice) == ANTIGRAVITY;
            let (checks, busy, words) = (this.clone(), pickers.checking, tr("Check limit", cx));
            return asks.then(|| {
                let (over, foreground) = (fade(look.foreground, 0.1), look.foreground);
                let button = line()
                    .role(Role::Button)
                    .aria_label(words.clone())
                    .h(px(24.))
                    .rounded(px(6.))
                    .px(px(6.))
                    .ml(px(-6.))
                    .text_color(look.text_muted)
                    .when(busy, |line| line.opacity(0.5))
                    .when(!busy, |line| line.cursor_pointer().hover(move |style| style.bg(over).text_color(foreground)))
                    .child(logo(choice, 12.))
                    .child(words)
                    .on_click(move |_, _, cx| checks.update(cx, |this, cx| this.check_antigravity(cx)));
                tip(button, tr("Antigravity's own CLI asks Google for this account's limits.", cx)).into_any_element()
            });
        };
        let left = span.left();
        let color = match left {
            0 => look.danger,
            left if (left as f64) < LOW => look.warning,
            _ => look.text_muted,
        };
        let words = |span: &Span, cx: &App| said(span, show_used, cx);
        let (length, percent) = (tr(&span.length, cx), words(span, cx));
        let resets = |span: &Span| span.resets_at.map(|reset| resets_in(reset, at));
        let reset = resets(span).map(|reset| SharedString::from(reset.trim_start_matches("in ").to_string()));
        // Every window it draws on, over the name of the account.
        let details: Vec<SharedString> = (!allowance.account.is_empty())
            .then(|| allowance.account.clone().into())
            .into_iter()
            .chain(allowance.spans.iter().filter(|span| span.resets_at.is_none_or(|reset| reset > at)).map(|span| {
                let reset = resets(span).map(|reset| format!(" · {}", tr_with("resets {when}", &[("when", &reset)], cx))).unwrap_or_default();
                format!("{}: {}{reset}", tr(&span.length, cx), words(span, cx)).into()
            }))
            .collect();
        let name = format!("{length}: {percent}{}", resets(span).map(|reset| format!(", {}", tr_with("resets {when}", &[("when", &reset)], cx))).unwrap_or_default());
        let full = if show_used { 100 - left } else { left };
        // A limit that is used up has a red track in place of an empty one.
        let track = if left == 0 { fade(look.danger, 0.6) } else { fade(look.foreground, 0.15) };
        let bar = if left < LOW as i64 { color } else { fade(look.foreground, 0.55) };
        let meter = div().flex_none().w(px(32.)).h(px(3.)).rounded_full().overflow_hidden().bg(track).child(div().h_full().rounded_full().w(relative(full as f32 / 100.)).bg(bar));
        let line = line()
            .role(Role::Group)
            .aria_label(name)
            .text_color(look.text_muted)
            .child(logo(choice, 12.))
            .child(length)
            .child(meter)
            .child(div().font_features(tabular()).text_color(color).child(percent))
            .children(reset.map(|reset| div().flex().items_center().gap(px(3.)).child(icon("rotate-ccw", 12.)).child(div().font_features(tabular()).child(reset))));
        let lines = move |_: &mut Window, _: &mut App| div().flex().flex_col().children(details.iter().map(|line| div().child(line.clone())));
        Some(Tooltip::rich(lines).on(line).into_any_element())
    }
}

fn said(span: &Span, show_used: bool, cx: &App) -> SharedString {
    let left = span.left();
    if show_used { tr_with("{percent}% used", &[("percent", &(100 - left))], cx) } else { tr_with("{percent}% left", &[("percent", &left)], cx) }
}

fn antigravity_spans(windows: &Value) -> Vec<Span> {
    let span = |window: &Value| {
        let reset = window["reset"].as_str().and_then(|at| at.parse::<jiff::Timestamp>().ok()).map(|at| at.as_millisecond());
        Some(Span { scope: window["family"].as_str()?.to_lowercase(), ..Span::new(window["kind"].as_str()?, window["used"].as_f64()?, reset) })
    };
    windows.as_array().into_iter().flatten().filter_map(span).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn choice(value: &str, description: &str) -> Choice {
        serde_json::from_value(json!({ "value": value, "name": value, "description": description })).unwrap()
    }

    #[test]
    fn the_line_is_about_the_shortest_window_until_another_one_runs_out() {
        let spans = |session: f64, week: f64| [Span::new("5h", session, Some(100)), Span::new("7d", week, Some(900))];
        let of = |spans: &[Span], now| shown(spans, now).map(|span| (span.length.clone(), span.left()));
        assert_eq!(of(&spans(38., 95.), 0), Some(("5h".into(), 62)));
        assert_eq!(of(&spans(38., 100.), 0), Some(("Week".into(), 0)));
        assert_eq!(of(&spans(100., 100.), 0), Some(("Week".into(), 0)), "it is the later one that ends the wait");
        assert_eq!(of(&spans(100., 40.), 0), Some(("5h".into(), 0)));
        assert_eq!(of(&spans(38., 40.), 100), Some(("Week".into(), 60)), "what was used before the reset says nothing of now");
        assert_eq!(of(&[], 0), None);
        assert_eq!(Span::new("5h", 99.7, None).left(), 1);
    }

    #[test]
    fn a_model_draws_on_the_next_account_that_has_it() {
        let usage = |provider: &str, name: &str, next| AccountUsage { provider: provider.into(), name: name.into(), next, ..Default::default() };
        let usages = [usage("anthropic", "work", false), usage("anthropic", "home", true), usage("usagefleet", "fleet", true)];
        let of = |value: &str, description: &str| account_of(&usages, &choice(value, description)).map(|usage| usage.name.as_str());
        assert_eq!(of("claude-a", "anthropic · work, home · 200k context"), Some("home"));
        assert_eq!(of("claude-a", "anthropic · work"), Some("work"));
        assert_eq!(of("claude-a", "anthropic · 200k context"), Some("home"));
        assert_eq!(of("usagefleet/claude/a", "usagefleet · fleet"), Some("fleet"));
        assert_eq!(of("usagefleet/codex/gpt", "usagefleet · fleet"), None);
        assert_eq!(of("grok-4", "xai · key"), None);
    }

    #[test]
    fn antigravity_tells_its_families_apart() {
        let windows = json!([{"family": "Gemini", "kind": "5h", "used": 86., "reset": "2026-12-29T15:00:00Z"}, {"family": "Claude and GPT", "kind": "weekly", "used": 10., "reset": null}]);
        let spans = antigravity_spans(&windows);
        assert_eq!((spans[0].scope.as_str(), spans[0].length.as_str(), spans[0].left()), ("gemini", "5h", 14));
        assert_eq!((spans[1].scope.as_str(), spans[1].length.as_str(), spans[1].resets_at), ("claude and gpt", "Week", None));
    }
}
