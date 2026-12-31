//! The updater end to end on a local feed and a throwaway installation: check, download, the signature check, the
//! swap, cancel, refusals and errors. Nothing here reaches the site, the installed Agent or the user's `~/.agents`.

#[cfg(target_os = "macos")]
mod macos {
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    use serde_json::json;

    use crate::updates::feed::{Platform, Source};
    use crate::updates::manifest::Key;
    use crate::updates::stage::{Installation, Trust};
    use crate::updates::state::{Status, Step, UpdateState};
    use crate::updates::{Env, Updater, install};

    const PLATFORM: Platform = Platform { asset: "ADE-macos-arm64.zip", target: "macos-arm64", folder: "Agent.app" };

    static RELAUNCHED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

    fn record_relaunch(_pid: u32, app: &Path, _exe: &Path, _pending: Option<(&Path, &Path)>) -> Result<(), String> {
        RELAUNCHED.lock().unwrap().push(app.to_path_buf());
        Ok(())
    }

    /// Ad hoc signatures carry the identifier, so this requirement lets a test build through where the release one does not.
    const ANY_AGENT: &str = "identifier \"com.rokartur.ade\"";

    struct Fixture {
        root: PathBuf,
        app: PathBuf,
        feed: PathBuf,
        home: PathBuf,
        seen: Arc<Mutex<Vec<UpdateState>>>,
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
            "tag_name": format!("ade-v{version}"),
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
        // Each change one revision on, so the window orders events and answers that cross on their way.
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
}

/// The same path on a folder with a signed manifest, as Windows and Linux update, ending in the platform's own restart.
#[cfg(not(target_os = "macos"))]
mod folder {
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::{Duration, Instant};

    use ring::signature::Ed25519KeyPair;
    use serde_json::json;

    use crate::updates::feed::{Platform, Source};
    use crate::updates::manifest::tests::{sign_folder, test_key};
    use crate::updates::stage::{Installation, Trust};
    use crate::updates::state::{Status, Step};
    use crate::updates::{Env, Updater, install};

    const PLATFORM: Platform = if cfg!(windows) {
        Platform { asset: "ADE-windows-x86_64.zip", target: "windows-x86_64", folder: "ADE" }
    } else {
        Platform { asset: "ADE-linux-x86_64.tar.gz", target: "linux-x86_64", folder: "ADE" }
    };
    const EXE: &str = if cfg!(windows) { "ade-tauri.exe" } else { "ade-tauri" };

    /// The platform's restart, waiting for a process that is about to end in place of this one.
    fn restart(_pid: u32, app: &Path, exe: &Path, pending: Option<(&Path, &Path)>) -> Result<(), String> {
        let mut brief = Command::new(if cfg!(windows) { "whoami" } else { "true" }).stdout(std::process::Stdio::null()).spawn().unwrap();
        let scheduled = install::restart_after_exit(brief.id(), app, exe, pending);
        brief.wait().unwrap();
        scheduled
    }

