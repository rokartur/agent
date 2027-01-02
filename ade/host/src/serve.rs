//! `serve`: Agent without a window, for a paired browser. It runs the same host as the window, on the same store, and
//! stands where the window's event loop would: nothing here needs a display.

#[cfg(unix)]
const USAGE: &str = "Runs Agent without a window and serves it to a browser you pair. Stop it with Ctrl-C.

Usage: serve [OPTIONS] [PROJECT]...

  PROJECT             Adds a folder to the projects a new thread can open in.
  --trust             Trusts the PROJECT folders too, which a terminal in the browser needs.
  --port PORT         Listens on this port. Without it, on the port of the last time.
  --lan[=ADDRESS]     Lets the local network in, over HTTP nobody encrypts. ADDRESS is this computer's own on that
                      network, needed when it is on more than one. Without --lan only this computer can connect.
  --address URL       The address of a route you made to this computer, such as Tailscale HTTPS.
  --no-terminal       Gives the browser no terminal.";

/// Runs `serve`; None when `args` ask for something else.
pub fn run(args: &[String]) -> Option<i32> {
    if args.get(1).is_none_or(|word| word != "serve") {
        return None;
    }
    #[cfg(unix)]
    return Some(unix::run(&args[2..]));
    #[cfg(not(unix))]
    {
        eprintln!("`serve` runs on macOS and Linux. On Windows open Agent and pair the browser in Settings -> Sharing & access.");
        Some(1)
    }
}

