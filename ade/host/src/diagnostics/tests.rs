use std::time::Duration;

use super::env::test_support::{env, scratch};
use super::process::test_support::{Fake, family};
use super::trace::SpanRecord;
use super::*;

/// Fast enough for a test to wait on, and a background cadence no test reaches.
const FAST: Cadence = Cadence { watching: Duration::from_millis(20), background: Duration::from_secs(600), watch_for: Duration::from_secs(600) };

/// The diagnostics of an app at PID 100, the app of `process::test_support::family`.
fn diagnostics(root: &Path, fake: &Fake, vars: &[(&str, &str)], layers: &Layers, cadence: Cadence) -> Diagnostics {
    Diagnostics::build(Env { pid: 100, ..env(root, vars) }, fake.probe(), layers, true, cadence)
}

fn family_of_processes() -> Fake {
    let fake = Fake::default();
    fake.set(family());
    fake
}

/// A store over `root` that the machine's own policy file does not decide.
fn store(root: &Path) -> Store {
    let mut store = Store::open(root).unwrap();
    store.policy = ade_core::policy::Policy::default();
    store
}

fn spans(root: &Path) -> Vec<SpanRecord> {
    std::fs::read_to_string(trace::trace_path(root)).unwrap_or_default().lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

#[test]
fn an_address_saved_in_the_page_runs_only_after_a_restart() {
    let root = scratch("root-otlp-save");
    let mut store = store(&root);
    let diagnostics = diagnostics(&root, &family_of_processes(), &[], &Layers::of(&store), FAST);
    let state = diagnostics.save_otlp(&mut store, [Some(" http://127.0.0.1:4318/v1/traces ".into()), None, Some(String::new())]).unwrap();
    let traces = &state.signals[0];
    assert_eq!((traces.signal, traces.saved.as_str(), traces.running.as_deref(), traces.restart_needed), (OtlpSignal::Traces, "http://127.0.0.1:4318/v1/traces", None, true));
    assert_eq!((state.signals[1].saved.as_str(), state.signals[1].restart_needed, state.signals[2].restart_needed), ("", false, false));
    assert_eq!(state.protocol, "http/json");
    assert!(!diagnostics.0.otlp.exports(), "the running app keeps the configuration it started with");
    // An address that carries a password is refused whole: nothing of the call is saved.
    let refused = diagnostics.save_otlp(&mut store, [None, Some("http://127.0.0.1:4318/v1/metrics".into()), Some("https://fake-user:fake-pass@127.0.0.1/v1/logs".into())]).unwrap_err();
    assert!(refused.starts_with("The logs address was not saved: ") && refused.ends_with("Nothing was changed.") && !refused.contains("fake-pass"), "{refused}");
    assert_eq!(diagnostics.otlp_state(&Layers::of(&store)).signals[1].saved, "");
    // The next start reads what was saved.
    let restarted = self::diagnostics(&root, &family_of_processes(), &[], &Layers::of(&store), FAST);
    let state = restarted.otlp_state(&Layers::of(&store));
    assert_eq!((state.signals[0].running.as_deref(), state.signals[0].restart_needed), (Some("http://127.0.0.1:4318/v1/traces"), false));
    assert!(restarted.0.otlp.exports());
    let names: Vec<String> = spans(&root).iter().map(|span| span.name.clone()).collect();
    assert_eq!(names, ["otlp.save", "otlp.save"]);
    let _ = std::fs::remove_dir_all(&root);
}

/// The TypeScript side of the diagnostics commands, as `ipc.rs` writes `bindings.ts`: `UPDATE_BINDINGS=1` rewrites it.
#[test]
fn diagnostics_bindings_match_the_rust_types() {
    const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/diagnostics-bindings.ts");
    let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(
        specta::Types::default()
            .register::<DiagnosticsAbout>()
            .register::<LogView>()
            .register::<pressure::HostPressure>()
            .register::<ResourceSnapshot>()
            .register::<ResourceHistory>()
            .register::<SignalResult>()
            .register::<TraceDiagnostics>()
            .register::<OtlpState>()
            .register::<OtlpCheck>()
            .register::<FeedbackSettings>()
            .register::<FeedbackRequest>()
            .register::<FeedbackReport>()
            .register::<FeedbackAnswer>()
            .register::<TriageSession>(),
    );
    let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-host` regenerates this file from the Rust types in ade/host/src/diagnostics.";
    let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
    if std::env::var_os("UPDATE_BINDINGS").is_some() {
        std::fs::write(BINDINGS, &bindings).unwrap();
    }
    assert!(std::fs::read_to_string(BINDINGS).unwrap_or_default() == bindings, "ade/web/src/diagnostics-bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-host");
}
