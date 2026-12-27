//! Terminals for a paired device: who may have one, what a device can do to one, and every way one ends. The shell
//! here is scripted, so a test says what the program writes and when it exits; `pty.rs` tests the real one.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::buffer::{Kept, Read};
use super::policy::{self, Gone, Limit, Refusal, Session, Standing};
use super::registry::{Control, Owner, Registry, Shell, Sink, Spawn, Step};
use super::service::{self, Service, Sessions};
use super::wire;

/// Long enough for another thread to do its part on a busy machine.
const SOON: Duration = Duration::from_secs(10);
/// Long enough to say that nothing came.
const A_MOMENT: Duration = Duration::from_millis(40);
const START: u64 = 1_700_000_000_000;

const PHONE: Owner<'static> = Owner { id: "phone", label: "Phone" };
const TABLET: Owner<'static> = Owner { id: "tablet", label: "Tablet" };
const DEVICE: Standing<'static> = Standing { kind: "", granted: true, sealed: true };

/// A program on a scripted PTY: what was typed into it, the size it was given, and whether it was hung up.
#[derive(Clone)]
struct Program {
    folder: PathBuf,
    size: Arc<Mutex<(u16, u16)>>,
    typed: Arc<Mutex<Vec<u8>>>,
    /// While a test holds this, the program does not read what is typed.
    reading: Arc<Mutex<()>>,
    hung_up: Arc<AtomicBool>,
    sink: Sink,
}

impl Program {
    fn says(&self, text: &str) {
        self.sink.output(text.as_bytes());
    }

    fn exits(&self, how: &str) {
        self.sink.ended(how.to_string());
    }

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
    }
}

/// Starts scripted programs, or none when `refuse` says why.
#[derive(Default)]
struct Script {
    programs: Mutex<Vec<Program>>,
    refuse: Mutex<Option<String>>,
}

