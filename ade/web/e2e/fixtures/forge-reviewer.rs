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
    let file = Path::new("src/api.rs");
    assert!(file.metadata().unwrap().permissions().readonly());
    assert!(fs::read_to_string(file).unwrap().starts_with("fn a()"));
    assert!(
        !Path::new(".git").exists() && !Path::new(".env").exists() && !Path::new(".codex").exists()
    );
    let mut ask = String::new();
    io::stdin().read_to_string(&mut ask).unwrap();
    assert!(ask.contains("Check the API") && ask.contains("+fn b()"));
    fs::write(
        bin.join("review-path"),
        env::current_dir().unwrap().to_string_lossy().as_bytes(),
    )
    .unwrap();
    println!(
        "src/api.rs:2: Look closely: the new function\nsrc/api.rs:3: its helper\nsrc/api.rs:4: the last one\nabsent.rs:1: skip"
    );
}
