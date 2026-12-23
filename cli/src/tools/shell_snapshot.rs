//! One session server per process. /reload execs a fresh server.
use crate::{agent::edit_hooks::shell_quote, process};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

static SOURCE: OnceLock<Snapshot> = OnceLock::new();

#[derive(Debug)]
struct Snapshot {
    source: String,
    dir: PathBuf,
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        remove_files(&self.dir);
    }
}

fn remove_files(dir: &Path) {
    for name in ["login.bash", "functions.zsh"] {
        let _ = std::fs::remove_file(dir.join(name));
    }
    let _ = std::fs::remove_dir(dir);
}

// Static values do not run Drop at exit or exec.
pub fn cleanup() {
    if let Some(snapshot) = SOURCE.get() {
        remove_files(&snapshot.dir);
    }
}

pub fn start(enabled: bool, session: Option<&Path>) -> Result<(), String> {
    let Some(shell) = std::env::var_os("SHELL").filter(|_| enabled) else { return Ok(()) };
    let shell = Path::new(&shell);
    let Some(kind @ ("bash" | "zsh" | "fish")) = shell.file_name().and_then(|s| s.to_str()) else { return Ok(()) };
    let dir = session.map_or_else(super::spill_dir, |path| path.with_extension(""));
    let source = capture(process::command(shell), kind, Duration::from_secs(5), &dir).map_err(|e| format!("Shell snapshot failed ({kind}): {e}. Using the inherited environment."))?;
    let _ = SOURCE.set(source);
    Ok(())
}

pub fn active() -> bool {
    SOURCE.get().is_some()
}

pub fn script(command: &str) -> String {
    // Bash expands aliases when reading a line, so the command needs its own line.
    match SOURCE.get() {
        Some(snapshot) => format!("{}\n{command}", snapshot.source),
        None => command.to_owned(),
    }
}

const BASH: &str = r#"
if [[ ! -f ~/.bash_profile && ! -f ~/.bash_login && ! -f ~/.profile && -r ~/.bashrc ]]; then
    source ~/.bashrc
fi
builtin printf '\0BEGIN\0'
/usr/bin/env -0 || exit 1
builtin printf '\0'
# Bash needs extglob while parsing completion functions, even before they run.
builtin shopt -p extglob || :
builtin declare -f
builtin alias -p
builtin printf '\0END\0'
"#;

const ZSH: &str = r#"
builtin printf '\0BEGIN\0'
/usr/bin/env -0 || exit 1
builtin printf '\0'
builtin typeset -f
builtin printf '\0'
for name in ${(k)functions}; do builtin printf '%s\0' "$name"; done
for name in ${(k)aliases}; do builtin printf '%s=%s\0' "$name" "$aliases[$name]"; done
builtin printf '\0END\0'
"#;

const FISH: &str = r#"
builtin printf '\0BEGIN\0'
/usr/bin/env -0; or exit 1
builtin printf '\0\0END\0'
"#;

fn capture(mut shell: Command, kind: &str, timeout: Duration, dir: &Path) -> Result<Snapshot, String> {
    let script = match kind {
        "bash" => BASH,
        "zsh" => ZSH,
        _ => FISH,
    };
    shell.arg("-l");
    if kind != "fish" {
        shell.arg("-i");
    }
    // A daemon started by an rc file can hold a pipe open indefinitely.
    let (file, path) = super::private_file("login", "tmp")?;
    let result = (|| {
        let mut child = shell.args(["-c", script]).env("TERM", "dumb").stdout(file).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
        let status = process::wait_within(&mut child, timeout).map_err(|e| e.to_string())?.ok_or("login timed out")?;
        if !status.success() {
            return Err(status.to_string());
        }
        // Bound memory even if a background process keeps writing startup messages.
        let mut bytes = Vec::new();
        std::fs::File::open(&path).and_then(|f| f.take(16 << 20).read_to_end(&mut bytes)).map_err(|e| e.to_string())?;
        let data = String::from_utf8_lossy(&bytes);
        let (_, data) = data.split_once("\0BEGIN\0").ok_or("missing login marker")?;
        let (data, _) = data.split_once("\0END\0").ok_or("incomplete login output")?;
        snapshot(kind, data, dir)
    })();
    let _ = std::fs::remove_file(path);
    result
}

fn save(path: PathBuf, contents: &str) -> Result<String, String> {
    let mut file = process::private_file().write(true).create_new(true).open(&path).map_err(|e| e.to_string())?;
    file.write_all(contents.as_bytes()).map_err(|e| e.to_string())?;
    Ok(shell_quote(path.to_str().ok_or("invalid snapshot path")?))
}

