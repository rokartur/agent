// A stand-in for an editor or the file manager: appends its own name and its arguments, as one line, to `launches.log`
// beside it.
use std::io::Write;

fn main() {
    let exe = std::env::current_exe().unwrap();
    let words: Vec<String> = std::iter::once(exe.file_name().unwrap().to_string_lossy().into_owned()).chain(std::env::args().skip(1)).collect();
    let mut log = std::fs::OpenOptions::new().create(true).append(true).open(exe.with_file_name("launches.log")).unwrap();
    log.write_all(format!("{}\n", words.join(" ")).as_bytes()).unwrap();
}