impl Spawn for Script {
    fn spawn(&self, folder: &Path, cols: u16, rows: u16, sink: Sink) -> Result<Shell, String> {
        if let Some(reason) = self.refuse.lock().unwrap().clone() {
            return Err(reason);
        }
        let program = Program { folder: folder.to_path_buf(), size: Arc::new(Mutex::new((cols, rows))), typed: Arc::default(), reading: Arc::default(), hung_up: Arc::default(), sink };
        self.programs.lock().unwrap().push(program.clone());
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
    clock: Arc<AtomicU64>,
    changes: Arc<AtomicUsize>,
    known: Arc<Known>,
    folder: tempfile::TempDir,
}

/// A computer with five sessions: `open` qualifies, and `secret`, `limited`, `untrusted` and `moved` each fail one check.
fn lab() -> Lab {
    let folder = tempfile::tempdir().unwrap();
    let script = Arc::new(Script::default());
    let clock = Arc::new(AtomicU64::new(START));
    let changes = Arc::new(AtomicUsize::new(0));
    let ids = AtomicU64::new(0);
    let registry = Registry::new(
        script.clone(),
        {
            let clock = clock.clone();
            Arc::new(move || clock.load(Ordering::SeqCst))
        },
        Arc::new(move || Ok(format!("{:032x}", ids.fetch_add(1, Ordering::SeqCst) + 0xa0))),
        {
            let changes = changes.clone();
            Arc::new(move || {
                changes.fetch_add(1, Ordering::SeqCst);
            })
        },
    );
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
    Lab { service: Service::new(registry, known.clone()), script, clock, changes, known, folder }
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

    fn pass(&self, time: u64) {
        self.clock.fetch_add(time, Ordering::SeqCst);
    }

    fn changes(&self) -> usize {
        self.changes.load(Ordering::SeqCst)
    }

    fn change(&self, id: &str, change: impl FnOnce(&mut Session)) {
        change(self.known.0.lock().unwrap().get_mut(id).unwrap());
    }
}

fn eventually(what: &str, done: impl Fn() -> bool) {
    let until = Instant::now() + SOON;
    while !done() {
        assert!(Instant::now() < until, "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The events of a stream as (name, data), without its pings.
fn events(out: &[u8]) -> Vec<(String, Value)> {
    String::from_utf8(out.to_vec())
        .unwrap()
        .split("\n\n")
        .filter(|frame| frame.starts_with("event: "))
        .map(|frame| {
            let (name, data) = frame.strip_prefix("event: ").unwrap().split_once("\ndata: ").unwrap();
            (name.to_string(), serde_json::from_str(data).unwrap())
        })
        .collect()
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
fn a_private_session_reads_as_a_missing_one() {
    let lab = lab();
    for method in ["terminal_list", "terminal_open"] {
        let params = |id: &str| if method == "terminal_open" { json!({"id": id, "cols": 80, "rows": 24}) } else { json!({"id": id}) };
        let secret = lab.call(PHONE, method, params("secret")).unwrap_err();
        let missing = lab.call(PHONE, method, params("nowhere")).unwrap_err();
        assert_eq!((secret.clone(), missing.clone()), (Refusal::NoSession("secret".into()), Refusal::NoSession("nowhere".into())));
        assert_eq!((secret.status(), secret.message()), ((404, "not_found"), "no session secret".to_string()));
        assert_eq!(secret.message().replace("secret", "nowhere"), missing.message(), "the same words for both");
    }
    assert_eq!(lab.started(), 0);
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

#[test]
fn no_refusal_of_this_module_carries_a_code_of_the_gate() {
    let all = [
        Refusal::NotADevice,
        Refusal::Ungranted,
        Refusal::Unsealed,
        Refusal::NoSession("s".into()),
        Refusal::Limited("plan".into()),
        Refusal::Untrusted,
        Refusal::NoFolder,
        Refusal::NoTerminal,
        Refusal::Over,
        Refusal::TooMany(Limit::Device),
        Refusal::TooMany(Limit::Computer),
        Refusal::Full,
        Refusal::Streams,
        Refusal::Invalid("x".into()),
        Refusal::Unavailable("x".into()),
        Refusal::Unresized("x".into()),
    ];
    for refusal in all {
        let (status, code) = refusal.status();
        assert!((400..600).contains(&status) && status != 401, "{refusal:?}");
        assert!(!["scope", "kind", "policy", "insecure", "origin", "command", "unpaired", "revoked", "expired"].contains(&code), "{refusal:?}");
        assert!(!refusal.message().is_empty());
    }
}

// What a device names, and what it never does.

#[test]
fn opening_starts_the_login_shell_in_the_sessions_folder() {
    let lab = lab();
    let opened = lab.call(PHONE, "terminal_open", json!({"id": "open", "cols": 100, "rows": 30})).unwrap();
    let folder = lab.folder.path().file_name().unwrap().to_str().unwrap();
    assert_eq!(
        opened,
        json!({"terminal": format!("{:032x}", 0xa0), "session": "open", "label": "Terminal 1", "folder": folder, "status": "running", "how": null, "cols": 100, "rows": 30, "created": START, "seq": 0})
    );
    let program = lab.program(0);
    assert_eq!((program.folder.as_path(), *program.size.lock().unwrap()), (lab.folder.path(), (100, 30)));
    assert!(!opened.to_string().contains(lab.folder.path().parent().unwrap().to_str().unwrap()), "a device hears the folder's name, not where it is");
}

#[test]
fn a_device_names_a_session_and_a_grid_and_nothing_else() {
    let lab = lab();
    for extra in ["command", "cwd", "env", "shell", "program", "args"] {
        let mut params = json!({"id": "open", "cols": 80, "rows": 24});
        params[extra] = json!(["/bin/sh", "-c", "id"]);
        let refused = lab.call(PHONE, "terminal_open", params).unwrap_err();
        assert!(matches!(&refused, Refusal::Invalid(reason) if reason.contains(extra)), "{extra}: {refused:?}");
    }
    for (cols, rows) in [(0, 24), (80, 0), (1001, 24), (80, 501), (70000, 24)] {
        let refused = lab.call(PHONE, "terminal_open", json!({"id": "open", "cols": cols, "rows": rows})).unwrap_err();
        assert!(matches!(refused, Refusal::Invalid(_)), "{cols}x{rows}: {refused:?}");
    }
    assert_eq!(lab.started(), 0, "nothing started for a request that does not read");
    assert!(lab.call(PHONE, "terminal_open", json!({"id": "open", "cols": 1000, "rows": 500})).is_ok(), "T3 Code's largest grid");
    assert!(matches!(lab.call(PHONE, "terminal_exec", json!({"command": "id"})), Err(Refusal::Invalid(_))), "the table is closed");
    assert_eq!(lab.started(), 1);
}

#[test]
fn the_list_is_the_devices_own_terminals_of_one_session_with_the_limits() {
    let lab = lab();
    let first = lab.open(PHONE);
    let second = lab.open(PHONE);
    lab.registry().open(PHONE, "other", lab.folder.path(), 80, 24).unwrap();
    lab.open(TABLET);
    let listed = lab.call(PHONE, "terminal_list", json!({"id": "open"})).unwrap();
    let ids: Vec<&str> = listed["terminals"].as_array().unwrap().iter().map(|terminal| terminal["terminal"].as_str().unwrap()).collect();
    assert_eq!(ids, [first.as_str(), second.as_str()], "oldest first; neither the other session's nor the tablet's");
    assert_eq!(
        listed["limits"],
        json!({"terminals": policy::MAX_PER_CLIENT, "write_bytes": policy::MAX_WRITE_BYTES, "cols": policy::MAX_COLS, "rows": policy::MAX_ROWS, "kept_bytes": policy::KEPT_BYTES, "stream_ms": policy::STREAM_LIFE_MS, "idle_ms": policy::IDLE_LIFE_MS})
    );
    assert!(matches!(lab.call(PHONE, "terminal_list", json!({"id": "open", "all": true})), Err(Refusal::Invalid(_))));
}

#[test]
fn terminals_are_numbered_per_session_for_each_device() {
    let lab = lab();
    let label = |owner: Owner<'_>, session: &str| lab.registry().open(owner, session, lab.folder.path(), 80, 24).unwrap().label;
    assert_eq!((label(PHONE, "open"), label(PHONE, "open"), label(PHONE, "other"), label(TABLET, "open")), ("Terminal 1".into(), "Terminal 2".into(), "Terminal 1".into(), "Terminal 1".into()));
    let first = lab.registry().list("phone", "open")[0].terminal.clone();
    lab.registry().close("phone", &first).unwrap();
    assert_eq!(label(PHONE, "open"), "Terminal 3", "a number is not reused while a later one is open");
}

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

#[test]
fn what_is_typed_reaches_the_shell_in_order() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    for part in ["ls", " -la", "\r", "żółw\r"] {
        assert_eq!(lab.call(PHONE, "terminal_write", json!({"terminal": terminal, "data": part})), Ok(Value::Null));
    }
    let program = lab.program(0);
    eventually("the shell got the keys", || program.typed() == "ls -la\rżółw\r");
}

#[test]
fn a_write_is_at_most_64_kib_and_never_empty() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    let write = |data: String| lab.call(PHONE, "terminal_write", json!({"terminal": terminal, "data": data}));
    assert!(matches!(write(String::new()), Err(Refusal::Invalid(_))));
    assert!(matches!(write("a".repeat(policy::MAX_WRITE_BYTES + 1)), Err(Refusal::Invalid(_))));
    // Counted in bytes: 32,769 two-byte letters are one byte too many.
    assert!(matches!(write("ż".repeat(policy::MAX_WRITE_BYTES / 2 + 1)), Err(Refusal::Invalid(_))));
    assert_eq!(lab.program(0).typed(), "", "nothing of a refused write was typed");
    assert_eq!(write("a".repeat(policy::MAX_WRITE_BYTES)), Ok(Value::Null));
    eventually("the largest write arrived whole", || lab.program(0).typed().len() == policy::MAX_WRITE_BYTES);
    assert!(matches!(lab.call(PHONE, "terminal_write", json!({"terminal": terminal, "data": "a", "enter": true})), Err(Refusal::Invalid(_))));
}

#[test]
fn a_program_that_stops_reading_holds_a_megabyte_and_no_more() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    let program = lab.program(0);
    let chunk = vec![b'x'; policy::MAX_WRITE_BYTES];
    let held = program.reading.lock().unwrap();
    for at in 0..policy::MAX_PENDING_BYTES / policy::MAX_WRITE_BYTES {
        assert_eq!(lab.registry().write("phone", &terminal, &chunk), Ok(()), "chunk {at}");
    }
    assert_eq!(lab.registry().write("phone", &terminal, b"y"), Err(Refusal::Full));
    assert_eq!(Refusal::Full.status(), (409, "busy"));
    drop(held);
    eventually("the program read what was held", || program.typed.lock().unwrap().len() == policy::MAX_PENDING_BYTES);
    assert_eq!(lab.registry().write("phone", &terminal, b"y"), Ok(()));
    eventually("and what came after", || program.typed.lock().unwrap().ends_with(b"y"));
}

#[test]
fn a_resize_reaches_the_pty_and_the_list() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    assert_eq!(lab.call(PHONE, "terminal_resize", json!({"terminal": terminal, "cols": 120, "rows": 40})), Ok(Value::Null));
    assert_eq!(*lab.program(0).size.lock().unwrap(), (120, 40));
    let listed = &lab.registry().list("phone", "open")[0];
    assert_eq!((listed.cols, listed.rows), (120, 40));
    for (cols, rows) in [(0, 40), (120, 0), (1001, 40), (120, 501)] {
        assert!(matches!(lab.call(PHONE, "terminal_resize", json!({"terminal": terminal, "cols": cols, "rows": rows})), Err(Refusal::Invalid(_))));
    }
    assert_eq!(*lab.program(0).size.lock().unwrap(), (120, 40), "a size out of bounds changes nothing");
}

#[test]
fn nothing_is_typed_into_a_shell_that_ended() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    let program = lab.program(0);
    program.says("bye\r\n");
    program.exits("Exited with code 0.");
    assert!(program.hung_up(), "the PTY is released when the shell ends");
    assert_eq!(lab.registry().write("phone", &terminal, b"ls\r"), Err(Refusal::Over));
    assert_eq!(lab.registry().resize("phone", &terminal, 90, 30), Err(Refusal::Over));
    let listed = &lab.registry().list("phone", "open")[0];
    assert_eq!((listed.status, listed.how.as_deref(), listed.seq), ("exited", Some("Exited with code 0."), 5), "it stays listed, for its last output");
    let (mut follower, hello) = lab.registry().follow("phone", &terminal, None).unwrap();
    assert_eq!((hello.status, hello.how.as_deref()), ("exited", Some("Exited with code 0.")));
    assert_eq!(follower.next(SOON), Step::Output { seq: 5, bytes: b"bye\r\n".to_vec() });
    assert_eq!(follower.next(SOON), Step::Exited { seq: 5, how: "Exited with code 0.".into() });
    program.says("late");
    assert_eq!(follower.next(A_MOMENT), Step::Quiet, "what comes after the end is not kept");
}

// Limits, and a shell that does not start.

#[test]
fn a_device_runs_four_terminals_and_the_computer_sixteen() {
    let lab = lab();
    for _ in 0..policy::MAX_PER_CLIENT {
        lab.open(PHONE);
    }
    let open = |owner: Owner<'_>| lab.registry().open(owner, "open", lab.folder.path(), 80, 24);
    assert_eq!(open(PHONE).err(), Some(Refusal::TooMany(Limit::Device)));
    assert_eq!(lab.started(), policy::MAX_PER_CLIENT, "the refused one started nothing");
    // One that ended is not running.
    lab.program(0).exits("Exited with code 0.");
    assert!(open(PHONE).is_ok());
    for device in ["a", "b", "c"] {
        for _ in 0..policy::MAX_PER_CLIENT {
            open(Owner { id: device, label: device }).unwrap();
        }
    }
    assert_eq!(open(Owner { id: "d", label: "d" }).err(), Some(Refusal::TooMany(Limit::Computer)));
    assert_eq!(lab.started(), 1 + policy::MAX_RUNNING);
    assert_eq!((Refusal::TooMany(Limit::Device).status(), Refusal::TooMany(Limit::Computer).status()), ((409, "busy"), (409, "busy")));
}

#[test]
fn a_shell_that_does_not_start_leaves_nothing_behind_and_the_next_try_works() {
    let lab = lab();
    *lab.script.refuse.lock().unwrap() = Some("no PTY left".into());
    let refused = lab.call(PHONE, "terminal_open", json!({"id": "open", "cols": 80, "rows": 24})).unwrap_err();
    assert_eq!(refused, Refusal::Unavailable("no PTY left".into()));
    assert_eq!((refused.status(), refused.message()), ((503, "unavailable"), "The computer could not start a shell: no PTY left".to_string()));
    assert!(lab.registry().list("phone", "open").is_empty() && lab.registry().view().is_empty());
    *lab.script.refuse.lock().unwrap() = None;
    let opened = lab.call(PHONE, "terminal_open", json!({"id": "open", "cols": 80, "rows": 24})).unwrap();
    assert_eq!((opened["label"].as_str(), opened["status"].as_str()), (Some("Terminal 1"), Some("running")), "the failed try took no number and no place");
}

// The stream of a terminal's output.

#[test]
fn a_stream_starts_with_what_is_kept_and_follows_the_program_to_its_end() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    let program = lab.program(0);
    program.says("one\r\n");
    let (mut follower, hello) = lab.registry().follow("phone", &terminal, None).unwrap();
    assert_eq!((hello.terminal.as_str(), hello.status, hello.seq, hello.reset, hello.cols, hello.rows), (terminal.as_str(), "running", 0, true, 80, 24));
    assert_eq!(follower.next(SOON), Step::Output { seq: 5, bytes: b"one\r\n".to_vec() });
    assert_eq!(follower.next(A_MOMENT), Step::Quiet);
    program.says("two");
    assert_eq!(follower.next(SOON), Step::Output { seq: 8, bytes: b"two".to_vec() });
    program.exits("Exited with code 3.");
    assert_eq!(follower.next(SOON), Step::Exited { seq: 8, how: "Exited with code 3.".into() });
    assert_eq!(follower.next(A_MOMENT), Step::Quiet, "the end is said once");
}

