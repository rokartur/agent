//! Terminals for a paired device: who may have one, what a device can do to one, and every way one ends. The shell
//! here is scripted, so a test says what the program writes and when it exits; `pty.rs` tests the real one.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::policy::{Gone, Refusal, Session, Standing};
use super::registry::{Control, Owner, Registry, Shell, Sink, Spawn, Step};
use super::service::{self, Service, Sessions};

/// Long enough for another thread to do its part on a busy machine.
const SOON: Duration = Duration::from_secs(10);
const START: u64 = 1_700_000_000_000;

const PHONE: Owner<'static> = Owner { id: "phone", label: "Phone" };
const TABLET: Owner<'static> = Owner { id: "tablet", label: "Tablet" };
const DEVICE: Standing<'static> = Standing { kind: "", granted: true, sealed: true };

/// A program on a scripted PTY: what was typed into it, the size it was given, and whether it was hung up.
#[derive(Clone)]
struct Program {
    size: Arc<Mutex<(u16, u16)>>,
    typed: Arc<Mutex<Vec<u8>>>,
    /// While a test holds this, the program does not read what is typed.
    reading: Arc<Mutex<()>>,
    /// While a test holds this, hanging up does not return.
    hanging_up: Arc<Mutex<()>>,
    hung_up: Arc<AtomicBool>,
}

impl Program {
    fn typed(&self) -> String {
        String::from_utf8(self.typed.lock().unwrap().clone()).unwrap()
    }

    fn hung_up(&self) -> bool {
        self.hung_up.load(Ordering::SeqCst)
    }
}

struct Keys(Program);

impl Write for Keys {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let _reading = self.0.reading.lock().unwrap();
        self.0.typed.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct Handle(Program);

impl Control for Handle {
    fn resize(&mut self, cols: u16, rows: u16) -> Result<(), String> {
        *self.0.size.lock().unwrap() = (cols, rows);
        Ok(())
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.0.hung_up.store(true, Ordering::SeqCst);
        drop(self.0.hanging_up.lock());
    }
}

/// Starts scripted programs, or none when `refuse` says why.
#[derive(Default)]
struct Script {
    programs: Mutex<Vec<Program>>,
    sinks: Mutex<Vec<Sink>>,
    refuse: Mutex<Option<String>>,
}

impl Spawn for Script {
    fn spawn(&self, _folder: &Path, cols: u16, rows: u16, sink: Sink) -> Result<Shell, String> {
        if let Some(reason) = self.refuse.lock().unwrap().clone() {
            return Err(reason);
        }
        let program = Program { size: Arc::new(Mutex::new((cols, rows))), typed: Arc::default(), reading: Arc::default(), hanging_up: Arc::default(), hung_up: Arc::default() };
        self.programs.lock().unwrap().push(program.clone());
        self.sinks.lock().unwrap().push(sink);
        Ok(Shell { input: Box::new(Keys(program.clone())), control: Box::new(Handle(program)) })
    }
}

#[derive(Default)]
struct Known(Mutex<HashMap<String, Session>>);

impl Sessions for Known {
    fn session(&self, id: &str) -> Option<Session> {
        self.0.lock().unwrap().get(id).cloned()
    }
}

struct Lab {
    service: Service,
    script: Arc<Script>,
    folder: tempfile::TempDir,
}

/// A computer with five sessions: `open` qualifies, and `secret`, `limited`, `untrusted` and `moved` each fail one check.
fn lab() -> Lab {
    let folder = tempfile::tempdir().unwrap();
    let script = Arc::new(Script::default());
    let ids = AtomicU64::new(0);
    let registry = Registry::new(script.clone(), Arc::new(|| START), Arc::new(move || Ok(format!("{:032x}", ids.fetch_add(1, Ordering::SeqCst) + 0xa0))), Arc::new(|| {}));
    let session = |private: bool, limit: &str, trusted: bool, folder: PathBuf| Session { private, limit: limit.into(), trusted, folder };
    let here = folder.path().to_path_buf();
    let known = Arc::new(Known::default());
    known.0.lock().unwrap().extend([
        ("open".to_string(), session(false, "", true, here.clone())),
        ("other".to_string(), session(false, "", true, here.clone())),
        ("secret".to_string(), session(true, "", true, here.clone())),
        ("limited".to_string(), session(false, "plan", true, here.clone())),
        ("untrusted".to_string(), session(false, "", false, here.clone())),
        ("moved".to_string(), session(false, "", true, here.join("gone"))),
    ]);
    Lab { service: Service::new(registry, known), script, folder }
}

impl Lab {
    fn registry(&self) -> &Registry {
        self.service.registry()
    }

