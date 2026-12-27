//! What a session does when its account's limit is reached, for the whole device (`FailoverSettings` of
//! `providers-page.tsx`).

use ade_host::providers::{AllLimited, FailoverMode, FailoverPolicy, ProviderEntry, ProvidersView, RunPath};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Role, SharedString, Window, div, px};

use super::parts::{card, quiet, titled};
use crate::look::text;
use crate::ui::kit::segmented_control::SegmentedControl;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::switch::Switch;

const MODES: [(FailoverMode, &str, &str); 3] = [
    (FailoverMode::Off, "Off", "The session shows the limit; you decide what to do."),
    (FailoverMode::Ask, "Ask", "The session offers the next account that no limit holds."),
    (FailoverMode::Auto, "Automatic", "Once its turn ends, the session moves to the next account that no limit holds."),
];
const ALL_LIMITED: [(AllLimited, &str, &str); 3] =
    [(AllLimited::Wait, "wait", "Wait for the earliest reset"), (AllLimited::Stop, "stop", "Stop"), (AllLimited::Fallback, "fallback", "Switch to another agent")];

type Change = std::rc::Rc<dyn Fn(FailoverPolicy, &mut App)>;

/// The agents a session may go to. One picked before stays, so the page shows what a limit really does.
fn fallbacks<'a>(view: &'a ProvidersView) -> impl Iterator<Item = &'a ProviderEntry> {
    view.providers.iter().filter(|entry| entry.enabled && entry.run != RunPath::Terminal && (entry.offered || entry.id == view.failover.fallback))
}

/// What the policy is once `next` is what happens when every account is limited.
fn limited(policy: &FailoverPolicy, next: AllLimited, first: Option<&str>) -> FailoverPolicy {
    let fallback = if next == AllLimited::Fallback && policy.fallback.is_empty() { first.unwrap_or_default().to_string() } else { policy.fallback.clone() };
    FailoverPolicy { when_all_limited: next, fallback, ..policy.clone() }
}

pub fn settings(view: &ProvidersView, change: Change, window: &mut Window, cx: &mut App) -> AnyElement {
    let (policy, locked) = (view.failover.clone(), view.providers_locked);
    let inset = if window.viewport_size().width >= px(640.) { 16. } else { 12. };
    let row = |title: &'static str, about: &'static str, control: AnyElement| {
        let words = div().min_w_0().flex_1().child(text(div(), 500, 14., 20.).child(title)).child(quiet(about, cx));
        div().flex().flex_wrap().items_center().gap_x(px(16.)).gap_y(px(8.)).px(px(inset)).py(px(12.)).child(words).child(control).into_any_element()
    };
    let said = |words: &str| text(div(), 400, 14., 20.).child(words.to_string()).into_any_element();
    let (at, (_, mode, about)) = MODES.iter().enumerate().find(|(_, mode)| mode.0 == policy.mode).expect("every mode is listed");
    let modes = if locked {
        said(mode)
    } else {
        let (policy, change) = (policy.clone(), change.clone());
        SegmentedControl::new("next-account", "Next account", MODES.map(|mode| mode.1), at).on_choose(move |at, _, cx| change(FailoverPolicy { mode: MODES[at].0, ..policy.clone() }, cx)).into_any_element()
    };
    let pick = |id: &'static str, name: &'static str, now: &str, options: Vec<Choice>| Select::new(id, name, now.to_string()).options(options).w_auto().gap(px(4.)).px(px(8.));
    let (_, value, label) = ALL_LIMITED.iter().find(|when| when.0 == policy.when_all_limited).expect("every choice is listed");
    let when = if locked {
        said(label)
    } else {
        let (policy, change, first) = (policy.clone(), change.clone(), fallbacks(view).next().map(|entry| entry.id.clone()));
        pick("all-limited", "When every account is limited", value, ALL_LIMITED.map(|(_, value, label)| Choice::new(value, label)).into())
            .on_change(move |value, _, cx| {
                let next = ALL_LIMITED.iter().find(|when| when.1 == value.as_ref()).map_or(AllLimited::Wait, |when| when.0);
                change(limited(&policy, next, first.as_deref()), cx);
            })
            .into_any_element()
    };
    let mut rows = vec![
        row("Next account", about, modes),
        row("When every account is limited", "An account whose limit holds is skipped until its window resets.", when),
    ];
    if policy.when_all_limited == AllLimited::Fallback {
        let options: Vec<(SharedString, SharedString)> = fallbacks(view).map(|entry| (entry.id.clone().into(), entry.name.clone().into())).collect();
        let control = if locked {
            said(options.iter().find(|option| option.0 == policy.fallback.as_str()).map_or("None", |option| option.1.as_ref()))
        } else {
            let (policy, change) = (policy.clone(), change.clone());
            pick("fallback", "Fall back to", &policy.fallback.clone(), options.into_iter().map(|(value, label)| Choice::new(value, label)).collect())
                .on_change(move |value, _, cx| change(FailoverPolicy { fallback: value.to_string(), ..policy.clone() }, cx))
                .into_any_element()
        };
        rows.push(row("Fall back to", "The session switches to this agent, which reads the conversation so far from its history.", control));
    }
    let resume = {
        let policy = policy.clone();
        Switch::new("resume", policy.resume)
            .name("Send the stopped prompt again")
            .disabled(locked || policy.mode != FailoverMode::Auto)
            .on_change(move |resume, _, cx| change(FailoverPolicy { resume, ..policy.clone() }, cx))
    };
    rows.push(row("Send the stopped prompt again", "After an automatic switch, the prompt the limit stopped goes once more, to the new account.", resume.into_any_element()));
    let title = "When a limit is reached";
    div()
        .id("limit-reached")
        .role(Role::Region)
        .aria_label(title)
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(titled(text(div(), 600, 16., 24.).flex().min_h(px(28.)).items_center().px(px(inset)), title, 2))
        .child(card(rows, cx))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_agent_is_chosen_with_the_way_that_needs_one() {
        let policy = FailoverPolicy::default();
        assert_eq!(limited(&policy, AllLimited::Fallback, Some("codex")).fallback, "codex");
        assert_eq!(limited(&policy, AllLimited::Stop, Some("codex")).fallback, "");
        let picked = FailoverPolicy { fallback: "gemini".into(), ..policy };
        assert_eq!(limited(&picked, AllLimited::Fallback, Some("codex")).fallback, "gemini");
    }
}