    /// A folder of `version` signed by `pair`. Its binary ends at once; on Linux it says first that it ran.
    fn build(dir: &Path, version: &str, pair: &Ed25519KeyPair) {
        std::fs::create_dir_all(dir.join("locales")).unwrap();
        std::fs::write(dir.join("locales/en-US.pak"), version).unwrap();
        #[cfg(windows)]
        std::fs::copy(PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\whoami.exe"), dir.join(EXE)).unwrap();
        #[cfg(unix)]
        {
            std::fs::write(dir.join(EXE), "#!/bin/sh\n: > \"$(dirname \"$0\")/../started\"\n").unwrap();
            std::fs::set_permissions(dir.join(EXE), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        }
        sign_folder(dir, pair, version, PLATFORM.target);
    }

    fn version_of(app: &Path) -> Option<String> {
        std::fs::read_to_string(app.join("locales/en-US.pak")).ok()
    }

    struct Fixture {
        root: PathBuf,
        app: PathBuf,
        updater: Updater,
        pair: Ed25519KeyPair,
    }

    fn fixture(name: &str) -> Fixture {
        let root = std::env::temp_dir().join(format!("ade-updates-folder-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (pair, key) = test_key();
        let app = root.join("Programs/ADE");
        build(&app, "0.1.149", &pair);
        std::fs::create_dir_all(root.join("feed")).unwrap();
        std::fs::create_dir_all(root.join("home/.agents/app")).unwrap();
        std::fs::write(root.join("home/.agents/app/sessions.json"), "user data").unwrap();
        let env = Env {
            limits: Default::default(),
            owner: String::new(),
            home: root.join("home"),
            root: root.join("home/.agents/app"),
            current: "0.1.149".into(),
            installation: Ok(Installation { app: app.clone(), exe: PathBuf::from(EXE) }),
            platform: Some(PLATFORM),
            source: Source::Local(root.join("feed")),
            trust: Ok(Trust { requirement: String::new(), key, target: PLATFORM.target.into() }),
            automatic: false,
            relaunch: restart,
        };
        Fixture { updater: Updater::new(env, Box::new(|_| {})), root, app, pair }
    }

    /// Lists 0.1.150 with a package whose own version is `version` and which `change` touched after the signature.
    fn publish(fixture: &Fixture, version: &str, pair: &Ed25519KeyPair, change: impl Fn(&Path), more: &[&str]) {
        let work = fixture.root.join("build");
        let _ = std::fs::remove_dir_all(&work);
        build(&work.join("ADE"), version, pair);
        change(&work.join("ADE"));
        let asset = fixture.root.join("feed").join(PLATFORM.asset);
        let _ = std::fs::remove_file(&asset);
        #[cfg(windows)]
        let mut tar = Command::new(PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\tar.exe"));
        #[cfg(unix)]
        let mut tar = Command::new("tar");
        let made = tar.args(["-a", "-c", "-P", "-f"]).arg(&asset).arg("ADE").args(more).current_dir(&work).output().unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        let releases = json!([{
            "tag_name": "ade-v0.1.150", "prerelease": false, "draft": false, "body": "## 0.1.150",
            "assets": [{"name": PLATFORM.asset, "size": std::fs::metadata(&asset).unwrap().len(), "browser_download_url": PLATFORM.asset}],
        }]);
        std::fs::write(fixture.root.join("feed/releases.json"), releases.to_string()).unwrap();
    }

    #[test]
    fn a_signed_release_replaces_the_folder_and_the_restart_starts_it() {
        let fixture = fixture("ok");
        publish(&fixture, "0.1.150", &fixture.pair, |_| {}, &[]);
        assert_eq!(fixture.updater.check().unwrap().status, Status::Available);
        let ready = fixture.updater.download().unwrap();
        assert_eq!((ready.status, ready.downloaded_version.as_deref()), (Status::Downloaded, Some("0.1.150")), "{:?}", ready.message);
        assert_eq!(version_of(&fixture.app).as_deref(), Some("0.1.149"), "a download installs nothing");
        fixture.updater.install().unwrap();
        // On Windows the folder moves once the process that ran from it has ended.
        let backup = install::backup_path(&fixture.app);
        let deadline = Instant::now() + Duration::from_secs(60);
        let done = || version_of(&fixture.app).as_deref() == Some("0.1.150") && (cfg!(windows) || fixture.root.join("Programs/started").exists());
        while !done() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(done(), "the new version is in place and ran: {:?}", version_of(&fixture.app));
        assert_eq!(version_of(&backup).as_deref(), Some("0.1.149"), "the old version waits aside");
        let record = install::read_record(&fixture.root.join("home/.agents/app")).unwrap();
        assert_eq!((record.from.as_str(), record.target.as_str(), record.launches), ("0.1.149", "0.1.150", 0));
        assert_eq!(std::fs::read_to_string(fixture.root.join("home/.agents/app/sessions.json")).unwrap(), "user data");
        // The binary just started can hold its folder for a moment on Windows.
        while std::fs::remove_dir_all(&fixture.root).is_err() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    #[test]
    fn a_changed_foreign_older_or_escaping_package_is_refused_and_removed() {
        let fixture = fixture("refused");
        std::fs::write(fixture.root.join("outside.txt"), "x").unwrap();
        let (stranger, _) = test_key();
        let touch = |dir: &Path| std::fs::write(dir.join("locales/en-US.pak"), "planted").unwrap();
        type Change<'a> = &'a dyn Fn(&Path);
        let cases: [(&str, &Ed25519KeyPair, Change, &[&str], &str); 4] = [
            ("0.1.150", &fixture.pair, &touch, &[], "Refused the update, locales/en-US.pak changed after signing."),
            ("0.1.150", &stranger, &|_| {}, &[], "Refused the update, its signature is not Agent's."),
            ("0.1.148", &fixture.pair, &|_| {}, &[], "Refused the update, its version 0.1.148 is not newer than 0.1.149."),
            ("0.1.150", &fixture.pair, &|_| {}, &["../outside.txt"], "Refused the update, its archive reaches outside its folder."),
        ];
        for (version, pair, change, more, why) in cases {
            publish(&fixture, version, pair, change, more);
            fixture.updater.check().unwrap();
            let refused = fixture.updater.download().unwrap();
            assert_eq!((refused.status, refused.refused, refused.error_step), (Status::Error, true, Some(Step::Verify)), "{why}");
            assert!(refused.message.as_deref().unwrap_or_default().starts_with(why), "{:?}", refused.message);
            assert!(fixture.updater.install().is_err(), "{why}");
            let beside: Vec<_> = std::fs::read_dir(fixture.app.parent().unwrap()).unwrap().map(|entry| entry.unwrap().file_name()).collect();
            assert_eq!(beside, ["ADE"], "{why}");
            assert_eq!(version_of(&fixture.app).as_deref(), Some("0.1.149"));
        }
        std::fs::remove_dir_all(&fixture.root).unwrap();
    }
}

const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/update-bindings.ts");

/// The web's types for this module follow the Rust ones: `UPDATE_BINDINGS=1 cargo test -p ade-host` rewrites them.
#[test]
fn update_bindings_match_the_rust_types() {
    let types = specta_util::Remapper::new()
        .dangerous_bigints_as_number()
        .remap_types(specta::Types::default().register::<super::UpdateState>().register::<super::CliUpdate>().register::<super::CliCheck>().register::<super::Channel>());
    let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-host` regenerates this file from the Rust types of `ade/host/src/updates`.";
    let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
    if std::env::var_os("UPDATE_BINDINGS").is_some() {
        std::fs::write(BINDINGS, &bindings).unwrap();
    }
    // The web's formatter rewrites the file: layout and separators are not compared.
    let plain = |text: &str| text.chars().filter(|c| !c.is_whitespace() && !matches!(c, ',' | ';' | '|' | '*' | '/')).collect::<String>();
    assert!(
        plain(&std::fs::read_to_string(BINDINGS).unwrap_or_default()) == plain(&bindings),
        "ade/web/src/update-bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-host, then oxfmt on it"
    );
}