fn snapshot(kind: &str, data: &str, dir: &Path) -> Result<Snapshot, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let dir = dir.join(format!("shell-{}", crate::api::oauth::random_hex(8)));
    process::private_dir(&dir)?;
    let mut snapshot = Snapshot { dir, source: String::new() };
    let (env, definitions) = data.split_once("\0\0").ok_or("missing environment")?;
    let mut script = String::new();
    for entry in env.split('\0') {
        let Some((key, value)) = entry.split_once('=') else { continue };
        if !identifier(key) || matches!(key, "PWD" | "OLDPWD" | "SHLVL" | "_" | "TERM" | "HISTFILE" | "fish_history" | "BASHOPTS" | "SHELLOPTS" | "UID" | "EUID" | "PPID") {
            continue;
        }
        if std::env::var(key).as_deref() != Ok(value) {
            script.push_str(&format!("export {key}={}\n", shell_quote(value)));
        }
    }
    if kind == "bash" {
        script.push_str(definitions);
    } else if kind == "zsh" {
        // Keep Bash syntax for tool commands. Zsh function bodies can contain
        // syntax Bash cannot even parse, so invoke them in a clean zsh. Even that one has the aliases run-help and
        // which-command; with aliases on, a function of such a name, as Debian's zshrc makes, stops the whole file.
        let (bodies, rest) = definitions.split_once('\0').ok_or("missing zsh functions")?;
        let file = save(snapshot.dir.join("functions.zsh"), bodies)?;
        for name in rest.split('\0').filter(|name| !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c)) && !matches!(*name, "." | ".." | "-")) {
            script.push_str(&format!("function {name} {{ command zsh -f -o no_aliases -c 'source \"$1\"; shift; {name} \"$@\"' -- {file} \"$@\"; }}\n"));
        }
        for alias in rest.split('\0').filter(|a| a.contains('=')) {
            script.push_str(&format!("builtin alias -- {}\n", shell_quote(alias)));
        }
    }
    script.push_str("\nshopt -s expand_aliases\n");
    snapshot.source = format!("builtin source {}", save(snapshot.dir.join("login.bash"), &script)?);
    Ok(snapshot)
}

fn identifier(name: &str) -> bool {
    !name.is_empty() && !name.as_bytes()[0].is_ascii_digit() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn login(kind: &str, rc: &str, timeout: Duration) -> Result<Snapshot, String> {
        let home = std::env::temp_dir().join(format!("agent-558-{}", crate::api::oauth::random_hex(8)));
        fs::create_dir_all(home.join("fish")).unwrap();
        let file = match kind {
            "fish" => "fish/config.fish",
            "bash" => ".bashrc",
            _ => ".zshrc",
        };
        fs::write(home.join(file), rc).unwrap();
        fs::write(home.join(".zprofile"), "export SNAP_PROFILE=yes").unwrap();
        let mut shell = process::command(kind);
        shell.env("HOME", &home).env("ZDOTDIR", &home).env("XDG_CONFIG_HOME", &home).current_dir(&home);
        let source = capture(shell, kind, timeout, &super::super::spill_dir());
        fs::remove_dir_all(home).unwrap();
        source
    }

    fn run(snapshot: &Snapshot, command: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(snapshot.dir.join("login.bash")).unwrap().permissions().mode() & 0o777, 0o600);
        let source = &snapshot.source;
        let out = process::command("bash").arg("-c").arg(format!("{source}\n{command}")).output().unwrap();
        assert!(out.status.success() && out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    }

    #[test]
    fn login_rc_is_silent_and_reusable() {
        for kind in ["bash", "zsh"] {
            if !process::installed(kind) {
                continue;
            }
            let source = login(
                kind,
                r#"echo welcome
export SNAP_VALUE="it's
literal \$(false)"
export PATH="/test/bin:$PATH"
alias say='printf "%s"'
say-hello() { printf '%s' "$1"; }
unalias run-help 2>/dev/null
run-help() { printf helped; }
"#,
                Duration::from_secs(5),
            )
            .unwrap();
            assert_eq!(run(&source, r#"say "$SNAP_VALUE""#), "it's\nliteral $(false)");
            assert_eq!(run(&source, r#"say-hello "${PATH%%:*}""#), "/test/bin");
            assert_eq!(run(&source, "run-help"), "helped", "zsh starts with an alias of this name");
            if kind == "zsh" {
                assert_eq!(run(&source, "say \"$SNAP_PROFILE\""), "yes");
            }
        }
    }

    #[test]
    fn bash_restores_extended_globs_before_parsing_functions() {
        let rc = r#"shopt -s extglob
match_path() { case "$1" in /..?(/*)) printf matched ;; esac; }
"#;
        let source = login("bash", rc, Duration::from_secs(5)).unwrap();
        assert_eq!(run(&source, "match_path /../foo"), "matched");
    }

    #[test]
    fn fish_exports_path() {
        if !process::installed("fish") {
            return;
        }
        let source = login("fish", "echo welcome; set -gx PATH /fish/bin $PATH", Duration::from_secs(5)).unwrap();
        assert_eq!(run(&source, r#"printf %s "${PATH%%:*}""#), "/fish/bin");
    }

    #[test]
    fn stuck_login_times_out() {
        assert!(login("bash", "sleep 30", Duration::from_millis(200)).unwrap_err().contains("timed out"));
    }
}
