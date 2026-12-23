//! Azure Boards work items as the issues of an Azure DevOps project, through the same `az` as its pull requests
//! (`azure.rs`) and in the fields `gh` prints. A work item belongs to a project, so every call names the organization
//! and the project of the folder's remote. Comments and reactions go through `az devops invoke`: the extension has no
//! command for them.

use std::io::Write;
use std::path::Path;

use serde_json::{Value, json};

use super::azure::{Site, az, az_with, person};
use super::confirm::{ForgeOutcome, ask};
use super::pr::{self, ForgeQuery};
use super::run::Cli;
use super::{ForgeAction, ForgeIssueInput, Reach};

const REST: &str = "7.1";
/// The preview that knows a comment's format and its reactions.
const COMMENTS: &str = "api-version=7.1-preview.4";
/// States a process without categories may call finished.
const FINISHED: [&str; 5] = ["Closed", "Done", "Removed", "Resolved", "Completed"];
/// What an issue is filed as: the first of these the project's process has.
const FILED_AS: [&str; 5] = ["Issue", "Bug", "Task", "User Story", "Product Backlog Item"];
/// Each reaction as the page names it and as Azure Boards does, which knows no rocket and no eyes.
const REACTIONS: [(&str, &str); 6] = [("+1", "like"), ("-1", "dislike"), ("laugh", "smile"), ("hooray", "hooray"), ("confused", "confused"), ("heart", "heart")];

struct Board<'a> {
    cli: &'a Cli,
    dir: &'a Path,
    site: Site,
}

/// A work item type of the project: its name and its states, each with the category Azure files it under.
struct Kind {
    name: String,
    disabled: bool,
    states: Vec<(String, String)>,
}

impl Kind {
    fn finished(category: &str) -> bool {
        ["Completed", "Resolved", "Removed"].iter().any(|known| known.eq_ignore_ascii_case(category))
    }

    /// The first state of one of `categories`, in their order.
    fn first(&self, categories: &[&str]) -> Option<&str> {
        categories.iter().find_map(|wanted| self.states.iter().find(|(_, category)| category.eq_ignore_ascii_case(wanted))).map(|(name, _)| name.as_str())
    }
}

/// Text of a WIQL query. A quote is the only character that ends it.
fn quoted(text: &str) -> String {
    format!("'{}'", text.trim().replace('\'', "''"))
}

/// The names of the states that end a work item, over all types.
fn finished(kinds: &[Kind]) -> Vec<&str> {
    let mut names: Vec<&str> = kinds.iter().flat_map(|kind| &kind.states).filter(|(_, category)| Kind::finished(category)).map(|(name, _)| name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    if names.is_empty() { FINISHED.to_vec() } else { names }
}

/// Refuses what `az` would read as a file's name: a value given as `field=@path`.
fn plain<'a>(what: &str, value: &'a str) -> Result<&'a str, String> {
    let value = value.trim();
    if value.starts_with('@') { Err(format!("Azure DevOps takes no {what} that starts with @.")) } else { Ok(value) }
}

