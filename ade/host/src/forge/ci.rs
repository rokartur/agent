//! The log of a check and its rerun, on the hosts that run checks themselves: GitHub Actions, GitLab's jobs and
//! Bitbucket Pipelines. A check another service reported has only its page.

use std::path::Path;

use ade_core::forge::{self, Outcome};
use serde_json::{Value, json};

use super::pr::run_of;
use super::run::{Program, WRITE};
use super::{ForgeKind, Provider, Reach, bitbucket, gitlab};

/// What the host starts and keeps a log of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Run {
    /// A workflow run, or one job of it.
    Github {
        run: String,
        job: Option<String>,
    },
    Gitlab {
        project: u64,
        job: u64,
    },
    /// The pipeline a commit status links to, and the commit that status is on.
    Bitbucket {
        build: String,
        commit: String,
    },
}

pub(super) struct Log {
    /// Empty when the host has none.
    pub text: String,
    /// Whether lines before `text` were left out.
    pub cut: bool,
    /// What the log leaves out, or why there is none.
    pub note: Option<String>,
}

/// The last `most` lines of a log of at most `size` bytes, and whether more came before them.
pub(super) fn last_lines(log: &str, most: usize, size: usize) -> (String, bool) {
    let lines: Vec<&str> = log.lines().collect();
    let mut from = lines.len().saturating_sub(most);
    let mut kept: usize = lines[from..].iter().map(|line| line.len() + 1).sum();
    while kept > size && from + 1 < lines.len() {
        kept -= lines[from].len() + 1;
        from += 1;
    }
    let text = lines[from..].join("\n");
    if text.len() <= size {
        return (text, from > 0);
    }
    // One line alone is longer: its end says why the check failed.
    (text[text.ceil_char_boundary(text.len() - size)..].to_string(), true)
}

impl Run {
    /// The run a check of this host belongs to; None when another service ran it.
    pub(super) fn of(reach: &Reach, check: &Value) -> Option<Run> {
        let url = forge::check_url(check);
        match reach.provider {
            Provider::Github => run_of(url).map(|(run, job)| Run::Github { run, job }),
            Provider::Gitlab => Some(Run::Gitlab { project: check["job"]["project"].as_u64()?, job: check["job"]["id"].as_u64()? }),
            Provider::Bitbucket => bitbucket::build_of(url, &reach.repo).zip(check["commit"].as_str()).map(|(build, commit)| Run::Bitbucket { build, commit: commit.into() }),
            _ => None,
        }
    }
}

impl Reach {
    /// Refuses on a host whose checks Agent neither reads nor starts, before anything is asked of it.
    pub(super) fn runs_checks(&self) -> Result<(), String> {
        if self.provider.can().contains(&"ci_logs") { Ok(()) } else { Err(format!("Agent cannot read or rerun {} checks. Open the check's page.", self.provider.label())) }
    }

    /// Why a check has no `Run`.
    pub(super) fn elsewhere(&self) -> String {
        let runner = match self.provider {
            Provider::Gitlab => "is not a job of the merge request's GitLab pipeline",
            Provider::Bitbucket => "does not link to a Bitbucket Pipelines run of this repository",
            _ => "did not run on GitHub Actions",
        };
        format!("This check {runner}. Open its page.")
    }

    /// The checks of pull request `number`, without its conversation and diff where the host gives them apart.
    pub(super) fn checks(&self, dir: &Path, number: u64) -> Result<Vec<Value>, String> {
        let item = match self.provider {
            Provider::Github => self.one(dir, ForgeKind::PullRequests, number)?,
            Provider::Gitlab => return gitlab::checks(&self.cli, dir, number),
            Provider::Bitbucket => return bitbucket::checks(self, number),
            _ => self.read(dir, ForgeKind::PullRequests, number)?.0,
        };
        if let Some(error) = item["checksError"].as_str() {
            return Err(error.to_string());
        }
        Ok(item["statusCheckRollup"].as_array().cloned().unwrap_or_default())
    }

    /// The end of the log of `check`: its last `lines`, and no more than `size` bytes.
    pub(super) fn log(&self, dir: &Path, check: &Value, (lines, size): (usize, usize)) -> Result<Log, String> {
        let read = match Run::of(self, check).ok_or_else(|| self.elsewhere())? {
            Run::Github { run, job } => {
                let job = job.map(|job| format!("--job={job}"));
                let steps = if forge::outcome(check) == Outcome::Failed { "--log-failed" } else { "--log" };
                self.cli.text(Program::Gh, dir, &["run", "view", job.as_deref().unwrap_or(&run), steps], WRITE)?
            }
            Run::Gitlab { project, job } => self.cli.text(Program::Glab, dir, &["api", &format!("projects/{project}/jobs/{job}/trace")], WRITE)?,
            Run::Bitbucket { build, commit } => return bitbucket::log(self, &build, &commit, (lines, size)),
        };
        if read.trim().is_empty() {
            return Ok(Log { text: String::new(), cut: false, note: Some("The run has no log yet, or it is no longer kept.".into()) });
        }
        let (text, cut) = last_lines(&read, lines, size);
        Ok(Log { text, cut, note: None })
    }

    pub(super) fn rerun(&self, dir: &Path, run: &Run) -> Result<(), String> {
        match run {
            Run::Github { job: Some(job), .. } => self.cli.text(Program::Gh, dir, &["run", "rerun", &format!("--job={job}")], WRITE).map(drop),
            Run::Github { run, job: None } => self.cli.text(Program::Gh, dir, &["run", "rerun", run, "--failed"], WRITE).map(drop),
            Run::Gitlab { project, job } => self.cli.text(Program::Glab, dir, &["api", &format!("projects/{project}/jobs/{job}/retry"), "--method", "POST"], WRITE).map(drop),
            Run::Bitbucket { build, commit } => bitbucket::rerun(self, build, commit),
        }
    }
}

/// A GitLab job or a trigger job of a merge request's pipeline, as `gh` lists a check run.
pub(super) fn from_gitlab_job(job: &Value, project: u64) -> Value {
    let downstream = &job["downstream_pipeline"];
    // A trigger job reads as the pipeline it started, and has no log of its own.
    let of = if downstream.is_object() { downstream } else { job };
    let conclusion = match (of["status"].as_str().unwrap_or(""), job["allow_failure"] == true) {
        ("success", _) => "SUCCESS",
        ("skipped" | "manual", _) => "SKIPPED",
        ("failed" | "canceled", true) => "NEUTRAL",
        ("failed", _) => "FAILURE",
        ("canceled", _) => "CANCELLED",
        _ => "",
    };
    let name = match (job["stage"].as_str(), job["name"].as_str().unwrap_or("job")) {
        (Some(stage), name) if !stage.is_empty() => format!("{stage} / {name}"),
        (_, name) => name.to_string(),
    };
    let mut check = json!({"name": name, "state": if conclusion.is_empty() { "PENDING" } else { conclusion }, "conclusion": conclusion, "targetUrl": of["web_url"]});
    if !downstream.is_object() && job["id"].is_u64() && job["name"].is_string() {
        check["job"] = json!({"project": project, "id": job["id"]});
    }
    check
}