#[test]
fn a_device_that_comes_back_is_sent_only_what_it_missed() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    let program = lab.program(0);
    program.says("abc");
    let (mut follower, _) = lab.registry().follow("phone", &terminal, None).unwrap();
    assert_eq!(follower.next(SOON), Step::Output { seq: 3, bytes: b"abc".to_vec() });
    drop(follower);
    program.says("def");
    let (mut follower, hello) = lab.registry().follow("phone", &terminal, Some(3)).unwrap();
    assert_eq!((hello.seq, hello.reset), (3, false));
    assert_eq!(follower.next(SOON), Step::Output { seq: 6, bytes: b"def".to_vec() });
    drop(follower);
    // A count the terminal never reached is no place to go on from.
    let (mut follower, hello) = lab.registry().follow("phone", &terminal, Some(99)).unwrap();
    assert_eq!((hello.seq, hello.reset), (0, true));
    assert_eq!(follower.next(SOON), Step::Output { seq: 6, bytes: b"abcdef".to_vec() });
}

#[test]
fn long_output_comes_in_pieces_a_phone_can_take() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    lab.program(0).says(&"x".repeat(100_000));
    let (mut follower, _) = lab.registry().follow("phone", &terminal, None).unwrap();
    let mut seen = 0;
    while seen < 100_000 {
        let Step::Output { seq, bytes } = follower.next(SOON) else { panic!("output was expected at {seen}") };
        assert!(bytes.len() <= 48 * 1024 && seq == seen + bytes.len() as u64);
        seen = seq;
    }
    assert_eq!(follower.next(A_MOMENT), Step::Quiet);
}