impl<'a> Board<'a> {
    fn new(reach: &'a Reach, dir: &'a Path) -> Result<Board<'a>, String> {
        let site = Site::of(&reach.repo)?;
        // Both go into arguments of `az`.
        plain("project", &site.project)?;
        Ok(Board { cli: &reach.cli, dir, site })
    }

    fn run(&self, args: &[&str], text: Option<&str>) -> Result<Value, String> {
        let args = [args, &["--detect", "false", "--organization", &self.site.organization]].concat();
        match text {
            Some(text) => az_with(self.cli, self.dir, &args, text),
            None => az(self.cli, self.dir, &args),
        }
    }

    /// A route of the work item API, with a body from a file: `az devops invoke` takes one no other way.
    fn invoke(&self, resource: &str, route: &[String], query: &[&str], sent: Option<(&str, Value)>) -> Result<Value, String> {
        let project = format!("project={}", self.site.project);
        let version = if query.contains(&COMMENTS) { "7.1-preview" } else { REST };
        let mut args = vec!["devops", "invoke", "--area", "wit", "--resource", resource, "--api-version", version, "--route-parameters", &project];
        args.extend(route.iter().map(String::as_str));
        if !query.is_empty() {
            args.push("--query-parameters");
            args.extend(query);
        }
        let Some((method, body)) = sent else { return self.run(&args, None) };
        args.extend(["--http-method", method]);
        if body.is_null() {
            return self.run(&args, Some(""));
        }
        let unwritten = |error: std::io::Error| format!("The request could not be written: {error}. Nothing was sent.");
        // Closed before `az` opens it: Windows shares no file that is still written to.
        let file = tempfile::Builder::new().prefix("ade-azure-").tempfile().map_err(unwritten)?;
        file.as_file().write_all(body.to_string().as_bytes()).map_err(unwritten)?;
        let file = file.into_temp_path();
        let path = file.to_string_lossy().into_owned();
        args.extend(["--media-type", "application/json", "--in-file", &path]);
        self.run(&args, Some(""))
    }

    fn kinds(&self) -> Result<Vec<Kind>, String> {
        let text = |value: &Value| value.as_str().unwrap_or("").to_string();
        let read = self.invoke("workitemtypes", &[], &[], None)?;
        Ok(read["value"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|kind| Kind {
                name: text(&kind["name"]),
                disabled: kind["isDisabled"] == true,
                states: kind["states"].as_array().into_iter().flatten().map(|state| (text(&state["name"]), text(&state["category"]))).collect(),
            })
            .collect())
    }

    /// The work item as Azure has it. `az` finds one by the organization and its number alone, so another project's is
    /// refused here.
    fn show(&self, number: u64) -> Result<Value, String> {
        let raw = self.run(&["boards", "work-item", "show", "--id", &number.to_string()], None)?;
        let project = raw["fields"]["System.TeamProject"].as_str().unwrap_or("");
        if raw["id"].as_u64() != Some(number) || !project.eq_ignore_ascii_case(&self.site.project) {
            return Err(format!("{} has no work item #{number}.", self.site.project));
        }
        Ok(raw)
    }

    fn update(&self, number: u64, args: &[&str], text: Option<&str>) -> Result<(), String> {
        let id = number.to_string();
        self.run(&[&["boards", "work-item", "update", "--id", &id], args].concat(), Some(text.unwrap_or_default())).map(drop)
    }

    fn comments(&self, number: u64) -> Result<Vec<Value>, String> {
        let read = self.invoke("comments", &[format!("workItemId={number}")], &["$top=100", "order=desc", "$expand=reactions", COMMENTS], None)?;
        // The newest hundred, shown oldest first.
        Ok(read["comments"].as_array().into_iter().flatten().rev().filter(|comment| comment["isDeleted"] != true).map(from_comment).collect())
    }

    fn page(&self, number: &Value) -> String {
        format!("{}{number}", self.site.work_items())
    }

    fn item(&self, raw: &Value, finished: &[&str]) -> Value {
        let fields = &raw["fields"];
        let text = |name: &str| fields[name].as_str().unwrap_or("").to_string();
        let state = text("System.State");
        let ended = finished.iter().any(|name| name.eq_ignore_ascii_case(&state));
        let people = |name: &str| if fields[name].is_object() { vec![person(&fields[name])] } else { Vec::new() };
        json!({
            "number": raw["id"], "title": text("System.Title"), "body": fields[body_field(fields)].as_str().unwrap_or(""), "url": self.page(&raw["id"]),
            "author": people("System.CreatedBy").first(), "state": if ended { "CLOSED" } else { "OPEN" }, "stateName": state, "type": text("System.WorkItemType"),
            "labels": tags(fields).iter().map(|name| json!({"name": name})).collect::<Vec<_>>(), "assignees": people("System.AssignedTo"), "comments": [],
            "commentCount": fields["System.CommentCount"], "createdAt": text("System.CreatedDate"), "updatedAt": text("System.ChangedDate"),
            "closedAt": if ended { text("Microsoft.VSTS.Common.ClosedDate") } else { String::new() },
        })
    }
}

