use std::path::Path;

use serde_json::{Value, json};

// pi's audit of 53k bash calls: 10k were cat/sed -n/head file reads (a third of the "edit without read" failures),
// and blind `sleep N` burned 41h of wall time.
const MIN_BLOCKED_SLEEP_SECS: u64 = 15;
const HEAD_DEFAULT_LINES: u64 = 10;
const SCRATCH_DIRS: [&str; 4] = ["/tmp", "/private/tmp", "/var/folders", "/private/var/folders"];

/// Why bash should not run `command` (a catastrophic delete, a blind sleep, a merge that ignores CI or an in-place edit of one file), or None when it may run.
/// File reads chained with other commands run as written: refusing them cost every benchmark run 1-3 turns,
/// and Edit by `file_path` needs no anchors.
pub fn bash(command: &str, cwd: &Path) -> Option<String> {
    if std::env::var_os("AGENT_ALLOW_DANGEROUS_RM").is_none()
        && let Some(reason) = catastrophic_delete(command, cwd, crate::home().ok().as_deref())
    {
        return Some(reason);
    }
    if crate::process::Shell::active().tool() == "PowerShell" && recursive_removal(command) {
        return Some("Recursive deletion with Remove-Item is blocked. Inspect the tree and remove only the intended files.".into());
    }
    if blind_sleep(command) {
        return Some(crate::process::Shell::active().named("No blind sleep. Server: curl -sf --retry 30 --retry-all-errors --retry-delay 1 URL. CI: gh run watch --exit-status, gh pr checks --watch (rerun it when it says no checks reported yet). Long job: Bash run_in_background."));
    }
    if unchecked_merge(command) {
        return Some("gh pr merge would run whatever gh pr checks returned. Gate it on the exit status: gh pr checks N --watch --fail-fast && gh pr merge N ...".into());
    }
    if in_place_edit(command) {
        return Some("Edit one file with Edit (`edits` for several changes), ReplaceLines or InsertLines: they run the edit checks and show new language server errors. sed -i and perl -i stay for many files at once (a glob, xargs, find -exec), a scratch file under /tmp or another machine.".into());
    }
    None
}

/// Refuses `rm`, `find -delete`, `xargs rm`, and Windows `Remove-Item`/`rd`/`del` when a target resolves to
/// the disk root, the user's home folder, or a top-level system folder — in every permission mode.
fn catastrophic_delete(command: &str, cwd: &Path, home: Option<&Path>) -> Option<String> {
    let cwd_norm = normalize_path(&cwd.to_string_lossy(), None, home);
    let home_norm = home.map(|h| normalize_path(&h.to_string_lossy(), None, None));
    catastrophic_delete_in(command, &cwd_norm, home_norm.as_deref(), 0)
}

fn catastrophic_delete_in(command: &str, initial_cwd: &str, home: Option<&str>, depth: usize) -> Option<String> {
    if depth > 4 {
        return None;
    }
    let mut current_cwd = initial_cwd.to_string();
    let segments = shell_segments(command);
    let mut prev_find_targets: Vec<String> = Vec::new();
    for words in &segments {
        let stripped: Vec<String> = words.iter().map(|w| unquote_word(w)).collect();
        let Some((tool_idx, tool_raw)) = first_command_word(&stripped) else { continue };
        let tool = strip_tool_prefix(tool_raw);
        let args = &stripped[tool_idx + 1..];

        // Track `cd DIR` across chained segments.
        if tool == "cd" {
            if let Some(target) = args.iter().find(|a| !a.starts_with('-') || a.as_str() == "-") {
                if target == "-" {
                    current_cwd = initial_cwd.to_string();
                } else {
                    current_cwd = normalize_path(target, Some(&current_cwd), home.map(Path::new));
                }
            } else if let Some(h) = home {
                current_cwd = h.to_string();
            }
            prev_find_targets.clear();
            continue;
        }

        // Recurse into `sh -c '...'`, `bash -c "..."`, `zsh -c`, `powershell -Command`, `cmd /c`.
        if matches!(tool.as_str(), "sh" | "bash" | "zsh" | "dash" | "fish" | "pwsh" | "powershell" | "cmd")
            && let Some(script) = nested_shell_script(args)
            && let Some(reason) = catastrophic_delete_in(script, &current_cwd, home, depth + 1)
        {
            return Some(reason);
        }

        // `find <paths...> ... -delete` or `-exec rm ...`, or `find <paths...> | xargs rm`
        if tool == "find" {
            let targets: Vec<String> = args.iter().take_while(|a| !a.starts_with('-') && *a != "!" && *a != "(").cloned().collect();
            let targets = if targets.is_empty() { vec![".".to_string()] } else { targets };
            let deletes = args.iter().any(|a| a == "-delete") || find_exec_rm(args);
            if deletes {
                for target in &targets {
                    if let Some(reason) = check_protected_target(target, &current_cwd, home) {
                        return Some(reason);
                    }
                }
            }
            prev_find_targets = targets;
            continue;
        }

        // `xargs ... rm ...` piped from `find <protected>` (or with explicit targets after `rm`)
        if tool == "xargs" {
            if let Some(rm_pos) = args.iter().position(|a| is_rm_command(&strip_tool_prefix(a))) {
                for target in &prev_find_targets {
                    if let Some(reason) = check_protected_target(target, &current_cwd, home) {
                        return Some(reason);
                    }
                }
                for target in rm_targets(&args[rm_pos + 1..]) {
                    if let Some(reason) = check_protected_target(target, &current_cwd, home) {
                        return Some(reason);
                    }
                }
            }
            prev_find_targets.clear();
            continue;
        }

        prev_find_targets.clear();

        if is_rm_command(&tool) {
            for target in rm_targets(args) {
                if let Some(reason) = check_protected_target(target, &current_cwd, home) {
                    return Some(reason);
                }
            }
        }
    }
    None
}

