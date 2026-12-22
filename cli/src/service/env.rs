//! `~/.agents/service.env`: the variables the listener takes when launchd or systemd starts it, one literal
//! `KEY=VALUE` a line, so an API key or a proxy reaches the sessions without a shell. Nothing in it is expanded, the
//! names the service itself sets cannot be changed here, and what is said about the file names variables and line
//! numbers, never a value.

use std::path::{Path, PathBuf};

const FILE: &str = ".agents/service.env";
/// What `agent service install` records for the listener; a file cannot move its PATH, its home or its mark.
const LOCKED: [&str; 3] = ["PATH", "HOME", super::MARKER];

#[derive(Debug, Default, PartialEq)]
pub(super) struct Loaded {
    /// In the order of the file; a name set twice keeps its last value.
    pub variables: Vec<(String, String)>,
    /// The lines that set nothing: the line's number and why, without its text.
    pub ignored: Vec<(usize, String)>,
}

pub(super) fn path(home: &Path) -> PathBuf {
    home.join(FILE)
}

/// The file's variables, or None when there is no file. One that cannot be read sets nothing and says so.
pub(super) fn load(home: &Path) -> Option<Loaded> {
    match std::fs::read(path(home)) {
        Ok(bytes) => Some(match String::from_utf8(bytes) {
            Ok(text) => parse(&text),
            Err(_) => Loaded { ignored: vec![(0, "the file is not UTF-8, so no line of it is read.".into())], ..Loaded::default() },
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => Some(Loaded { ignored: vec![(0, format!("the file cannot be read ({}), so no line of it is read.", error.kind()))], ..Loaded::default() }),
    }
}

pub(super) fn parse(text: &str) -> Loaded {
    let mut loaded = Loaded::default();
    // Windows PowerShell 5.1 saves UTF-8 with a byte order mark.
    for (at, line) in text.strip_prefix('\u{feff}').unwrap_or(text).lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").map_or(line, str::trim_start);
        let Some((name, value)) = line.split_once('=').map(|(name, value)| (name.trim_end(), value.trim_start())).filter(|(name, _)| is_name(name)) else {
            loaded.ignored.push((at + 1, "it is not a KEY=VALUE line with a variable name.".into()));
            continue;
        };
        if LOCKED.iter().any(|locked| locked.eq_ignore_ascii_case(name)) {
            loaded.ignored.push((at + 1, format!("{name} is set by agent service install and cannot be changed here.")));
        } else if test_hook(name) {
            loaded.ignored.push((at + 1, format!("{name} is a test hook and is never read from this file.")));
        } else if value.contains('\0') {
            // The system refuses such a variable, and `set_var` panics on it with the value in its message.
            loaded.ignored.push((at + 1, format!("the value of {name} contains a NUL byte.")));
        } else if let Some(value) = literal(value) {
            loaded.variables.retain(|(known, _)| known != name);
            loaded.variables.push((name.to_string(), value));
        } else {
            loaded.ignored.push((at + 1, format!("the quote of {name} does not close on its line.")));
        }
    }
    loaded
}

fn is_name(name: &str) -> bool {
    let mut letters = name.chars();
    letters.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_') && letters.all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
}

/// The listener's test hooks stay out of a file: they replace Tailscale's answers (ADR 0002).
fn test_hook(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.strip_prefix("AGENT_").is_some_and(|rest| rest.starts_with("TEST_"))
}

/// A value as written: in double quotes with `\n`, `\"` and `\\`, in single quotes untouched, or bare up to a ` #`
/// comment. No `$NAME` is expanded. None when a quote does not close.
fn literal(value: &str) -> Option<String> {
    if let Some(rest) = value.strip_prefix('\'') {
        return rest.split_once('\'').map(|(text, _)| text.to_string());
    }
    let Some(rest) = value.strip_prefix('"') else {
        let bare = value.find(" #").or_else(|| value.find("\t#")).map_or(value, |comment| &value[..comment]);
        return Some(bare.trim_end().to_string());
    };
    let mut text = String::new();
    let mut letters = rest.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '"' => return Some(text),
            '\\' => match letters.next()? {
                'n' => text.push('\n'),
                escaped @ ('"' | '\\') => text.push(escaped),
                other => text.extend(['\\', other]),
            },
            other => text.push(other),
        }
    }
    None
}

/// What the file gives the listener, for `status` and for the listener's log: the names and the lines left out.
pub(super) fn report(home: &Path, loaded: &Loaded) -> String {
    let names: Vec<&str> = loaded.variables.iter().map(|(name, _)| name.as_str()).collect();
    let sets = match names.len() {
        0 => "sets no variables.".to_string(),
        1 => format!("sets 1 variable: {}.", names[0]),
        count => format!("sets {count} variables: {}.", names.join(", ")),
    };
    let mut text = format!("Environment: {} {sets}\n", path(home).display());
    for (line, why) in &loaded.ignored {
        let place = if *line == 0 { String::new() } else { format!("line {line}: ") };
        text += &format!("[service-env] {place}{why} The other lines are kept. Fix the line, then run agent service restart.\n");
    }
    text
}