/// A bug keeps its text in its steps to reproduce, unless someone wrote a description.
fn body_field(fields: &Value) -> &'static str {
    const STEPS: &str = "Microsoft.VSTS.TCM.ReproSteps";
    let empty = |name: &str| fields[name].as_str().is_none_or(|text| text.trim().is_empty());
    if empty("System.Description") && (!empty(STEPS) || fields["System.WorkItemType"] == "Bug") { STEPS } else { "System.Description" }
}

fn tags(fields: &Value) -> Vec<&str> {
    fields["System.Tags"].as_str().unwrap_or("").split(';').map(str::trim).filter(|tag| !tag.is_empty()).collect()
}

fn from_comment(raw: &Value) -> Value {
    let groups: Vec<Value> = raw["reactions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|given| {
            let (content, _) = REACTIONS.into_iter().find(|(_, name)| given["type"] == *name)?;
            let (_, group, _) = pr::reaction(content).ok()?;
            Some(json!({"content": group, "users": {"totalCount": given["count"]}, "viewerHasReacted": given["isCurrentUserEngaged"] == true}))
        })
        .collect();
    json!({"id": raw["id"].to_string(), "author": person(&raw["createdBy"]), "body": raw["text"], "createdAt": raw["createdDate"], "reactionGroups": groups})
}

/// A comment's id as part of a route.
fn comment_id(given: &str) -> Result<String, String> {
    given.parse::<u64>().map(|id| format!("commentId={id}")).map_err(|_| "Azure DevOps has no such comment.".to_string())
}

pub(super) fn list(reach: &Reach, dir: &Path, query: &ForgeQuery) -> Result<Vec<Value>, String> {
    let board = Board::new(reach, dir)?;
    let kinds = if query.state == "all" { Ok(Vec::new()) } else { board.kinds() }?;
    let known = finished(&kinds);
    let closed = known.iter().map(|name| quoted(name)).collect::<Vec<_>>().join(", ");
    let mut wiql = format!("SELECT [System.Id] FROM WorkItems WHERE [System.TeamProject] = {}", quoted(&board.site.project));
    match query.state.as_str() {
        "" | "open" => wiql.push_str(&format!(" AND [System.State] NOT IN ({closed})")),
        "closed" => wiql.push_str(&format!(" AND [System.State] IN ({closed})")),
        "all" => {}
        other => return Err(format!("No state {other}: it is open, closed or all.")),
    }
    let search = query.search.trim();
    match search.trim_start_matches('#').parse::<u64>() {
        _ if search.is_empty() => {}
        Ok(number) => wiql.push_str(&format!(" AND [System.Id] = {number}")),
        Err(_) => wiql.push_str(&format!(" AND [System.Title] CONTAINS {}", quoted(search))),
    }
    for (field, operator, value) in [("System.Tags", "CONTAINS", &query.label), ("System.AssignedTo", "=", &query.assignee), ("System.CreatedBy", "=", &query.author)] {
        if !value.trim().is_empty() {
            wiql.push_str(&format!(" AND [{field}] {operator} {}", quoted(value)));
        }
    }
    wiql.push_str(" ORDER BY [System.ChangedDate] DESC, [System.Id] DESC");
    let top = format!("$top={}", if query.limit == 0 { 100 } else { query.limit.min(500) });
    let found = board.invoke("wiql", &[], &["timePrecision=true", &top], Some(("POST", json!({"query": wiql}))))?;
    let ids: Vec<u64> = found["workItems"].as_array().ok_or("Azure DevOps returned no list of work items.")?.iter().filter_map(|item| item["id"].as_u64()).collect();
    // The states of every type are needed only to say which rows ended.
    let kinds = if query.state == "all" && !ids.is_empty() { board.kinds()? } else { kinds };
    let known = finished(&kinds);
    let fields = [
        "System.Id",
        "System.Title",
        "System.State",
        "System.WorkItemType",
        "System.Tags",
        "System.AssignedTo",
        "System.CreatedBy",
        "System.CreatedDate",
        "System.ChangedDate",
        "System.CommentCount",
        "Microsoft.VSTS.Common.ClosedDate",
    ];
    let mut read = Vec::new();
    for some in ids.chunks(200) {
        let batch = board.invoke("workitemsbatch", &[], &[], Some(("POST", json!({"ids": some, "fields": fields}))))?;
        read.extend(batch["value"].as_array().cloned().unwrap_or_default());
    }
    // The batch has an order of its own.
    Ok(ids.iter().filter_map(|id| read.iter().find(|raw| raw["id"] == *id)).map(|raw| board.item(raw, &known)).collect())
}

