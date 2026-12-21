//! Terminals on a PTY in Rust, drawn by xterm.js in the page (#495). Output goes to the page as raw bytes, at most
//! one Channel message per frame.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{State, Window};

#[derive(Default)]
pub struct Terminals(Mutex<HashMap<(String, u32), Pty>>);

/// An open terminal's PTY master, which hangs up its program when dropped, and its input end.
struct Pty {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    #[cfg(unix)]
    _stop: std::os::unix::net::UnixStream,
}

/// A send per read is 10,000 messages a second at 10 MB/s, more than the Channel carries, so reads inside one frame
/// go out together.
const FRAME: Duration = Duration::from_millis(5);

/// What a terminal's reader hands its sender: output, or how the program ended.
enum Chunk {
    Output(Vec<u8>),
    Ended(String),
}

/// Starts `command` in a PTY as terminal `id`, in `cwd` when given; its output goes to `output`. An empty command is
/// the user's login shell. When the program ends, after its last output, `exited` gets how: "Exited with code 0.".
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn term_open(
    window: Window,
    terminals: State<Terminals>,
    id: u32,
    command: Vec<String>,
    cwd: Option<String>,
    cols: u16,
    rows: u16,
    output: Channel<InvokeResponseBody>,
    exited: Channel<String>,
) -> Result<(), String> {
    let pair = native_pty_system().openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }).map_err(|error| error.to_string())?;
    let mut builder = match command.split_first() {
        Some((program, args)) => {
            let mut builder = CommandBuilder::new(program);
            builder.args(args);
            builder
        }
        None => CommandBuilder::new_default_prog(),
    };
    if let Some(cwd) = cwd {
        builder.cwd(cwd);
    }
    builder.env("TERM", "xterm-256color");
    #[cfg(unix)]
    let (mut reader, writer, stop) = ade_core::terminal::pty_io(&*pair.master).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    let writer = Box::new(writer);
    #[cfg(windows)]
    let mut reader = pair.master.try_clone_reader().map_err(|error| error.to_string())?;
    #[cfg(windows)]
    let writer = pair.master.take_writer().map_err(|error| error.to_string())?;
    let mut child = ade_core::terminal::spawn_pty(&pair, builder)?;
    drop(pair.slave);
    let pty = Pty {
        master: pair.master,
        writer,
        #[cfg(unix)]
        _stop: stop,
    };
    terminals.0.lock().unwrap().insert((window.label().to_owned(), id), pty);
    let (reads, batches) = mpsc::channel::<Chunk>();
    // ConPTY keeps the output open until the pseudoconsole closes, so on Windows the read never ends at the exit.
    #[cfg(windows)]
    {
        let reads = reads.clone();
        std::thread::spawn(move || reads.send(Chunk::Ended(how_it_ended(child.wait()))));
    }
    std::thread::spawn(move || {
        let mut buffer = vec![0; 64 * 1024];
        while let Ok(read) = reader.read(&mut buffer) {
            if read == 0 || reads.send(Chunk::Output(buffer[..read].to_vec())).is_err() {
                break;
            }
        }
        drop(reader);
        #[cfg(unix)]
        let _ = reads.send(Chunk::Ended(how_it_ended(child.wait())));
    });
    std::thread::spawn(move || {
        let mut last = Instant::now() - FRAME;
        while let Ok(first) = batches.recv() {
            let mut batch = match first {
                Chunk::Output(bytes) => bytes,
                Chunk::Ended(how) => {
                    let _ = exited.send(how);
                    return;
                }
            };
            let mut ended = None;
            let due = last + FRAME;
            while ended.is_none()
                && let Some(wait) = due.checked_duration_since(Instant::now())
                && let Ok(more) = batches.recv_timeout(wait)
            {
                match more {
                    Chunk::Output(bytes) => batch.extend(bytes),
                    Chunk::Ended(how) => ended = Some(how),
                }
            }
            last = Instant::now();
            if output.send(InvokeResponseBody::Raw(batch)).is_err() {
                return;
            }
            if let Some(how) = ended {
                let _ = exited.send(how);
                return;
            }
        }
    });
    Ok(())
}

fn how_it_ended(status: std::io::Result<portable_pty::ExitStatus>) -> String {
    match status {
        Ok(status) => match status.signal() {
            Some(signal) => format!("Ended by {signal}."),
            None => format!("Exited with code {}.", status.exit_code()),
        },
        Err(error) => error.to_string(),
    }
}

#[tauri::command]
pub fn term_write(window: Window, terminals: State<Terminals>, id: u32, data: String) -> Result<(), String> {
    let mut open = terminals.0.lock().unwrap();
    let pty = open.get_mut(&(window.label().to_owned(), id)).ok_or_else(|| format!("No terminal {id}."))?;
    pty.writer.write_all(data.as_bytes()).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn term_resize(window: Window, terminals: State<Terminals>, id: u32, cols: u16, rows: u16) -> Result<(), String> {
    let open = terminals.0.lock().unwrap();
    let pty = open.get(&(window.label().to_owned(), id)).ok_or_else(|| format!("No terminal {id}."))?;
    pty.master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }).map_err(|error| error.to_string())
}

/// Dropping the PTY master hangs up its program.
#[tauri::command]
pub fn term_close(window: Window, terminals: State<Terminals>, id: u32) {
    terminals.0.lock().unwrap().remove(&(window.label().to_owned(), id));
}