fn first_command_word(words: &[String]) -> Option<(usize, &str)> {
    let mut i = 0;
    while i < words.len() {
        let w = words[i].as_str();
        if matches!(w, "do" | "then" | "else" | "elif" | "!" | "{" | "(" | "sudo" | "command" | "builtin" | "noglob" | "nohup" | "time") {
            i += 1;
            continue;
        }
        if w == "env" {
            i += 1;
            while i < words.len() && (words[i].starts_with('-') || words[i].contains('=')) {
                i += 1;
            }
            continue;
        }
        if w.contains('=') && !w.starts_with('/') && !w.starts_with('.') {
            i += 1;
            continue;
        }
        return Some((i, w));
    }
    None
}

fn strip_tool_prefix(word: &str) -> String {
    let w = word.trim_start_matches(['\\', '(', '{']).trim_end_matches([')', '}']);
    let base = w.rsplit(['/', '\\']).next().unwrap_or(w);
    let base = base.strip_suffix(".exe").or_else(|| base.strip_suffix(".EXE")).unwrap_or(base);
    base.to_ascii_lowercase()
}

fn is_rm_command(tool: &str) -> bool {
    matches!(tool, "rm" | "rmdir" | "remove-item" | "ri" | "del" | "erase" | "rd")
}

fn nested_shell_script(args: &[String]) -> Option<&str> {
    for (i, arg) in args.iter().enumerate() {
        let lower = arg.to_ascii_lowercase();
        if matches!(lower.as_str(), "-c" | "-lc" | "/c" | "-command" | "-comm") {
            return args.get(i + 1).map(String::as_str);
        }
    }
    None
}

fn find_exec_rm(args: &[String]) -> bool {
    args.windows(2).any(|pair| matches!(pair[0].as_str(), "-exec" | "-execdir") && is_rm_command(&strip_tool_prefix(&pair[1])))
}

/// Positional path arguments of `rm`/`Remove-Item`/`rd`/`del`, skipping flags and redirections.
fn rm_targets(args: &[String]) -> Vec<&str> {
    let mut targets = Vec::new();
    let mut after_double_dash = false;
    let mut skip_next = false;
    for arg in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if arg == "--" && !after_double_dash {
            after_double_dash = true;
            continue;
        }
        if !after_double_dash {
            let lower = arg.to_ascii_lowercase();
            // PowerShell `-Path <target>` / `-LiteralPath <target>` keeps the next word as a target.
            if matches!(lower.as_str(), "-path" | "-literalpath") {
                continue;
            }
            if matches!(lower.as_str(), "-include" | "-exclude" | "-filter") {
                skip_next = true;
                continue;
            }
            if arg.starts_with('-') || is_windows_switch(arg) {
                continue;
            }
        }
        if arg.contains(['>', '<']) {
            continue;
        }
        targets.push(arg.as_str());
    }
    targets
}

fn is_windows_switch(arg: &str) -> bool {
    let Some(rest) = arg.strip_prefix('/') else { return false };
    matches!(rest.to_ascii_lowercase().as_str(), "s" | "q" | "f" | "p" | "a")
}

