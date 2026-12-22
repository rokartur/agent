//! Linux programs shell-split BROWSER. Give them one executable path and pass URL arguments verbatim.
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;

pub(super) fn launcher(root: &Path, executable: &Path) -> Option<PathBuf> {
    let dir = root.join("bin");
    let path = dir.join("ade-browser");
    if !path.is_absolute() || path.to_str()?.chars().any(|c| c.is_whitespace() || "'\"\\`$;|&()<>*?[]{}!:#%".contains(c)) {
        return None;
    }
    let quoted = executable.to_str()?.replace('\'', "'\"'\"'");
    let script = format!("#!/bin/sh\nexec '{quoted}' browser open \"$@\"\n");
    std::fs::create_dir_all(&dir).ok()?;
    if !dir.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    // A concurrent shell can execute the old file until the new one is complete.
    let mut tmp = tempfile::NamedTempFile::new_in(&dir).ok()?;
    tmp.write_all(script.as_bytes()).ok()?;
    tmp.as_file().set_permissions(std::fs::Permissions::from_mode(0o700)).ok()?;
    tmp.persist(&path).ok()?;
    Some(path)
}

fn send(mut socket: UnixStream, terminal: &str, token: &str, url: &str) -> std::io::Result<bool> {
    let limit = Some(Duration::from_secs(3));
    socket.set_read_timeout(limit)?;
    socket.set_write_timeout(limit)?;
    writeln!(socket, "{}", json!({"kind":"browser","terminal":terminal,"token":token,"url":url}))?;
    let mut reply = String::new();
    BufReader::new(socket).read_line(&mut reply)?;
    Ok(serde_json::from_str::<serde_json::Value>(&reply).is_ok_and(|value| value["ok"] == true))
}

fn forward(url: &str) -> Option<bool> {
    let socket = UnixStream::connect(std::env::var_os("AGENT_SOCKET")?).ok()?;
    send(socket, &std::env::var("AGENT_TERMINAL_ID").ok()?, &std::env::var("AGENT_ACTIVITY_TOKEN").ok()?, url).ok()
}

pub(super) fn open(args: &[String]) -> bool {
    let [url] = args else { return false };
    if url.is_empty() || url.starts_with('-') || url.chars().any(char::is_control) {
        return false;
    }
    if (url.starts_with("https://") || url.starts_with("http://")) && forward(url) == Some(true) {
        return true;
    }
    // Detached shells, local files and non-web URLs still use the host. Never recurse into this launcher.
    std::process::Command::new("xdg-open").env_remove("BROWSER").arg(url).status().is_ok_and(|status| status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_handles_single_quotes_in_executable_and_preserves_url_arguments() {
        let home = tempfile::Builder::new().prefix("ade-term-07-").tempdir_in("/tmp").unwrap();
        let executable = home.path().join("ade's app");
        std::fs::write(&executable, "#!/bin/sh\nprintf '%s\\n' \"$@\"\n").unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
        let path = launcher(home.path(), &executable).unwrap();
        let url = "https://example.test/a?x=1&y='$(echo no)'";
        let result = std::process::Command::new(&path).arg(url).output().unwrap();
        assert!(result.status.success());
        assert_eq!(String::from_utf8(result.stdout).unwrap(), format!("browser\nopen\n{url}\n"));
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        for bad in ["has spaces", "a'b", "a\"b", "a\\b", "a`b", "a$b", "a:b", "a;b", "a\tb"] {
            assert!(launcher(&home.path().join(bad), &executable).is_none());
        }
    }

    #[test]
    fn browser_requests_require_a_positive_acknowledgement() {
        for ok in [true, false] {
            let (client, mut server) = UnixStream::pair().unwrap();
            let worker = std::thread::spawn(move || {
                let mut line = String::new();
                BufReader::new(&server).read_line(&mut line).unwrap();
                assert_eq!(serde_json::from_str::<serde_json::Value>(&line).unwrap(), json!({"kind":"browser","terminal":"main:4","token":"sample","url":"https://example.test"}));
                writeln!(server, "{}", json!({"ok":ok})).unwrap();
            });
            assert_eq!(send(client, "main:4", "sample", "https://example.test").unwrap(), ok);
            worker.join().unwrap();
        }
        assert!(!open(&[]));
        assert!(!open(&["-option".into()]));
        assert!(!open(&["https://example.test\n".into()]));
    }
}
