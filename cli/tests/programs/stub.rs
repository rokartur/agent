//! Stands in for a program the agent or its installer finds on PATH. `mod.rs` compiles it with rustc and copies it under
//! the program's name. It logs its arguments to `calls.log` beside itself and answers as far as the tests read; with a
//! `<name>.fails` file beside it, it refuses instead.

use std::io::{BufRead, Read, Write};

fn main() {
    let exe = std::env::current_exe().unwrap();
    let (dir, name) = (exe.parent().unwrap(), exe.file_stem().unwrap().to_str().unwrap());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut log = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("calls.log")).unwrap();
    // One write per line, so programs that run at the same time do not mix theirs.
    log.write_all(format!("{name} {}\n", args.join(" ")).as_bytes()).unwrap();
    if dir.join(format!("{name}.fails")).exists() {
        eprintln!("stub {name} refuses");
        std::process::exit(1);
    }
    match name {
        // The installer's asset.
        "agent" => println!("agent stub"),
        "rg" => println!("found-by-stub-rg.txt"),
        "ffprobe" => println!(r#"{{"format":{{"duration":"4.0"}},"streams":[{{"codec_type":"video"}}]}}"#),
        "agy" => serve(&[("session/new", r#"{"sessionId":"s","configOptions":[{"id":"model","options":[{"value":"stub","name":"Stub"}]}]}"#)]),
        "muse" => serve(&[("initialize", r#"{"schema":{"version":1}}"#), ("model/list", r#"{"models":[{"modelId":"stub"}]}"#)]),
        "fruit-lsp" => language_server(&mut log),
        _ => {}
    }
}

/// A language server that finds things at fixed lines of the file last opened. It logs each method, and echoes the
/// position a definition was asked for, so the test sees what the agent sent.
fn language_server(log: &mut std::fs::File) {
    let mut input = std::io::stdin().lock();
    let mut uri = String::new();
    loop {
        let mut length = 0;
        let mut header = String::new();
        while input.read_line(&mut header).unwrap_or(0) > 2 {
            length = header.trim().strip_prefix("Content-Length: ").map_or(length, |value| value.parse().unwrap());
            header.clear();
        }
        if length == 0 {
            return;
        }
        let mut body = vec![0; length];
        input.read_exact(&mut body).unwrap();
        let body = String::from_utf8(body).unwrap();
        let field = |name: &str, end: char| body.split_once(&format!("\"{name}\":")).map(|(_, rest)| rest.trim_start_matches('"').split(end).next().unwrap().to_string());
        let method = field("method", '"').unwrap_or_default();
        log.write_all(format!("{method}\n").as_bytes()).unwrap();
        if method == "textDocument/didOpen" {
            uri = field("uri", '"').unwrap();
        }
        let Some(id) = field("id", ',') else { continue };
        let at = |start: String| format!(r#""uri":"{uri}","range":{{"start":{start},"end":{start}}}"#);
        let line = |line: u32| at(format!(r#"{{"line":{line},"character":0}}"#));
        let result = match method.as_str() {
            "initialize" => r#"{"capabilities":{}}"#.into(),
            "textDocument/definition" => format!("{{{}}}", at(field("position", '}').unwrap() + "}")),
            "textDocument/implementation" => format!("[{{{}}}]", line(6)),
            "textDocument/references" => format!("[{{{}}},{{{}}}]", line(1), line(4)),
            "textDocument/hover" => r#"{"contents":{"kind":"markdown","value":"pear: Fruit"}}"#.into(),
            "textDocument/documentSymbol" => r#"[{"name":"Orchard","selectionRange":{"start":{"line":0}},"children":[{"name":"Pear","selectionRange":{"start":{"line":1}}}]}]"#.into(),
            "workspace/symbol" => format!(r#"[{{"name":"{}","location":{{{}}}}}]"#, field("query", '"').unwrap(), line(2)),
            _ => "null".into(),
        };
        let reply = format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{result}}}"#);
        print!("Content-Length: {}\r\n\r\n{reply}", reply.len());
        std::io::stdout().flush().unwrap();
    }
}

/// JSON-RPC over lines until the client closes stdin: the result listed for a method, else an empty one.
fn serve(answers: &[(&str, &str)]) {
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Some(id) = line.split_once(r#""id":"#).map(|(_, rest)| rest.chars().take_while(char::is_ascii_digit).collect::<String>()) else { continue };
        let result = answers.iter().find(|(method, _)| line.contains(&format!(r#""method":"{method}""#))).map_or("{}", |(_, result)| result);
        println!(r#"{{"jsonrpc":"2.0","id":{id},"result":{result}}}"#);
    }
}
