// Recorded gh replies for the forge window tests. The first matching prefix wins.
use std::io::{self, Write};

fn main() {
    let dir = std::env::current_exe().unwrap().parent().unwrap().to_owned();
    let args = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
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
