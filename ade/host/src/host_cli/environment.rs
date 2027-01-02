//! `environment link|list|unlink|name`. Links belong to the running app, which this asks over the owner's local socket;
//! the name is a file, so it can be set before the app first runs.
//!
//! A pairing code comes from stdin or a file: on the command line other programs of this computer could read it.

use std::io::Read;
use std::path::Path;

use serde_json::{Value, json};

use super::{Failure, Given, Said, absolute, list, usage, words};
use crate::linked_hosts::owner::Command;
use crate::linked_hosts::{Access, is_pairing_code, name};

const HELP: &str = "\
environment link ADDRESS [--access ACCESS] [--json]
environment link --from FILE|- [--access ACCESS] [--json]
environment list [--json]
environment unlink ENVIRONMENT [--json]
environment name [NAME | --reset] [--json]

link reads the pairing code made on the other computer from stdin. It never goes on the command line.
--from reads one address and pairing code per line, - from stdin. Environments linked already stay as they are.
ACCESS is read-only, approval-required, auto-accept-edits, auto or full-access; approval-required unless given.
ENVIRONMENT is an id or a name from environment list, which asks each environment whether it answers now.";

/// More than a code is long, however it is spelled.
const MAX_CODE: usize = 256;
/// What one request to the app carries.
const MAX_BATCH: usize = 60_000;

type Owner<'a> = &'a dyn Fn(Command) -> Result<Value, String>;

pub(super) fn run(owner: Owner, args: &[String], root: &Path, cwd: &Path, stdin: &mut dyn Read, notice: &mut dyn FnMut(&str)) -> Result<Said, Failure> {
    if args.is_empty() || args.iter().take_while(|arg| *arg != "--").any(|arg| matches!(arg.as_str(), "--help" | "-h")) {
        return Ok(Said::out(HELP));
    }
    let ask = |command| owner(command).map_err(|reason| Failure::new("refused", reason));
    let args_of = &args[1..];
    match args[0].as_str() {
        "link" => link(&ask, args_of, cwd, stdin, notice),
        "list" => {
            let given = Given::read(args_of, &[], &["json"])?;
            let [] = given.words()?;
            let links = ask(Command::List)?;
            Ok(Said::out(if given.has("json") { links.to_string() } else { listed(&links) }))
        }
        "unlink" => {
            let given = Given::read(args_of, &[], &["json"])?;
            let [environment] = given.words()?;
            let gone = ask(Command::Unlink { environment: environment.into() })?;
            Ok(Said::out(if given.has("json") { gone.to_string() } else { forgotten(&gone) }))
        }
        "name" => named(args_of, root),
        _ => usage(HELP),
    }
}

fn link(ask: &dyn Fn(Command) -> Result<Value, Failure>, args: &[String], cwd: &Path, stdin: &mut dyn Read, notice: &mut dyn FnMut(&str)) -> Result<Said, Failure> {
    let given = Given::read(args, &["from", "access", "pairing-code"], &["json"])?;
    if given.value("pairing-code").is_some() || given.words.iter().any(|word| is_pairing_code(word)) {
        return usage("A pairing code does not go on the command line, where other programs can read it. Leave it out: the command asks for it, or reads it from stdin.");
    }
    let access = match given.value("access") {
        None => Access::default(),
        Some(name) => Access::named(name).ok_or_else(|| Failure::new("usage", "--access is read-only, approval-required, auto-accept-edits, auto or full-access."))?,
    };
    if let Some(file) = given.value("from") {
        if !given.words.is_empty() {
            return usage("--from takes its addresses and pairing codes from the file.");
        }
        let text = if file == "-" { all_of(stdin) } else { all_of(&mut *opened(&absolute(file, cwd))?) }?;
        let report = ask(Command::LinkSeveral { text, access })?;
        return Ok(Said { code: i32::from(report["ok"] != true), out: if given.has("json") { report.to_string() } else { reported(&report) }, ..Said::default() });
    }
    let [address] = given.words.as_slice() else { return usage("Give one address, or --from FILE.") };
    notice("Pairing code:");
    let linked = ask(Command::Link { address: address.clone(), code: first_line(stdin)?, access })?;
    if given.has("json") {
        return Ok(Said::out(linked.to_string()));
    }
    Ok(Said::out(format!("Linked {} ({}) with {} access, until {}.", words(&linked["label"]), words(&linked["environmentId"]), words(&linked["access"]), words(&linked["expiresAt"]))))
}

