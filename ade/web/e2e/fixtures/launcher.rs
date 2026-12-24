// A program of the test's own on Windows, where a script cannot stand in for an .exe: it runs the command in the
// `.run` file beside it, one part a line, with the arguments it is given.
use std::process::{Command, exit};

fn main() {
    let command = std::fs::read_to_string(std::env::current_exe().unwrap().with_extension("run")).unwrap();
    let mut parts = command.lines();
    let ended = Command::new(parts.next().unwrap()).args(parts).args(std::env::args_os().skip(1)).status().unwrap();
    exit(ended.code().unwrap_or(1));
}