#[test]
fn clearing_forgets_the_kept_output_and_tells_the_open_streams() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    let program = lab.program(0);
    program.says("secret output");
    let (mut follower, _) = lab.registry().follow("phone", &terminal, None).unwrap();
    assert_eq!(follower.next(SOON), Step::Output { seq: 13, bytes: b"secret output".to_vec() });
    assert_eq!(lab.call(PHONE, "terminal_clear", json!({"terminal": terminal})), Ok(Value::Null));
    assert_eq!(follower.next(SOON), Step::Cleared { seq: 14 });
    // A device that was away for the clear starts over too, with nothing to show.
    let (mut late, hello) = lab.registry().follow("phone", &terminal, Some(13)).unwrap();
    assert_eq!((hello.seq, hello.reset), (14, true));
    assert_eq!(late.next(A_MOMENT), Step::Quiet);
    program.says("x");
    assert_eq!((follower.next(SOON), late.next(SOON)), (Step::Output { seq: 15, bytes: b"x".to_vec() }, Step::Output { seq: 15, bytes: b"x".to_vec() }));
}

#[test]
fn a_terminal_has_two_streams_at_most() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    let first = lab.registry().follow("phone", &terminal, None).unwrap();
    let _second = lab.registry().follow("phone", &terminal, None).unwrap();
    assert_eq!(lab.registry().follow("phone", &terminal, None).err(), Some(Refusal::Streams));
    assert_eq!(Refusal::Streams.status(), (429, "rate_limited"));
    drop(first);
    assert!(lab.registry().follow("phone", &terminal, None).is_ok(), "a stream that ended made room");
}

