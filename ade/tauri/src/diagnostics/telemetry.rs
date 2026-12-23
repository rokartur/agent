//! Whether anything about the user's work may be recorded for the Agent team at all (OPS-13). Agent has no usage
//! analytics, so today this gates one thing: agent feedback reports. Every way of saying no wins over every way of
//! saying yes, and `DO_NOT_TRACK` wins over all of them.

use serde::{Deserialize, Serialize};

use super::env::{Env, Layers};

/// A variable an automation service sets; any of them not empty, `false` or `0` means this is not a person's machine.
pub const CI_VARIABLES: &[&str] =
    &["CI", "GITHUB_ACTIONS", "GITLAB_CI", "CIRCLECI", "TRAVIS", "BUILDKITE", "JENKINS_URL", "TEAMCITY_VERSION", "TF_BUILD", "BITBUCKET_BUILD_NUMBER", "CODEBUILD_BUILD_ID", "DRONE", "APPVEYOR"];
pub const DO_NOT_TRACK: &str = "DO_NOT_TRACK";
pub const ENABLED_VARIABLE: &str = "AGENT_TELEMETRY_ENABLED";
/// The key in `settings.json` and in the policy's settings.
pub const SETTING: &str = "telemetry";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum TelemetryReason {
    /// `DO_NOT_TRACK` is set: nothing overrides it.
    DoNotTrack,
    /// `policy.json` sets `telemetry` to false.
    Policy,
    /// `AGENT_TELEMETRY_ENABLED` decided, either way.
    Environment,
    /// `settings.json` sets `telemetry` to false.
    Setting,
    /// An automation service runs this process.
    Ci,
    /// Nothing said otherwise.
    Default,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TelemetryState {
    pub enabled: bool,
    pub reason: TelemetryReason,
    /// The variable that decided, when one did.
    pub variable: Option<String>,
}

impl TelemetryState {
    /// Why it is off, in words for the settings page and an agent; None while it is on. `owner` set the policy.
    pub fn off_because(&self, owner: &str) -> Option<String> {
        if self.enabled {
            return None;
        }
        let variable = self.variable.as_deref().unwrap_or_default();
        Some(match self.reason {
            TelemetryReason::DoNotTrack => format!("{DO_NOT_TRACK} is set"),
            TelemetryReason::Policy => format!("{owner} turns telemetry off"),
            TelemetryReason::Environment => format!("{variable} is false"),
            TelemetryReason::Setting => "settings.json sets telemetry to false".to_string(),
            TelemetryReason::Ci => format!("{variable} says this is an automated run"),
            TelemetryReason::Default => "telemetry is off".to_string(),
        })
    }
}

/// The automation variable that is set, if any.
pub fn ci_variable(env: &Env) -> Option<&'static str> {
    CI_VARIABLES.iter().copied().find(|name| env.var(name).is_some_and(|value| !matches!(value.to_ascii_lowercase().as_str(), "false" | "0")))
}

