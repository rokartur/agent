// Node's socket paths are named pipes on Windows. The CLI uses AF_UNIX on all three platforms.
#[path = "../../../../cli/src/local_socket.rs"]
pub mod local_socket;

use std::io::{self, BufRead, Write};
use std::net::Shutdown;
use std::path::Path;
use std::sync::{Arc, Mutex};

fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().expect("session socket");
    if let Some(target) = args.next() {
        let legacy = args.next();
        return relay(Path::new(&path), Path::new(&target), legacy.as_ref().and_then(|arg| arg.to_str()));
    }
    let mut writer = local_socket::connect(Path::new(&path))?;
    let mut reader = io::BufReader::new(writer.try_clone()?);
    std::thread::spawn(move || {
        let _ = io::copy(&mut io::stdin().lock(), &mut writer);
        let _ = writer.shutdown(Shutdown::Both);
    });
    // Each line keeps its own end: a server that quits inside a line leaves a part, which must not look like a whole one.
    let mut line = String::new();
    while reader.read_line(&mut line)? > 0 {
        print!("{line}");
        line.clear();
    }
    Ok(())
}

enum NextReply {
    Forward,
    Hold,
    Held(String),
    DropAnswer,
    DelayResolution(Vec<String>),
}

/// Forward both directions unchanged after the optional compatibility handshake.
/// Tests can delay a control reply, lose an answer in transit, or delay the resolution
/// and all subsequent events in order while the server's own pings keep reaching the window.
fn relay(path: &Path, target: &Path, legacy: Option<&str>) -> io::Result<()> {
    let listener = local_socket::bind(path)?;
    let mut commands = io::stdin().lock().lines();
    let mut reconnect = false;
    for socket in listener.incoming() {
        let mut client = socket?;
        let mut reader = io::BufReader::new(client.try_clone()?);
        let mut hello = String::new();
        if reader.read_line(&mut hello)? == 0 {
            continue;
        }
        if legacy == Some("--no-answer-files") {
            // Exercise a real serve connection without negotiating answer files. Nothing after the hello is rewritten.
            hello = hello.replace("\"question_attachments\"", "\"fixture_legacy_client\"");
        }
        print!("{hello}");
        if reconnect && commands.next().transpose()?.as_deref() != Some("resume") {
            break;
        }
        let mut server = local_socket::connect(target)?;
        server.write_all(hello.as_bytes())?;
        let mut to_server = server.try_clone()?;
        let lost = server.try_clone()?;
        let mut to_client = client.try_clone()?;
        let gate = Arc::new(Mutex::new(NextReply::Forward));
        let outbound = gate.clone();
        std::thread::spawn(move || {
            for line in reader.lines().map_while(Result::ok) {
                if line.starts_with("{\"answer\":") {
                    println!("{{\"answerWritten\":true}}");
                    if matches!(*outbound.lock().unwrap(), NextReply::DropAnswer) {
                        println!("{{\"gate\":\"held\"}}");
                        continue;
                    }
                }
                if writeln!(to_server, "{line}").is_err() {
                    break;
                }
            }
            let _ = to_server.shutdown(Shutdown::Both);
        });
        // Serialise writes at line boundaries. Report only counts and gate state,
        // never the command, answer text or response.
        let no_controls = legacy == Some("--no-controls");
        let next = gate.clone();
        std::thread::spawn(move || {
            for (index, mut line) in io::BufReader::new(server).lines().map_while(Result::ok).enumerate() {
                if no_controls && index == 0 {
                    // Simulate an older server greeting. Do not edit history or later events.
                    line = line.replace("\"session_controls\"", "\"fixture_old_host\"");
                }
                let mut reply = next.lock().unwrap();
                if let NextReply::DelayResolution(backlog) = &mut *reply {
                    if line == "{\"ping\":true}" {
                        println!("{{\"heartbeat\":true}}");
                    } else if !backlog.is_empty() || line.contains("\"resolved\":") {
                        if backlog.is_empty() {
                            println!("{{\"gate\":\"held\"}}");
                        }
                        backlog.push(line);
                        continue;
                    }
                }
                if matches!(*reply, NextReply::Hold) && line.starts_with("{\"control\":") {
                    *reply = NextReply::Held(line);
                    println!("{{\"gate\":\"held\"}}");
                } else if writeln!(to_client, "{line}").is_err() {
                    break;
                }
            }
            let _ = to_client.shutdown(Shutdown::Both);
        });
        loop {
            match commands.next().transpose()?.as_deref() {
                Some(mode @ ("hold" | "answer" | "resolution")) => {
                    *gate.lock().unwrap() = match mode {
                        "answer" => NextReply::DropAnswer,
                        "resolution" => NextReply::DelayResolution(Vec::new()),
                        _ => NextReply::Hold,
                    };
                    println!("{{\"gate\":\"armed\"}}");
                }
                Some("release") => {
                    let mut reply = gate.lock().unwrap();
                    match std::mem::replace(&mut *reply, NextReply::Forward) {
                        NextReply::Held(line) => writeln!(client, "{line}")?,
                        NextReply::DelayResolution(backlog) => {
                            for line in backlog {
                                writeln!(client, "{line}")?;
                            }
                        }
                        _ => continue,
                    }
                    println!("{{\"gate\":\"released\"}}");
                }
                Some("drop") => break,
                _ => return Ok(()),
            }
        }
        client.shutdown(Shutdown::Both)?;
        // On Windows a shutdown does not wake a thread that reads the same socket, so the one that forwards to the
        // server would not notice.
        let _ = lost.shutdown(Shutdown::Both);
        reconnect = true;
    }
    Ok(())
}