    /// Opens a terminal of session `open` for `owner` and gives its id.
    fn open(&self, owner: Owner<'_>) -> String {
        self.registry().open(owner, "open", self.folder.path(), 80, 24).unwrap().terminal
    }

    fn program(&self, at: usize) -> Program {
        self.script.programs.lock().unwrap()[at].clone()
    }

    fn started(&self) -> usize {
        self.script.programs.lock().unwrap().len()
    }

    fn call(&self, owner: Owner<'_>, method: &str, params: Value) -> Result<Value, Refusal> {
        self.service.call(DEVICE, owner, method, params)
    }
}

// Who may have a terminal.

#[test]
fn only_a_devices_browser_with_the_permission_over_an_encrypted_address_is_let_in() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    let refused = [
        (Standing { kind: "agent", ..DEVICE }, Refusal::NotADevice),
        (Standing { kind: "link", ..DEVICE }, Refusal::NotADevice),
        (Standing { granted: false, ..DEVICE }, Refusal::Ungranted),
        (Standing { sealed: false, ..DEVICE }, Refusal::Unsealed),
        // The first refusal is the one said: an agent without the permission hears that it is no device.
        (Standing { kind: "agent", granted: false, sealed: false }, Refusal::NotADevice),
    ];
    for (standing, refusal) in refused {
        let calls = [
            ("terminal_list", json!({"id": "open"})),
            ("terminal_open", json!({"id": "open", "cols": 80, "rows": 24})),
            ("terminal_write", json!({"terminal": terminal, "data": "id\r"})),
            ("terminal_resize", json!({"terminal": terminal, "cols": 90, "rows": 30})),
            ("terminal_clear", json!({"terminal": terminal})),
            ("terminal_close", json!({"terminal": terminal})),
        ];
        for (method, params) in calls {
            assert_eq!(lab.service.call(standing, PHONE, method, params), Err(refusal.clone()), "{method} as {standing:?}");
        }
        assert_eq!(lab.service.follow(standing, PHONE, &terminal, None).err(), Some(refusal.clone()), "the stream as {standing:?}");
    }
    assert_eq!(lab.started(), 1, "no refused request started a shell");
    assert_eq!((lab.program(0).typed(), lab.program(0).hung_up()), (String::new(), false), "nor touched the one that runs");
    assert_eq!(lab.registry().list("phone", "open").len(), 1);
}

#[test]
fn a_limited_an_untrusted_and_a_moved_session_get_no_terminal() {
    let lab = lab();
    let cases = [("limited", Refusal::Limited("plan".into()), 403), ("untrusted", Refusal::Untrusted, 403), ("moved", Refusal::NoFolder, 503)];
    for (session, refusal, status) in cases {
        assert_eq!(lab.call(PHONE, "terminal_open", json!({"id": session, "cols": 80, "rows": 24})), Err(refusal.clone()), "{session}");
        assert_eq!(lab.call(PHONE, "terminal_list", json!({"id": session})), Err(refusal.clone()), "{session}");
        assert_eq!(refusal.status().0, status);
    }
    assert_eq!(lab.started(), 0);
    assert!(Refusal::Limited("plan".into()).message().contains("limited to plan mode"));
}

// What a device names, and what it never does.

#[test]
fn a_terminal_is_its_devices_alone() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    assert!(lab.registry().list("tablet", "open").is_empty());
    assert_eq!(lab.registry().write("tablet", &terminal, b"id\r"), Err(Refusal::NoTerminal));
    assert_eq!(lab.registry().resize("tablet", &terminal, 10, 10), Err(Refusal::NoTerminal));
    assert_eq!(lab.registry().clear("tablet", &terminal), Err(Refusal::NoTerminal));
    assert_eq!(lab.registry().close("tablet", &terminal), Err(Refusal::NoTerminal));
    assert_eq!(lab.registry().session_of("tablet", &terminal), Err(Refusal::NoTerminal));
    assert_eq!(lab.registry().follow("tablet", &terminal, None).err(), Some(Refusal::NoTerminal));
    assert_eq!(lab.call(TABLET, "terminal_write", json!({"terminal": terminal, "data": "id\r"})), Err(Refusal::NoTerminal));
    let program = lab.program(0);
    assert_eq!((program.typed(), program.hung_up(), *program.size.lock().unwrap()), (String::new(), false, (80, 24)));
    assert_eq!((Refusal::NoTerminal.status(), lab.registry().list("phone", "open").len()), ((404, "not_found"), 1));
}

