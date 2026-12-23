//! The updater end to end on a local feed and a throwaway installation: check, download, the signature check, the
//! swap, cancel, refusals and errors. Nothing here reaches GitHub, the installed Agent or the user's `~/.agents`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::feed::{Platform, Source};
use super::manifest::Key;
use super::stage::Trust;
use super::state::{Channel, Status, UpdateState};
use super::{Env, Updater};

const PLATFORM: Platform = Platform { asset: "ADE-macos-arm64.zip", target: "macos-arm64", folder: "Agent.app" };

static RELAUNCHED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn record_relaunch(_pid: u32, app: &Path, _exe: &Path, _pending: Option<(&Path, &Path)>) -> Result<(), String> {
    RELAUNCHED.lock().unwrap().push(app.to_path_buf());
    Ok(())
}

#[cfg(target_os = "macos")]
mod macos {
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    use serde_json::json;

    use super::{PLATFORM, RELAUNCHED, record_relaunch};
    use crate::updates::feed::Source;
    use crate::updates::manifest::Key;
    use crate::updates::stage::{Installation, Trust};
    use crate::updates::state::{Channel, Status, Step, UpdateState};
    use crate::updates::{Env, Updater, channel, install};

    /// Ad hoc signatures carry the identifier, so this requirement lets a test build through where the release one does not.
    const ANY_AGENT: &str = "identifier \"com.rokartur.ade\"";

    struct Fixture {
        root: PathBuf,
        app: PathBuf,
        feed: PathBuf,
        home: PathBuf,
        seen: Arc<Mutex<Vec<UpdateState>>>,
    }

    fn failing_relaunch(_pid: u32, _app: &Path, _exe: &Path, _pending: Option<(&Path, &Path)>) -> Result<(), String> {
        Err("Cannot schedule the restart: test.".into())
    }