#[cfg(unix)]
mod unix {
    use std::io::{IsTerminal as _, Write as _};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM, SIGUSR1};

    use super::USAGE;
    use crate::client_access::{self, Opening, PairingTicket, Scope};
    use crate::shell::{self, AppHandle, Request};
    use crate::{Launch, Refused, shell::task::block_on};

    const NO_WINDOW: &str = "Agent runs without a window here.";

    #[derive(Debug, PartialEq)]
    struct Asked {
        opening: Opening,
        projects: Vec<String>,
        trust: bool,
    }

    /// None when the usage was asked for.
    fn parse(args: &[String]) -> Result<Option<Asked>, String> {
        let mut asked = Asked { opening: Opening { port: None, lan: None, address: None, terminals: true }, projects: Vec::new(), trust: false };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let (name, mut value) = match arg.split_once('=') {
                Some((name, value)) if name.starts_with("--") => (name, Some(value.to_string())),
                _ => (arg.as_str(), None),
            };
            match name {
                "-h" | "--help" => return Ok(None),
                "--trust" if value.is_none() => asked.trust = true,
                "--no-terminal" if value.is_none() => asked.opening.terminals = false,
                "--lan" => asked.opening.lan = Some(value.unwrap_or_default()),
                "--port" | "--address" => {
                    let value = value.take().or_else(|| args.next().cloned()).ok_or_else(|| format!("{name} needs a value."))?;
                    if name == "--address" {
                        asked.opening.address = Some(value);
                        continue;
                    }
                    let port = value.parse().ok().filter(|port| *port != 0).ok_or_else(|| format!("{value} is not a port."))?;
                    asked.opening.port = Some(port);
                }
                _ if name.starts_with('-') => return Err(format!("Unknown option {arg}.")),
                _ => asked.projects.push(arg.clone()),
            }
        }
        if asked.trust && asked.projects.is_empty() {
            return Err("--trust needs the PROJECT folders it trusts.".into());
        }
        Ok(Some(asked))
    }

    pub fn run(args: &[String]) -> i32 {
        let asked = match parse(args) {
            Ok(Some(asked)) => asked,
            Ok(None) => {
                println!("{USAGE}");
                return 0;
            }
            Err(error) => {
                eprintln!("{error}\n\n{USAGE}");
                return 2;
            }
        };
        // SAFETY: it reads this process's own id.
        if let Some(refused) = root_refused(unsafe { libc::geteuid() }) {
            eprintln!("{refused}");
            return 1;
        }
        match serve(&asked) {
            Ok(code) => code,
            Err(error) => {
                ade_core::log::last_words(&format!("ade: {error}"));
                1
            }
        }
    }

    /// Whoever pairs gets a shell and agents as this process's user.
    fn root_refused(user: u32) -> Option<&'static str> {
        (user == 0).then_some("Agent does not serve a browser as root: a paired browser would run agents and terminals as root. Start it as your own user.")
    }

    fn serve(asked: &Asked) -> Result<i32, String> {
        let projects = asked.projects.iter().map(|project| folder(project)).collect::<Result<Vec<_>, _>>()?;
        let root = crate::root();
        std::fs::create_dir_all(&root).map_err(|error| format!("Cannot make {}: {error}", root.display()))?;
        if !claimed(&root) {
            return Err("Agent already runs here. Quit it first, or pair the browser in its Settings -> Sharing & access.".into());
        }
        let store = crate::open(&root, false).map_err(|refused| match refused {
            Refused::Elsewhere => "An update of Agent is being put in place. Try again in a moment.".into(),
            Refused::Unreadable(error) | Refused::Failed(error) => error,
        })?;
        let (app, requests) = shell::app();
        listen_for_signals(&app)?;
        crate::start(&app, &root, store, &[], Launch { bench: false, served: true })?;
        let opened = open(&app, asked, &projects);
        if opened.is_ok()
            && let Err(error) = ade_core::instance::note_port(&root, client_access::port(&app))
        {
            eprintln!("ade: a window opened meanwhile will not find this page: {error}");
        }
        let code = opened.map(|()| answer(&requests));
        crate::stop(&app);
        code
    }

    /// The lock is let go only as the last Agent ends, a moment after its window closed.
    fn claimed(root: &Path) -> bool {
        let asked = Instant::now();
        loop {
            if crate::doctor::cli::running(root).is_some() {
                return false;
            }
            if ade_core::instance::claim(root) {
                return true;
            }
            if asked.elapsed() > Duration::from_secs(5) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn folder(project: &str) -> Result<PathBuf, String> {
        let path = ade_core::workspace::canonicalize(project).map_err(|error| format!("Cannot open {project}: {error}"))?;
        if path.is_dir() { Ok(path) } else { Err(format!("{project} is not a folder.")) }
    }

    fn open(app: &AppHandle, asked: &Asked, projects: &[PathBuf]) -> Result<(), String> {
        for project in projects {
            block_on(crate::project_sources::project_add_folder(app.clone(), project.display().to_string(), None, false))?;
            if asked.trust {
                let home = std::env::home_dir().ok_or("Agent cannot find your home directory.")?;
                crate::tool_settings::set_trust(&home, project, true)?;
            }
        }
        let address = client_access::serve(app, &asked.opening)?;
        invite(app, address.as_deref())?;
        let app = app.clone();
        let again = move || {
            if let Err(error) = invite(&app, address.as_deref()) {
                eprintln!("ade: no new code: {error}");
            }
        };
        let mut signals = signal_hook::iterator::Signals::new([SIGUSR1]).map_err(|error| error.to_string())?;
        std::thread::spawn(move || signals.forever().for_each(|_| again()));
        Ok(())
    }

    fn invite(app: &AppHandle, address: Option<&str>) -> Result<(), String> {
        let mut out = std::io::stdout().lock();
        let (ticket, qr) = client_access::invite(app, address, out.is_terminal())?;
        let _ = write!(out, "{}", invitation(&ticket, &qr, client_access::port(app), std::process::id())).and_then(|()| out.flush());
        Ok(())
    }

    fn invitation(ticket: &PairingTicket, qr: &str, port: u16, pid: u32) -> String {
        let PairingTicket { address, code, link, scopes, .. } = ticket;
        let mut text = format!("Agent is ready.\n\nAddress: {address}\nCode:    {code}\nLink:    {link}\n\n{qr}\n");
        text.push_str(&format!("The code pairs one browser within {} minutes. For another one: kill -USR1 {pid}\n", client_access::PAIRING_LIFE_MS / 60_000));
        let terminal = if scopes.contains(&Scope::Terminal) { ", use a terminal" } else { "" };
        text.push_str(&format!("The browser can start threads, answer what agents ask, see changes, change pull requests{terminal}.\n"));
        if address.starts_with("http://127.0.0.1") {
            text.push_str(&format!("Only this computer can connect. From another one: ssh -L {port}:127.0.0.1:{port} THIS-COMPUTER, then open the link there.\n"));
        } else if address.starts_with("http://") {
            text.push_str("Warning: this address is plain HTTP. Anyone on the same network can read the code and everything the browser shows.\n");
            text.push_str("A browser gets a terminal only at http://127.0.0.1 or over HTTPS.\n");
        }
        text.push_str("Stop it with Ctrl-C.\n\n");
        text
    }

    /// The first signal ends Agent as quitting does; a second one ends it at once.
    fn listen_for_signals(app: &AppHandle) -> Result<(), String> {
        let mut heard = vec![SIGTERM, SIGINT];
        // `nohup` ignores it, so that the work outlives the terminal.
        if !ignored(SIGHUP) {
            heard.push(SIGHUP);
        }
        let mut signals = signal_hook::iterator::Signals::new(heard).map_err(|error| error.to_string())?;
        let app = app.clone();
        std::thread::spawn(move || {
            let mut signals = signals.forever();
            if signals.next().is_some() {
                app.exit(0);
            }
            if signals.next().is_some() {
                std::process::exit(1);
            }
        });
        Ok(())
    }

    fn ignored(signal: i32) -> bool {
        // SAFETY: a null action only reads the present one, into memory of its size.
        unsafe {
            let mut now: libc::sigaction = std::mem::zeroed();
            libc::sigaction(signal, std::ptr::null(), &mut now) == 0 && now.sa_sigaction == libc::SIG_IGN
        }
    }

    /// Does for the host what it asks of a window, until it ends; the exit code.
    fn answer(requests: &async_channel::Receiver<Request>) -> i32 {
        while let Ok(request) = requests.recv_blocking() {
            match request {
                Request::Run(run) => run(),
                Request::Pick { answer, .. } => drop(answer.try_send(Err(NO_WINDOW.into()))),
                Request::Page(_, answer) => drop(answer.try_send(Err(NO_WINDOW.into()))),
                Request::Exit(code) => return code,
                // There is no window to tell.
                _ => {}
            }
        }
        0
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn args(line: &str) -> Vec<String> {
            line.split_whitespace().map(str::to_string).collect()
        }

        #[test]
        fn nothing_opens_the_local_network_or_trusts_a_folder_unasked() {
            let plain = parse(&[]).unwrap().unwrap();
            assert_eq!(plain, Asked { opening: Opening { port: None, lan: None, address: None, terminals: true }, projects: vec![], trust: false });
            let full = parse(&args("--port 4100 --lan=192.168.1.5 --address=https://box.ts.net --no-terminal --trust . /work")).unwrap().unwrap();
            let opening = Opening { port: Some(4100), lan: Some("192.168.1.5".into()), address: Some("https://box.ts.net".into()), terminals: false };
            assert_eq!(full, Asked { opening, projects: vec![".".into(), "/work".into()], trust: true });
            assert_eq!(parse(&args("--lan .")).unwrap().unwrap().opening.lan.as_deref(), Some(""));
            assert_eq!(parse(&args("--help --nonsense")), Ok(None));
            for wrong in ["--port", "--port 0", "--port 70000", "--host 0.0.0.0", "--trust", "--trust=yes .", "-p"] {
                assert!(parse(&args(wrong)).is_err(), "{wrong}");
            }
        }

        #[test]
        fn root_is_refused_and_a_user_is_not() {
            assert!(root_refused(0).is_some());
            assert!(root_refused(501).is_none());
        }

        #[test]
        fn a_host_without_a_window_gets_an_answer_to_everything_it_asks() {
            let (app, requests) = shell::app();
            let (answer_to, picked) = async_channel::bounded(1);
            let (ran, done) = std::sync::mpsc::channel();
            app.request(Request::Badge(Some(1))).unwrap();
            app.request(Request::Pick { window: "main".into(), folder: true, start: None, answer: answer_to }).unwrap();
            app.run_on_main_thread(move || ran.send(()).unwrap()).unwrap();
            app.exit(7);
            assert_eq!(answer(&requests), 7);
            assert_eq!(picked.try_recv().unwrap(), Err(NO_WINDOW.into()));
            done.try_recv().unwrap();
        }

        #[test]
        fn what_is_printed_says_who_can_connect() {
            let ticket = |address: &str, scopes: &[Scope]| PairingTicket {
                id: "one".into(),
                code: "ABCD-EFGH-JKLM".into(),
                link: format!("{address}/pair#code"),
                address: address.into(),
                scopes: scopes.to_vec(),
                expires: 0,
                qr: None,
            };
            let own = invitation(&ticket("http://127.0.0.1:4100", &[Scope::Terminal]), "QR", 4100, 7);
            assert!(own.contains("ABCD-EFGH-JKLM") && own.contains("http://127.0.0.1:4100/pair#code") && own.contains("QR"), "{own}");
            assert!(own.contains("Only this computer") && own.contains("kill -USR1 7") && own.contains("use a terminal") && !own.contains("Warning"), "{own}");
            let lan = invitation(&ticket("http://192.168.1.5:4100", &[Scope::Read]), "", 4100, 7);
            assert!(lan.contains("Warning: this address is plain HTTP") && !lan.contains("use a terminal"), "{lan}");
            let tailnet = invitation(&ticket("https://box.ts.net", &[Scope::Terminal]), "", 4100, 7);
            assert!(!tailnet.contains("Warning") && !tailnet.contains("Only this computer"), "{tailnet}");
        }
    }
}
