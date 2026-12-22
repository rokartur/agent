//! OpenTelemetry export to a receiver the user names (OPS-09): which address each signal goes to, the `Test` of an
//! address, and the exporter that posts spans, process metrics and log lines as OTLP/HTTP JSON.
//!
//! Nothing here opens a connection unless an address is set, by the user in settings or by the environment. A saved
//! address is sent without headers; headers come only with an address the environment set. A policy can turn export
//! off and never on.
//!
//! The environment is read as T3 Code's `otelEnvironment.ts` reads it, with `AGENT_` where it has `T3CODE_`: a
//! signal's own variable counts once it is set, readable or not, and an address, a headers list or a protocol that
//! cannot be used turns its signal off. Agent's own address outranks the standard ones and `OTEL_<SIGNAL>_EXPORTER`,
//! `AGENT_OTEL_SDK_DISABLED` outranks `OTEL_SDK_DISABLED` both ways, and `OTEL_RESOURCE_ATTRIBUTES` adds the
//! operator's attributes to what every export says about its sender. Agent speaks http/json only: asked for
//! http/protobuf, it sends JSON and says so.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ade_core::event::SECRET;
use ade_core::log::redact;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::env::{Env, Layers};
use super::http::{self, Failure, Request};
use super::logs::{self, LogLevel};
use super::trace::{SpanRecord, StatusCode, Tracer};

pub const CHECK_TIMEOUT: Duration = Duration::from_secs(5);
/// The key in `settings.json` the three addresses live under.
pub const SETTINGS: &str = "observability";
const SDK_DISABLED: [&str; 2] = ["AGENT_OTEL_SDK_DISABLED", "OTEL_SDK_DISABLED"];
/// The protocol asked of an address in one of Agent's own variables or in the settings, as T3 Code's
/// `T3CODE_OTLP_PROTOCOL`. The standard `OTEL_EXPORTER_OTLP_PROTOCOL` belongs to the standard addresses.
const OWN_PROTOCOL: &str = "AGENT_OTLP_PROTOCOL";
/// What the operator adds to the resource of every export, as `key=value,key=value` with both sides percent-encoded.
const RESOURCE_ATTRIBUTES: &str = "OTEL_RESOURCE_ATTRIBUTES";
const INSTANCE_ID: &str = "service.instance.id";
const FLUSH_EVERY: Duration = Duration::from_secs(5);
const METRICS_EVERY: Duration = Duration::from_secs(60);
const EXPORT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_SPANS: usize = 512;
const MAX_LOG_LINES: usize = 500;
const MAX_LOG_BYTES: u64 = 256 << 10;
const MAX_LOG_LINE: usize = 4000;
const MAX_BACKOFF: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum OtlpSignal {
    Traces,
    Metrics,
    Logs,
}

impl OtlpSignal {
    pub const ALL: [OtlpSignal; 3] = [OtlpSignal::Traces, OtlpSignal::Metrics, OtlpSignal::Logs];

    pub fn name(self) -> &'static str {
        match self {
            OtlpSignal::Traces => "traces",
            OtlpSignal::Metrics => "metrics",
            OtlpSignal::Logs => "logs",
        }
    }

    /// The key under `observability` in `settings.json`.
    pub fn setting(self) -> &'static str {
        match self {
            OtlpSignal::Traces => "otlp_traces_url",
            OtlpSignal::Metrics => "otlp_metrics_url",
            OtlpSignal::Logs => "otlp_logs_url",
        }
    }

    /// An export with nothing in it: what `Test` posts.
    pub fn empty_export(self) -> &'static str {
        match self {
            OtlpSignal::Traces => r#"{"resourceSpans":[]}"#,
            OtlpSignal::Metrics => r#"{"resourceMetrics":[]}"#,
            OtlpSignal::Logs => r#"{"resourceLogs":[]}"#,
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum OtlpSource {
    /// No address is set.
    #[default]
    Off,
    /// The address saved in `settings.json`: sent without headers.
    Settings,
    /// A variable set the address or turned the signal off.
    Environment,
    /// The policy turned the signal off.
    Policy,
}

/// Where one signal goes while the app runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignalConfig {
    /// None: the signal is not exported.
    pub url: Option<String>,
    pub headers: Vec<(String, String)>,
    pub source: OtlpSource,
    /// The variable that decided, when one did.
    pub variable: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    /// In the order of `OtlpSignal::ALL`.
    pub signals: [SignalConfig; 3],
    /// What was set and not used, in words for the settings page. A warning names a variable, never its value.
    pub warnings: Vec<String>,
    /// Why nothing at all is exported, when a variable says so.
    pub disabled: Option<String>,
    /// What `OTEL_RESOURCE_ATTRIBUTES` adds to the resource of every export.
    pub resource: Vec<(String, String)>,
}

impl Config {
    pub fn signal(&self, signal: OtlpSignal) -> &SignalConfig {
        &self.signals[signal.index()]
    }

    pub fn exports(&self) -> bool {
        self.signals.iter().any(|signal| signal.url.is_some())
    }
}

/// `%41` and the like as the bytes they stand for. None when a `%` is not followed by two hex digits or the bytes are
/// not UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = text.get(at + 1..at + 3).filter(|hex| hex.bytes().all(|byte| byte.is_ascii_hexdigit()))?;
            decoded.push(u8::from_str_radix(hex, 16).ok()?);
            at += 3;
        } else {
            decoded.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

/// `name=value,name=value` as OpenTelemetry writes a list into a variable: each value percent-encoded and, with
/// `encoded_names`, each name too. None when an entry has no name or does not decode: the list is then used not at
/// all, as T3 Code does. A name given twice keeps its last value.
fn parse_pairs(text: &str, encoded_names: bool) -> Option<Vec<(String, String)>> {
    let mut pairs: Vec<(String, String)> = Vec::new();
    for entry in text.split(',').filter(|entry| !entry.trim().is_empty()) {
        let (name, value) = entry.split_once('=')?;
        let name = if encoded_names { percent_decode(name.trim())? } else { name.trim().to_string() };
        if name.is_empty() {
            return None;
        }
        let value = percent_decode(value.trim())?;
        match pairs.iter_mut().find(|(known, _)| *known == name) {
            Some(known) => known.1 = value,
            None => pairs.push((name, value)),
        }
    }
    Some(pairs)
}

/// The headers a variable lists. A list that cannot be read whole gives none: an export without the header that was
/// meant would only be refused.
fn parse_headers(text: &str) -> Option<Vec<(String, String)>> {
    parse_pairs(text, false)
}

/// `base` with the signal's path after its own, as OpenTelemetry reads the address all signals share. The query
/// stays a query: an intake may take its key there.
fn with_signal_path(base: &str, name: &str) -> String {
    let (base, _) = base.split_once('#').unwrap_or((base, ""));
    let (path, query) = base.split_once('?').map_or((base, None), |(path, query)| (path, Some(query)));
    let slash = if path.ends_with('/') { "" } else { "/" };
    match query {
        Some(query) => format!("{path}{slash}v1/{name}?{query}"),
        None => format!("{path}{slash}v1/{name}"),
    }
}

/// The variable that turns every export off, when one does. Agent's own outranks OpenTelemetry's both ways, as T3
/// Code's does: set to a no, it lets export run beside `OTEL_SDK_DISABLED=true`.
fn sdk_disabled(env: &Env, warnings: &mut Vec<String>) -> Option<&'static str> {
    for variable in SDK_DISABLED {
        if env.var(variable).is_none() {
            continue;
        }
        match env.flag(variable) {
            Some(true) => return Some(variable),
            Some(false) => return None,
            None => warnings.push(format!("{variable} is not a yes or a no, so it is ignored.")),
        }
    }
    None
}

/// Whether the protocol a variable asks for lets `name` go out, and the variable that stops it when not. Agent
/// speaks http/json: http/protobuf is sent as JSON and said so, anything else turns the signal off.
fn protocol_allows(env: &Env, variables: &[String], name: &str, warnings: &mut Vec<String>) -> Result<(), String> {
    let Some((variable, protocol)) = variables.iter().find_map(|variable| env.var(variable).map(|value| (variable, value.to_ascii_lowercase()))) else { return Ok(()) };
    match protocol.as_str() {
        "http/json" => Ok(()),
        "http/protobuf" => {
            warnings.push(format!("{variable} asks for http/protobuf. Agent sends OTLP as http/json; a receiver that takes only protobuf rejects it."));
            Ok(())
        }
        _ => {
            warnings.push(format!("{variable} asks for a protocol Agent does not speak. Agent sends OTLP as http/json only, so {name} are not exported."));
            Err(variable.clone())
        }
    }
}

/// `url` as a client may see it: no user name or password, and no value of the query.
pub fn redact_url(url: &str) -> String {
    let (url, _) = url.split_once('#').unwrap_or((url, ""));
    let (base, query) = url.split_once('?').map_or((url, None), |(base, query)| (base, Some(query)));
    let base = match base.split_once("://") {
        Some((scheme, rest)) => {
            let end = rest.find('/').unwrap_or(rest.len());
            let host = rest[..end].rsplit_once('@').map_or(&rest[..end], |(_, host)| host);
            format!("{scheme}://{host}{}", &rest[end..])
        }
        None => base.to_string(),
    };
    match query {
        Some(query) => {
            let pairs: Vec<String> = query.split('&').map(|pair| pair.split_once('=').map_or(pair.to_string(), |(name, _)| format!("{name}={SECRET}"))).collect();
            format!("{base}?{}", pairs.join("&"))
        }
        None => base,
    }
}