    fn run(program: &str, args: &[&str]) {
        let output = std::process::Command::new(program).args(args).output().unwrap();
        assert!(output.status.success(), "{program} {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    }

    /// A minimal `Agent.app` of `version` at `app`, signed ad hoc as com.rokartur.ade.
    fn bundle(app: &Path, version: &str) {
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::copy("/usr/bin/true", app.join("Contents/MacOS/ade-tauri")).unwrap();
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>ade-tauri</string><key>CFBundleIdentifier</key><string>com.rokartur.ade</string><key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"#
        );
        std::fs::write(app.join("Contents/Info.plist"), plist).unwrap();
        run("codesign", &["--force", "--sign", "-", &app.to_string_lossy()]);
    }

    fn version_of(app: &Path) -> String {
        let output = std::process::Command::new("plutil").args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"]).arg(app.join("Contents/Info.plist")).output().unwrap();
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    /// Publishes `version` to the local feed as GitHub lists a release, with its zipped app.
    fn publish(fixture: &Fixture, version: &str, declared_size: Option<u64>) {
        let build = fixture.root.join(format!("build-{version}/Agent.app"));
        bundle(&build, version);
        let zip = fixture.feed.join(format!("{version}.zip"));
        run("ditto", &["-c", "-k", "--keepParent", &build.to_string_lossy(), &zip.to_string_lossy()]);
        let size = declared_size.unwrap_or_else(|| std::fs::metadata(&zip).unwrap().len());
        let releases = json!([{
            "tag_name": format!("v{version}"),
            "prerelease": version.contains('-'),
            "draft": false,
            "body": format!("## {version}\n- faster"),
            "assets": [{"name": PLATFORM.asset, "size": size, "browser_download_url": format!("{version}.zip")}],
        }]);
        std::fs::write(fixture.feed.join("releases.json"), releases.to_string()).unwrap();
    }

    fn fixture(name: &str) -> Fixture {
        let root = std::env::temp_dir().join(format!("ade-updates-flow-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (app, feed, home) = (root.join("Applications/Agent.app"), root.join("feed"), root.join("home"));
        std::fs::create_dir_all(&feed).unwrap();
        std::fs::create_dir_all(home.join(".agents/app")).unwrap();
        std::fs::write(home.join(".agents/app/sessions.json"), "user data").unwrap();
        bundle(&app, "0.1.149");
        Fixture { root, app, feed, home, seen: Arc::new(Mutex::new(Vec::new())) }
    }

    fn make_updater(fixture: &Fixture, requirement: &str, relaunch: crate::updates::Relaunch) -> Updater {
        let seen = Arc::clone(&fixture.seen);
        let env = Env {
            limits: Default::default(),
            owner: String::new(),
            home: fixture.home.clone(),
            root: fixture.home.join(".agents/app"),
            current: "0.1.149".into(),
            installation: Ok(Installation { app: fixture.app.clone(), exe: PathBuf::from("Contents/MacOS/ade-tauri") }),
            platform: Some(PLATFORM),
            source: Source::Local(fixture.feed.clone()),
            trust: Ok(Trust { requirement: requirement.into(), key: Key::release(), target: PLATFORM.target.into() }),
            automatic: false,
            relaunch,
        };
        Updater::new(env, Box::new(move |state: &UpdateState| seen.lock().unwrap().push(state.clone())))
    }

    fn statuses(fixture: &Fixture) -> Vec<Status> {
        let mut statuses: Vec<Status> = fixture.seen.lock().unwrap().iter().map(|state| state.status).collect();
        statuses.dedup();
        statuses
    }

    fn beside(fixture: &Fixture) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(fixture.app.parent().unwrap()).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn a_signed_newer_release_downloads_installs_and_restarts_with_the_old_version_aside() {
        let fixture = fixture("ok");
        publish(&fixture, "0.1.150", None);
        let updater = make_updater(&fixture, ANY_AGENT, record_relaunch);
        assert_eq!(updater.check().unwrap().status, Status::Available);
        let ready = updater.download().unwrap();
        assert_eq!((ready.status, ready.downloaded_version.as_deref()), (Status::Downloaded, Some("0.1.150")));
        assert_eq!(statuses(&fixture), [Status::Checking, Status::Available, Status::Downloading, Status::Verifying, Status::Downloaded]);
        // Each change one revision on, so the page orders events and answers that cross on their way.
        let revisions: Vec<u64> = fixture.seen.lock().unwrap().iter().map(|state| state.revision).collect();
        assert!(revisions.windows(2).all(|pair| pair[1] == pair[0] + 1) && revisions.last() == Some(&ready.revision), "{revisions:?}");
        assert_eq!(ready.release_notes[0].body, "## 0.1.150\n- faster");
        updater.install().unwrap();
        assert_eq!(version_of(&fixture.app), "0.1.150");
        assert_eq!(version_of(&install::backup_path(&fixture.app)), "0.1.149");
        assert!(RELAUNCHED.lock().unwrap().contains(&fixture.app));
        let record = install::read_record(&fixture.home.join(".agents/app")).unwrap();
        assert_eq!((record.from.as_str(), record.target.as_str(), record.launches), ("0.1.149", "0.1.150", 0));
        assert_eq!(std::fs::read_to_string(fixture.home.join(".agents/app/sessions.json")).unwrap(), "user data");
        std::fs::remove_dir_all(&fixture.root).unwrap();
    }

    #[test]
    fn a_build_without_agents_signature_is_refused_deleted_and_the_app_keeps_running() {
        let fixture = fixture("refused");
        publish(&fixture, "0.1.150", None);
        let updater = make_updater(&fixture, &crate::updates::stage::requirement("com.rokartur.ade").unwrap(), record_relaunch);
        updater.check().unwrap();
        let refused = updater.download().unwrap();
        assert_eq!((refused.status, refused.refused, refused.error_step, refused.can_retry), (Status::Error, true, Some(Step::Verify), true));
        let message = refused.message.unwrap();
        assert!(message.starts_with("Refused the update, its signature is not Agent's") && message.ends_with("It was deleted; Agent 0.1.149 keeps running."), "{message}");
        assert_eq!(beside(&fixture), ["Agent.app"]);
        assert_eq!(version_of(&fixture.app), "0.1.149");
        assert!(updater.install().unwrap_err().starts_with("No update is downloaded yet"));
        std::fs::remove_dir_all(&fixture.root).unwrap();
    }

    #[test]
    fn a_download_changed_before_the_install_is_refused_at_the_install() {
        let fixture = fixture("tampered");
        publish(&fixture, "0.1.150", None);
        let updater = make_updater(&fixture, ANY_AGENT, record_relaunch);
        updater.check().unwrap();
        updater.download().unwrap();
        let staged = fixture.app.parent().unwrap().join(".Agent-update-0.1.150/Agent.app/Contents/MacOS/ade-tauri");
        std::fs::write(&staged, b"#!/bin/sh\necho planted\n").unwrap();
        let error = updater.install().unwrap_err();
        assert!(error.starts_with("Refused the update, its signature is not Agent's"), "{error}");
        let state = updater.state();
        assert_eq!((state.status, state.refused, state.downloaded_version), (Status::Error, true, None));
        assert_eq!(version_of(&fixture.app), "0.1.149");
        assert_eq!(beside(&fixture), ["Agent.app"]);
        assert!(install::read_record(&fixture.home.join(".agents/app")).is_none());
        std::fs::remove_dir_all(&fixture.root).unwrap();
    }

    #[test]
    fn a_restart_that_cannot_be_scheduled_puts_the_old_version_back() {
        let fixture = fixture("no-restart");
        publish(&fixture, "0.1.150", None);
        let updater = make_updater(&fixture, ANY_AGENT, failing_relaunch);
        updater.check().unwrap();
        updater.download().unwrap();
        let error = updater.install().unwrap_err();
        assert!(error.ends_with("The update was put back aside; Agent keeps running."), "{error}");
        assert_eq!(version_of(&fixture.app), "0.1.149");
        let state = updater.state();
        assert_eq!((state.status, state.error_step), (Status::Downloaded, Some(Step::Install)));
        assert!(install::read_record(&fixture.home.join(".agents/app")).is_none());
        // The download is still there and checked, so the install can be tried again.
        assert_eq!(version_of(&fixture.app.parent().unwrap().join(".Agent-update-0.1.150/Agent.app")), "0.1.150");
        std::fs::remove_dir_all(&fixture.root).unwrap();
    }

    #[test]
    fn a_cancelled_or_truncated_download_keeps_the_offer_and_leaves_nothing() {
        let fixture = fixture("cancel");
        publish(&fixture, "0.1.150", None);
        let updater = make_updater(&fixture, ANY_AGENT, record_relaunch);
        updater.check().unwrap();
        {
            // The cancel arrives while the download runs: the notify of its start presses it.
            let cancelling = updater.clone();
            let seen = Arc::clone(&fixture.seen);
            std::thread::spawn(move || {
                while !seen.lock().unwrap().iter().any(|state| state.status == Status::Downloading) {
                    std::thread::yield_now();
                }
                cancelling.cancel();
            });
        }
        let mut stopped = updater.download().unwrap();
        // The copy may finish before the cancel lands; then the update is ready, which is no loss either.
        if stopped.status == Status::Downloaded {
            stopped = updater.state();
        } else {
            assert_eq!((stopped.status, stopped.error_step, stopped.message.as_deref()), (Status::Available, Some(Step::Download), Some(crate::updates::feed::CANCELLED)));
            assert_eq!(beside(&fixture), ["Agent.app"]);
        }
        assert!(stopped.can_retry);

        let truncated = fixture_with_truncated();
        let updater = make_updater(&truncated, ANY_AGENT, record_relaunch);
        updater.check().unwrap();
        let failed = updater.download().unwrap();
        assert_eq!((failed.status, failed.error_step), (Status::Available, Some(Step::Download)));
        assert!(failed.message.unwrap().starts_with("The download has "));
        assert_eq!(beside(&truncated), ["Agent.app"]);
        std::fs::remove_dir_all(&fixture.root).unwrap();
        std::fs::remove_dir_all(&truncated.root).unwrap();
    }

    /// The download command answers before the download runs: with its first state, or with why it cannot start.
    #[test]
    fn a_download_answers_with_its_start_and_one_more_with_the_step_that_runs() {
        let fixture = fixture("begin");
        publish(&fixture, "0.1.150", Some(999_999));
        let updater = make_updater(&fixture, ANY_AGENT, record_relaunch);
        let checked = updater.check().unwrap();
        let (offer, guard, started) = updater.begin_download().unwrap().unwrap();
        assert_eq!((started.status, started.download_percent, started.revision), (Status::Downloading, Some(0.0), checked.revision + 1));
        assert_eq!(updater.begin_download().err().as_deref(), Some("Agent is busy with the update (downloading). Wait for it to finish, or cancel it."));
        assert_eq!(updater.check().unwrap_err(), "Agent is busy with the update (downloading). Wait for it to finish, or cancel it.");
        let failed = updater.fetch(&offer);
        drop(guard);
        assert_eq!((failed.status, failed.error_step), (Status::Available, Some(Step::Download)));
        assert!(failed.revision > started.revision);
        assert_eq!(beside(&fixture), ["Agent.app"]);
        // The slot is free again once the step's guard is gone.
        assert!(updater.begin_download().unwrap().is_some());
        std::fs::remove_dir_all(&fixture.root).unwrap();
    }

    fn fixture_with_truncated() -> Fixture {
        let fixture = fixture("truncated");
        publish(&fixture, "0.1.150", Some(999_999));
        fixture
    }

    #[test]
    fn checks_report_offline_feeds_nothing_new_and_busy_steps() {
        let fixture = fixture("check");
        let updater = make_updater(&fixture, ANY_AGENT, record_relaunch);
        let offline = updater.check().unwrap();
        assert_eq!((offline.status, offline.error_step, offline.can_retry), (Status::Error, Some(Step::Check), true));
        assert!(offline.message.unwrap().starts_with("Cannot read the test feed"));
        publish(&fixture, "0.1.149", None);
        assert_eq!(updater.check().unwrap().status, Status::UpToDate);
        let guard = updater.claim(crate::updates::Busy::Download).unwrap();
        assert_eq!(updater.check().unwrap_err(), "Agent is busy with the update (downloading). Wait for it to finish, or cancel it.");
        drop(guard);
        assert!(updater.download().unwrap_err().starts_with("No update is offered yet"));
        std::fs::remove_dir_all(&fixture.root).unwrap();
    }

    #[test]
    fn a_new_channel_is_saved_for_the_cli_and_checked_at_once() {
        let fixture = fixture("channel");
        std::fs::write(channel::settings_path(&fixture.home), json!({"model": "kept", "update_channel": "latest"}).to_string()).unwrap();
        publish(&fixture, "0.1.150-beta.1", None);
        let updater = make_updater(&fixture, ANY_AGENT, record_relaunch);
        assert_eq!(updater.check().unwrap().status, Status::UpToDate);
        let pre = updater.set_channel(Channel::PreRelease).unwrap();
        assert_eq!((pre.channel, pre.status, pre.available_version.as_deref()), (Channel::PreRelease, Status::Available, Some("0.1.150-beta.1")));
        let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(channel::settings_path(&fixture.home)).unwrap()).unwrap();
        assert_eq!((saved["update_channel"].as_str(), saved["model"].as_str()), (Some("pre-release"), Some("kept")));
        let off = updater.set_channel(Channel::Off).unwrap();
        assert_eq!((off.channel, off.status), (Channel::Off, Status::Idle));
        assert!(off.revision > pre.revision);
        std::fs::remove_dir_all(&fixture.root).unwrap();
    }
}

#[test]
fn a_build_outside_a_package_stays_disabled_and_says_why() {
    let root = std::env::temp_dir().join(format!("ade-updates-flow-disabled-{}", std::process::id()));
    let env = Env {
        limits: Default::default(),
        owner: String::new(),
        home: root.clone(),
        root: root.join(".agents/app"),
        current: "0.1.149".into(),
        installation: Err("This build of Agent does not update itself: only a packaged release does.".into()),
        platform: Some(PLATFORM),
        source: Source::Local(root.clone()),
        trust: Ok(Trust { requirement: String::new(), key: Key::release(), target: PLATFORM.target.into() }),
        automatic: false,
        relaunch: record_relaunch,
    };
    let updater = Updater::new(env, Box::new(|_: &UpdateState| {}));
    let state = updater.state();
    assert_eq!((state.status, state.message.as_deref(), state.revision), (Status::Disabled, Some("This build of Agent does not update itself: only a packaged release does."), 0));
    assert_eq!(updater.check().unwrap_err(), "This build of Agent does not update itself: only a packaged release does.");
    let _ = std::fs::remove_dir_all(&root);
}

/// The TypeScript side of the update commands, as `ipc.rs` writes `bindings.ts`: `UPDATE_BINDINGS=1` rewrites it.
#[test]
fn update_bindings_match_the_rust_types() {
    const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/update-bindings.ts");
    let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(specta::Types::default().register::<UpdateState>().register::<super::CliUpdate>().register::<Channel>());
    let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-tauri` regenerates this file from the Rust types in ade/tauri/src/updates.";
    let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
    if std::env::var_os("UPDATE_BINDINGS").is_some() {
        std::fs::write(BINDINGS, &bindings).unwrap();
    }
    assert!(std::fs::read_to_string(BINDINGS).unwrap_or_default() == bindings, "ade/web/src/update-bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-tauri");
}

#[test]
fn managed_channel_limits_apply_before_reading_any_feed_or_writing_user_settings() {
    use ade_core::policy::{UpdateLimits, UpdateMode};
    let mut limits = UpdateLimits { mode: Some(UpdateMode::Auto), allow_nightly: Some(false), feed_url: None };
    assert_eq!(super::effective_channel(&limits, Channel::Off), Channel::Latest);
    assert_eq!(super::effective_channel(&limits, Channel::PreRelease), Channel::Latest);
    assert_eq!(super::allowed_channels(&limits), [Channel::Latest]);
    limits.mode = Some(UpdateMode::Off);
    assert!(super::allowed_channels(&limits).is_empty());
    assert_eq!(super::allowed_channels(&UpdateLimits::default()).len(), 3);
    let home = tempfile::tempdir().unwrap();
    let updater = Updater::new(
        Env {
            limits,
            owner: "Orchard (https://example.org/help)".into(),
            home: home.path().into(),
            root: home.path().join(".agents/app"),
            current: "0.1.149".into(),
            installation: Err("not packaged".into()),
            platform: Some(PLATFORM),
            source: Source::Local(home.path().into()),
            trust: Err("no release".into()),
            automatic: false,
            relaunch: record_relaunch,
        },
        Box::new(|_| {}),
    );
    assert_eq!(updater.state().channel, Channel::Off);
    assert!(updater.check().unwrap_err().contains("Orchard (https://example.org/help)"));
    assert!(updater.download().unwrap_err().contains("Orchard (https://example.org/help)"));
    assert!(updater.install().unwrap_err().contains("Orchard (https://example.org/help)"));
    assert!(updater.set_channel(Channel::Latest).is_err());
    assert!(updater.cli_state().message.unwrap().contains("Orchard (https://example.org/help)"));
    assert!(!home.path().join(".agents/settings.json").exists());
}