#[test]
fn a_stream_writes_what_the_program_says_and_ends_itself_for_the_next_one() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    lab.program(0).says("hi");
    let (follower, hello) = lab.service.follow(DEVICE, PHONE, &terminal, None).unwrap();
    let mut out = Vec::new();
    service::stream(&hello, follower, &mut out, Duration::from_millis(150), Duration::from_secs(15)).unwrap();
    assert_eq!(
        events(&out),
        [
            ("hello".to_string(), json!({"terminal": terminal, "status": "running", "how": null, "cols": 80, "rows": 24, "seq": 0, "reset": true})),
            ("output".to_string(), json!({"seq": 2, "data": "aGk="})),
            ("again".to_string(), json!({"seq": 2})),
        ]
    );
    assert_eq!(lab.registry().view()[0].streams, 0, "the stream left the terminal");
    // The next stream goes on from the count the last one ended with.
    lab.program(0).says("!");
    let (follower, hello) = lab.service.follow(DEVICE, PHONE, &terminal, Some("2")).unwrap();
    let mut out = Vec::new();
    service::stream(&hello, follower, &mut out, Duration::from_millis(150), Duration::from_secs(15)).unwrap();
    assert_eq!(events(&out)[1..], [("output".to_string(), json!({"seq": 3, "data": "IQ=="})), ("again".to_string(), json!({"seq": 3}))]);
}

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

#[test]
fn a_stream_says_how_the_shell_ended_and_why_the_terminal_went() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    let program = lab.program(0);
    let (follower, hello) = lab.service.follow(DEVICE, PHONE, &terminal, None).unwrap();
    let mut out = Vec::new();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(A_MOMENT);
            program.exits("Exited with code 3.");
            std::thread::sleep(A_MOMENT);
            lab.registry().drop_client("phone", Gone::Revoked);
        });
        service::stream(&hello, follower, &mut out, SOON, Duration::from_secs(15)).unwrap();
    });
    assert_eq!(
        events(&out)[1..],
        [("exited".to_string(), json!({"seq": 0, "how": "Exited with code 3."})), ("closed".to_string(), json!({"reason": "revoked", "message": Gone::Revoked.message()}))],
        "the stream ends with the terminal, long before its own time is up"
    );
}

#[test]
fn a_quiet_stream_pings_so_a_lost_device_is_noticed() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    let (follower, hello) = lab.service.follow(DEVICE, PHONE, &terminal, None).unwrap();
    let mut out = Vec::new();
    // Long enough for two pings on a busy machine, whose waits overrun.
    service::stream(&hello, follower, &mut out, Duration::from_secs(2), Duration::from_millis(50)).unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(text.matches(": ping\n\n").count() >= 2, "{text}");
    assert!(text.ends_with("event: again\ndata: {\"seq\":0}\n\n"), "{text}");
}

/// Takes the first write, then is a connection the device closed.
struct Hangs(usize);