fn setting(layer: &Value, signal: OtlpSignal) -> Option<&str> {
    layer.get(SETTINGS)?.get(signal.setting())?.as_str().map(str::trim)
}

/// The address each signal goes to, from the environment first and the settings after it.
pub fn resolve(env: &Env, layers: &Layers) -> Config {
    let mut config = Config::default();
    match sdk_disabled(env, &mut config.warnings) {
        // With every export off, the signals' own variables are not read: nothing is said about an address nobody uses.
        Some(variable) => {
            let anyway = if variable == SDK_DISABLED[0] { String::new() } else { format!(" {}=false lets Agent export anyway.", SDK_DISABLED[0]) };
            config.disabled = Some(format!("{variable} is true, so Agent exports nothing.{anyway}"));
            config.signals = std::array::from_fn(|_| SignalConfig { url: None, headers: Vec::new(), source: OtlpSource::Environment, variable: Some(variable.to_string()) });
        }
        None => {
            for signal in OtlpSignal::ALL {
                config.signals[signal.index()] = resolve_signal(env, layers, signal, &mut config.warnings);
            }
        }
    }
    if let Some(listed) = env.var(RESOURCE_ATTRIBUTES) {
        match parse_pairs(listed, true) {
            Some(attributes) => config.resource = attributes,
            // What the list holds stays out of the warning: an attribute can carry a credential.
            None => config.warnings.push(format!("{RESOURCE_ATTRIBUTES} is not a list of percent-encoded key=value pairs, so it is ignored.")),
        }
    }
    config.warnings.sort();
    config.warnings.dedup();
    config
}