/// A file with a key in it should be the user's alone; `status` says so and changes nothing.
#[cfg(unix)]
pub(super) fn warnings(home: &Path) -> String {
    use std::os::unix::fs::PermissionsExt;
    let file = path(home);
    match std::fs::metadata(&file) {
        Ok(meta) if meta.permissions().mode() & 0o077 != 0 => {
            format!("[service-env] {} can be read by other users of this computer. Nothing was changed. Run chmod 600 on it if it holds secrets.\n", file.display())
        }
        _ => String::new(),
    }
}

#[cfg(not(unix))]
pub(super) fn warnings(_: &Path) -> String {
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(loaded: &Loaded) -> Vec<(&str, &str)> {
        loaded.variables.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect()
    }

    #[test]
    fn the_file_gives_literal_values_and_never_the_locked_names() {
        let text = "\u{feff}# keys\nAPI_KEY=\"sk live\\n2\"\nexport  PROXY = http://proxy:8080 # the office\nHOME_DIR='$HOME/x # y'\n\nEMPTY=\nPATH=/evil\npath=/evil\nHome=/root\nAGENT_SERVICE_UNIT=mine\nagent_test_tailnet_args=peer\nAPI_KEY=second\n";
        let loaded = parse(text);
        assert_eq!(set(&loaded), [("PROXY", "http://proxy:8080"), ("HOME_DIR", "$HOME/x # y"), ("EMPTY", ""), ("API_KEY", "second")]);
        let lines: Vec<usize> = loaded.ignored.iter().map(|(line, _)| *line).collect();
        assert_eq!(lines, [7, 8, 9, 10, 11], "the managed names in any case: {:?}", loaded.ignored);
        assert!(loaded.ignored[0].1.starts_with("PATH is set by agent service install"));
        assert!(loaded.ignored[4].1.contains("test hook"));
    }

    #[test]
    fn a_line_that_sets_nothing_is_named_by_its_number_and_never_by_its_text() {
        let loaded = parse("FINE=1\nnot a line\n9LIVES=cat\nKEY WITH SPACE=1\n=value\nOPEN=\"sk-secret\nSINGLE='sk-secret\n");
        assert_eq!(set(&loaded), [("FINE", "1")]);
        assert_eq!(loaded.ignored.iter().map(|(line, _)| *line).collect::<Vec<_>>(), [2, 3, 4, 5, 6, 7]);
        let said = report(Path::new("/home/ada"), &loaded);
        let file = path(Path::new("/home/ada"));
        assert!(said.starts_with(&format!("Environment: {} sets 1 variable: FINE.\n", file.display())), "{said}");
        assert!(said.contains("[service-env] line 6: the quote of OPEN does not close on its line. The other lines are kept."), "{said}");
        for secret in ["sk-secret", "not a line", "cat", "value"] {
            assert!(!said.contains(secret), "{secret} leaked into {said}");
        }
        let nothing = format!("Environment: {} sets no variables.\n", path(Path::new("/h")).display());
        assert_eq!(report(Path::new("/h"), &Loaded::default()), nothing);
    }

    #[test]
    #[cfg(unix)]
    fn a_missing_file_is_no_file_and_one_others_can_read_is_named() {
        use std::os::unix::fs::PermissionsExt;
        let home = std::env::temp_dir().join(format!("agent-service-env-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".agents")).unwrap();
        assert_eq!(load(&home), None);
        assert_eq!(warnings(&home), "");
        std::fs::write(path(&home), [b'A', b'=', 0xff, b'\n']).unwrap();
        std::fs::set_permissions(path(&home), std::fs::Permissions::from_mode(0o640)).unwrap();
        let unreadable = load(&home).unwrap();
        let open = warnings(&home);
        std::fs::write(path(&home), "A=1\n").unwrap();
        std::fs::set_permissions(path(&home), std::fs::Permissions::from_mode(0o600)).unwrap();
        let (loaded, closed) = (load(&home).unwrap(), warnings(&home));
        std::fs::remove_dir_all(&home).unwrap();
        assert!(unreadable.variables.is_empty() && unreadable.ignored[0].1.contains("not UTF-8"), "{unreadable:?}");
        assert!(open.contains("chmod 600") && open.contains("Nothing was changed"), "{open}");
        assert_eq!((set(&loaded), closed.as_str()), (vec![("A", "1")], ""));
    }
}
