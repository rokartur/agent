//! Stands in for a program the agent or its installer finds on PATH. `mod.rs` compiles it with rustc and copies it under
//! the program's name. It logs its arguments to `calls.log` beside itself and answers as far as the tests read; with a
//! `<name>.fails` file beside it, it refuses instead.

use std::io::{BufRead, Write};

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
        _ => {}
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
