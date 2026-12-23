// A gh, glab, gt, az or curl for the forge action tests: recorded replies as `gh.rs` gives them, and every call
// appended to `calls`, so a test can tell that nothing was sent before a confirmation. The first matching prefix
// wins; one with a `fail-N` file ends in that error instead. What a write sends on stdin is in `last-input` and, one
// line each, in `inputs`; so is the file `az` is given with `--in-file`. As curl it is asked by "METHOD URL", which the config on its stdin names.
use std::fs::OpenOptions;
use std::io::{self, Write};

fn main() {
    let exe = std::env::current_exe().unwrap();
    let dir = exe.parent().unwrap().to_owned();
    let append = |file: &str, line: &str| writeln!(OpenOptions::new().create(true).append(true).open(dir.join(file)).unwrap(), "{line}").unwrap();
    let mut args = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    let curl = exe.file_stem().is_some_and(|name| name == "curl");
    let mut input = None;
    if curl {
        let config = io::read_to_string(io::stdin()).unwrap();
        let field = |name: &str| {
            let quoted = config.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(" = \""))?.strip_suffix('"')?;
            Some(quoted.replace("\\\"", "\"").replace("\\\\", "\\"))
        };
        args = format!("{} {}", field("request").unwrap(), field("url").unwrap());
        input = field("data");
    } else if ["--input -", "--input=-"].iter().any(|flag| args.contains(flag)) || args.split(' ').any(|arg| arg.ends_with("@-") || arg == "@/dev/stdin") {
        input = Some(io::read_to_string(io::stdin()).unwrap());
    } else if let Some(path) = std::env::args().skip_while(|arg| arg != "--in-file").nth(1) {
        input = Some(std::fs::read_to_string(path).unwrap());
    }
    append("calls", &args.replace('\n', " "));
    if let Some(input) = input {
        append("inputs", &input.replace('\n', " "));
        std::fs::write(dir.join("last-input"), input).unwrap();
    }
    let prefixes = std::fs::read_to_string(dir.join("commands")).unwrap();
    for (index, prefix) in prefixes.lines().enumerate() {
        if args == prefix || args.strip_prefix(prefix).is_some_and(|tail| tail.starts_with([' ', '?', '&'])) {
            if let Ok(error) = std::fs::read_to_string(dir.join(format!("fail-{index}"))) {
                eprintln!("{error}");
                std::process::exit(1);
            }
            let answer = std::fs::read(dir.join(format!("answer-{index}"))).unwrap();
            io::stdout().write_all(&answer).unwrap();
            return;
        }
    }
    eprintln!("no recorded reply for {args}");
    std::process::exit(1);
}