/// Removes shell quotes and Unix backslash escapes from a single word without losing Windows path separators.
fn unquote_word(word: &str) -> String {
    let lower = word.to_ascii_lowercase();
    let keep_backslashes = word.contains(":\\") || lower.starts_with("%") || lower.starts_with("$env:") || lower.starts_with("\"%") || lower.starts_with("\"$env:");
    let mut out = String::with_capacity(word.len());
    let mut quote = None;
    let mut chars = word.chars();
    while let Some(ch) = chars.next() {
        match quote {
            Some(open) if ch == open => quote = None,
            Some('\'') => out.push(ch),
            Some('"') => {
                if !keep_backslashes && ch == '\\' {
                    if let Some(next) = chars.next() {
                        if matches!(next, '"' | '\\' | '$' | '`') {
                            out.push(next);
                        } else {
                            out.push('\\');
                            out.push(next);
                        }
                    }
                } else {
                    out.push(ch);
                }
            }
            None if ch == '\'' || ch == '"' => quote = Some(ch),
            None if !keep_backslashes && ch == '\\' => {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            }
            None => out.push(ch),
            _ => out.push(ch),
        }
    }
    out
}

fn check_protected_target(raw: &str, cwd: &str, home: Option<&str>) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Strip trailing glob wildcards like `~/*`, `$HOME/*`, `/*`, `C:\*`, `%USERPROFILE%\**`.
    let base = strip_trailing_wildcard(trimmed);
    let expanded = expand_home_vars(base, home);
    let normalized = normalize_path(&expanded, Some(cwd), home.map(Path::new));
    if is_protected_path(&normalized, home) {
        return Some(format!("Refused: deleting `{raw}` would remove the disk root, home folder, or a top-level system folder. Narrow the path to a specific project directory."));
    }
    None
}

fn strip_trailing_wildcard(raw: &str) -> &str {
    let mut s = raw;
    loop {
        if let Some(prefix) = s.strip_suffix("/**").or_else(|| s.strip_suffix("/*")).or_else(|| s.strip_suffix("\\**")).or_else(|| s.strip_suffix("\\*")) {
            s = if prefix.is_empty() { "/" } else { prefix };
        } else if let Some(prefix) = s.strip_suffix("/*.") {
            s = if prefix.is_empty() { "/" } else { prefix };
        } else {
            break;
        }
    }
    // `C:\*` stripped `\*` leaving `C:` -> restore `C:/`
    if s.len() == 2 && s.as_bytes()[0].is_ascii_alphabetic() && s.as_bytes()[1] == b':' {
        return raw.get(..3).unwrap_or(s);
    }
    s
}

fn expand_home_vars(raw: &str, home: Option<&str>) -> String {
    let home_str = home.unwrap_or("/__home__");
    let lower = raw.to_ascii_lowercase();
    for var in ["$env:userprofile", "$env:home", "%userprofile%", "${home}", "$home"] {
        if lower == var {
            return home_str.to_string();
        }
        if let Some(rest) = lower.strip_prefix(var)
            && (rest.starts_with('/') || rest.starts_with('\\'))
        {
            return format!("{home_str}{}", &raw[var.len()..]);
        }
    }
    if raw == "~" {
        return home_str.to_string();
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        return format!("{home_str}/{rest}");
    }
    raw.to_string()
}

/// Normalizes Unix, Windows (`C:\...`), Git Bash (`/c/...`), and WSL (`/mnt/c/...`) paths, resolving `.` and `..`.
fn normalize_path(raw: &str, cwd: Option<&str>, home: Option<&Path>) -> String {
    let mut path = raw.replace('\\', "/");
    if path == "~" {
        if let Some(h) = home {
            path = h.to_string_lossy().replace('\\', "/");
        }
    } else if let Some(rest) = path.strip_prefix("~/")
        && let Some(h) = home
    {
        path = format!("{}/{rest}", h.to_string_lossy().replace('\\', "/"));
    }

    // Map Git Bash `/c/...` or WSL `/mnt/c/...` to canonical Windows drive `c:/...`.
    if let Some(win) = map_bash_or_wsl_drive(&path) {
        path = win;
    }

    // Determine drive prefix (e.g. `c:`) if Windows-style.
    let (drive, rest) = if path.len() >= 2 && path.as_bytes()[0].is_ascii_alphabetic() && path.as_bytes()[1] == b':' {
        (Some(path[..2].to_ascii_lowercase()), &path[2..])
    } else if path.starts_with('/') {
        (None, path.as_str())
    } else if let Some(cwd) = cwd {
        let combined = format!("{}/{path}", cwd.trim_end_matches('/'));
        return normalize_path(&combined, None, home);
    } else {
        (None, path.as_str())
    };

    let mut stack: Vec<&str> = Vec::new();
    for part in rest.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            p => stack.push(p),
        }
    }
    match drive {
        Some(d) if stack.is_empty() => format!("{d}/"),
        Some(d) => format!("{d}/{}", stack.join("/")),
        None if stack.is_empty() => "/".to_string(),
        None => format!("/{}", stack.join("/")),
    }
}

