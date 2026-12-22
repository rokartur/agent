// A gh for the forge action tests: recorded replies as `gh.rs` gives them, and every call appended to `calls`, so a
// test can tell that nothing was sent before a confirmation. The first matching prefix wins.
use std::io::{self, Write};

fn main() {
    let dir = std::env::current_exe().unwrap().parent().unwrap().to_owned();
    let args = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    let mut calls = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("calls")).unwrap();
    writeln!(calls, "{}", args.replace('\n', " ")).unwrap();
    if args.starts_with("api --host ") && args.ends_with(" --input -") {
        std::fs::write(dir.join("last-input"), io::read_to_string(io::stdin()).unwrap()).unwrap();
    }
    let prefixes = std::fs::read_to_string(dir.join("commands")).unwrap();
    for (index, prefix) in prefixes.lines().enumerate() {
        if args == prefix || args.strip_prefix(prefix).is_some_and(|tail| tail.starts_with(' ')) {
            let answer = std::fs::read(dir.join(format!("answer-{index}"))).unwrap();
            io::stdout().write_all(&answer).unwrap();
            return;
        }
    }
    eprintln!("no recorded gh reply for {args}");
    std::process::exit(1);
}