/// The work item with its comments and the states its type has.
pub(super) fn read(reach: &Reach, dir: &Path, number: u64) -> Result<Value, String> {
    let board = Board::new(reach, dir)?;
    // Each call takes a second or more, so they run side by side.
    let (raw, kinds, comments) = std::thread::scope(|scope| {
        let (raw, kinds, comments) = (scope.spawn(|| board.show(number)), scope.spawn(|| board.kinds()), scope.spawn(|| board.comments(number)));
        (super::bitbucket::joined(raw.join()), super::bitbucket::joined(kinds.join()), super::bitbucket::joined(comments.join()))
    });
    let (raw, kinds) = (raw?, kinds?);
    let mut item = board.item(&raw, &finished(&kinds));
    let states = kinds.iter().find(|kind| item["type"] == kind.name.as_str()).map(|kind| kind.states.as_slice()).unwrap_or_default();
    item["states"] = states.iter().map(|(name, category)| json!({"category": if Kind::finished(category) { "closed" } else { "open" }, "name": name})).collect();
    match comments {
        Ok(comments) => item["comments"] = json!(comments),
        Err(error) => item["commentsError"] = json!(format!("The comments could not be read: {error}")),
    }
    Ok(item)
}

/// What a link needs: the title, the state and the page.
pub(super) fn one(reach: &Reach, dir: &Path, number: u64) -> Result<Value, String> {
    let board = Board::new(reach, dir)?;
    let raw = board.show(number)?;
    // A finished state of the stock processes needs no second call.
    let state = raw["fields"]["System.State"].as_str().unwrap_or("");
    let stock = FINISHED.iter().chain(&["New", "To Do", "Active", "Doing", "Approved", "Committed", "In Progress"]).any(|known| known.eq_ignore_ascii_case(state));
    let kinds = if stock { Vec::new() } else { board.kinds()? };
    Ok(board.item(&raw, &finished(&kinds)))
}

pub(super) fn create(reach: &Reach, dir: &Path, input: &ForgeIssueInput) -> Result<ForgeOutcome, String> {
    let title = input.title.trim();
    if title.is_empty() {
        return Err("The issue has no title. Nothing was filed.".to_string());
    }
    let kept = |error: String| format!("{error}\nNothing was filed; your text is kept.");
    let fields = fields(&input.labels, &input.assignees).map_err(kept)?;
    let board = Board::new(reach, dir).map_err(kept)?;
    let kinds = board.kinds().map_err(kept)?;
    let kind = FILED_AS
        .iter()
        .find_map(|name| kinds.iter().find(|kind| !kind.disabled && kind.name.eq_ignore_ascii_case(name)))
        .ok_or_else(|| kept(format!("{} has no work item type Agent files an issue as.", board.site.project)))?;
    let mut args = vec!["boards", "work-item", "create", "--project", &board.site.project, "--type", &kind.name, "--title=@-"];
    if !fields.is_empty() {
        args.push("--fields");
        args.extend(fields.iter().map(String::as_str));
    }
    let made = board.run(&args, Some(title)).map_err(kept)?;
    let Some(number) = made["id"].as_u64() else {
        return Ok(ForgeOutcome::done("Azure DevOps accepted the request. Refresh the issue list to find your issue."));
    };
    let url = board.page(&json!(number));
    // `az` reads one text from stdin, so the description follows the title.
    if !input.body.trim().is_empty() {
        let body = json!({"System.WorkItemType": kind.name});
        if let Err(error) = write_body(&board, number, body_field(&body), &input.body) {
            return Ok(ForgeOutcome::made(format!("Filed {url}, but its description was not saved: {error}"), url));
        }
    }
    Ok(ForgeOutcome::made(format!("Filed {url}."), url))
}