fn map_bash_or_wsl_drive(path: &str) -> Option<String> {
    let bytes = path.as_bytes();
    // Git Bash: `/c` or `/c/...`
    if bytes.len() >= 2 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && (bytes.len() == 2 || bytes[2] == b'/') {
        let drive = (bytes[1] as char).to_ascii_lowercase();
        let tail = &path[2..];
        return Some(if tail.is_empty() { format!("{drive}:/") } else { format!("{drive}:{tail}") });
    }
    // WSL: `/mnt/c` or `/mnt/c/...`
    if let Some(after) = path.strip_prefix("/mnt/") {
        let ab = after.as_bytes();
        if !ab.is_empty() && ab[0].is_ascii_alphabetic() && (ab.len() == 1 || ab[1] == b'/') {
            let drive = (ab[0] as char).to_ascii_lowercase();
            let tail = &after[1..];
            return Some(if tail.is_empty() { format!("{drive}:/") } else { format!("{drive}:{tail}") });
        }
    }
    None
}

fn is_protected_path(norm: &str, home: Option<&str>) -> bool {
    let lower = norm.to_ascii_lowercase();
    let lower = lower.trim_end_matches('/');
    let lower = if lower.is_empty() { "/" } else { lower };

    // Sentinel home when `home` is None.
    if lower == "/__home__" {
        return true;
    }
    if let Some(h) = home {
        let h_lower = h.to_ascii_lowercase();
        let h_lower = h_lower.trim_end_matches('/');
        if lower == h_lower {
            return true;
        }
    }

    // Windows drive root (`c:`) and Windows system directories.
    if lower.len() == 2 && lower.as_bytes()[0].is_ascii_alphabetic() && lower.as_bytes()[1] == b':' {
        return true;
    }
    if lower.len() > 3 && lower.as_bytes()[0].is_ascii_alphabetic() && &lower.as_bytes()[1..3] == b":/" {
        let sub = &lower[3..];
        return matches!(sub, "windows" | "program files" | "program files (x86)" | "programdata" | "users" | "system volume information" | "recovery" | "perflogs");
    }

    // Unix root and top-level system folders (including macOS `/private/*` symlink targets).
    matches!(
        lower,
        "/" | "/users"
            | "/home"
            | "/etc"
            | "/usr"
            | "/var"
            | "/system"
            | "/applications"
            | "/library"
            | "/bin"
            | "/sbin"
            | "/lib"
            | "/lib64"
            | "/boot"
            | "/dev"
            | "/proc"
            | "/sys"
            | "/opt"
            | "/root"
            | "/srv"
            | "/run"
            | "/tmp"
            | "/volumes"
            | "/private"
            | "/private/var"
            | "/private/etc"
            | "/private/tmp"
    )
}

fn recursive_removal(command: &str) -> bool {
    shell_segments(&command.to_lowercase()).iter().any(|words| {
        let Some((name, args)) = words.split_first() else { return false };
        let name = name.trim_matches(['\'', '"', '(', '{']).rsplit('\\').next().unwrap_or_default();
        matches!(name, "remove-item" | "rm" | "ri" | "del" | "erase" | "rd" | "rmdir")
            && args.iter().any(|arg| {
                let flag = arg.split(':').next().unwrap_or_default().trim_end_matches([')', '}']);
                flag.len() >= 2 && "-recurse".starts_with(flag) && !arg.ends_with(":$false")
            })
    })
}

#[test]
fn detects_recursive_powershell_removal() {
    assert!(recursive_removal("pwd; REMOVE-ITEM -Force -Recurse foo"));
    assert!(recursive_removal("ls | rm -r"));
    assert!(!recursive_removal("Write-Output 'rm -r'"));
    assert!(!recursive_removal("Remove-Item file"));
}