pub fn resolve(env: &Env, layers: &Layers) -> TelemetryState {
    let off = |reason, variable: Option<&str>| TelemetryState { enabled: false, reason, variable: variable.map(str::to_string) };
    if env.flag(DO_NOT_TRACK) == Some(true) {
        return off(TelemetryReason::DoNotTrack, Some(DO_NOT_TRACK));
    }
    // A policy can take telemetry away; `true` there switches nothing on.
    if layers.policy.get(SETTING).and_then(serde_json::Value::as_bool) == Some(false) {
        return off(TelemetryReason::Policy, None);
    }
    // Honour an existing opt-out on migration. An opt-in in another app
    // must never grant Agent permission to collect feedback.
    if env.flag("T3CODE_TELEMETRY_ENABLED") == Some(false) {
        return off(TelemetryReason::Environment, Some("T3CODE_TELEMETRY_ENABLED"));
    }
    let asked = env.flag(ENABLED_VARIABLE);
    if asked == Some(false) {
        return off(TelemetryReason::Environment, Some(ENABLED_VARIABLE));
    }
    if layers.user.get(SETTING).and_then(serde_json::Value::as_bool) == Some(false) {
        return off(TelemetryReason::Setting, None);
    }
    if asked == Some(true) {
        return TelemetryState { enabled: true, reason: TelemetryReason::Environment, variable: Some(ENABLED_VARIABLE.to_string()) };
    }
    match ci_variable(env) {
        Some(variable) => off(TelemetryReason::Ci, Some(variable)),
        None => TelemetryState { enabled: true, reason: TelemetryReason::Default, variable: None },
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::env::test_support::{env, scratch};
    use super::*;

    fn decide(vars: &[(&str, &str)], user: serde_json::Value, policy: serde_json::Value) -> (bool, TelemetryReason) {
        let root = scratch("telemetry");
        let state = resolve(&env(&root, vars), &Layers { user, policy, ..Default::default() });
        let _ = std::fs::remove_dir_all(&root);
        (state.enabled, state.reason)
    }

    #[test]
    fn nothing_set_leaves_it_on_and_each_opt_out_turns_it_off() {
        assert_eq!(decide(&[], json!({}), json!({})), (true, TelemetryReason::Default));
        assert_eq!(decide(&[("AGENT_TELEMETRY_ENABLED", "false")], json!({}), json!({})), (false, TelemetryReason::Environment));
        assert_eq!(decide(&[("AGENT_TELEMETRY_ENABLED", "0")], json!({}), json!({})), (false, TelemetryReason::Environment));
        assert_eq!(decide(&[], json!({"telemetry": false}), json!({})), (false, TelemetryReason::Setting));
        assert_eq!(decide(&[], json!({}), json!({"telemetry": false})), (false, TelemetryReason::Policy));
        for name in CI_VARIABLES.iter().copied() {
            assert_eq!(decide(&[(name, "true")], json!({}), json!({})), (false, TelemetryReason::Ci), "{name}");
        }
    }

    #[test]
    fn do_not_track_wins_over_every_way_of_saying_yes() {
        for value in ["1", "true", "TRUE", "yes", "on", "y", " 1 "] {
            let decided = decide(&[("DO_NOT_TRACK", value), ("AGENT_TELEMETRY_ENABLED", "true")], json!({"telemetry": true}), json!({"telemetry": true}));
            assert_eq!(decided, (false, TelemetryReason::DoNotTrack), "{value}");
        }
        // Words that do not say yes are not an opt-out, as the convention has it.
        for value in ["0", "false", "no", ""] {
            assert_eq!(decide(&[("DO_NOT_TRACK", value)], json!({}), json!({})), (true, TelemetryReason::Default), "{value}");
        }
    }

    #[test]
    fn a_policy_takes_telemetry_away_and_never_switches_it_on() {
        assert_eq!(decide(&[("AGENT_TELEMETRY_ENABLED", "true")], json!({}), json!({"telemetry": false})), (false, TelemetryReason::Policy));
        assert_eq!(decide(&[], json!({"telemetry": false}), json!({"telemetry": true})), (false, TelemetryReason::Setting));
        assert_eq!(decide(&[("CI", "1")], json!({}), json!({"telemetry": true})), (false, TelemetryReason::Ci));
        // The user's own no stands against the variable's yes.
        assert_eq!(decide(&[("AGENT_TELEMETRY_ENABLED", "true")], json!({"telemetry": false}), json!({})), (false, TelemetryReason::Setting));
    }

    #[test]
    fn an_automated_run_is_off_and_a_migrated_opt_out_cannot_be_overridden() {
        assert_eq!(decide(&[("CI", "true"), ("AGENT_TELEMETRY_ENABLED", "true")], json!({}), json!({})), (true, TelemetryReason::Environment));
        assert_eq!(decide(&[("CI", "false")], json!({}), json!({})), (true, TelemetryReason::Default));
        assert_eq!(decide(&[("CI", "0")], json!({}), json!({})), (true, TelemetryReason::Default));
        assert_eq!(decide(&[("T3CODE_TELEMETRY_ENABLED", "false"), ("AGENT_TELEMETRY_ENABLED", "1")], json!({}), json!({})), (false, TelemetryReason::Environment));
        assert_eq!(decide(&[("T3CODE_TELEMETRY_ENABLED", "true"), ("CI", "1")], json!({}), json!({})), (false, TelemetryReason::Ci));
        assert_eq!(decide(&[("T3CODE_TELEMETRY_ENABLED", "false"), ("DO_NOT_TRACK", "1")], json!({}), json!({})), (false, TelemetryReason::DoNotTrack));
        assert_eq!(decide(&[("AGENT_TELEMETRY_ENABLED", "perhaps")], json!({}), json!({})), (true, TelemetryReason::Default));
    }

    #[test]
    fn the_reason_names_what_decided() {
        let root = scratch("telemetry-reason");
        let state = resolve(&env(&root, &[("GITHUB_ACTIONS", "true")]), &Layers::default());
        assert_eq!(state.variable.as_deref(), Some("GITHUB_ACTIONS"));
        assert_eq!(state.off_because("").as_deref(), Some("GITHUB_ACTIONS says this is an automated run"));
        assert_eq!(resolve(&env(&root, &[("DO_NOT_TRACK", "1")]), &Layers::default()).off_because("").as_deref(), Some("DO_NOT_TRACK is set"));
        assert_eq!(resolve(&env(&root, &[]), &Layers::default()).off_because(""), None);
        let _ = std::fs::remove_dir_all(&root);
    }
}