fn resolve_signal(env: &Env, layers: &Layers, signal: OtlpSignal, warnings: &mut Vec<String>) -> SignalConfig {
    let (name, upper) = (signal.name(), signal.name().to_ascii_uppercase());
    let off = |source, variable: Option<&str>| SignalConfig { url: None, headers: Vec::new(), source, variable: variable.map(str::to_string) };
    // A policy restricts: an empty address there turns the signal off, a set one is not Agent's to follow.
    match setting(&layers.policy, signal) {
        Some("") => return off(OtlpSource::Policy, None),
        Some(_) => warnings.push(format!("{} sets an OTLP {name} address. Agent ignores it: a policy can turn export off, not on.", ade_core::policy::PATH)),
        None => {}
    }
    let own = format!("AGENT_OTLP_{upper}_URL");
    let imported = format!("T3CODE_OTLP_{upper}_URL");
    let own_protocol = [OWN_PROTOCOL.to_string()];
    let specific = format!("OTEL_EXPORTER_OTLP_{upper}_ENDPOINT");
    let general = "OTEL_EXPORTER_OTLP_ENDPOINT";
    // Agent's own variable is asked first, as T3 Code asks its own: it exports whatever the standard variables say.
    let from_environment = if let Some(url) = env.var(&own) {
        Some((own.clone(), url.to_string(), vec!["AGENT_OTLP_HEADERS".to_string()], own_protocol.to_vec()))
    } else if env.flag("AGENT_USE_T3_OTLP") == Some(true)
        && let Some(url) = env.var(&imported)
    {
        // A T3 collector must never receive Agent data implicitly. Keep headers
        // paired with the exact source that supplied the collector address.
        Some((imported, url.to_string(), vec!["T3CODE_OTLP_HEADERS".into()], vec!["T3CODE_OTLP_PROTOCOL".into()]))
    } else {
        // OpenTelemetry's list of exporters for the signal: `none` turns the standard and the saved address off,
        // unless `otlp` is named beside it.
        let exporter = format!("OTEL_{upper}_EXPORTER");
        if let Some(named) = env.var(&exporter) {
            let entries: Vec<String> = named.split(',').map(|entry| entry.trim().to_ascii_lowercase()).filter(|entry| !entry.is_empty()).collect();
            let names = |wanted: &str| entries.iter().any(|entry| entry == wanted);
            if entries.iter().any(|entry| !matches!(entry.as_str(), "otlp" | "none")) {
                warnings.push(format!("{exporter} names an exporter Agent does not have. Agent exports OTLP only, so that name is ignored."));
            }
            if names("none") && !names("otlp") {
                return off(OtlpSource::Environment, Some(exporter.as_str()));
            }
        }
        let headers = vec![format!("OTEL_EXPORTER_OTLP_{upper}_HEADERS"), "OTEL_EXPORTER_OTLP_HEADERS".to_string()];
        let protocols = vec![format!("OTEL_EXPORTER_OTLP_{upper}_PROTOCOL"), "OTEL_EXPORTER_OTLP_PROTOCOL".to_string()];
        if let Some(url) = env.var(&specific) {
            Some((specific.clone(), url.to_string(), headers, protocols))
        } else {
            env.var(general).map(|base| (general.to_string(), with_signal_path(base, name), headers, protocols))
        }
    };
    if let Some((variable, url, header_variables, protocol_variables)) = from_environment {
        if let Err(reason) = http::parse(&url) {
            warnings.push(format!("{variable} is not an address Agent can export to ({reason}), so {name} are not exported."));
            return off(OtlpSource::Environment, Some(variable.as_str()));
        }
        // Both are read before either stops the signal, so the page names everything that has to be put right.
        let protocol = protocol_allows(env, &protocol_variables, name, warnings);
        // The first headers variable that is set is the one that counts, readable or not.
        let headers = match header_variables.iter().find_map(|header_variable| env.var(header_variable).map(|value| (header_variable, parse_headers(value)))) {
            Some((_, Some(headers))) => Ok(headers),
            Some((header_variable, None)) => {
                warnings.push(format!("{header_variable} is not a list of name=value pairs with percent-encoded values, so {name} are not exported."));
                Err(header_variable.clone())
            }
            None => Ok(Vec::new()),
        };
        return match (protocol, headers) {
            (Ok(()), Ok(headers)) => SignalConfig { url: Some(url), headers, source: OtlpSource::Environment, variable: Some(variable) },
            (Err(stopped), _) | (_, Err(stopped)) => off(OtlpSource::Environment, Some(stopped.as_str())),
        };
    }
    match setting(&layers.user, signal) {
        Some(url) if !url.is_empty() => match http::parse(url) {
            // A saved address goes out in the protocol Agent's own variable names, as an address in Agent's variable does.
            Ok(_) => match protocol_allows(env, &own_protocol, name, warnings) {
                Ok(()) => SignalConfig { url: Some(url.to_string()), headers: Vec::new(), source: OtlpSource::Settings, variable: None },
                Err(protocol_variable) => off(OtlpSource::Environment, Some(protocol_variable.as_str())),
            },
            Err(reason) => {
                warnings.push(format!("The saved {name} address cannot be used ({reason}), so {name} are not exported."));
                off(OtlpSource::Off, None)
            }
        },
        _ => off(OtlpSource::Off, None),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct OtlpSignalState {
    pub signal: OtlpSignal,
    /// The address in `settings.json`, as the user typed it.
    pub saved: String,
    /// Where the running app sends this signal, without credentials; None when it is not exported.
    pub running: Option<String>,
    pub source: OtlpSource,
    pub variable: Option<String>,
    /// What is saved differs from what runs: a restart applies it.
    pub restart_needed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct OtlpState {
    pub signals: Vec<OtlpSignalState>,
    pub warnings: Vec<String>,
    pub disabled: Option<String>,
    /// The policy file, when it keeps the addresses from being changed.
    pub locked: Option<String>,
    /// Always `http/json`.
    pub protocol: String,
}

/// What the settings page shows: `running` is the configuration read at start, `layers` the settings as they are now.
pub fn state(running: &Config, env: &Env, layers: &Layers) -> OtlpState {
    let saved = resolve(env, layers);
    let signals = OtlpSignal::ALL
        .into_iter()
        .map(|signal| {
            let (now, then) = (running.signal(signal), saved.signal(signal));
            OtlpSignalState {
                signal,
                saved: setting(&layers.user, signal).unwrap_or_default().to_string(),
                running: now.url.as_deref().map(redact_url),
                source: now.source,
                variable: now.variable.clone(),
                restart_needed: now.url != then.url,
            }
        })
        .collect();
    let mut warnings = running.warnings.clone();
    warnings.extend(saved.warnings.into_iter().filter(|warning| !running.warnings.contains(warning)));
    let locked = layers.policy.get(SETTINGS).is_some_and(|value| !value.is_null()).then(|| ade_core::policy::PATH.to_string());
    OtlpState { signals, warnings, disabled: running.disabled.clone(), locked, protocol: "http/json".to_string() }
}

/// Saves the addresses given; None leaves a signal as it is and an empty one removes it. Nothing is written when any
/// of them is refused.
pub fn save(store: &mut ade_core::store::Store, addresses: [Option<String>; 3]) -> Result<(), String> {
    let mut changes = Vec::new();
    for (signal, address) in OtlpSignal::ALL.into_iter().zip(addresses) {
        let Some(address) = address else { continue };
        let address = address.trim().to_string();
        if !address.is_empty() {
            http::parse(&address).map_err(|reason| format!("The {} address was not saved: {reason} Nothing was changed.", signal.name()))?;
        }
        changes.push((signal, address));
    }
    for (signal, address) in changes {
        let value = (!address.is_empty()).then_some(Value::String(address));
        store.set_key(None, &[SETTINGS, signal.setting()], value).map_err(|error| format!("The {} address was not saved: {error}", signal.name()))?;
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum OtlpCheck {
    /// A 2xx answer.
    Accepted {
        latency_ms: u32,
    },
    /// Any other HTTP answer, a redirect included: it is not followed.
    Rejected {
        status: u16,
        latency_ms: u32,
    },
    Unreachable {
        timed_out: bool,
        message: String,
    },
}

/// Posts an empty export to `url`, or to the address that runs for `signal` when `url` is None. The environment's
/// headers go only to the address the environment set: one typed into the page could be anyone's.
pub fn check(running: &Config, signal: OtlpSignal, url: Option<&str>, timeout: Duration) -> Result<OtlpCheck, String> {
    let current = running.signal(signal);
    let url = match url.map(str::trim).filter(|url| !url.is_empty()) {
        Some(url) => url,
        None => current.url.as_deref().ok_or_else(|| format!("No {} address is set, so there is nothing to test. Enter one first.", signal.name()))?,
    };
    http::parse(url)?;
    let headers: &[(String, String)] = if current.source == OtlpSource::Environment && current.url.as_deref() == Some(url) { &current.headers } else { &[] };
    let started = Instant::now();
    let answer = http::post(&Request { url, headers, body: signal.empty_export().as_bytes(), timeout });
    let latency_ms = started.elapsed().as_millis().min(u128::from(u32::MAX)) as u32;
    Ok(match answer {
        Ok(status) if (200..300).contains(&status) => OtlpCheck::Accepted { latency_ms },
        Ok(status) => OtlpCheck::Rejected { status, latency_ms },
        Err(Failure::TimedOut) => OtlpCheck::Unreachable { timed_out: true, message: format!("No answer within {} s.", timeout.as_secs().max(1)) },
        Err(Failure::Unreachable(message) | Failure::Invalid(message)) => OtlpCheck::Unreachable { timed_out: false, message: redact(&message) },
    })
}

fn attribute(key: &str, value: &str) -> Value {
    json!({ "key": key, "value": { "stringValue": value } })
}

/// A random id for one run of the app, written as a version 4 UUID. It is new at every start and kept nowhere, so
/// it tells a receiver two runs apart and nothing about the machine or its user.
fn instance_id() -> String {
    let hex = super::trace::random_hex(16);
    // The two fields a version 4 UUID fixes: the version, and the variant in the top two bits of the next group.
    let variant = ["8", "9", "a", "b"][usize::from(u8::from_str_radix(&hex[16..17], 16).unwrap_or(0) & 3)];
    format!("{}-{}-4{}-{variant}{}-{}", &hex[..8], &hex[8..12], &hex[13..16], &hex[17..20], &hex[20..])
}

/// What every export says about its sender: Agent's own attributes, then the `operator`'s. The name and the version
/// stay Agent's, as T3 Code keeps its own, and the instance id is the operator's when they gave one. The machine's
/// name and the user's are sent only when the operator wrote them into the list.
pub fn resource(version: &str, operator: &[(String, String)]) -> Value {
    let own = [("service.name", "agent"), ("service.version", version), ("os.type", std::env::consts::OS), ("host.arch", std::env::consts::ARCH)];
    let mut attributes: Vec<Value> = own.iter().map(|(key, value)| attribute(key, value)).collect();
    let operator: Vec<&(String, String)> = operator.iter().filter(|(key, value)| !own.iter().any(|(known, _)| known == key) && !(key == INSTANCE_ID && value.is_empty())).collect();
    if !operator.iter().any(|(key, _)| key == INSTANCE_ID) {
        attributes.push(attribute(INSTANCE_ID, &instance_id()));
    }
    attributes.extend(operator.iter().map(|(key, value)| attribute(key, value)));
    json!({ "attributes": attributes })
}

pub fn traces_body(spans: &[SpanRecord], resource: &Value) -> String {
    let spans: Vec<Value> = spans
        .iter()
        .map(|span| {
            let mut attributes: Vec<Value> = span.attributes.iter().map(|(key, value)| attribute(key, value)).collect();
            if span.status.code == StatusCode::Interrupted {
                attributes.push(json!({ "key": "agent.interrupted", "value": { "boolValue": true } }));
            }
            let events: Vec<Value> =
                span.events.iter().map(|event| json!({ "timeUnixNano": event.time_unix_nano, "name": event.level, "attributes": [attribute("message", &event.message)] })).collect();
            let mut exported = json!({
                "traceId": span.trace_id,
                "spanId": span.span_id,
                "name": span.name,
                "kind": 1,
                "startTimeUnixNano": span.start_time_unix_nano,
                "endTimeUnixNano": span.end_time_unix_nano,
                "attributes": attributes,
                "events": events,
                "status": if span.status.code == StatusCode::Error { json!({ "code": 2, "message": span.status.message.clone().unwrap_or_default() }) } else { json!({}) },
            });
            if let Some(parent) = &span.parent_span_id {
                exported["parentSpanId"] = json!(parent);
            }
            exported
        })
        .collect();
    json!({ "resourceSpans": [{ "resource": resource, "scopeSpans": [{ "scope": { "name": "agent.app" }, "spans": spans }] }] }).to_string()
}

/// A line of the log for the receiver. The line's own time is local and names no zone, so the record's time is when it
/// was read and the line's stays an attribute.
pub fn logs_body(lines: &[logs::LogLine], now_ns: u128, resource: &Value) -> String {
    let records: Vec<Value> = lines
        .iter()
        .map(|line| {
            let (number, text) = match line.level {
                LogLevel::Error => (17, "ERROR"),
                LogLevel::Warning => (13, "WARN"),
                LogLevel::Info => (9, "INFO"),
            };
            let attributes: Vec<Value> = line.at.iter().map(|at| attribute("log.timestamp", at)).collect();
            json!({ "timeUnixNano": now_ns.to_string(), "observedTimeUnixNano": now_ns.to_string(), "severityNumber": number, "severityText": text, "body": { "stringValue": line.text }, "attributes": attributes })
        })
        .collect();
    json!({ "resourceLogs": [{ "resource": resource, "scopeLogs": [{ "scope": { "name": "agent.log" }, "logRecords": records }] }] }).to_string()
}

/// One group of processes at one moment, for the metrics export.
#[derive(Clone, Debug, PartialEq)]
pub struct MetricPoint {
    pub group: &'static str,
    pub process_count: u32,
    pub cpu_percent: f64,
    pub resident_bytes: u64,
}

pub fn metrics_body(points: &[MetricPoint], now_ns: u128, resource: &Value) -> String {
    let gauge = |name: &str, unit: &str, value: &dyn Fn(&MetricPoint) -> Value| {
        let points: Vec<Value> = points
            .iter()
            .map(|point| {
                let mut data = json!({ "timeUnixNano": now_ns.to_string(), "attributes": [attribute("group", point.group)] });
                // OTLP's JSON writes a 64-bit integer as a string.
                let (key, value) = match value(point) {
                    value if value.is_f64() => ("asDouble", value),
                    value => ("asInt", json!(value.to_string())),
                };
                data[key] = value;
                data
            })
            .collect();
        json!({ "name": name, "unit": unit, "gauge": { "dataPoints": points } })
    };
    let metrics = vec![
        gauge("agent.process.count", "{process}", &|point| json!(point.process_count)),
        gauge("agent.process.cpu.percent", "%", &|point| json!(point.cpu_percent)),
        gauge("agent.process.memory.resident", "By", &|point| json!(point.resident_bytes)),
    ];
    json!({ "resourceMetrics": [{ "resource": resource, "scopeMetrics": [{ "scope": { "name": "agent.processes" }, "metrics": metrics }] }] }).to_string()
}

/// Reads what the log gained since the last read, a line at a time.
struct LogFollower {
    path: PathBuf,
    offset: u64,
    lines: logs::Lines,
}

impl LogFollower {
    /// Starts at the log's end: what was written before export began is not sent.
    fn new(path: PathBuf) -> LogFollower {
        let offset = std::fs::metadata(&path).map_or(0, |meta| meta.len());
        LogFollower { path, offset, lines: logs::Lines::default() }
    }

    fn read(&mut self) -> Vec<logs::LogLine> {
        use std::io::{Read as _, Seek as _};
        let Ok(mut file) = std::fs::File::open(&self.path) else { return Vec::new() };
        let size = file.metadata().map_or(0, |meta| meta.len());
        if size < self.offset {
            // The log was rotated: the file is a new one.
            self.offset = 0;
        }
        // A burst longer than one export holds loses its start, not the app's time.
        let mut skipped = false;
        if size - self.offset > MAX_LOG_BYTES {
            self.offset = size - MAX_LOG_BYTES;
            skipped = true;
        }
        let mut bytes = Vec::new();
        if file.seek(std::io::SeekFrom::Start(self.offset)).is_err() || file.take(MAX_LOG_BYTES).read_to_end(&mut bytes).is_err() {
            return Vec::new();
        }
        // A line still being written waits for its end.
        let Some(end) = bytes.iter().rposition(|byte| *byte == b'\n') else { return Vec::new() };
        self.offset += end as u64 + 1;
        let text = String::from_utf8_lossy(&bytes[..end]);
        let mut lines: Vec<logs::LogLine> =
            text.lines().skip(usize::from(skipped)).filter_map(|line| self.lines.line(line)).map(|line| logs::parse(&super::trace::clean(&line, MAX_LOG_LINE))).collect();
        let extra = lines.len().saturating_sub(MAX_LOG_LINES);
        drop(lines.drain(..extra));
        lines
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportStats {
    pub sent: [u64; 3],
    pub failed: [u64; 3],
    pub last_error: Option<String>,
}

/// Posts what the app recorded to the addresses of `config`. `flush` is one round; `start` runs rounds on a thread.
pub struct Exporter {
    config: Config,
    tracer: Tracer,
    resource: Value,
    log: Option<LogFollower>,
    metrics: Box<dyn Fn() -> Vec<MetricPoint> + Send>,
    stats: Arc<Mutex<ExportStats>>,
    /// Per signal: how many rounds failed in a row, and when the next try is due.
    waits: [(u32, Option<Instant>); 3],
    last_metrics: Option<Instant>,
}

impl Exporter {
    pub fn new(config: Config, tracer: Tracer, root: &Path, version: &str, metrics: Box<dyn Fn() -> Vec<MetricPoint> + Send>) -> Exporter {
        tracer.set_exporting(config.signal(OtlpSignal::Traces).url.is_some());
        let log = config.signal(OtlpSignal::Logs).url.is_some().then(|| LogFollower::new(ade_core::log::log_path(root)));
        // Made once, so the three signals of one run name the same instance.
        let sender = resource(version, &config.resource);
        Exporter { config, tracer, resource: sender, log, metrics, stats: Arc::default(), waits: Default::default(), last_metrics: None }
    }

    #[cfg(test)]
    pub fn stats(&self) -> Arc<Mutex<ExportStats>> {
        self.stats.clone()
    }

    /// One round: the spans that ended, the log's new lines, and the process metrics when a minute has passed.
    pub fn flush(&mut self, now: Instant, now_ns: u128) {
        if self.due(OtlpSignal::Traces, now) {
            let spans = self.tracer.drain(MAX_SPANS);
            if !spans.is_empty() {
                let body = traces_body(&spans, &self.resource);
                self.send(OtlpSignal::Traces, &body, now);
            }
        }
        if self.due(OtlpSignal::Logs, now)
            && let Some(lines) = self.log.as_mut().map(LogFollower::read).filter(|lines| !lines.is_empty())
        {
            let body = logs_body(&lines, now_ns, &self.resource);
            self.send(OtlpSignal::Logs, &body, now);
        }
        if self.due(OtlpSignal::Metrics, now) && self.last_metrics.is_none_or(|last| now.duration_since(last) >= METRICS_EVERY) {
            self.last_metrics = Some(now);
            let points = (self.metrics)();
            if !points.is_empty() {
                let body = metrics_body(&points, now_ns, &self.resource);
                self.send(OtlpSignal::Metrics, &body, now);
            }
        }
    }

    fn due(&self, signal: OtlpSignal, now: Instant) -> bool {
        self.config.signal(signal).url.is_some() && self.waits[signal.index()].1.is_none_or(|until| now >= until)
    }

    /// A batch that is refused is dropped, not kept: a receiver that is down must not grow the app.
    fn send(&mut self, signal: OtlpSignal, body: &str, now: Instant) {
        let endpoint = self.config.signal(signal);
        let Some(url) = endpoint.url.as_deref() else { return };
        let failure = match http::post(&Request { url, headers: &endpoint.headers, body: body.as_bytes(), timeout: EXPORT_TIMEOUT }) {
            Ok(status) if (200..300).contains(&status) => None,
            Ok(status) => Some(format!("the receiver answered HTTP {status}")),
            Err(Failure::TimedOut) => Some("the receiver did not answer in time".to_string()),
            Err(Failure::Unreachable(message) | Failure::Invalid(message)) => Some(redact(&message)),
        };
        let mut stats = self.stats.lock().unwrap_or_else(PoisonError::into_inner);
        let wait = &mut self.waits[signal.index()];
        match failure {
            None => {
                stats.sent[signal.index()] += 1;
                *wait = (0, None);
            }
            Some(failure) => {
                stats.failed[signal.index()] += 1;
                if wait.0 == 0 {
                    // Once a streak, so a receiver that stays down does not fill the log it is sent.
                    eprintln!("ade: the OTLP {} export failed: {failure}. Agent keeps running and tries again later.", signal.name());
                }
                stats.last_error = Some(failure);
                *wait = (wait.0 + 1, Some(now + (FLUSH_EVERY * 2u32.saturating_pow(wait.0.min(8))).min(MAX_BACKOFF)));
            }
        }
    }

    /// Runs rounds until `stop` is set. Only called with an address set for some signal.
    pub fn start(mut self, stop: Arc<AtomicBool>) {
        let spawned = std::thread::Builder::new().name("otlp-export".into()).spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(FLUSH_EVERY);
                let now_ns = u128::from(super::time::now_ms()) * 1_000_000;
                self.flush(Instant::now(), now_ns);
            }
        });
        if let Err(error) = spawned {
            eprintln!("ade: the OTLP exporter did not start: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use serde_json::json;

    use super::super::env::test_support::{env, scratch};
    use super::super::http::test_support::{Answer, Receiver, closed_port};
    use super::*;

    fn layers(user: Value, policy: Value) -> Layers {
        Layers { user, policy }
    }

    fn resolved(vars: &[(&str, &str)], user: Value, policy: Value) -> Config {
        let root = scratch("otlp-resolve");
        let config = resolve(&env(&root, vars), &layers(user, policy));
        let _ = std::fs::remove_dir_all(&root);
        config
    }

    fn urls(config: &Config) -> [Option<&str>; 3] {
        [config.signals[0].url.as_deref(), config.signals[1].url.as_deref(), config.signals[2].url.as_deref()]
    }

    #[test]
    fn nothing_set_exports_nothing() {
        let config = resolved(&[], json!({}), json!({}));
        assert_eq!(urls(&config), [None, None, None]);
        assert!(!config.exports() && config.warnings.is_empty() && config.disabled.is_none());
        assert!(config.signals.iter().all(|signal| signal.source == OtlpSource::Off && signal.headers.is_empty()));
    }

    #[test]
    fn the_running_address_comes_from_the_environment_before_the_settings() {
        let user = json!({"observability": {"otlp_traces_url": "http://saved:4318/v1/traces", "otlp_logs_url": " http://saved:4318/v1/logs "}});
        let saved = resolved(&[], user.clone(), json!({}));
        assert_eq!(urls(&saved), [Some("http://saved:4318/v1/traces"), None, Some("http://saved:4318/v1/logs")]);
        assert!(saved.signals.iter().all(|signal| signal.headers.is_empty()), "a saved address has no headers");
        assert_eq!(saved.signals[0].source, OtlpSource::Settings);

        let general = resolved(
            &[("OTEL_EXPORTER_OTLP_ENDPOINT", "http://collector:4318/"), ("OTEL_EXPORTER_OTLP_HEADERS", "authorization=Bearer%20fake-header-value, x-scope = tenant-1")],
            user.clone(),
            json!({}),
        );
        assert_eq!(urls(&general), [Some("http://collector:4318/v1/traces"), Some("http://collector:4318/v1/metrics"), Some("http://collector:4318/v1/logs")]);
        let headers = vec![("authorization".to_string(), "Bearer fake-header-value".to_string()), ("x-scope".to_string(), "tenant-1".to_string())];
        assert!(general.signals.iter().all(|signal| signal.headers == headers && signal.source == OtlpSource::Environment && signal.variable.as_deref() == Some("OTEL_EXPORTER_OTLP_ENDPOINT")));

        let specific = resolved(
            &[
                ("OTEL_EXPORTER_OTLP_ENDPOINT", "http://collector:4318"),
                ("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT", "http://traces:4318/custom"),
                ("OTEL_EXPORTER_OTLP_TRACES_HEADERS", "x-traces=1"),
                ("OTEL_EXPORTER_OTLP_HEADERS", "x-general=1"),
                ("AGENT_OTLP_LOGS_URL", "https://agent-logs.example/v1/logs"),
                ("AGENT_OTLP_HEADERS", "x-agent=1"),
            ],
            user,
            json!({}),
        );
        assert_eq!(urls(&specific), [Some("http://traces:4318/custom"), Some("http://collector:4318/v1/metrics"), Some("https://agent-logs.example/v1/logs")]);
        assert_eq!(specific.signals[0].headers, [("x-traces".to_string(), "1".to_string())], "the signal's own headers win");
        assert_eq!(specific.signals[1].headers, [("x-general".to_string(), "1".to_string())]);
        assert_eq!(specific.signals[2].headers, [("x-agent".to_string(), "1".to_string())], "Agent's address takes Agent's headers only");
        assert_eq!(specific.signals[2].variable.as_deref(), Some("AGENT_OTLP_LOGS_URL"));
    }

    #[test]
    fn explicit_import_keeps_each_collectors_headers_separate() {
        let config = resolved(
            &[
                ("AGENT_USE_T3_OTLP", "true"),
                ("T3CODE_OTLP_TRACES_URL", "http://t3:4318/v1/traces"),
                ("T3CODE_OTLP_LOGS_URL", "http://t3:4318/v1/logs"),
                ("T3CODE_OTLP_HEADERS", "x-t3=1"),
                ("AGENT_OTLP_LOGS_URL", "http://agent:4318/v1/logs"),
                ("AGENT_OTLP_HEADERS", "x-agent=2"),
                ("OTEL_EXPORTER_OTLP_HEADERS", "x-standard=3"),
            ],
            json!({"observability":{"otlp_metrics_url":"http://saved:4318/v1/metrics"}}),
            json!({}),
        );
        assert_eq!(urls(&config), [Some("http://t3:4318/v1/traces"), Some("http://saved:4318/v1/metrics"), Some("http://agent:4318/v1/logs")]);
        assert_eq!(config.signals[0].headers, [("x-t3".to_owned(), "1".to_owned())]);
        assert!(config.signals[1].headers.is_empty());
        assert_eq!(config.signals[2].headers, [("x-agent".to_owned(), "2".to_owned())]);
    }

    #[test]
    fn the_running_configuration_ignores_t3_variables_and_obeys_the_off_switches() {
        let t3 = resolved(&[("T3CODE_OTLP_TRACES_URL", "http://t3:4318/v1/traces"), ("T3CODE_OTLP_HEADERS", "x=1")], json!({}), json!({}));
        assert!(!t3.exports());
        let none = resolved(&[("OTEL_EXPORTER_OTLP_ENDPOINT", "http://collector:4318"), ("OTEL_METRICS_EXPORTER", "None")], json!({}), json!({}));
        assert_eq!(urls(&none), [Some("http://collector:4318/v1/traces"), None, Some("http://collector:4318/v1/logs")]);
        assert_eq!((none.signals[1].source, none.signals[1].variable.as_deref()), (OtlpSource::Environment, Some("OTEL_METRICS_EXPORTER")));
        for variable in SDK_DISABLED {
            let disabled = resolved(&[("OTEL_EXPORTER_OTLP_ENDPOINT", "http://collector:4318"), (variable, "true")], json!({"observability": {"otlp_logs_url": "http://saved/v1/logs"}}), json!({}));
            assert!(!disabled.exports(), "{variable}");
            let anyway = if variable == "OTEL_SDK_DISABLED" { " AGENT_OTEL_SDK_DISABLED=false lets Agent export anyway." } else { "" };
            assert_eq!(disabled.disabled, Some(format!("{variable} is true, so Agent exports nothing.{anyway}")));
            assert!(disabled.signals.iter().all(|signal| signal.headers.is_empty() && signal.variable.as_deref() == Some(variable)));
        }
        assert!(resolved(&[("OTEL_EXPORTER_OTLP_ENDPOINT", "http://collector:4318"), ("OTEL_SDK_DISABLED", "false")], json!({}), json!({})).exports());
    }

    #[test]
    fn agents_own_switch_outranks_the_standard_one_both_ways() {
        let collector = ("OTEL_EXPORTER_OTLP_ENDPOINT", "http://collector:4318");
        let anyway = resolved(&[collector, ("OTEL_SDK_DISABLED", "true"), ("AGENT_OTEL_SDK_DISABLED", "false")], json!({}), json!({}));
        assert!(anyway.exports() && anyway.disabled.is_none() && anyway.warnings.is_empty(), "Agent's own no lets export run: {anyway:?}");
        let own = resolved(&[collector, ("OTEL_SDK_DISABLED", "false"), ("AGENT_OTEL_SDK_DISABLED", " On ")], json!({}), json!({}));
        assert_eq!((own.exports(), own.disabled.as_deref()), (false, Some("AGENT_OTEL_SDK_DISABLED is true, so Agent exports nothing.")));

        // A word that is neither a yes nor a no decides nothing and is said, without the word.
        let unreadable = resolved(&[collector, ("OTEL_SDK_DISABLED", "true"), ("AGENT_OTEL_SDK_DISABLED", "fake-maybe")], json!({}), json!({}));
        assert!(!unreadable.exports(), "the standard switch is still in charge");
        assert_eq!(unreadable.warnings, ["AGENT_OTEL_SDK_DISABLED is not a yes or a no, so it is ignored."]);
        let neither = resolved(&[collector, ("OTEL_SDK_DISABLED", "fake-maybe")], json!({}), json!({}));
        assert!(neither.exports() && neither.disabled.is_none());
        assert_eq!(neither.warnings, ["OTEL_SDK_DISABLED is not a yes or a no, so it is ignored."]);

        // With every export off, nothing is said about an address nobody uses.
        let quiet = resolved(&[("OTEL_EXPORTER_OTLP_ENDPOINT", "grpc://collector:4317"), ("OTEL_EXPORTER_OTLP_HEADERS", "fake-broken-entry"), ("OTEL_SDK_DISABLED", "true")], json!({}), json!({}));
        assert!(!quiet.exports() && quiet.warnings.is_empty(), "{:?}", quiet.warnings);
    }

    #[test]
    fn the_shared_address_gets_the_signals_path_before_its_query() {
        assert_eq!(with_signal_path("http://collector:4318", "traces"), "http://collector:4318/v1/traces");
        assert_eq!(with_signal_path("http://collector:4318/", "metrics"), "http://collector:4318/v1/metrics");
        assert_eq!(with_signal_path("https://intake.example/otlp/?api-key=fake-query-value#fake-fragment", "logs"), "https://intake.example/otlp/v1/logs?api-key=fake-query-value");
        assert_eq!(with_signal_path("https://intake.example/otlp?a=1&b=2", "traces"), "https://intake.example/otlp/v1/traces?a=1&b=2");

        let config = resolved(&[("OTEL_EXPORTER_OTLP_ENDPOINT", "https://intake.example/otlp?api-key=fake-query-value")], json!({}), json!({}));
        assert_eq!(
            urls(&config),
            [
                Some("https://intake.example/otlp/v1/traces?api-key=fake-query-value"),
                Some("https://intake.example/otlp/v1/metrics?api-key=fake-query-value"),
                Some("https://intake.example/otlp/v1/logs?api-key=fake-query-value")
            ]
        );
        assert!(config.warnings.is_empty(), "{:?}", config.warnings);
        // A signal's own address is used as it is written, query and all.
        let own = resolved(&[("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT", "https://intake.example/custom?api-key=fake-query-value")], json!({}), json!({}));
        assert_eq!(urls(&own), [Some("https://intake.example/custom?api-key=fake-query-value"), None, None]);
    }

    #[test]
    fn the_operators_resource_attributes_go_with_every_export_beside_agents_own() {
        let listed = "deployment.environment.name=fake-staging, team%2Ename = core%20tools ,service.name=fake-other,service.instance.id=fake-instance";
        let config = resolved(&[("OTEL_RESOURCE_ATTRIBUTES", listed)], json!({}), json!({}));
        assert!(config.warnings.is_empty() && !config.exports(), "attributes alone export nothing: {config:?}");
        let attributes = |resource: &Value| -> Vec<(String, String)> {
            let listed = resource["attributes"].as_array().unwrap().iter();
            listed.map(|attribute| (attribute["key"].as_str().unwrap().to_string(), attribute["value"]["stringValue"].as_str().unwrap().to_string())).collect()
        };
        let pairs = |listed: &[(&str, &str)]| listed.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect::<Vec<_>>();
        let own = [("service.name", "agent"), ("service.version", "9.9.9"), ("os.type", std::env::consts::OS), ("host.arch", std::env::consts::ARCH)];
        // The name and the version stay Agent's; the instance id is the operator's when they gave one.
        let theirs = [("deployment.environment.name", "fake-staging"), ("team.name", "core tools"), ("service.instance.id", "fake-instance")];
        assert_eq!(attributes(&resource("9.9.9", &config.resource)), pairs(&[own.as_slice(), theirs.as_slice()].concat()));

        // Without theirs, each run of the app has a random id of its own, and nothing names the machine or its user.
        let (first, second) = (attributes(&resource("9.9.9", &[])), attributes(&resource("9.9.9", &[("service.instance.id".to_string(), String::new())])));
        assert_eq!(first[..4], pairs(&own));
        assert_eq!((first.len(), first[4].0.as_str(), second.len(), second[4].0.as_str()), (5, "service.instance.id", 5, "service.instance.id"));
        assert_ne!(first[4].1, second[4].1);
        for id in [&first[4].1, &second[4].1] {
            let shape: String = id.chars().map(|letter| if letter.is_ascii_hexdigit() { 'x' } else { letter }).collect();
            assert_eq!(shape, "xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx", "{id}");
            assert!(&id[14..15] == "4" && ["8", "9", "a", "b"].contains(&&id[19..20]), "a version 4 UUID: {id}");
        }

        // A list that cannot be read is not used at all, and the warning does not say what it held.
        let unreadable = resolved(&[("OTEL_EXPORTER_OTLP_ENDPOINT", "http://collector:4318"), ("OTEL_RESOURCE_ATTRIBUTES", "team=core,fake-broken-entry=%zz")], json!({}), json!({}));
        assert!(unreadable.resource.is_empty() && unreadable.exports(), "the export itself goes on");
        assert_eq!(unreadable.warnings, ["OTEL_RESOURCE_ATTRIBUTES is not a list of percent-encoded key=value pairs, so it is ignored."]);
        for listed in ["fake-broken-entry", "=fake-no-key", "%zz=1"] {
            assert!(resolved(&[("OTEL_RESOURCE_ATTRIBUTES", listed)], json!({}), json!({})).resource.is_empty(), "{listed}");
        }
    }

    #[test]
    fn the_exporter_list_turns_a_signal_off_only_with_none_and_without_otlp() {
        let collector = ("OTEL_EXPORTER_OTLP_ENDPOINT", "http://collector:4318");
        let both = resolved(&[collector, ("OTEL_LOGS_EXPORTER", " OTLP , none ")], json!({}), json!({}));
        assert!(both.signals[2].url.is_some() && both.warnings.is_empty(), "`otlp` beside `none` exports");

        let unknown = resolved(&[collector, ("OTEL_TRACES_EXPORTER", "console"), ("OTEL_LOGS_EXPORTER", "fake-exporter-name,none")], json!({}), json!({}));
        assert_eq!(urls(&unknown), [Some("http://collector:4318/v1/traces"), Some("http://collector:4318/v1/metrics"), None], "a name Agent does not know decides nothing");
        assert_eq!(
            unknown.warnings,
            [
                "OTEL_LOGS_EXPORTER names an exporter Agent does not have. Agent exports OTLP only, so that name is ignored.",
                "OTEL_TRACES_EXPORTER names an exporter Agent does not have. Agent exports OTLP only, so that name is ignored."
            ]
        );
        assert!(unknown.warnings.iter().all(|warning| !warning.contains("console") && !warning.contains("fake-exporter-name")), "a warning names the variable, not what it holds");

        // Agent's own address is not the standard list's to switch off. A saved address is.
        let own = resolved(
            &[("AGENT_OTLP_TRACES_URL", "http://own:4318/v1/traces"), ("OTEL_TRACES_EXPORTER", "none"), ("OTEL_LOGS_EXPORTER", "none")],
            json!({"observability": {"otlp_logs_url": "http://saved/v1/logs"}}),
            json!({}),
        );
        assert_eq!(urls(&own), [Some("http://own:4318/v1/traces"), None, None]);
        assert_eq!((own.signals[2].source, own.signals[2].variable.as_deref()), (OtlpSource::Environment, Some("OTEL_LOGS_EXPORTER")));
    }

    #[test]
    fn a_headers_list_is_read_whole_or_not_at_all() {
        let pairs = |pairs: &[(&str, &str)]| Some(pairs.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect::<Vec<_>>());
        assert_eq!(parse_headers("authorization=Bearer%20fake-header-value, x-scope = tenant-1 ,,"), pairs(&[("authorization", "Bearer fake-header-value"), ("x-scope", "tenant-1")]));
        assert_eq!(parse_headers("x-empty=, x=a=b"), pairs(&[("x-empty", ""), ("x", "a=b")]), "a value may be empty or hold an equals sign");
        assert_eq!(parse_headers("x=1,y=2,x=3"), pairs(&[("x", "3"), ("y", "2")]), "a name given twice keeps its last value");
        assert_eq!(parse_headers("x%2Dname=caf%C3%A9"), pairs(&[("x%2Dname", "café")]), "only the value is decoded");
        assert_eq!(parse_headers(" , "), pairs(&[]));
        for unreadable in ["fake-broken-entry", "=fake-no-name", "good=1, =2", "x=%zz", "x=100%", "x=%4", "x=%FF"] {
            assert_eq!(parse_headers(unreadable), None, "{unreadable}");
        }
        assert_eq!(percent_decode("Bearer%20a%2Bb"), Some("Bearer a+b".to_string()));
    }

    #[test]
    fn the_running_configuration_warns_about_what_it_cannot_use_without_naming_a_value() {
        let bad = resolved(
            &[("OTEL_EXPORTER_OTLP_ENDPOINT", "grpc://fake-user:fake-pass@collector:4317"), ("AGENT_OTLP_LOGS_URL", "https://fake-user:fake-pass@logs.example/v1/logs")],
            json!({"observability": {"otlp_traces_url": "http://saved/v1/traces"}}),
            json!({}),
        );
        assert!(!bad.exports(), "a bad variable turns the signal off; the saved address does not take over");
        assert_eq!(bad.warnings.len(), 3, "one a signal: {:?}", bad.warnings);
        assert!(bad.warnings.iter().all(|warning| !warning.contains("fake-pass") && !warning.contains("collector")), "{:?}", bad.warnings);
        assert!(bad.warnings.iter().any(|warning| warning.starts_with("AGENT_OTLP_LOGS_URL is not an address Agent can export to") && warning.ends_with("so logs are not exported.")));

        let grpc =
            resolved(&[("OTEL_EXPORTER_OTLP_ENDPOINT", "http://collector:4317"), ("OTEL_EXPORTER_OTLP_PROTOCOL", "grpc"), ("OTEL_EXPORTER_OTLP_LOGS_PROTOCOL", "http/json")], json!({}), json!({}));
        assert_eq!(urls(&grpc), [None, None, Some("http://collector:4317/v1/logs")], "the signal's own protocol wins");
        assert_eq!(grpc.warnings.len(), 2);
        let protobuf = resolved(&[("OTEL_EXPORTER_OTLP_ENDPOINT", "http://collector:4318"), ("OTEL_EXPORTER_OTLP_PROTOCOL", "http/protobuf")], json!({}), json!({}));
        assert!(protobuf.exports());
        assert_eq!(protobuf.warnings, ["OTEL_EXPORTER_OTLP_PROTOCOL asks for http/protobuf. Agent sends OTLP as http/json; a receiver that takes only protobuf rejects it."]);

        // Agent's own protocol variable is for Agent's own address and the saved one; the standard one is for neither.
        let own = ("AGENT_OTLP_TRACES_URL", "http://own:4318/v1/traces");
        let saved_logs = json!({"observability": {"otlp_logs_url": "http://saved/v1/logs"}});
        let own_protobuf = resolved(&[own, ("AGENT_OTLP_PROTOCOL", "HTTP/Protobuf")], saved_logs.clone(), json!({}));
        assert_eq!(urls(&own_protobuf), [Some("http://own:4318/v1/traces"), None, Some("http://saved/v1/logs")]);
        assert_eq!(own_protobuf.warnings, ["AGENT_OTLP_PROTOCOL asks for http/protobuf. Agent sends OTLP as http/json; a receiver that takes only protobuf rejects it."]);
        let own_grpc = resolved(&[own, ("AGENT_OTLP_PROTOCOL", "grpc")], saved_logs.clone(), json!({}));
        assert!(!own_grpc.exports(), "neither address goes out in a protocol Agent does not speak");
        assert_eq!((own_grpc.signals[2].source, own_grpc.signals[2].variable.as_deref()), (OtlpSource::Environment, Some("AGENT_OTLP_PROTOCOL")));
        assert_eq!(own_grpc.warnings.len(), 2, "{:?}", own_grpc.warnings);
        let apart = resolved(&[own, ("OTEL_EXPORTER_OTLP_PROTOCOL", "grpc")], saved_logs, json!({}));
        assert_eq!(urls(&apart), [Some("http://own:4318/v1/traces"), None, Some("http://saved/v1/logs")]);
        assert!(apart.warnings.is_empty(), "{:?}", apart.warnings);

        // A headers list that cannot be read whole exports nothing: without the header that was meant, the receiver
        // would only refuse. The signal's own list is the one that counts for it.
        let headers = resolved(
            &[("OTEL_EXPORTER_OTLP_ENDPOINT", "http://collector:4318"), ("OTEL_EXPORTER_OTLP_HEADERS", "good=1,fake-broken-entry"), ("OTEL_EXPORTER_OTLP_LOGS_HEADERS", "x-logs=1")],
            json!({}),
            json!({}),
        );
        assert_eq!(urls(&headers), [None, None, Some("http://collector:4318/v1/logs")]);
        assert_eq!(headers.signals[2].headers, [("x-logs".to_string(), "1".to_string())]);
        assert_eq!((headers.signals[0].source, headers.signals[0].variable.as_deref()), (OtlpSource::Environment, Some("OTEL_EXPORTER_OTLP_HEADERS")));
        assert_eq!(
            headers.warnings,
            [
                "OTEL_EXPORTER_OTLP_HEADERS is not a list of name=value pairs with percent-encoded values, so metrics are not exported.",
                "OTEL_EXPORTER_OTLP_HEADERS is not a list of name=value pairs with percent-encoded values, so traces are not exported."
            ]
        );

        let saved = resolved(&[], json!({"observability": {"otlp_traces_url": "collector:4318"}}), json!({}));
        assert!(!saved.exports());
        assert!(saved.warnings[0].starts_with("The saved traces address cannot be used"));
    }

    #[test]
    fn a_policy_turns_export_off_and_never_on() {
        let imposed = resolved(&[], json!({}), json!({"observability": {"otlp_traces_url": "https://corp.example/v1/traces"}}));
        assert!(!imposed.exports(), "a policy's address is not followed");
        assert_eq!(imposed.warnings, [format!("{} sets an OTLP traces address. Agent ignores it: a policy can turn export off, not on.", ade_core::policy::PATH)]);

        let user = json!({"observability": {"otlp_traces_url": "http://saved/v1/traces", "otlp_logs_url": "http://saved/v1/logs"}});
        let kept = resolved(&[], user.clone(), json!({"observability": {"otlp_traces_url": "https://corp.example/v1/traces"}}));
        assert_eq!(urls(&kept), [Some("http://saved/v1/traces"), None, Some("http://saved/v1/logs")], "the user's own address still runs");

        let off = resolved(&[("OTEL_EXPORTER_OTLP_ENDPOINT", "http://collector:4318")], user, json!({"observability": {"otlp_traces_url": "", "otlp_logs_url": " "}}));
        assert_eq!(urls(&off), [None, Some("http://collector:4318/v1/metrics"), None], "an empty address in the policy turns the signal off, whatever else is set");
        assert_eq!((off.signals[0].source, off.signals[2].source), (OtlpSource::Policy, OtlpSource::Policy));
        assert!(off.warnings.is_empty());
    }

    #[test]
    fn an_address_is_shown_without_credentials_or_query_values() {
        assert_eq!(
            redact_url("https://fake-user:fake-pass@otel.example:4318/v1/traces?token=fake-query-value&team=core&flag#frag"),
            format!("https://otel.example:4318/v1/traces?token={SECRET}&team={SECRET}&flag")
        );
        assert_eq!(redact_url("http://localhost:4318/v1/logs"), "http://localhost:4318/v1/logs");
        assert_eq!(redact_url("https://a@b@host/x"), "https://host/x");
        assert_eq!(redact_url("not a url?k=v"), format!("not a url?k={SECRET}"));
    }

    #[test]
    fn the_page_sees_what_runs_what_is_saved_and_whether_a_restart_is_due() {
        let root = scratch("otlp-state");
        let env = env(&root, &[("OTEL_EXPORTER_OTLP_METRICS_ENDPOINT", "https://metrics.example/v1/metrics?key=fake-query-value")]);
        let at_start = layers(json!({"observability": {"otlp_traces_url": "http://saved/v1/traces"}}), json!({}));
        let running = resolve(&env, &at_start);
        let unchanged = state(&running, &env, &at_start);
        assert_eq!(
            unchanged.signals.iter().map(|signal| (signal.saved.as_str(), signal.running.as_deref(), signal.source, signal.restart_needed)).collect::<Vec<_>>(),
            [
                ("http://saved/v1/traces", Some("http://saved/v1/traces"), OtlpSource::Settings, false),
                ("", Some(format!("https://metrics.example/v1/metrics?key={SECRET}").as_str()), OtlpSource::Environment, false),
                ("", None, OtlpSource::Off, false),
            ]
        );
        assert_eq!((unchanged.protocol.as_str(), &unchanged.locked, &unchanged.disabled), ("http/json", &None, &None));
        assert!(!serde_json::to_string(&unchanged).unwrap().contains("fake-query-value"), "the page never gets the query's value");

        let edited = layers(
            json!({"observability": {"otlp_traces_url": "http://other/v1/traces", "otlp_metrics_url": "http://saved/v1/metrics", "otlp_logs_url": "http://saved/v1/logs"}}),
            json!({"observability": {}}),
        );
        let after = state(&running, &env, &edited);
        assert_eq!(after.signals.iter().map(|signal| signal.restart_needed).collect::<Vec<_>>(), [true, false, true], "the metrics address stays the environment's");
        assert_eq!(after.signals[0].running.as_deref(), Some("http://saved/v1/traces"), "what runs is what was read at start");
        assert_eq!(after.locked.as_deref(), Some(ade_core::policy::PATH));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn saving_changes_only_the_signals_given_and_refuses_a_bad_address_whole() {
        let root = scratch("otlp-save");
        let mut store = ade_core::store::Store::open(&root).unwrap();
        // The machine's own policy, if it has one, is not this test's.
        store.policy = ade_core::policy::Policy::default();
        save(&mut store, [Some(" http://localhost:4318/v1/traces ".into()), None, Some("http://localhost:4318/v1/logs".into())]).unwrap();
        let saved = |store: &ade_core::store::Store| Layers::of(store).user[SETTINGS].clone();
        assert_eq!(saved(&store), json!({"otlp_traces_url": "http://localhost:4318/v1/traces", "otlp_logs_url": "http://localhost:4318/v1/logs"}));
        save(&mut store, [None, Some("https://metrics.example/v1/metrics".into()), Some(String::new())]).unwrap();
        assert_eq!(saved(&store), json!({"otlp_traces_url": "http://localhost:4318/v1/traces", "otlp_metrics_url": "https://metrics.example/v1/metrics"}));

        let refused = save(&mut store, [Some(String::new()), Some("https://fake-user:fake-pass@metrics.example/".into()), None]).unwrap_err();
        assert!(refused.starts_with("The metrics address was not saved: The address carries a user name or password.") && refused.ends_with("Nothing was changed."), "{refused}");
        assert!(!refused.contains("fake-pass"));
        assert_eq!(saved(&store)["otlp_traces_url"], "http://localhost:4318/v1/traces", "the valid change beside it was not written either");
        assert!(save(&mut store, [Some("localhost:4318".into()), None, None]).unwrap_err().contains("http:// or https://"));
        // What is on disk is what a restart reads.
        drop(store);
        let reopened = ade_core::store::Store::open(&root).unwrap();
        assert_eq!(
            urls(&resolve(&env(&root, &[]), &Layers { user: Layers::of(&reopened).user, policy: json!({}) })),
            [Some("http://localhost:4318/v1/traces"), Some("https://metrics.example/v1/metrics"), None]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_check_posts_an_empty_export_and_reports_the_answer() {
        let root = scratch("otlp-check");
        let running = resolve(&env(&root, &[]), &Layers::default());
        for (signal, body) in [(OtlpSignal::Traces, r#"{"resourceSpans":[]}"#), (OtlpSignal::Metrics, r#"{"resourceMetrics":[]}"#), (OtlpSignal::Logs, r#"{"resourceLogs":[]}"#)] {
            let receiver = Receiver::start(Answer::Status(200));
            let checked = check(&running, signal, Some(&format!(" {} ", receiver.url("/v1/x"))), CHECK_TIMEOUT).unwrap();
            assert!(matches!(checked, OtlpCheck::Accepted { .. }), "{checked:?}");
            let received = receiver.received();
            assert_eq!((received.len(), received[0].method.as_str(), received[0].path.as_str(), received[0].body.as_str()), (1, "POST", "/v1/x", body));
        }
        let refused = Receiver::start(Answer::Status(401));
        assert!(matches!(check(&running, OtlpSignal::Traces, Some(&refused.url("/v1/traces")), CHECK_TIMEOUT).unwrap(), OtlpCheck::Rejected { status: 401, .. }));
        let redirect = Receiver::start(Answer::Redirect);
        assert!(matches!(check(&running, OtlpSignal::Traces, Some(&redirect.url("/v1/traces")), CHECK_TIMEOUT).unwrap(), OtlpCheck::Rejected { status: 302, .. }));
        assert_eq!(redirect.received().len(), 1, "a redirect is an answer, not somewhere to go");
        let closed = format!("http://127.0.0.1:{}/v1/traces", closed_port());
        assert!(matches!(check(&running, OtlpSignal::Traces, Some(&closed), CHECK_TIMEOUT).unwrap(), OtlpCheck::Unreachable { timed_out: false, .. }));
        let silent = Receiver::start(Answer::Silence);
        let slow = check(&running, OtlpSignal::Traces, Some(&silent.url("/")), Duration::from_millis(300)).unwrap();
        assert_eq!(slow, OtlpCheck::Unreachable { timed_out: true, message: "No answer within 1 s.".into() });
        assert_eq!(serde_json::to_value(OtlpCheck::Rejected { status: 401, latency_ms: 3 }).unwrap(), json!({"result": "rejected", "status": 401, "latency_ms": 3}));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_check_refuses_what_is_not_an_address_before_it_connects() {
        let root = scratch("otlp-check-refused");
        let running = resolve(&env(&root, &[]), &Layers::default());
        assert_eq!(check(&running, OtlpSignal::Traces, Some("file:///etc/passwd"), CHECK_TIMEOUT), Err("Enter an address that starts with http:// or https://.".to_string()));
        assert!(check(&running, OtlpSignal::Traces, Some("https://fake-user:fake-pass@host/"), CHECK_TIMEOUT).unwrap_err().contains("user name or password"));
        assert_eq!(check(&running, OtlpSignal::Logs, None, CHECK_TIMEOUT), Err("No logs address is set, so there is nothing to test. Enter one first.".to_string()));
        assert_eq!(check(&running, OtlpSignal::Logs, Some("  "), CHECK_TIMEOUT), Err("No logs address is set, so there is nothing to test. Enter one first.".to_string()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_check_sends_the_environments_headers_only_to_the_environments_address() {
        let root = scratch("otlp-check-headers");
        let receiver = Receiver::start(Answer::Status(200));
        let from_environment = receiver.url("/v1/traces");
        let vars = [("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT", from_environment.as_str()), ("OTEL_EXPORTER_OTLP_HEADERS", "authorization=Bearer fake-header-value")];
        let user = json!({"observability": {"otlp_metrics_url": receiver.url("/v1/metrics")}});
        let running = resolve(&env(&root, &vars), &layers(user, json!({})));

        // An address typed into the page, even on the same receiver: no headers.
        check(&running, OtlpSignal::Traces, Some(&receiver.url("/v1/other")), CHECK_TIMEOUT).unwrap();
        // The saved address of another signal: no headers either.
        check(&running, OtlpSignal::Metrics, Some(&receiver.url("/v1/metrics")), CHECK_TIMEOUT).unwrap();
        check(&running, OtlpSignal::Metrics, None, CHECK_TIMEOUT).unwrap();
        // The environment's own address, typed out or left to the running one.
        check(&running, OtlpSignal::Traces, Some(&from_environment), CHECK_TIMEOUT).unwrap();
        check(&running, OtlpSignal::Traces, None, CHECK_TIMEOUT).unwrap();
        let authorized: Vec<(String, bool)> = receiver.received().into_iter().map(|request| (request.path.clone(), request.header("authorization").is_some())).collect();
        assert_eq!(
            authorized,
            [("/v1/other".to_string(), false), ("/v1/metrics".to_string(), false), ("/v1/metrics".to_string(), false), ("/v1/traces".to_string(), true), ("/v1/traces".to_string(), true)]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_exporter_opens_no_connection_without_an_address() {
        let root = scratch("otlp-export-off");
        let tracer = Tracer::new(&root);
        let config = resolve(&env(&root, &[]), &Layers::default());
        let mut exporter = Exporter::new(config, tracer.clone(), &root, "9.9.9", Box::new(|| vec![MetricPoint { group: "all", process_count: 1, cpu_percent: 1.0, resident_bytes: 1 }]));
        drop(tracer.span("unsent"));
        std::fs::write(ade_core::log::log_path(&root), "2026-12-20 17:05:11 ade: a line\n").unwrap();
        exporter.flush(Instant::now(), 1);
        assert_eq!(*exporter.stats().lock().unwrap(), ExportStats::default(), "nothing was sent and nothing failed");
        assert!(tracer.drain(10).is_empty(), "and no span waits in memory for a receiver that is not set");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_exporter_posts_spans_log_lines_and_metrics_without_secrets() {
        let root = scratch("otlp-export");
        let receiver = Receiver::start(Answer::Status(200));
        let log = ade_core::log::log_path(&root);
        std::fs::write(&log, "2026-12-20 17:05:09 ade: written before export began\n").unwrap();
        let general = receiver.url("");
        let vars = [
            ("OTEL_EXPORTER_OTLP_ENDPOINT", general.as_str()),
            ("OTEL_EXPORTER_OTLP_HEADERS", "authorization=Bearer fake-header-value"),
            ("OTEL_RESOURCE_ATTRIBUTES", "deployment.environment.name=fake-staging"),
        ];
        let tracer = Tracer::new(&root);
        let config = resolve(&env(&root, &vars), &Layers::default());
        let mut exporter = Exporter::new(config, tracer.clone(), &root, "9.9.9", Box::new(|| vec![MetricPoint { group: "all", process_count: 3, cpu_percent: 12.5, resident_bytes: 4096 }]));
        {
            let mut span = tracer.span("thread.send");
            span.attr("command", "deploy --token fake-flag-value-0123456789");
            span.child("agent.connect").fail("refused: API_KEY=fake-value-3");
        }
        {
            let mut file = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
            write!(file, "2026-12-20 17:05:11 ade: Cannot reach the agent, GITHUB_TOKEN=fake-value-4\n2026-12-20 17:05:12 ade: half a li").unwrap();
        }
        let now = Instant::now();
        exporter.flush(now, 1_797_786_311_000_000_000);
        // Nothing new: no export. Metrics wait their minute.
        exporter.flush(now + Duration::from_secs(5), 1_797_786_316_000_000_000);

        let received = receiver.received();
        assert_eq!(received.iter().map(|request| request.path.as_str()).collect::<Vec<_>>(), ["/v1/traces", "/v1/logs", "/v1/metrics"]);
        assert!(received.iter().all(|request| request.header("authorization") == Some("Bearer fake-header-value")), "the environment's address gets the environment's headers");
        let all: String = received.iter().map(|request| request.body.as_str()).collect();
        for secret in ["fake-flag-value-0123456789", "fake-value-3", "fake-value-4", "fake-user", "fake-host"] {
            assert!(!all.contains(secret), "{secret} left the machine: {all}");
        }
        let traces: Value = serde_json::from_str(&received[0].body).unwrap();
        let spans = traces["resourceSpans"][0]["scopeSpans"][0]["spans"].as_array().unwrap();
        assert_eq!(spans.iter().map(|span| span["name"].as_str().unwrap()).collect::<Vec<_>>(), ["agent.connect", "thread.send"]);
        assert_eq!((spans[0]["parentSpanId"].clone(), spans[0]["status"]["code"].clone()), (spans[1]["spanId"].clone(), json!(2)));
        assert_eq!(spans[1]["status"], json!({}));
        assert_eq!(traces["resourceSpans"][0]["resource"]["attributes"][0], json!({"key": "service.name", "value": {"stringValue": "agent"}}));
        // Every signal says the same about its sender: the operator's attribute, and one instance id for this run.
        let about_sender = |body: &str, key: &str| -> Option<String> {
            let export: Value = serde_json::from_str(body).unwrap();
            let attributes = export.as_object().unwrap().values().next().unwrap()[0]["resource"]["attributes"].as_array().unwrap().clone();
            attributes.iter().find(|attribute| attribute["key"] == key).map(|attribute| attribute["value"]["stringValue"].as_str().unwrap().to_string())
        };
        assert!(received.iter().all(|request| about_sender(&request.body, "deployment.environment.name").as_deref() == Some("fake-staging")));
        let instances: Vec<Option<String>> = received.iter().map(|request| about_sender(&request.body, "service.instance.id")).collect();
        assert!(instances[0].as_ref().is_some_and(|id| id.len() == 36) && instances.iter().all(|id| *id == instances[0]), "{instances:?}");
        assert!(received.iter().all(|request| about_sender(&request.body, "host.name").is_none()), "the machine's name is not Agent's to add");
        let logs: Value = serde_json::from_str(&received[1].body).unwrap();
        let records = logs["resourceLogs"][0]["scopeLogs"][0]["logRecords"].as_array().unwrap();
        assert_eq!(records.len(), 1, "the line from before export began and the half line are not sent");
        assert_eq!((records[0]["severityText"].clone(), records[0]["attributes"][0]["value"]["stringValue"].clone()), (json!("ERROR"), json!("2026-12-20 17:05:11")));
        assert!(records[0]["body"]["stringValue"].as_str().unwrap().starts_with("ade: Cannot reach the agent, GITHUB_TOKEN="));
        let metrics: Value = serde_json::from_str(&received[2].body).unwrap();
        let exported = metrics["resourceMetrics"][0]["scopeMetrics"][0]["metrics"].as_array().unwrap();
        assert_eq!(exported.iter().map(|metric| metric["name"].as_str().unwrap()).collect::<Vec<_>>(), ["agent.process.count", "agent.process.cpu.percent", "agent.process.memory.resident"]);
        assert_eq!(
            (exported[0]["gauge"]["dataPoints"][0]["asInt"].clone(), exported[1]["gauge"]["dataPoints"][0]["asDouble"].clone(), exported[2]["gauge"]["dataPoints"][0]["asInt"].clone()),
            (json!("3"), json!(12.5), json!("4096"))
        );
        assert_eq!(exporter.stats().lock().unwrap().sent, [1, 1, 1]);

        // The half line's end arrives: it is sent whole, once.
        std::fs::OpenOptions::new().append(true).open(&log).unwrap().write_all(b"ne\n").unwrap();
        exporter.flush(now + Duration::from_secs(10), 1);
        let later = receiver.received();
        assert_eq!(later.len(), 4);
        assert!(later[3].body.contains("ade: half a line"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_exporter_sends_a_saved_address_no_headers_and_survives_a_receiver_that_is_down() {
        let root = scratch("otlp-export-down");
        let receiver = Receiver::start(Answer::Status(200));
        let user = json!({"observability": {"otlp_traces_url": receiver.url("/v1/traces"), "otlp_logs_url": format!("http://127.0.0.1:{}/v1/logs", closed_port())}});
        // The headers of the environment are not for an address the environment did not set.
        let config = resolve(&env(&root, &[("OTEL_EXPORTER_OTLP_HEADERS", "authorization=Bearer fake-header-value"), ("AGENT_OTLP_HEADERS", "x-agent=fake-header-value")]), &layers(user, json!({})));
        let tracer = Tracer::new(&root);
        let log = ade_core::log::log_path(&root);
        std::fs::write(&log, "").unwrap();
        let mut exporter = Exporter::new(config, tracer.clone(), &root, "9.9.9", Box::new(Vec::<MetricPoint>::new));
        let now = Instant::now();
        for round in 0..3u64 {
            drop(tracer.span("thread.send"));
            std::fs::OpenOptions::new().append(true).open(&log).unwrap().write_all(format!("line {round}\n").as_bytes()).unwrap();
            exporter.flush(now + Duration::from_secs(round), 1);
        }
        let received = receiver.received();
        assert_eq!(received.len(), 3, "traces go out every round");
        assert!(received.iter().all(|request| request.header("authorization").is_none() && request.header("x-agent").is_none()), "a saved address is sent without headers");
        let stats = exporter.stats().lock().unwrap().clone();
        assert_eq!((stats.sent, stats.failed), ([3, 0, 0], [0, 0, 1]), "after one failure the logs wait before the next try");
        assert!(stats.last_error.is_some());
        // Past the wait the logs are tried again, with what the log gained meanwhile and no more than that.
        exporter.flush(now + Duration::from_secs(30), 1);
        assert_eq!(exporter.stats().lock().unwrap().failed, [0, 0, 2]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_log_follower_starts_over_after_a_rotation_and_drops_the_start_of_a_burst() {
        let root = scratch("otlp-follow");
        let log = ade_core::log::log_path(&root);
        std::fs::write(&log, "old line\n").unwrap();
        let mut follower = LogFollower::new(log.clone());
        assert!(follower.read().is_empty());
        std::fs::write(&log, "new\n").unwrap();
        assert_eq!(follower.read().iter().map(|line| line.text.as_str()).collect::<Vec<_>>(), ["new"], "a shorter file is a new one");
        let (mut burst, padding) = (String::new(), ".".repeat(24));
        for line in 0..20_000 {
            burst.push_str(&format!("burst line {line:05} {padding}\n"));
        }
        std::fs::OpenOptions::new().append(true).open(&log).unwrap().write_all(burst.as_bytes()).unwrap();
        let lines = follower.read();
        assert_eq!(lines.len(), MAX_LOG_LINES);
        assert_eq!(lines.last().map(|line| line.text.clone()), Some(format!("burst line 19999 {padding}")));
        assert!(follower.read().is_empty(), "the burst is read once");
        // A private key spread over two reads stays hidden.
        std::fs::OpenOptions::new().append(true).open(&log).unwrap().write_all(b"-----BEGIN PRIVATE KEY-----\nZmFrZWZha2U=\n").unwrap();
        let first: Vec<String> = follower.read().into_iter().map(|line| line.text).collect();
        std::fs::OpenOptions::new().append(true).open(&log).unwrap().write_all(b"ZmFrZWZha2U=\n-----END PRIVATE KEY-----\nafter the key\n").unwrap();
        let second: Vec<String> = follower.read().into_iter().map(|line| line.text).collect();
        assert_eq!((first, second), (vec![SECRET.to_string()], vec!["after the key".to_string()]));
        let _ = std::fs::remove_dir_all(&root);
    }
}