/// `sed -i` or `perl -i` on one named file. A glob, a variable, xargs, find -exec, ssh or offload passes:
/// Edit cannot reach those files in one call. A scratch file passes too: no repo's edit checks cover it.
fn in_place_edit(command: &str) -> bool {
    if command.contains("ssh ") || command.contains("offload ") {
        return false;
    }
    let segments = shell_segments(command);
    let dir = match segments.first().map(Vec::as_slice) {
        Some([cd, dir]) if cd == "cd" => dir.as_str(),
        _ => "",
    };
    segments.iter().any(|words| {
        let start = words.iter().position(|word| !word.contains('=') && !matches!(word.as_str(), "do" | "then" | "else")).unwrap_or(words.len());
        let [tool, args @ ..] = &words[start..] else { return false };
        let in_place = match tool.as_str() {
            "sed" => args.iter().any(|arg| arg.starts_with("--in-place") || short_flags(arg, char::is_ascii_alphanumeric).contains('i')),
            // Perl's uppercase switches take a glued argument, as in -MList::Util.
            "perl" => args.iter().any(|arg| short_flags(arg, |ch| ch.is_ascii_lowercase() || ch.is_ascii_digit()).contains('i')),
            _ => false,
        };
        let file = args.iter().rev().find(|arg| !arg.contains(['>', '<']));
        in_place && file.is_some_and(|file| !file.contains(['*', '?', '[', '{', '$', '`']) && !is_scratch(file, dir))
    })
}

/// A file under a system temp directory, named outright or relative to the command's leading `cd DIR`.
fn is_scratch(file: &str, dir: &str) -> bool {
    let file = file.trim_matches(['\'', '"']);
    let path = if file.starts_with('/') { file } else { dir };
    !file.contains("..") && SCRATCH_DIRS.iter().any(|scratch| path == *scratch || path.strip_prefix(scratch).is_some_and(|rest| rest.starts_with('/')))
}

/// The switch letters a `-xyz` word starts with, up to the first one `is_switch` rejects; empty for `--long` and non-flags.
fn short_flags(word: &str, is_switch: impl Fn(&char) -> bool) -> String {
    match word.strip_prefix('-') {
        Some(flags) if !flags.starts_with('-') => flags.chars().take_while(is_switch).collect(),
        _ => String::new(),
    }
}

/// The words of each command `;`, `&`, `|` or a newline separates, quotes kept, so a quoted script stays one word.
fn shell_segments(command: &str) -> Vec<Vec<String>> {
    let mut segments = vec![Vec::new()];
    let mut word = String::new();
    let mut quote = None;
    let mut chars = command.chars();
    while let Some(ch) = chars.next() {
        if quote.is_none() && (ch.is_whitespace() || ";&|".contains(ch)) {
            if !word.is_empty() {
                segments.last_mut().unwrap().push(std::mem::take(&mut word));
            }
            if ch != ' ' && ch != '\t' {
                segments.push(Vec::new());
            }
            continue;
        }
        word.push(ch);
        match quote {
            Some(open) if ch == open => quote = None,
            Some('\'') => {}
            _ if ch == '\\' => word.extend(chars.next()),
            None if ch == '\'' || ch == '"' => quote = Some(ch),
            _ => {}
        }
    }
    if !word.is_empty() {
        segments.last_mut().unwrap().push(word);
    }
    segments
}

/// `gh pr merge` reached from `gh pr checks` through `;`, a newline or a pipe, which drop the checks' exit status.
/// A script that reads `$?` gates the merge itself.
fn unchecked_merge(command: &str) -> bool {
    let Some(merge) = command.find("gh pr merge") else { return false };
    let Some(checks) = command[..merge].rfind("gh pr checks") else { return false };
    let between = &command[checks..merge];
    between.contains([';', '\n', '|']) && !between.contains("$?")
}

/// The `Read` input for a command that only prints files: `cat FILE`, `head [-N] FILE` or `sed -n 'N,Mp' FILE`
/// chained with `;`, `&&` or newlines, maybe after `cd DIR` and between `echo` separators. Running it as `Read`
/// returns anchors in the same turn, where a refusal cost the model a second call.
pub fn file_read(command: &str) -> Option<Value> {
    let (paths, runs_other) = split_reads(command);
    (!paths.is_empty() && !runs_other).then(|| json!({"paths": paths}))
}

/// The ranges the plain `cat`, `head` and `sed -n` segments of `command` print, and whether any other segment runs.
fn split_reads(command: &str) -> (Vec<Value>, bool) {
    let command = command.replace("&&", ";").replace('\n', ";");
    let mut dir = None;
    let mut paths: Vec<Value> = Vec::new();
    let mut runs_other = false;
    for (index, segment) in command.split(';').enumerate() {
        let words: Vec<&str> = segment.split_whitespace().collect();
        match words.as_slice() {
            [] => {}
            ["cd", cd_dir] if index == 0 => dir = Some(*cd_dir),
            ["echo", rest @ ..] if !rest.iter().any(|word| word.contains('>')) => {}
            words => match printed_range(words, dir) {
                Some(range) if !paths.contains(&range) => paths.push(range),
                Some(_) => {}
                None => runs_other = true,
            },
        }
    }
    (paths, runs_other)
}

