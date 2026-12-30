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