impl Write for Hangs {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 += 1;
        if self.0 > 1 { Err(std::io::ErrorKind::BrokenPipe.into()) } else { Ok(bytes.len()) }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_device_that_stops_reading_ends_its_stream_and_keeps_its_terminal() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    lab.program(0).says("more");
    let (follower, hello) = lab.service.follow(DEVICE, PHONE, &terminal, None).unwrap();
    assert_eq!(lab.registry().view()[0].streams, 1);
    let ended = service::stream(&hello, follower, &mut Hangs(0), SOON, Duration::from_secs(15));
    assert_eq!(ended.unwrap_err().kind(), std::io::ErrorKind::BrokenPipe);
    assert_eq!((lab.registry().view()[0].streams, lab.program(0).hung_up()), (0, false), "the stream is gone, the shell runs on");
}

#[test]
fn the_count_a_device_has_seen_must_be_a_number() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    for after in ["abc", "-1", "1.5", "", "18446744073709551616"] {
        assert!(matches!(lab.service.follow(DEVICE, PHONE, &terminal, Some(after)).err(), Some(Refusal::Invalid(_))), "{after:?}");
    }
    assert!(lab.service.follow(DEVICE, PHONE, &terminal, Some("0")).is_ok());
    assert_eq!(lab.service.follow(DEVICE, PHONE, "not-an-id", None).err(), Some(Refusal::NoTerminal), "a name that is no id is a terminal that is not there");
}

// Every way a terminal ends.

#[test]
fn closing_hangs_up_the_shell_ends_its_streams_and_forgets_it() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    let program = lab.program(0);
    program.says("history");
    let (mut follower, _) = lab.registry().follow("phone", &terminal, None).unwrap();
    assert_eq!(follower.next(SOON), Step::Output { seq: 7, bytes: b"history".to_vec() });
    assert_eq!(lab.call(PHONE, "terminal_close", json!({"terminal": terminal})), Ok(Value::Null));
    assert!(program.hung_up());
    assert_eq!(follower.next(SOON), Step::Closed(Gone::Closed));
    assert!(lab.registry().list("phone", "open").is_empty() && lab.registry().view().is_empty());
    assert_eq!(lab.registry().write("phone", &terminal, b"x"), Err(Refusal::NoTerminal));
    assert_eq!(lab.registry().follow("phone", &terminal, Some(0)).err(), Some(Refusal::NoTerminal), "its output went with it");
    assert_eq!(lab.call(PHONE, "terminal_close", json!({"terminal": terminal})), Err(Refusal::NoTerminal));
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

#[test]
fn a_shell_hung_up_while_the_program_ignores_its_keys_still_goes() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    let program = lab.program(0);
    let held = program.reading.lock().unwrap();
    lab.registry().write("phone", &terminal, b"stuck").unwrap();
    assert_eq!(lab.registry().drop_client("phone", Gone::Revoked), 1, "a revocation does not wait for the program");
    assert!(program.hung_up());
    drop(held);
}

#[test]
fn the_owner_sees_every_device_terminal_and_ends_any() {
    let lab = lab();
    let phones = lab.open(PHONE);
    let tablets = lab.open(TABLET);
    let (mut follower, _) = lab.registry().follow("phone", &phones, None).unwrap();
    let view = lab.registry().view();
    assert_eq!(view.len(), 2);
    let row = &view[0];
    assert_eq!((row.terminal.as_str(), row.client.as_str(), row.device.as_str(), row.session.as_str(), row.label.as_str()), (phones.as_str(), "phone", "Phone", "open", "Terminal 1"));
    assert_eq!((row.folder.as_str(), row.how.as_deref(), row.created, row.active, row.streams), (lab.folder.path().to_str().unwrap(), None, START, START, 1));
    assert_eq!((view[1].device.as_str(), view[1].streams), ("Tablet", 0));
    assert!(lab.registry().end(&phones));
    assert!(lab.program(0).hung_up() && !lab.program(1).hung_up());
    assert_eq!(follower.next(SOON), Step::Closed(Gone::Ended));
    assert!(!lab.registry().end(&phones), "it is gone already");
    assert_eq!(lab.registry().end_all(Gone::Ended), 1);
    assert!(lab.program(1).hung_up() && lab.registry().view().is_empty());
    assert_eq!(lab.registry().write("tablet", &tablets, b"x"), Err(Refusal::NoTerminal));
}

#[test]
fn turning_client_access_or_terminals_off_ends_every_terminal() {
    for why in [Gone::Stopped, Gone::Policy] {
        let lab = lab();
        let terminal = lab.open(PHONE);
        lab.open(TABLET);
        let (mut follower, _) = lab.registry().follow("phone", &terminal, None).unwrap();
        assert_eq!(lab.registry().end_all(why), 2);
        assert!(lab.program(0).hung_up() && lab.program(1).hung_up());
        assert_eq!(follower.next(SOON), Step::Closed(why));
        assert!(lab.registry().view().is_empty());
        // Turned on again, a device opens a new one.
        assert_eq!(lab.registry().open(PHONE, "open", lab.folder.path(), 80, 24).unwrap().label, "Terminal 1");
    }
}