/// The `{path, offset, limit}` range a lone `cat FILE`, `head [-N] FILE` or `sed -n 'N,Mp' FILE` prints, with `path` joined onto `dir`.
fn printed_range(words: &[&str], dir: Option<&str>) -> Option<Value> {
    let (file, offset, limit) = match words {
        [program, file] if crate::process::Shell::active().tool() == "PowerShell" && matches!(program.to_ascii_lowercase().as_str(), "get-content" | "gc" | "cat" | "type") => (file, None, None),
        [program, file] if crate::process::Shell::active() == crate::process::Shell::Cmd && program.eq_ignore_ascii_case("type") => (file, None, None),
        ["cat", file] | ["cat", "-n", file] => (file, None, None),
        ["head", file] => (file, None, Some(HEAD_DEFAULT_LINES)),
        ["head", count, file] => (file, None, Some(count.strip_prefix("-n").or(count.strip_prefix('-')).and_then(number)?)),
        ["head", "-n", count, file] => (file, None, Some(number(count)?)),
        ["sed", "-n", range, file] => {
            let (first, last) = print_range(range)?;
            (file, Some(first), Some(last.saturating_sub(first) + 1))
        }
        _ => return None,
    };
    let file = file.trim_matches(['\'', '"']);
    // Joined as text: these are bash paths, and Path::join would put a backslash in them on Windows.
    let path = match dir {
        Some(dir) if !file.starts_with('/') => format!("{}/{file}", dir.trim_end_matches('/')),
        _ => file.to_string(),
    };
    if file.starts_with('-') || path.contains(['|', '<', '>', ';', '&', '$', '`', '*', '?', '[', '{', '(']) {
        return None;
    }
    let mut range = json!({"file_path": path});
    if let Some(offset) = offset {
        range["offset"] = offset.into();
    }
    if let Some(limit) = limit {
        range["limit"] = limit.into();
    }
    Some(range)
}

/// First and last line of `Np` or `N,Mp`, bare or quoted.
fn print_range(range: &str) -> Option<(u64, u64)> {
    let lines = range.trim_matches(['\'', '"']).strip_suffix('p')?;
    match lines.split_once(',') {
        Some((first, last)) => Some((number(first)?, number(last)?)),
        None => number(lines).map(|line| (line, line)),
    }
}

/// A `sleep` of MIN_BLOCKED_SLEEP_SECS or more that starts a command before the first loop body.
fn blind_sleep(command: &str) -> bool {
    let command = command.replace('\n', " ; ").replace('(', "( ");
    let words: Vec<&str> = command.split_whitespace().collect();
    let words = &words[..words.iter().position(|word| *word == "do").unwrap_or(words.len())];
    words.iter().enumerate().any(|(index, word)| {
        let starts_command = index == 0 || words[index - 1].ends_with([';', '&', '|', '(', '{']) || matches!(words[index - 1], "then" | "else");
        *word == "sleep" && starts_command && words.get(index + 1).map_or(0, |arg| sleep_seconds(arg)) >= MIN_BLOCKED_SLEEP_SECS
    })
}

/// Seconds of a `sleep` argument such as `30`, `5m` or `2h`; a count too large for u64 saturates.
fn sleep_seconds(arg: &str) -> u64 {
    let digits = arg.find(|ch: char| !ch.is_ascii_digit()).unwrap_or(arg.len());
    let scale = match &arg[digits..] {
        "m" => 60,
        "h" => 3_600,
        "d" => 86_400,
        _ => 1,
    };
    match arg[..digits].parse::<u64>() {
        Ok(count) => count.saturating_mul(scale),
        Err(_) if digits > 0 => u64::MAX,
        Err(_) => 0,
    }
}