/// A line of stdin, read no further: a terminal gives it without an end of input.
fn first_line(stdin: &mut dyn Read) -> Result<String, Failure> {
    let (mut line, mut byte) = (Vec::new(), [0u8]);
    while line.len() < MAX_CODE && stdin.read(&mut byte).is_ok_and(|read| read == 1) && byte[0] != b'\n' {
        line.push(byte[0]);
    }
    let code = String::from_utf8(line).unwrap_or_default().trim().to_string();
    if code.is_empty() { usage("No pairing code came on stdin.") } else { Ok(code) }
}

fn opened(path: &Path) -> Result<Box<dyn Read>, Failure> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        // A pipe nobody writes to would hold the open itself.
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    match options.open(path).ok().filter(|file| file.metadata().is_ok_and(|meta| meta.is_file())) {
        Some(file) => Ok(Box::new(file)),
        None => usage("Cannot open the link file. Use a regular file, or - for stdin."),
    }
}

fn all_of(input: &mut dyn Read) -> Result<String, Failure> {
    let mut text = String::new();
    input.take(MAX_BATCH as u64 + 1).read_to_string(&mut text).map_err(|_| Failure::new("usage", "Cannot read the addresses and pairing codes as UTF-8."))?;
    if text.len() > MAX_BATCH { usage("Split the link file into smaller batches.") } else { Ok(text) }
}

/// The outcomes by line number: the addresses stay in the file, with their codes.
fn reported(report: &Value) -> String {
    let lines = list(&report["reports"]).map(|row| format!("Line {}: {}", row["line"], words(&row["outcome"])));
    lines.chain([words(&report["summary"]).to_string()]).collect::<Vec<_>>().join("\n")
}

fn listed(links: &Value) -> String {
    let rows: Vec<String> = list(links)
        .map(|link| {
            let urls: Vec<&str> = list(&link["urls"]).map(words).collect();
            let error = link["lastError"].as_str().map(|error| format!("\n  last error: {error}")).unwrap_or_default();
            format!(
                "{} ({})\n  {}, access {}, expires {}\n  {}{error}",
                words(&link["label"]),
                words(&link["environmentId"]),
                words(&link["status"]),
                words(&link["access"]),
                words(&link["expiresAt"]),
                urls.join(", ")
            )
        })
        .collect();
    if rows.is_empty() { "No linked environments.".into() } else { rows.join("\n\n") }
}

fn forgotten(gone: &Value) -> String {
    let label = words(&gone["label"]);
    match words(&gone["there"]) {
        "ended" => format!("Forgot {label} and ended the link there."),
        "already-ended" => format!("Forgot {label}. The link had already ended there."),
        "not-told" => format!("Forgot {label}. Linked environments are off here, so it was not told: revoke this computer there too."),
        _ => format!("Forgot {label}. It did not answer: revoke this computer there too."),
    }
}

fn named(args: &[String], root: &Path) -> Result<Said, Failure> {
    let given = Given::read(args, &[], &["reset", "json"])?;
    let refused = |reason| Failure::new("refused", reason);
    let done = match (given.words.as_slice(), given.has("reset")) {
        ([], false) => None,
        ([], true) => {
            name::save(root, None).map_err(refused)?;
            Some("This environment uses its machine name again.".to_string())
        }
        ([name], false) => {
            name::save(root, Some(name)).map_err(refused)?;
            Some(format!("Renamed this environment to {}.", name.trim()))
        }
        (_, true) => return usage("Pass a name or --reset, not both."),
        _ => return usage("Put a name of several words in quotes."),
    };
    let (shown, custom) = name::shown(root).map_err(refused)?;
    Ok(Said::out(match done {
        _ if given.has("json") => json!({"name": shown, "custom": custom}).to_string(),
        Some(done) => done,
        None if custom => shown,
        None => format!("{shown} (the machine name)"),
    }))
}