#[test]
fn a_terminal_its_device_forgot_ends_after_two_hours() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    let all = |_: &str| true;
    lab.pass(policy::IDLE_LIFE_MS - 1);
    assert_eq!(lab.registry().sweep(&all), 0);
    // Any request about it is the device still being there.
    lab.registry().resize("phone", &terminal, 81, 24).unwrap();
    lab.pass(policy::IDLE_LIFE_MS - 1);
    assert_eq!(lab.registry().sweep(&all), 0);
    assert_eq!(lab.registry().view()[0].active, START + policy::IDLE_LIFE_MS - 1);
    // So is a stream, for as long as it is open.
    let followed = lab.registry().follow("phone", &terminal, None).unwrap();
    lab.pass(policy::IDLE_LIFE_MS * 3);
    assert_eq!(lab.registry().sweep(&all), 0);
    drop(followed);
    let (mut follower, _) = lab.registry().follow("phone", &terminal, None).unwrap();
    assert_eq!(lab.registry().sweep(&all), 0, "the stream that just came counts from now");
    drop(lab.registry().follow("phone", &terminal, None).unwrap());
    lab.pass(policy::IDLE_LIFE_MS);
    // An open stream keeps it; without one it is over.
    assert_eq!(lab.registry().sweep(&all), 0);
    assert_eq!(follower.next(A_MOMENT), Step::Quiet);
    let (mut watcher, _) = {
        drop(follower);
        lab.registry().follow("phone", &terminal, None).unwrap()
    };
    lab.pass(policy::IDLE_LIFE_MS);
    assert_eq!(lab.registry().sweep(&all), 0);
    assert_eq!(watcher.next(A_MOMENT), Step::Quiet);
    drop(watcher);
    assert_eq!(lab.registry().sweep(&all), 1, "two hours after the last request, with no stream left");
    assert!(lab.program(0).hung_up() && lab.registry().view().is_empty());
    assert_eq!(lab.registry().write("phone", &terminal, b"x"), Err(Refusal::NoTerminal));
    assert_eq!(Gone::Expired.name(), "expired");
}

#[test]
fn an_ended_terminal_is_forgotten_ten_minutes_later() {
    let lab = lab();
    lab.open(PHONE);
    lab.pass(5_000);
    lab.program(0).exits("Exited with code 0.");
    lab.pass(policy::ENDED_LIFE_MS - 1);
    assert_eq!(lab.registry().sweep(&|_| true), 0);
    assert_eq!(lab.registry().list("phone", "open")[0].status, "exited");
    lab.pass(1);
    assert_eq!(lab.registry().sweep(&|_| true), 1);
    assert!(lab.registry().list("phone", "open").is_empty());
}

#[test]
fn losing_trust_ends_the_sessions_terminals_at_the_next_request() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    let others = lab.registry().open(PHONE, "other", lab.folder.path(), 80, 24).unwrap().terminal;
    let (mut follower, _) = lab.registry().follow("phone", &terminal, None).unwrap();
    lab.change("open", |session| session.trusted = false);
    assert_eq!(lab.call(PHONE, "terminal_write", json!({"terminal": terminal, "data": "id\r"})), Err(Refusal::Untrusted));
    assert!(lab.program(0).hung_up() && !lab.program(1).hung_up());
    assert_eq!((lab.program(0).typed(), follower.next(SOON)), (String::new(), Step::Closed(Gone::Session)));
    assert_eq!(lab.call(PHONE, "terminal_list", json!({"id": "open"})), Err(Refusal::Untrusted));
    assert_eq!(lab.service.follow(DEVICE, PHONE, &terminal, None).err(), Some(Refusal::NoTerminal));
    assert_eq!(lab.call(PHONE, "terminal_write", json!({"terminal": others, "data": "x"})), Ok(Value::Null), "another session's terminal is untouched");
}

#[test]
fn a_session_that_stops_qualifying_loses_its_terminals_without_a_request() {
    let lab = lab();
    lab.open(PHONE);
    lab.registry().open(PHONE, "other", lab.folder.path(), 80, 24).unwrap();
    assert_eq!(lab.service.sweep(), 0);
    lab.change("open", |session| session.limit = "plan".into());
    assert_eq!(lab.service.sweep(), 1);
    assert!(lab.program(0).hung_up() && !lab.program(1).hung_up());
    lab.known.0.lock().unwrap().remove("other");
    assert_eq!(lab.service.sweep(), 1, "a deleted session's terminal goes too");
    assert!(lab.program(1).hung_up() && lab.registry().view().is_empty());
}

#[test]
fn a_device_can_still_close_the_terminal_of_a_session_that_stopped_qualifying() {
    let lab = lab();
    let terminal = lab.open(PHONE);
    lab.change("open", |session| session.trusted = false);
    assert_eq!(lab.call(PHONE, "terminal_close", json!({"terminal": terminal})), Ok(Value::Null));
    assert!(lab.program(0).hung_up());
}

