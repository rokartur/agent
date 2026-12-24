// A reviewer that refuses any checkout or arguments other than those used for the read-only tour.
use std::{
    env, fs,
    io::{self, Read},
    path::Path,
};

fn main() {
    let exe = env::current_exe().unwrap();
    let bin = exe.parent().unwrap();
    let args: Vec<_> = env::args().skip(1).collect();
    let has = |item: &str| args.iter().any(|arg| arg == item);
    if exe.file_stem().unwrap() == "codex" {
        assert!(
            has("exec")
                && has("--ignore-user-config")
                && has("read-only")
                && has("approval_policy=\"never\"")
        );
    } else {
        assert!(
            has("--restricted")
                && has("--strict-mcp-config")
                && has("Read,Grep,Glob")
                && has("dontAsk")
        );
    }
    assert!(has("--model") && has("test-reviewer"));
    // It starts in an empty folder and is told where the files are: a shim there would run a program of theirs.
    let started = env::current_dir().unwrap();
    assert!(fs::read_dir(&started).unwrap().next().is_none());
    let files = args
        .iter()
        .position(|arg| arg == "--cd" || arg == "--add-dir")
        .map(|at| &args[at + 1])
        .unwrap();
    env::set_current_dir(files).unwrap();
    let file = Path::new("src/api.rs");
    assert!(file.metadata().unwrap().permissions().readonly());
    assert!(fs::read_to_string(file).unwrap().starts_with("fn a()"));
    assert!(
        !Path::new(".git").exists() && !Path::new(".env").exists() && !Path::new(".codex").exists()
    );
    let mut ask = String::new();
    io::stdin().read_to_string(&mut ask).unwrap();
    assert!(ask.contains(files) && ask.contains("Check the API") && ask.contains("+fn b()"));
    fs::write(
        bin.join("review-path"),
        format!("{files}\n{}", started.display()),
    )
    .unwrap();
    println!(
        "src/api.rs:2: Look closely: the new function\nsrc/api.rs:3: its helper\nsrc/api.rs:4: the last one\nabsent.rs:1: skip"
    );
}