// Typing and the screen's size.

// Limits, and a shell that does not start.

// The stream of a terminal's output.

/// A device's connection that looks at the terminal the moment its stream says `again`.
struct Watching<'a> {
    lab: &'a Lab,
    streams_at_again: Option<usize>,
}

impl Write for Watching<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.starts_with(b"event: again") {
            self.streams_at_again = Some(self.lab.registry().view()[0].streams);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_stream_gives_its_place_back_before_it_tells_the_device_to_come_again() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    let (follower, hello) = lab.service.follow(DEVICE, PHONE, &terminal, None).unwrap();
    let mut out = Watching { lab: &lab, streams_at_again: None };
    service::stream(&hello, follower, &mut out, Duration::from_millis(50), Duration::from_secs(15)).unwrap();
    assert_eq!(out.streams_at_again, Some(0), "a device that comes again at once must not find its old stream still counted");
}

// Every way a terminal ends.

#[test]
fn a_device_that_heard_the_shell_end_has_nothing_more_accepted() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    let (mut follower, _) = lab.registry().follow("phone", &terminal, None).unwrap();
    let program = lab.program(0);
    let hanging_up = program.hanging_up.lock().unwrap();
    let sink = lab.script.sinks.lock().unwrap()[0].clone();
    let ended = std::thread::spawn(move || sink.ended("Exited with code 0.".into()));
    let step = (0..500).map(|_| follower.next(Duration::from_millis(20))).find(|step| *step != Step::Quiet);
    assert_eq!(step, Some(Step::Exited { seq: 0, how: "Exited with code 0.".into() }));
    assert_eq!(lab.registry().write("phone", &terminal, b"ls\r"), Err(Refusal::Over));
    drop(hanging_up);
    ended.join().unwrap();
}

#[test]
fn a_revoked_device_loses_its_terminals_at_once_and_other_devices_keep_theirs() {
    let lab = lab();
    let first = lab.open(PHONE);
    let second = lab.open(PHONE);
    let tablets = lab.open(TABLET);
    let (mut follower, _) = lab.registry().follow("phone", &first, None).unwrap();
    assert_eq!(lab.registry().drop_client("phone", Gone::Revoked), 2);
    assert!(lab.program(0).hung_up() && lab.program(1).hung_up() && !lab.program(2).hung_up());
    assert_eq!(follower.next(SOON), Step::Closed(Gone::Revoked));
    for terminal in [&first, &second] {
        assert_eq!(lab.registry().write("phone", terminal, b"id\r"), Err(Refusal::NoTerminal));
        assert_eq!(lab.registry().follow("phone", terminal, None).err(), Some(Refusal::NoTerminal));
    }
    assert_eq!((lab.program(0).typed(), lab.program(1).typed()), (String::new(), String::new()));
    assert!(lab.registry().list("phone", "open").is_empty());
    assert_eq!(lab.registry().list("tablet", "open")[0].terminal, tablets);
    // The notice may come again, and for a device that never had a terminal.
    assert_eq!((lab.registry().drop_client("phone", Gone::Revoked), lab.registry().drop_client("nobody", Gone::Revoked)), (0, 0));
    assert_eq!(lab.registry().view().len(), 1);
}

// The kept output.

// The wire.

const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/mobile-terminal-bindings.ts");

/// The web's types for this module follow the Rust ones: `UPDATE_BINDINGS=1 cargo test -p ade-host` rewrites them.
#[test]
fn mobile_terminal_bindings_match_the_rust_types() {
    let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(specta::Types::default().register::<super::MobileTerminalsView>());
    let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-host` regenerates this file from the Rust types of `ade/host/src/mobile_terminal.rs`.";
    let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
    if std::env::var_os("UPDATE_BINDINGS").is_some() {
        std::fs::write(BINDINGS, &bindings).unwrap();
    }
    // The web's formatter rewrites the file: layout and separators are not compared.
    let plain = |text: &str| text.chars().filter(|c| !c.is_whitespace() && !matches!(c, ',' | ';' | '|' | '*' | '/')).collect::<String>();
    assert!(
        plain(&std::fs::read_to_string(BINDINGS).unwrap_or_default()) == plain(&bindings),
        "ade/web/src/mobile-terminal-bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-host, then oxfmt on it"
    );
}