#[test]
fn the_owners_list_hears_of_every_change() {
    let lab = lab();
    let mut last = lab.changes();
    let mut changed = |what: &str| {
        let now = lab.changes();
        assert!(now > last, "{what}");
        last = now;
    };
    let terminal = lab.open(PHONE);
    changed("a terminal opened");
    let followed = lab.registry().follow("phone", &terminal, None).unwrap();
    changed("a stream came");
    drop(followed);
    changed("a stream left");
    lab.program(0).exits("Exited with code 0.");
    changed("the shell ended");
    lab.registry().close("phone", &terminal).unwrap();
    changed("the terminal closed");
    let quiet = lab.changes();
    lab.registry().drop_client("phone", Gone::Revoked);
    assert_eq!(lab.registry().sweep(&|_| true), 0);
    assert_eq!(lab.changes(), quiet, "nothing changed, nothing is said");
}

// The kept output.

#[test]
fn kept_output_is_counted_from_the_first_byte() {
    let mut kept = Kept::new(64);
    assert_eq!((kept.start(), kept.end(), kept.enter(None)), (0, 0, (0, true)));
    kept.push(b"hello ");
    kept.push(b"world");
    assert_eq!((kept.start(), kept.end()), (0, 11));
    assert_eq!(kept.read(0, 64), Read::Bytes(b"hello world".to_vec()));
    assert_eq!(kept.read(6, 3), Read::Bytes(b"wor".to_vec()), "at most what was asked");
    assert_eq!(kept.read(11, 64), Read::Bytes(Vec::new()), "nothing new");
    assert_eq!(kept.read(12, 64), Read::Lost, "a count it never reached");
    assert_eq!((kept.enter(Some(6)), kept.enter(Some(11)), kept.enter(Some(12))), ((6, false), (11, false), (0, true)));
}

#[test]
fn what_falls_off_the_front_is_lost_and_the_rest_starts_at_a_line() {
    let all = b"first line\nsecond line\nthird\n";
    let mut kept = Kept::new(16);
    kept.push(&all[..20]);
    kept.push(&all[20..]);
    assert_eq!((kept.start(), kept.end()), (13, 29));
    assert_eq!(kept.read(12, 64), Read::Lost);
    assert_eq!(kept.read(13, 64), Read::Bytes(all[13..].to_vec()));
    // A device that is behind starts after the line that was cut: what is left of it would be read as garbage.
    assert_eq!(kept.enter(Some(3)), (23, true));
    assert_eq!(kept.read(23, 64), Read::Bytes(b"third\n".to_vec()));
    assert_eq!(kept.enter(Some(20)), (20, false), "one that is inside what is kept goes on where it was");
    // One write larger than everything kept leaves its end.
    let mut small = Kept::new(4);
    small.push(b"0123456789");
    assert_eq!((small.start(), small.end(), small.read(6, 64)), (6, 10, Read::Bytes(b"6789".to_vec())));
}

#[test]
fn a_clear_makes_every_earlier_count_lost() {
    let mut kept = Kept::new(64);
    kept.push(b"before");
    kept.clear();
    assert_eq!((kept.start(), kept.end()), (7, 7));
    assert_eq!((kept.read(6, 64), kept.enter(Some(6)), kept.enter(Some(0))), (Read::Lost, (7, true), (7, true)));
    kept.push(b"after\n");
    assert_eq!((kept.enter(None), kept.read(7, 64)), ((7, true), Read::Bytes(b"after\n".to_vec())), "what follows a clear starts whole, not after a line");
}

// The wire.

#[test]
fn the_output_path_names_one_terminal() {
    let id = "0123456789abcdef0123456789abcdef";
    assert_eq!(wire::terminal_of_path(&format!("/client/v1/x/terminal/{id}/output")), Some(id));
    for path in [
        format!("/client/v1/x/terminal/{id}"),
        format!("/client/v1/x/terminal/{id}/output/"),
        format!("/client/v1/x/terminal/{id}/input"),
        format!("/client/v1/x/terminal/{}/output", id.to_uppercase()),
        format!("/client/v1/x/terminal/{}/output", &id[1..]),
        format!("/client/v1/x/terminal/../{id}/output"),
        format!("/client/v1/x/terminals/{id}/output"),
        format!("/client/v1/terminal/{id}/output"),
        "/client/v1/x/terminal//output".to_string(),
    ] {
        assert_eq!(wire::terminal_of_path(&path), None, "{path}");
    }
}

#[test]
fn an_event_is_one_line_of_json() {
    let frame = String::from_utf8(wire::event("output", &json!({"seq": 3, "data": "a\nb"}))).unwrap();
    let data = frame.strip_prefix("event: output\ndata: ").and_then(|rest| rest.strip_suffix("\n\n")).expect(&frame);
    assert!(!data.contains('\n'), "a line break in the data would end the event early: {frame}");
    assert_eq!(serde_json::from_str::<Value>(data).unwrap(), json!({"seq": 3, "data": "a\nb"}));
}
