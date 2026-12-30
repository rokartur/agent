//! A new project from a name (T3 Code's `ManagedProjectFolders`): a free folder under the projects root, `git init` on
//! the configured default branch, a README and an icon, and a first commit. A folder this made and could not finish
//! is removed; a first commit Git refused leaves the project and says why.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::run::{RunError, Tool, first_safe_line, run};

pub const GIT_MISSING: &str = "Git isn't installed on this machine. Install Git to create a project.";
const ATTEMPTS: usize = 100;
const ICON_BACKGROUNDS: [&str; 15] =
    ["#dc2626", "#ea580c", "#d97706", "#16a34a", "#059669", "#0d9488", "#0891b2", "#0284c7", "#2563eb", "#4f46e5", "#7c3aed", "#9333ea", "#c026d3", "#db2777", "#e11d48"];

#[derive(Debug)]
pub struct Created {
    pub path: PathBuf,
    /// Why there is no first commit, when Git refused it.
    pub commit_error: Option<String>,
}

/// Creates project `name` in folder `folder` (the palette's slug of the name) under `root`, or `folder-2` up to
/// `folder-100` when taken. An exact path shown in a preview may not change under the user.
pub fn create(git: &Tool, root: &Path, folder: &str, name: &str, exact: bool) -> Result<Created, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Enter a project name.".into());
    }
    if !valid_folder(folder) {
        return Err(format!("\"{folder}\" is not a project folder name."));
    }
    std::fs::create_dir_all(root).map_err(|error| format!("Could not create {}: {error}", root.display()))?;
    let path = claim(root, folder, exact)?;
    match scaffold(git, &path, name) {
        Ok(commit_error) => Ok(Created { path, commit_error }),
        Err(error) => {
            let _ = std::fs::remove_dir_all(&path);
            Err(error)
        }
    }
}

/// Lowercase letters and digits in words joined by single hyphens, as the palette's slug makes them.
fn valid_folder(folder: &str) -> bool {
    !folder.is_empty() && folder.len() <= 80 && folder.split('-').all(|word| !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()))
}

fn claim(root: &Path, folder: &str, exact: bool) -> Result<PathBuf, String> {
    for attempt in 1..=ATTEMPTS {
        let path = if attempt == 1 { root.join(folder) } else { root.join(format!("{folder}-{attempt}")) };
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                if exact {
                    return Err(format!("{} already exists. Choose a different project name.", path.display()));
                }
            }
            Err(error) => return Err(format!("Could not create {}: {error}", path.display())),
        }
    }
    Err(format!("Every folder name for \"{folder}\" is taken."))
}

/// The repository, README, icon and first commit in `dir`; why the commit failed, if it did.
fn scaffold(git: &Tool, dir: &Path, name: &str) -> Result<Option<String>, String> {
    let branch = match git_in(git, dir, &["config", "--get", "init.defaultBranch"], 10) {
        Ok(output) if output.status.success() => Some(String::from_utf8_lossy(&output.stdout).trim().to_string()).filter(|branch| !branch.is_empty()),
        Ok(_) => None,
        Err(RunError::Missing) => return Err(GIT_MISSING.into()),
        Err(_) => None,
    };
    let branch = branch.unwrap_or_else(|| "main".into());
    checked(git_in(git, dir, &["init", &format!("--initial-branch={branch}")], 10), "git init")?;
    let written =
        std::fs::write(dir.join("README.md"), readme(name)).and_then(|()| std::fs::create_dir(dir.join("assets"))).and_then(|()| std::fs::write(dir.join("assets").join("icon.svg"), icon_svg(name)));
    written.map_err(|error| format!("Could not write the project's files: {error}"))?;
    // Name the files so a global ignore rule cannot drop them, and keep core.safecrlf from refusing LF files.
    checked(git_in(git, dir, &["-c", "core.safecrlf=false", "add", "--force", "--", "README.md", "assets/icon.svg"], 10), "git add")?;
    Ok(match git_in(git, dir, &["commit", "--message", "Initial commit"], 30) {
        Ok(output) if output.status.success() => None,
        Ok(output) => Some(commit_error(&String::from_utf8_lossy(&output.stderr))),
        Err(RunError::TimedOut) => Some("Git took too long to make the first commit.".into()),
        Err(RunError::Missing) => Some(GIT_MISSING.into()),
        Err(RunError::Other(error)) => Some(error),
    })
}

fn git_in(git: &Tool, dir: &Path, args: &[&str], seconds: u64) -> Result<std::process::Output, RunError> {
    let mut command = git.command();
    command.args(args).current_dir(dir);
    run(command, Duration::from_secs(seconds))
}

fn checked(result: Result<std::process::Output, RunError>, what: &str) -> Result<(), String> {
    match result {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => Err(first_safe_line(&String::from_utf8_lossy(&output.stderr)).unwrap_or_else(|| format!("{what} failed."))),
        Err(RunError::Missing) => Err(GIT_MISSING.into()),
        Err(RunError::TimedOut) => Err(format!("{what} took too long.")),
        Err(RunError::Other(error)) => Err(error),
    }
}

/// T3 Code's reading of a refused first commit: a missing identity gets its fix, anything else Git's last line.
pub fn commit_error(stderr: &str) -> String {
    let lower = stderr.to_lowercase();
    if lower.contains("identity unknown") || lower.contains("tell me who you are") || lower.contains("no name was given") || lower.contains("no email was given") {
        return "Git has no name or email on this machine. Set user.name and user.email, then commit.".into();
    }
    stderr.lines().map(str::trim).rfind(|line| !line.is_empty()).map(String::from).unwrap_or_else(|| "Git could not make the first commit.".into())
}

pub fn readme(name: &str) -> String {
    format!("<img src=\"assets/icon.svg\" width=\"64\" height=\"64\" alt=\"\">\n\n# {name}\n\nCreated in [Agent](https://github.com/rokartur/agent).\n")
}

/// The project's icon: up to two initials on a colour picked by a hash of the name, as T3 Code draws it.
pub fn icon_svg(name: &str) -> String {
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    let mut initials: String = words.iter().take(2).filter_map(|word| word.chars().next()).collect::<String>().to_uppercase();
    if initials.is_empty() {
        initials = name.trim().chars().next().map(String::from).unwrap_or_else(|| "?".into());
    }
    let hash = name.chars().fold(0u32, |hash, c| hash.wrapping_mul(31).wrapping_add(c as u32));
    let background = ICON_BACKGROUNDS[hash as usize % ICON_BACKGROUNDS.len()];
    // JavaScript's length counts UTF-16 units; T3 Code sizes the text by it.
    let size = if initials.encode_utf16().count() > 1 { 26 } else { 32 };
    let text = initials.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 64 64\">\n  <rect width=\"64\" height=\"64\" rx=\"14\" fill=\"{background}\"/>\n  <text x=\"32\" y=\"32\" dy=\"0.35em\" text-anchor=\"middle\" font-family=\"ui-sans-serif, system-ui, -apple-system, sans-serif\" font-size=\"{size}\" font-weight=\"600\" fill=\"#ffffff\">{text}</text>\n</svg>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::super::run::fixture_git;
    use super::*;

    #[test]
    fn only_slugs_name_a_folder() {
        let temp = tempfile::tempdir().unwrap();
        let git = fixture_git(temp.path(), "");
        for folder in ["", "../x", "a/b", "A", "a--b", "-a", "a-", "a b"] {
            assert!(create(&git, temp.path(), folder, "X", false).is_err(), "{folder:?}");
        }
        assert_eq!(create(&git, temp.path(), "x", "  ", false).unwrap_err(), "Enter a project name.");
    }
}