fn number(text: &str) -> Option<u64> {
    text.bytes().all(|byte| byte.is_ascii_digit()).then(|| text.parse().ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_file_reads_become_read_ranges() {
        let reads = [
            ("cat package.json", json!([{"file_path": "package.json"}])),
            ("cd /repo && sed -n '10,40p' src/a.ts", json!([{"file_path": "/repo/src/a.ts", "offset": 10, "limit": 31}])),
            ("sed -n 5p notes.md", json!([{"file_path": "notes.md", "offset": 5, "limit": 1}])),
            ("head -50 README.md", json!([{"file_path": "README.md", "limit": 50}])),
            ("head -n 20 Cargo.toml", json!([{"file_path": "Cargo.toml", "limit": 20}])),
            ("head src/main.rs", json!([{"file_path": "src/main.rs", "limit": 10}])),
            ("cat -n src/a.rs", json!([{"file_path": "src/a.rs"}])),
            ("cat \"notes.md\"", json!([{"file_path": "notes.md"}])),
            ("head -n20 a.md", json!([{"file_path": "a.md", "limit": 20}])),
            ("sed -n '1,40p' a.rs; echo ---; sed -n 5,9p b.rs", json!([{"file_path": "a.rs", "offset": 1, "limit": 40}, {"file_path": "b.rs", "offset": 5, "limit": 5}])),
            (
                "cd /r && sed -n 1,5p a.rs && sed -n 9p a.rs\nhead b.rs",
                json!([{"file_path": "/r/a.rs", "offset": 1, "limit": 5}, {"file_path": "/r/a.rs", "offset": 9, "limit": 1}, {"file_path": "/r/b.rs", "limit": 10}]),
            ),
            ("cat a.rs; cat a.rs", json!([{"file_path": "a.rs"}])),
        ];
        for (command, paths) in reads {
            assert_eq!(file_read(command), Some(json!({"paths": paths})), "{command}");
        }
    }

    #[test]
    fn blocks_blind_sleeps_unchecked_merges_and_one_file_in_place_edits_only() {
        let blocked = [
            ("sleep 150; gh run list --limit 3", "gh run watch"),
            ("(bun run dev &) ; sleep 30 && curl localhost:3000", "curl -sf --retry"),
            ("sleep 15", "gh run watch"),
            ("sleep 5m && gh run list", "gh run watch"),
            ("sleep 99999999999999999999", "gh run watch"),
            ("gh run rerun 1\nsleep 120\ngh run view 1", "gh run watch"),
            ("(sleep 30) && curl localhost:3000", "curl -sf --retry"),
            ("if true; then sleep 60; fi", "gh run watch"),
            ("sleep 60 && echo waiting for deploy", "gh run watch"),
            ("sleep 60; for f in *.log; do wc -l $f; done", "gh run watch"),
            ("gh pr checks 26 --watch 2>&1 | tail -5; gh pr merge 26 --squash", "&& gh pr merge"),
            ("gh pr checks 12 --watch; gh pr merge 12 --squash", "&& gh pr merge"),
            ("gh pr checks 12 --watch\ngh pr merge 12", "&& gh pr merge"),
            ("gh pr checks 12 --watch || gh pr merge 12", "&& gh pr merge"),
            ("sed -i '' 's/a/b/' src/main.rs", "Edit one file"),
            ("cd source && sed -i 's/foo; bar/baz/' src/a.rs && cargo build", "Edit one file"),
            ("perl -pi -e 's/x/y/' README.md", "Edit one file"),
            ("sed -Ei.bak 's/a b/c/' 'my notes.md'", "Edit one file"),
            ("LC_ALL=C sed --in-place 's/a/b/' a.md 2>/dev/null", "Edit one file"),
            ("if true; then sed -i '' \"s/a/\\\"b/\" a.md; fi", "Edit one file"),
            ("cd /tmp/x && sed -i '' 's/a/b/' ../../repo/a.md", "Edit one file"),
            ("cd /tmpfiles && sed -i '' 's/a/b/' a.md", "Edit one file"),
        ];
        for (command, advice) in blocked {
            let reason = bash(command, Path::new("/tmp/project")).unwrap_or_else(|| panic!("{command} should be blocked"));
            assert!(reason.contains(advice), "{command}: {reason}");
        }
        let allowed = [
            "git status --short && cat a.rs",
            "cat TASK.md; ls -R | head -50",
            "echo hi > a.txt; cat a.txt",
            "cat a.log | rg error",
            "cat > /tmp/x.py <<'EOF'\nprint(1)\nEOF",
            "cat src/*.ts",
            "cat a.txt b.txt",
            "tail -50 dev.log",
            "sleep 2 && curl localhost:3000",
            "for i in $(seq 10); do curl -sf localhost && break; sleep 20; done",
            "echo sleep 60",
            "sleep 14",
            "while ! curl -sf localhost; do sleep 20; done",
            "cat --help",
            "cat src/{a,b}.ts",
            "cd $(foo) && cat x",
            "sed -n 1,400p a.php | rg -n Column",
            "cat > /tmp/x.sh <<'EOF'\nhead a.rs\nEOF\nbash /tmp/x.sh",
            "rg -n \"a; cat b.rs\" src",
            "echo ---",
            "gh pr checks 5 --watch --fail-fast && gh pr merge 5 --squash --delete-branch",
            "gh pr checks 13 --watch >/dev/null 2>&1; s=$?; [ $s -eq 0 ] && gh pr merge 13 --squash",
            "gh pr merge 7 --squash; gh pr checks 8",
            "sed -i '' 's/a/b/' src/*.ts",
            "sed -i 's/a/b/; s/c/d/' src/{a,b}.rs",
            "rg -l foo | xargs sed -i '' 's/foo/bar/'",
            "for f in a b; do sed -i '' 's/x/y/' \"$f\"; done",
            "find . -name '*.md' -exec sed -i '' 's/a/b/' {} +",
            "ssh studio 'cd /tmp/x && sed -i \"\" \"s/a/b/\" src/a.rs'",
            "offload 'sed -i \"\" \"\\$d\" src/a.rs'",
            "perl -MList::Util -ne 'print' a.txt",
            "sed -i '' 's/a/b/' /tmp/verify-phone.js; rm -f x.js",
            "cd /tmp/kit-test && perl -pi -e 's|a|b|' cases.txt && bun run.ts",
            "cd /tmp && sed -i '' 's/sleep 20/sleep 12/' cases.txt",
            "sed -i '' 's/a/b/' /var/folders/v9/x/T/agent-1/diff-0.log",
            "sed -n 's/a/b/p' a.md",
        ];
        for command in allowed {
            assert_eq!(bash(command, Path::new("/tmp/project")), None, "{command}");
            assert_eq!(file_read(command), None, "{command}");
        }
    }

    #[test]
    fn refuses_catastrophic_deletes_on_unix_and_windows() {
        let unix_home = Path::new("/Users/alice");
        let unix_cwd = Path::new("/Users/alice/dev/app");
        let blocked_unix = [
            "rm -rf /",
            "rm -rf /*",
            "rm -rf ~",
            "rm -rf ~/",
            "rm -rf ~/*",
            "rm -rf $HOME",
            "rm -rf \"$HOME/*\"",
            "rm -rf ${HOME}/",
            "rm -rf '/Users/alice'",
            "rm -rf ~/dev/..",
            "rm -rf /tmp/..",
            "rm -rf ./../../../..",
            "rm -rf /etc",
            "rm -rf /usr",
            "rm -rf /var",
            "rm -rf /private/var",
            "rm -rf /System",
            "rm -rf /Applications",
            "rm -rf /Users",
            "rm -rf /home",
            "rm -rf /bin",
            "sudo rm -rf /",
            "/bin/rm -rf ~",
            "\\rm -rf ~",
            "command rm -rf /etc",
            "cd ~ && rm -rf .",
            "cd / && rm -rf etc",
            "cd /Users && rm -rf .",
            "find / -delete",
            "find ~ -name '*' -delete",
            "find \"$HOME\" -print0 | xargs -0 rm -rf",
            "sh -c 'rm -rf ~'",
            "bash -c \"rm -rf /\"",
            "rm -rf \"/\"",
            "rm -rf ''~",
        ];
        for cmd in blocked_unix {
            assert!(catastrophic_delete(cmd, unix_cwd, Some(unix_home)).is_some(), "should refuse: {cmd}");
        }

        let allowed_unix =
            ["rm -rf ./build", "rm -rf target/debug", "rm -rf /tmp/my-scratch", "rm -rf ~/dev/app/dist", "rm -f notes.txt", "echo 'rm -rf /'", "git rm -rf old_dir", "find ./target -delete"];
        for cmd in allowed_unix {
            assert!(catastrophic_delete(cmd, unix_cwd, Some(unix_home)).is_none(), "should allow: {cmd}");
        }

        let win_home = Path::new("C:\\Users\\alice");
        let win_cwd = Path::new("C:\\Users\\alice\\dev\\app");
        let blocked_win = [
            "rm -rf /c/",
            "rm -rf /c/Users/alice",
            "rm -rf /c/Windows",
            "rm -rf /mnt/c",
            "rm -rf /mnt/c/Windows",
            "Remove-Item -Recurse $env:USERPROFILE",
            "Remove-Item -Recurse -Force C:\\",
            "Remove-Item -Recurse \"C:\\Program Files\"",
            "rd /s /q C:\\Windows",
            "del /s /q %USERPROFILE%\\*",
        ];
        for cmd in blocked_win {
            assert!(catastrophic_delete(cmd, win_cwd, Some(win_home)).is_some(), "should refuse on Windows: {cmd}");
        }
        assert!(catastrophic_delete("Remove-Item -Recurse ./build", win_cwd, Some(win_home)).is_none());
    }
}