/// The tags and the assignee as `az` takes them: tags are one field, and a work item has one assignee.
fn fields(labels: &[String], assignees: &[String]) -> Result<Vec<String>, String> {
    let mut fields = Vec::new();
    if !labels.is_empty() {
        for label in labels {
            tag(label)?;
        }
        fields.push(format!("System.Tags={}", labels.join("; ")));
    }
    match assignees {
        [] => {}
        [one] => fields.push(format!("System.AssignedTo={}", plain("assignee", one)?)),
        _ => return Err("An Azure DevOps work item has one assignee at most.".to_string()),
    }
    Ok(fields)
}

fn tag(name: &str) -> Result<&str, String> {
    let name = plain("tag", name)?;
    if name.is_empty() || name.contains([';', ',']) { Err(format!("\"{name}\" is not a tag: it holds no comma or semicolon.")) } else { Ok(name) }
}

fn write_body(board: &Board, number: u64, field: &str, body: &str) -> Result<(), String> {
    if field == "System.Description" {
        return board.update(number, &["--description=@-"], Some(body));
    }
    // As an argument it would be read as a file's name when it starts with @, and Windows starts no batch file with a
    // line break in one.
    board.update(number, &["--fields", &format!("{field}=@-")], Some(body))
}

pub(super) fn act(reach: &Reach, dir: &Path, number: u64, action: ForgeAction, confirm: Option<&str>) -> Result<ForgeOutcome, String> {
    let board = Board::new(reach, dir)?;
    // Every change starts with the item as it is: that also keeps it to this project.
    let raw = board.show(number)?;
    let fields = &raw["fields"];
    let done = |message: String| Ok(ForgeOutcome::done(message));
    let work_item = format!("workItemId={number}");
    let state = |name: &str| board.update(number, &["--state", plain("state", name)?], None);
    let kind = || -> Result<Kind, String> {
        let name = fields["System.WorkItemType"].as_str().unwrap_or("");
        board.kinds()?.into_iter().find(|kind| kind.name == name).ok_or_else(|| format!("Azure DevOps names no states of {name}."))
    };
    match action {
        ForgeAction::Rename { title } => {
            board.update(number, &["--title=@-"], Some(title.trim()))?;
            done("Renamed.".to_string())
        }
        ForgeAction::SetBody { body } => {
            write_body(&board, number, body_field(fields), &body)?;
            done("Saved the description.".to_string())
        }
        ForgeAction::AddLabel { name } | ForgeAction::RemoveLabel { name } if tag(&name).is_err() => tag(&name).map(|_| ForgeOutcome::done("")),
        ForgeAction::AddLabel { ref name } | ForgeAction::RemoveLabel { ref name } => {
            let adds = matches!(action, ForgeAction::AddLabel { .. });
            let mut all: Vec<&str> = tags(fields).into_iter().filter(|each| !each.eq_ignore_ascii_case(name.trim())).collect();
            if adds {
                all.push(name.trim());
            }
            // `az` reads a value that starts with @ as a file's name, so such a tag of the work item goes last.
            all.sort_by_key(|each| each.starts_with('@'));
            board.update(number, &["--fields", &format!("System.Tags={}", plain("list of tags", &all.join("; "))?)], None)?;
            done(if adds { "Added the label." } else { "Removed the label." }.to_string())
        }
        ForgeAction::AddAssignee { login } => {
            board.update(number, &["--fields", &format!("System.AssignedTo={}", plain("assignee", &login)?)], None)?;
            done(format!("Assigned {login}."))
        }
        ForgeAction::RemoveAssignee { login } => {
            if person(&fields["System.AssignedTo"])["login"].as_str().is_none_or(|now| !now.eq_ignore_ascii_case(login.trim())) {
                return Err(format!("{login} is not assigned. Load it again."));
            }
            board.update(number, &["--fields", "System.AssignedTo="], None)?;
            done(format!("{login} is no longer assigned."))
        }
        ForgeAction::Close { .. } => {
            let kind = kind()?;
            let target = kind.first(&["Completed", "Resolved"]).ok_or("This work item's type has no state that ends it. Choose a state instead.")?;
            let revision = raw["rev"].to_string();
            let place = dir.to_string_lossy();
            if let Some(asked) =
                ask(confirm, &["close", &place, &reach.repo, &number.to_string(), &revision], format!("Close #{number}?"), format!("This moves the work item to {target}. You can reopen it later."))
            {
                return Ok(asked);
            }
            state(target)?;
            done(format!("Moved #{number} to {target}."))
        }
        ForgeAction::Reopen => {
            let kind = kind()?;
            let target = kind.first(&["Proposed", "InProgress"]).ok_or("This work item's type has no state to reopen it in. Choose a state instead.")?;
            state(target)?;
            done(format!("Moved #{number} to {target}."))
        }
        ForgeAction::SetState { name } => {
            let kind = kind()?;
            let (target, _) = kind.states.iter().find(|(state, _)| state.eq_ignore_ascii_case(name.trim())).ok_or_else(|| {
                let known: Vec<&str> = kind.states.iter().map(|(name, _)| name.as_str()).collect();
                format!("A {} has no state {name}. Its states: {}.", kind.name, known.join(", "))
            })?;
            state(target)?;
            done(format!("Moved #{number} to {target}."))
        }
        ForgeAction::Comment { body } => {
            board.invoke("comments", &[work_item], &["format=markdown", COMMENTS], Some(("POST", json!({"text": body}))))?;
            done("Commented.".to_string())
        }
        ForgeAction::EditComment { comment, body, .. } => {
            board.invoke("comments", &[work_item, comment_id(&comment)?], &["format=markdown", COMMENTS], Some(("PATCH", json!({"text": body}))))?;
            done("Saved the comment.".to_string())
        }
        ForgeAction::React { comment, content, remove } => {
            let content = if content.is_empty() { "+1" } else { content.as_str() };
            let (_, name) = REACTIONS.into_iter().find(|(known, _)| *known == content).ok_or_else(|| format!("Azure DevOps has no reaction {content}."))?;
            let route = [work_item, comment_id(&comment)?, format!("reactionType={name}")];
            board.invoke("commentsReactions", &route, &["api-version=7.1-preview.1"], Some((if remove { "DELETE" } else { "PUT" }, Value::Null)))?;
            done(if remove { "Removed the reaction." } else { "Reacted." }.to_string())
        }
        _ => Err("Do it on Azure DevOps: Agent cannot from here.".to_string()),
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::super::{Provider, settings::ForgeSettings};
    use super::*;

    #[test]
    fn a_bugs_text_of_several_lines_reaches_the_batch_file_whole() {
        let bin = tempfile::tempdir().unwrap();
        let script = "@echo off\r\nif \"%~3\"==\"show\" (type \"%~dp0show.json\" & exit /b 0)\r\necho %* > \"%~dp0calls\"\r\nfindstr \"^\" > \"%~dp0stdin\"\r\necho {}\r\n";
        std::fs::write(bin.path().join("az.cmd"), script).unwrap();
        let bug = json!({"id": 8, "rev": 1, "fields": {"System.TeamProject": "project", "System.WorkItemType": "Bug"}});
        std::fs::write(bin.path().join("show.json"), bug.to_string()).unwrap();
        let cli = Cli { bin: Some(bin.path().into()), ..Cli::default() };
        let reach = Reach { cli, provider: Provider::AzureDevops, settings: ForgeSettings::default(), repo: "dev.azure.com/org/project/api".into() };
        let done = act(&reach, bin.path(), 8, ForgeAction::SetBody { body: "@first line\nsecond 100% line\n".into() }, None).unwrap();
        assert!(done.done);
        let read = |name: &str| std::fs::read_to_string(bin.path().join(name)).unwrap();
        assert!(read("calls").contains("Microsoft.VSTS.TCM.ReproSteps=@-"), "{}", read("calls"));
        assert_eq!(read("stdin").lines().collect::<Vec<_>>(), ["@first line", "second 100% line"]);
    }
}
