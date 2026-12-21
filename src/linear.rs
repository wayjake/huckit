//! Linear: to-dos synced with the issues assigned to you.
//!
//! You connect one workspace by pasting a personal API key in Preferences;
//! the key stays in the keychain (a file in the data folder for a test
//! copy). Then a folder can be linked to a Linear project. From then on:
//!
//! - open issues assigned to you in that project are listed as the folder's
//!   to-dos;
//! - a to-do you send ("Send to Linear") becomes an issue there, assigned to
//!   you;
//! - a linked to-do and its issue keep the same title and the same done or
//!   not done. Each side is compared with how both stood at the last sync:
//!   whichever changed wins, and if both did, the later change;
//! - an issue that's reassigned, or moved to another project, leaves the
//!   list. One that's deleted or archived leaves the to-do here, unlinked.
//!   A linked to-do you delete here is only unlinked: the issue stays, and
//!   isn't pulled in again.
//!
//! Requests go through `curl`, like the updater's, with the key on stdin so
//! it never shows in the process list. They run on threads; `Linear::tick`,
//! called from the app's poll, picks up their results. The merge itself is
//! `reconcile`, which does no I/O.
//!
//! What's linked is kept in `<data dir>/linear.json`, apart from the to-dos,
//! so a build without Linear that rewrites `todos.json` can't lose it.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::todo::{Todo, Todos, clean, now_secs};

const API: &str = "https://api.linear.app/graphql";
/// Points the requests elsewhere, for testing against a stand-in server.
const URL_ENV: &str = "HUCKIT_LINEAR_URL";
/// How often Huckit syncs on its own.
const EVERY: Duration = Duration::from_secs(60);
/// How soon after a change here it syncs.
const SOON: Duration = Duration::from_secs(2);
const KEYCHAIN_SERVICE: &str = "Huckit Linear";
const KEYCHAIN_ACCOUNT: &str = "api-key";
/// Workflow state types that count as done.
const DONE_TYPES: [&str; 3] = ["completed", "canceled", "duplicate"];
/// The most issues one list asks for. Linear charges a query by what it
/// could return, and refuses one over 10,000 points; a list of 100 issues
/// with these fields is about 650.
const PAGE: usize = 100;
/// The most lists in one request, so a sync with many linked folders or
/// tracked issues is split rather than refused.
const LISTS_PER_QUERY: usize = 8;

const ISSUE_FIELDS: &str = "id identifier title url updatedAt archivedAt assignee { id } project { id } state { type } team { id }";

/// Who the key belongs to, and in which workspace.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Account {
    pub user_id: String,
    pub name: String,
    pub workspace: String,
}

/// A folder synced with a Linear project. New issues go to `team_id`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Link {
    pub folder: PathBuf,
    pub project_id: String,
    pub project: String,
    pub team_id: String,
}

/// A to-do and the issue it's synced with.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Tracked {
    pub todo: String,
    /// The issue's ID. For one not yet created, the ID it will be made with.
    pub issue: String,
    /// Such as DUB-123, once Linear has given it one.
    #[serde(default)]
    pub identifier: String,
    #[serde(default)]
    pub url: String,
    pub project_id: String,
    pub team_id: String,
    /// Its title and whether it was done, as both sides had them at the
    /// last sync.
    pub title: String,
    pub done: bool,
    /// Sent, but not yet seen in Linear: it's created with `issue` as its
    /// ID, so sending it again can't make a second one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pending: bool,
    /// When the to-do last changed here, in seconds since 1970.
    #[serde(default)]
    pub touched: u64,
}

#[derive(Serialize, Deserialize, Default, Debug, Clone, PartialEq)]
pub struct State {
    #[serde(default)]
    pub account: Option<Account>,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default)]
    pub tracked: Vec<Tracked>,
    /// Issues whose to-do was deleted here, so they aren't pulled in again.
    #[serde(default)]
    pub dismissed: Vec<String>,
}

impl State {
    pub fn link_for(&self, folder: &Path) -> Option<&Link> {
        self.links.iter().find(|l| l.folder == folder)
    }

    pub fn tracked_for(&self, todo: &str) -> Option<&Tracked> {
        self.tracked.iter().find(|t| t.todo == todo)
    }
}

/// An issue, as much of it as syncing needs.
#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    pub id: String,
    pub identifier: String,
    pub title: String,
    pub url: String,
    /// When it last changed, in seconds since 1970.
    pub updated: u64,
    pub archived: bool,
    pub assignee: Option<String>,
    pub project: Option<String>,
    pub done: bool,
    pub team: String,
}

impl Issue {
    fn from_json(v: &Value) -> Option<Issue> {
        let s = |key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
        let nested = |key: &str| v.get(key).and_then(|o| o.get("id")).and_then(Value::as_str).map(str::to_string);
        let state = v.get("state").and_then(|s| s.get("type")).and_then(Value::as_str).unwrap_or("");
        Some(Issue {
            id: s("id")?,
            identifier: s("identifier").unwrap_or_default(),
            // As a to-do would have it, so a title Linear spaces differently
            // doesn't look like a change to send back.
            title: clean(&s("title").unwrap_or_default()),
            url: s("url").unwrap_or_default(),
            updated: s("updatedAt").as_deref().and_then(parse_time).unwrap_or(0),
            archived: v.get("archivedAt").is_some_and(|a| !a.is_null()),
            assignee: nested("assignee"),
            project: nested("project"),
            done: DONE_TYPES.contains(&state),
            team: nested("team").unwrap_or_default(),
        })
    }
}

/// A project to link a folder to, with one of its teams.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub team_id: String,
    pub team_key: String,
}

/// The states a team's issues move to when checked off, or back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct States {
    pub done: Option<String>,
    pub open: Option<String>,
}

/// The first state of each kind, by the team's own order: Done for done,
/// Todo (or else Backlog, or else In Progress) for not done.
fn pick_states(nodes: &[Value]) -> States {
    let first = |kinds: &[&str]| {
        kinds.iter().find_map(|kind| {
            nodes
                .iter()
                .filter(|n| n.get("type").and_then(Value::as_str) == Some(kind))
                .min_by(|a, b| {
                    let p = |n: &Value| n.get("position").and_then(Value::as_f64).unwrap_or(0.0);
                    p(a).total_cmp(&p(b))
                })
                .and_then(|n| n.get("id").and_then(Value::as_str).map(str::to_string))
        })
    };
    States { done: first(&["completed"]), open: first(&["unstarted", "backlog", "started"]) }
}

/// What a sync read from Linear.
#[derive(Clone, Debug, Default)]
pub struct Fetched {
    pub me: String,
    /// Open issues assigned to you, by linked project.
    pub open: HashMap<String, Vec<Issue>>,
    /// The tracked issues, archived ones included. One that isn't here is
    /// gone, or you can't see it anymore.
    pub by_id: HashMap<String, Issue>,
    pub states: HashMap<String, States>,
    /// A list of open issues filled its page, so there may be more.
    pub truncated: bool,
}

/// A change to make here.
#[derive(Clone, Debug, PartialEq)]
pub enum Local {
    Title(String, String),
    Done(String, bool),
    /// The issue isn't yours, or in the project, anymore.
    Remove(String),
    /// A new issue assigned to you: a to-do for it in `folder`.
    Add { folder: PathBuf, issue: Issue },
}

/// A change to make in Linear.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Create { issue: String, team_id: String, project_id: String, title: String, done: bool },
    Update { issue: String, team_id: String, title: Option<String>, done: Option<bool> },
}

impl Op {
    fn issue(&self) -> &str {
        match self {
            Op::Create { issue, .. } | Op::Update { issue, .. } => issue,
        }
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub local: Vec<Local>,
    pub ops: Vec<Op>,
    /// What to tell you: issues that left the list or came unlinked.
    pub notes: Vec<String>,
}

/// One field, three ways: `here` and `there` against `base`, as at the
/// last sync. Some(true) takes this side's, Some(false) Linear's, None
/// leaves it. When both changed, the later change wins.
fn merge<T: PartialEq>(base: &T, here: &T, there: &T, touched: u64, updated: u64) -> Option<bool> {
    match (here != base, there != base) {
        (false, false) => None,
        (true, false) => Some(true),
        (false, true) => Some(false),
        // Both made the same change.
        (true, true) if here == there => Some(false),
        (true, true) => Some(touched > updated),
    }
}

/// Merges what Linear says with the to-dos here. Updates `state` (what's
/// tracked and dismissed) and returns what to change on each side.
pub fn reconcile(state: &mut State, todos: &[Todo], fetched: &Fetched) -> Plan {
    let mut plan = Plan::default();
    let by_todo: HashMap<&str, &Todo> = todos.iter().map(|t| (t.id.as_str(), t)).collect();
    let me = fetched.me.as_str();
    let mut keep = Vec::new();
    for mut t in std::mem::take(&mut state.tracked) {
        let name = if t.identifier.is_empty() { "An issue".to_string() } else { t.identifier.clone() };
        // Deleted here: the issue stays in Linear, and isn't pulled in again.
        let Some(todo) = by_todo.get(t.todo.as_str()) else {
            if !t.pending {
                state.dismissed.push(t.issue);
            }
            continue;
        };
        let here_done = !todo.is_open();
        let issue = match fetched.by_id.get(&t.issue) {
            Some(issue) => issue,
            None if t.pending => {
                plan.ops.push(Op::Create {
                    issue: t.issue.clone(),
                    team_id: t.team_id.clone(),
                    project_id: t.project_id.clone(),
                    title: todo.text.clone(),
                    done: here_done,
                });
                keep.push(t);
                continue;
            }
            None => {
                plan.notes.push(format!("{name} is gone from Linear. Its to-do stays here."));
                continue;
            }
        };
        if t.pending {
            // Created: what it was made with is the base from here on.
            t.pending = false;
            t.title = issue.title.clone();
            t.done = issue.done;
        }
        t.identifier = issue.identifier.clone();
        t.url = issue.url.clone();
        if issue.archived {
            plan.notes.push(format!("{} was archived in Linear. Its to-do stays here.", issue.identifier));
            continue;
        }
        if issue.assignee.as_deref() != Some(me) || issue.project.as_deref() != Some(t.project_id.as_str()) {
            let why = if issue.assignee.as_deref() != Some(me) { "was assigned to someone else" } else { "moved to another project" };
            plan.notes.push(format!("{} {why}, so it left your to-dos.", issue.identifier));
            plan.local.push(Local::Remove(t.todo.clone()));
            continue;
        }
        let mut push_title = None;
        match merge(&t.title, &todo.text, &issue.title, t.touched, issue.updated) {
            Some(true) => push_title = Some(todo.text.clone()),
            Some(false) => {
                if todo.text != issue.title {
                    plan.local.push(Local::Title(t.todo.clone(), issue.title.clone()));
                }
                t.title = issue.title.clone();
            }
            None => {}
        }
        let mut push_done = None;
        match merge(&t.done, &here_done, &issue.done, t.touched, issue.updated) {
            Some(true) => push_done = Some(here_done),
            Some(false) => {
                if here_done != issue.done {
                    plan.local.push(Local::Done(t.todo.clone(), issue.done));
                }
                t.done = issue.done;
            }
            None => {}
        }
        if push_title.is_some() || push_done.is_some() {
            plan.ops.push(Op::Update { issue: t.issue.clone(), team_id: issue.team.clone(), title: push_title, done: push_done });
        }
        keep.push(t);
    }
    state.tracked = keep;

    let mut still_open: Vec<&str> = Vec::new();
    for link in &state.links {
        let Some(list) = fetched.open.get(&link.project_id) else { continue };
        for issue in list {
            still_open.push(&issue.id);
            let known = state.tracked.iter().any(|t| t.issue == issue.id) || state.dismissed.contains(&issue.id);
            let added = plan.local.iter().any(|l| matches!(l, Local::Add { issue: i, .. } if i.id == issue.id));
            if !known && !added && !issue.archived && !issue.done && issue.assignee.as_deref() == Some(me) {
                plan.local.push(Local::Add { folder: link.folder.clone(), issue: issue.clone() });
            }
        }
    }
    // A dismissed issue that's closed or not yours anymore needn't be kept.
    // Not when a list was cut short: it may just be on a page not read.
    if !fetched.truncated {
        state.dismissed.retain(|id| still_open.contains(&id.as_str()));
    }
    plan
}

/// Applies an issue Linear sent back after a change: both sides now have
/// what it says.
pub fn settle(state: &mut State, issue: &Issue) {
    if let Some(t) = state.tracked.iter_mut().find(|t| t.issue == issue.id) {
        t.pending = false;
        t.identifier = issue.identifier.clone();
        t.url = issue.url.clone();
        t.title = issue.title.clone();
        t.done = issue.done;
    }
}

/// RFC 3339 in UTC, as Linear writes it ("2026-12-21T18:04:05.123Z"), in
/// seconds since 1970.
pub fn parse_time(s: &str) -> Option<u64> {
    let (date, time) = s.split_once('T')?;
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let time = time.trim_end_matches('Z');
    let mut t = time.split(':');
    let (h, min) = (t.next()?.parse::<i64>().ok()?, t.next()?.parse::<i64>().ok()?);
    let sec = t.next()?.split('.').next()?.parse::<i64>().ok()?;
    // Days from 1970-01-01 to the date (Howard Hinnant's days_from_civil).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days * 86_400 + h * 3_600 + min * 60 + sec).ok()
}

// ---- requests ---------------------------------------------------------

pub struct Client {
    url: String,
    key: String,
}

/// Writes a string as a quoted value in a curl config file.
fn curl_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

impl Client {
    pub fn new(key: &str) -> Client {
        let url = std::env::var(URL_ENV).ok().filter(|u| !u.is_empty()).unwrap_or_else(|| API.to_string());
        Client { url, key: key.trim().to_string() }
    }

    /// Runs a query, returning its `data`. The key and the body go to curl
    /// on stdin, as a config file.
    fn post(&self, query: &str, variables: Value) -> Result<Value, String> {
        let body = json!({ "query": query, "variables": variables }).to_string();
        let config = format!(
            "header = {}\nheader = \"Content-Type: application/json\"\ndata-binary = {}\n",
            curl_quote(&format!("Authorization: {}", self.key)),
            curl_quote(&body)
        );
        let mut child = Command::new("curl")
            .args(["-sS", "--max-time", "30", "-w", "\n%{http_code}", "-K", "-"])
            .args(["-H", &format!("User-Agent: huckit/{}", crate::update::VERSION)])
            .arg(&self.url)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("couldn't run curl: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(config.as_bytes()).map_err(|e| format!("couldn't run curl: {e}"))?;
        }
        let out = child.wait_with_output().map_err(|e| format!("couldn't run curl: {e}"))?;
        if !out.status.success() {
            return Err("couldn't reach Linear".into());
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let (body, code) = text.rsplit_once('\n').unwrap_or(("", &text));
        answer(code.trim(), body)
    }
}

/// Linear's answer: its `data`, or why not.
fn answer(code: &str, body: &str) -> Result<Value, String> {
    let parsed: Option<Value> = serde_json::from_str(body).ok();
    let first_error = parsed.as_ref().and_then(|v| v.get("errors")).and_then(Value::as_array).and_then(|e| e.first().cloned());
    let error_code = first_error.as_ref().and_then(|e| e.pointer("/extensions/code")).and_then(Value::as_str).unwrap_or("");
    let message = first_error.as_ref().and_then(|e| e.get("message")).and_then(Value::as_str).unwrap_or("");
    if code == "429" || error_code == "RATELIMITED" {
        return Err("Linear is rate-limiting this key; Huckit will try again later".into());
    }
    let auth = |s: &str| s.to_lowercase().contains("authenticat") || s.to_lowercase().contains("api key");
    if code == "401" || code == "403" || auth(error_code) || auth(message) {
        return Err("Linear didn't accept the API key".into());
    }
    if let Some(e) = &first_error {
        let msg = e.get("message").and_then(Value::as_str).unwrap_or("an error");
        return Err(format!("Linear answered: {msg}"));
    }
    if !code.starts_with('2') {
        return Err(format!("Linear answered {code}"));
    }
    parsed.and_then(|mut v| v.get_mut("data").map(Value::take)).ok_or_else(|| "Linear's answer had no data".into())
}

fn nodes(v: Option<&Value>) -> Vec<Value> {
    v.and_then(|v| v.get("nodes")).and_then(Value::as_array).cloned().unwrap_or_default()
}

/// Who the key belongs to.
pub fn whoami(client: &Client) -> Result<Account, String> {
    let data = client.post("query Viewer { viewer { id name organization { name } } }", json!({}))?;
    let v = data.get("viewer").ok_or("Linear didn't say who the key belongs to")?;
    let s = |p: &str| v.pointer(p).and_then(Value::as_str).map(str::to_string);
    Ok(Account {
        user_id: s("/id").ok_or("Linear didn't say who the key belongs to")?,
        name: s("/name").unwrap_or_default(),
        workspace: s("/organization/name").unwrap_or_default(),
    })
}

/// The workspace's projects that aren't finished, one entry per team.
pub fn projects(client: &Client) -> Result<Vec<Project>, String> {
    let data = client.post(
        "query Projects($first: Int) { projects(first: $first) { nodes { id name completedAt canceledAt teams(first: 20) { nodes { id key } } } } }",
        json!({ "first": 250 }),
    )?;
    let mut list = Vec::new();
    for p in nodes(data.get("projects")) {
        if p.get("completedAt").is_some_and(|v| !v.is_null()) || p.get("canceledAt").is_some_and(|v| !v.is_null()) {
            continue;
        }
        let (Some(id), Some(name)) = (p.get("id").and_then(Value::as_str), p.get("name").and_then(Value::as_str)) else { continue };
        for team in nodes(p.get("teams")) {
            let (Some(team_id), Some(key)) = (team.get("id").and_then(Value::as_str), team.get("key").and_then(Value::as_str)) else { continue };
            list.push(Project { id: id.into(), name: name.into(), team_id: team_id.into(), team_key: key.into() });
        }
    }
    list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.team_key.cmp(&b.team_key)));
    Ok(list)
}

/// One list a sync reads: your open issues in a project, or some of the
/// tracked issues by ID.
#[derive(Clone, Debug, PartialEq)]
enum List {
    Project(String),
    Tracked(Vec<String>),
}

/// A query for some lists, and the states of `teams` teams (those in use).
/// Each list is an alias, l0, l1, …, with its own variable.
///
/// Linear charges 1 point an object and 0.1 a field, times each
/// connection's `first`: about 500 for a list of 100 issues, and 66 a team.
/// Eight lists and a few teams come to about 4,500 of the 10,000 allowed.
fn sync_query(lists: &[List], teams: usize) -> String {
    // A variable that's declared but not used makes the query invalid.
    let mut vars = if lists.is_empty() { Vec::new() } else { vec!["$first: Int".to_string()] };
    let mut parts = vec!["viewer { id }".to_string()];
    if teams > 0 {
        vars.push("$teams: [ID!]".into());
        parts.push(format!("teams(first: {teams}, filter: {{ id: {{ in: $teams }} }}) {{ nodes {{ id states(first: 50) {{ nodes {{ id type position }} }} }} }}"));
    }
    for (i, list) in lists.iter().enumerate() {
        let filter = match list {
            List::Project(_) => {
                vars.push(format!("$v{i}: ID"));
                format!(
                    "filter: {{ project: {{ id: {{ eq: $v{i} }} }}, assignee: {{ isMe: {{ eq: true }} }}, state: {{ type: {{ nin: {done:?} }} }} }}",
                    done = DONE_TYPES
                )
            }
            List::Tracked(_) => {
                vars.push(format!("$v{i}: [ID!]"));
                format!("includeArchived: true, filter: {{ id: {{ in: $v{i} }} }}")
            }
        };
        parts.push(format!("l{i}: issues(first: $first, {filter}) {{ nodes {{ {ISSUE_FIELDS} }} }}"));
    }
    let vars = if vars.is_empty() { String::new() } else { format!("({})", vars.join(", ")) };
    format!("query Sync{vars} {{ {} }}", parts.join(" "))
}

/// Reads what a sync needs, in as many requests as that takes.
pub fn fetch(client: &Client, project_ids: &[String], tracked: &[String], teams: &[String]) -> Result<Fetched, String> {
    let mut lists: Vec<List> = project_ids.iter().map(|p| List::Project(p.clone())).collect();
    lists.extend(tracked.chunks(PAGE).map(|c| List::Tracked(c.to_vec())));
    let mut fetched = Fetched::default();
    // The first request also asks who you are and for the teams' states,
    // even with no lists.
    let batches: Vec<&[List]> = if lists.is_empty() { vec![&[]] } else { lists.chunks(LISTS_PER_QUERY).collect() };
    for (n, batch) in batches.into_iter().enumerate() {
        let with_teams = if n == 0 { teams.len() } else { 0 };
        let mut vars = json!({});
        if !batch.is_empty() {
            vars["first"] = json!(PAGE);
        }
        if with_teams > 0 {
            vars["teams"] = json!(teams);
        }
        for (i, list) in batch.iter().enumerate() {
            vars[format!("v{i}")] = match list {
                List::Project(id) => json!(id),
                List::Tracked(ids) => json!(ids),
            };
        }
        let data = client.post(&sync_query(batch, with_teams), vars)?;
        parse_into(&mut fetched, &data, batch)?;
    }
    Ok(fetched)
}

fn parse_into(fetched: &mut Fetched, data: &Value, lists: &[List]) -> Result<(), String> {
    fetched.me = data.pointer("/viewer/id").and_then(Value::as_str).ok_or("Linear didn't say who you are")?.to_string();
    for (i, list) in lists.iter().enumerate() {
        let issues: Vec<Issue> = nodes(data.get(format!("l{i}"))).iter().filter_map(Issue::from_json).collect();
        match list {
            List::Project(id) => {
                fetched.truncated |= issues.len() >= PAGE;
                fetched.open.insert(id.clone(), issues);
            }
            List::Tracked(_) => fetched.by_id.extend(issues.into_iter().map(|i| (i.id.clone(), i))),
        }
    }
    for team in nodes(data.get("teams")) {
        if let Some(id) = team.get("id").and_then(Value::as_str) {
            fetched.states.insert(id.to_string(), pick_states(&nodes(team.get("states"))));
        }
    }
    Ok(())
}

/// Makes one change in Linear, returning the issue as it is after.
pub fn run(client: &Client, op: &Op, states: &HashMap<String, States>, me: &str) -> Result<Issue, String> {
    let state_for = |team: &str, done: bool| {
        let s = states.get(team);
        let id = if done { s.and_then(|s| s.done.clone()) } else { s.and_then(|s| s.open.clone()) };
        id.ok_or_else(|| format!("the team has no {} state", if done { "done" } else { "to-do" }))
    };
    let (query, vars, key) = match op {
        Op::Create { issue, team_id, project_id, title, done } => {
            let mut input = json!({ "id": issue, "teamId": team_id, "projectId": project_id, "title": title, "assigneeId": me });
            if *done {
                input["stateId"] = json!(state_for(team_id, true)?);
            }
            (format!("mutation Create($input: IssueCreateInput!) {{ issueCreate(input: $input) {{ success issue {{ {ISSUE_FIELDS} }} }} }}"), json!({ "input": input }), "issueCreate")
        }
        Op::Update { issue, team_id, title, done } => {
            let mut input = json!({});
            if let Some(title) = title {
                input["title"] = json!(title);
            }
            if let Some(done) = done {
                input["stateId"] = json!(state_for(team_id, *done)?);
            }
            (
                format!("mutation Update($id: String!, $input: IssueUpdateInput!) {{ issueUpdate(id: $id, input: $input) {{ success issue {{ {ISSUE_FIELDS} }} }} }}"),
                json!({ "id": issue, "input": input }),
                "issueUpdate",
            )
        }
    };
    let data = client.post(&query, vars)?;
    data.get(key).and_then(|p| p.get("issue")).and_then(Issue::from_json).ok_or_else(|| "Linear didn't send the issue back".into())
}

// ---- the key ----------------------------------------------------------

/// A test copy (its own data folder) keeps the key in a file there, so it
/// never touches the real one.
fn key_file() -> Option<PathBuf> {
    crate::state::custom_data_dir().then(|| crate::state::data_dir().join("linear-key"))
}

pub fn load_key() -> Result<Option<String>, String> {
    if let Some(path) = key_file() {
        return match std::fs::read_to_string(path) {
            Ok(k) => Ok(Some(k.trim().to_string()).filter(|k| !k.is_empty())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.to_string()),
        };
    }
    keychain::get()
}

pub fn save_key(key: &str) -> Result<(), String> {
    if let Some(path) = key_file() {
        use std::os::unix::fs::OpenOptionsExt;
        let _ = std::fs::remove_file(&path);
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).map_err(|e| e.to_string())?;
        return f.write_all(key.as_bytes()).map_err(|e| e.to_string());
    }
    keychain::set(key)
}

pub fn delete_key() {
    match key_file() {
        Some(path) => {
            let _ = std::fs::remove_file(path);
        }
        None => keychain::delete(),
    }
}

#[cfg(target_os = "macos")]
mod keychain {
    use super::{KEYCHAIN_ACCOUNT, KEYCHAIN_SERVICE};
    use security_framework::passwords;

    pub fn get() -> Result<Option<String>, String> {
        // errSecItemNotFound
        const NOT_FOUND: i32 = -25300;
        match passwords::get_generic_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT) {
            Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(|_| "The saved Linear key isn't text.".to_string()),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn set(key: &str) -> Result<(), String> {
        passwords::set_generic_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT, key.as_bytes()).map_err(|e| e.to_string())
    }

    pub fn delete() {
        let _ = passwords::delete_generic_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT);
    }
}

#[cfg(not(target_os = "macos"))]
mod keychain {
    pub fn get() -> Result<Option<String>, String> {
        Err("There's no keychain here.".into())
    }
    pub fn set(_key: &str) -> Result<(), String> {
        Err("There's no keychain here.".into())
    }
    pub fn delete() {}
}

// ---- the app's side ---------------------------------------------------

/// The projects for the link dialog, while they load and after.
pub enum Projects {
    Loading,
    Loaded(Vec<Project>),
    Failed(String),
}

/// What a tick did that the app shows or saves.
#[derive(Default)]
pub struct Tick {
    pub todos_changed: bool,
    pub notes: Vec<String>,
    /// A connect attempt finished: who it's connected as, or why not.
    pub connected: Option<Result<Account, String>>,
}

pub struct Linear {
    pub state: State,
    path: Option<PathBuf>,
    key: Option<String>,
    /// Why the saved key couldn't be read.
    pub key_error: Option<String>,
    fetching: Option<Receiver<Result<Fetched, String>>>,
    pushing: Option<Receiver<Vec<Result<Issue, String>>>>,
    connecting: Option<Receiver<Result<(Account, String), String>>>,
    loading: Option<Receiver<Result<Vec<Project>, String>>>,
    pub projects: Option<Projects>,
    states: HashMap<String, States>,
    last_sync: Option<Instant>,
    soon: Option<Instant>,
    /// The last sync's error, until one works.
    pub error: Option<String>,
    pub synced_at: Option<SystemTime>,
}

impl Linear {
    pub fn load() -> Linear {
        let path = crate::state::data_dir().join("linear.json");
        let state = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let state: State = state;
        // Only look in the keychain once connected.
        let (key, key_error) = match state.account.as_ref().map(|_| load_key()) {
            None => (None, None),
            Some(Ok(k)) => (k, None),
            Some(Err(e)) => (None, Some(e)),
        };
        Linear {
            state,
            path: Some(path),
            key,
            key_error,
            fetching: None,
            pushing: None,
            connecting: None,
            loading: None,
            projects: None,
            states: HashMap::new(),
            last_sync: None,
            soon: Some(Instant::now()),
            error: None,
            synced_at: None,
        }
    }

    pub fn save(&self) {
        let Some(path) = &self.path else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("json.tmp");
        if let Ok(json) = serde_json::to_string_pretty(&self.state)
            && std::fs::write(&tmp, json).is_ok()
        {
            let _ = std::fs::rename(tmp, path);
        }
    }

    /// Connected: there's a key, and Linear said whose it is.
    pub fn connected(&self) -> Option<&Account> {
        self.state.account.as_ref().filter(|_| self.key.is_some())
    }

    pub fn connecting(&self) -> bool {
        self.connecting.is_some()
    }

    pub fn busy(&self) -> bool {
        self.fetching.is_some() || self.pushing.is_some()
    }

    /// Checks a pasted key with Linear; `tick` reports how it went.
    pub fn connect(&mut self, key: &str) {
        let key = key.trim().to_string();
        if key.is_empty() || self.connecting.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = whoami(&Client::new(&key)).map(|a| (a, key));
            let _ = tx.send(result);
        });
        self.connecting = Some(rx);
    }

    /// Forgets the key, the account and what's linked. The to-dos stay.
    pub fn disconnect(&mut self) {
        delete_key();
        self.key = None;
        self.state = State::default();
        self.error = None;
        self.synced_at = None;
        self.projects = None;
        self.save();
    }

    /// Starts loading the projects for the link dialog.
    pub fn load_projects(&mut self) {
        let Some(key) = self.key.clone() else { return };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(projects(&Client::new(&key)));
        });
        self.loading = Some(rx);
        self.projects = Some(Projects::Loading);
    }

    pub fn link(&mut self, folder: &Path, project: &Project) {
        self.state.links.retain(|l| l.folder != folder);
        self.state.links.push(Link {
            folder: folder.to_path_buf(),
            project_id: project.id.clone(),
            project: project.name.clone(),
            team_id: project.team_id.clone(),
        });
        self.save();
        self.nudge();
    }

    /// Stops syncing a folder. Its to-dos stay, unlinked.
    pub fn unlink(&mut self, folder: &Path, todos: &Todos) {
        self.state.links.retain(|l| l.folder != folder);
        let in_folder = |id: &str| todos.get(id).is_some_and(|t| t.folder == folder);
        self.state.tracked.retain(|t| !in_folder(&t.todo));
        self.save();
    }

    /// A to-do changed here: sync soon, and let this side win if Linear
    /// changed it too, until then.
    pub fn touched(&mut self, todo: &str) {
        if let Some(t) = self.state.tracked.iter_mut().find(|t| t.todo == todo) {
            t.touched = now_secs();
            self.save();
            self.nudge();
        }
    }

    /// Makes an issue for a to-do, in its folder's project, assigned to you.
    pub fn send(&mut self, todo: &Todo) -> Result<(), String> {
        let link = self.state.link_for(&todo.folder).ok_or("Its folder isn't linked to a Linear project")?.clone();
        if self.state.tracked_for(&todo.id).is_some() {
            return Ok(());
        }
        self.state.tracked.push(Tracked {
            todo: todo.id.clone(),
            issue: uuid::Uuid::new_v4().to_string(),
            identifier: String::new(),
            url: String::new(),
            project_id: link.project_id,
            team_id: link.team_id,
            title: todo.text.clone(),
            done: !todo.is_open(),
            pending: true,
            touched: now_secs(),
        });
        self.save();
        self.nudge();
        Ok(())
    }

    /// Sync soon: something changed here, or the window came to the front.
    pub fn nudge(&mut self) {
        let at = Instant::now() + SOON;
        self.soon = Some(self.soon.map_or(at, |s| s.min(at)));
    }

    /// Picks up finished requests and starts the next sync when it's due.
    pub fn tick(&mut self, todos: &mut Todos) -> Tick {
        let mut out = Tick::default();
        if let Some(rx) = &self.connecting {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.connecting = None,
                Ok(result) => {
                    self.connecting = None;
                    out.connected = Some(match result {
                        Ok((account, key)) => match save_key(&key) {
                            Ok(()) => {
                                // Another workspace's links mean nothing here.
                                if self.state.account.as_ref().is_some_and(|a| a.user_id != account.user_id) {
                                    self.state = State::default();
                                }
                                self.state.account = Some(account.clone());
                                self.key = Some(key);
                                self.key_error = None;
                                self.error = None;
                                self.save();
                                self.nudge();
                                Ok(account)
                            }
                            Err(e) => Err(format!("couldn't keep the key in the keychain: {e}")),
                        },
                        Err(e) => Err(e),
                    });
                }
            }
        }
        if let Some(rx) = &self.loading {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.loading = None,
                Ok(result) => {
                    self.loading = None;
                    self.projects = Some(match result {
                        Ok(list) => Projects::Loaded(list),
                        Err(e) => Projects::Failed(e),
                    });
                }
            }
        }
        if let Some(rx) = &self.pushing {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.pushing = None,
                Ok(results) => {
                    self.pushing = None;
                    for result in results {
                        match result {
                            Ok(issue) => settle(&mut self.state, &issue),
                            Err(e) => {
                                if self.error.is_none() {
                                    out.notes.push(e.clone());
                                }
                                self.error = Some(e);
                            }
                        }
                    }
                    self.save();
                }
            }
        }
        if let Some(rx) = &self.fetching {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.fetching = None,
                Ok(Err(e)) => {
                    self.fetching = None;
                    // Said once, not every minute while it lasts.
                    if self.error.is_none() {
                        out.notes.push(format!("Couldn't sync with Linear: {e}"));
                    }
                    self.error = Some(e);
                }
                Ok(Ok(fetched)) => {
                    self.fetching = None;
                    self.error = None;
                    self.synced_at = Some(SystemTime::now());
                    self.apply(fetched, todos, &mut out);
                }
            }
        }
        let due = self.last_sync.is_none_or(|t| t.elapsed() >= EVERY) || self.soon.is_some_and(|s| Instant::now() >= s);
        let work = !self.state.links.is_empty() || !self.state.tracked.is_empty();
        if due && work && !self.busy() && self.connected().is_some()
            && let Some(key) = self.key.clone()
        {
            self.last_sync = Some(Instant::now());
            self.soon = None;
            let projects: Vec<String> = self.state.links.iter().map(|l| l.project_id.clone()).collect();
            let tracked: Vec<String> = self.state.tracked.iter().map(|t| t.issue.clone()).collect();
            let mut teams: Vec<String> = self.state.links.iter().map(|l| l.team_id.clone()).chain(self.state.tracked.iter().map(|t| t.team_id.clone())).collect();
            teams.sort();
            teams.dedup();
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(fetch(&Client::new(&key), &projects, &tracked, &teams));
            });
            self.fetching = Some(rx);
        }
        out
    }

    fn apply(&mut self, fetched: Fetched, todos: &mut Todos, out: &mut Tick) {
        let plan = reconcile(&mut self.state, &todos.items, &fetched);
        for change in plan.local {
            out.todos_changed = true;
            match change {
                Local::Title(id, title) => {
                    todos.edit(&id, &title);
                }
                Local::Done(id, done) => {
                    todos.set_done(&id, done);
                }
                Local::Remove(id) => {
                    todos.remove(&id);
                }
                Local::Add { folder, issue } => {
                    let Some(link) = self.state.link_for(&folder).cloned() else { continue };
                    // A to-do here by the same name, such as one left by
                    // unlinking the folder, is that issue's: link it rather
                    // than list the issue twice.
                    let tracked: Vec<&str> = self.state.tracked.iter().map(|t| t.todo.as_str()).collect();
                    let same = todos.items.iter().find(|t| t.folder == folder && t.is_open() && t.text == issue.title && !tracked.contains(&t.id.as_str()));
                    let id = match same {
                        Some(t) => t.id.clone(),
                        None => match todos.add(&folder, &issue.title, None) {
                            Some(id) => id,
                            None => {
                                // No title to list: don't try again each sync.
                                self.state.dismissed.push(issue.id.clone());
                                continue;
                            }
                        },
                    };
                    self.state.tracked.push(Tracked {
                        todo: id,
                        issue: issue.id.clone(),
                        identifier: issue.identifier.clone(),
                        url: issue.url.clone(),
                        project_id: link.project_id,
                        team_id: issue.team.clone(),
                        title: issue.title.clone(),
                        done: false,
                        pending: false,
                        touched: 0,
                    });
                }
            }
        }
        out.notes.extend(plan.notes);
        self.states = fetched.states.clone();
        self.save();
        if plan.ops.is_empty() {
            return;
        }
        let Some(key) = self.key.clone() else { return };
        let (states, me, ops) = (self.states.clone(), fetched.me.clone(), plan.ops);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let client = Client::new(&key);
            let results = ops
                .iter()
                .map(|op| run(&client, op, &states, &me).map_err(|e| format!("couldn't update {} in Linear: {e}", short(op.issue()))))
                .collect();
            let _ = tx.send(results);
        });
        self.pushing = Some(rx);
    }

    /// For the debug snapshot. Never the key.
    pub fn describe(&self) -> String {
        format!(
            "connected={:?} key={} busy={} error={:?} links={:?} tracked={:?} dismissed={}",
            self.connected().map(|a| format!("{} @ {}", a.name, a.workspace)),
            self.key.is_some(),
            self.busy(),
            self.error,
            self.state.links.iter().map(|l| format!("{} -> {}", crate::state::folder_name(&l.folder), l.project)).collect::<Vec<_>>(),
            self.state.tracked.iter().map(|t| format!("{} {} pending={}", t.identifier, t.title, t.pending)).collect::<Vec<_>>(),
            self.state.dismissed.len(),
        )
    }
}

fn short(id: &str) -> &str {
    &id[..id.len().min(8)]
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "me";

    fn issue(id: &str, title: &str) -> Issue {
        Issue {
            id: id.into(),
            identifier: format!("DUB-{id}"),
            title: title.into(),
            url: format!("https://linear.app/x/issue/DUB-{id}"),
            updated: 100,
            archived: false,
            assignee: Some(ME.into()),
            project: Some("P".into()),
            done: false,
            team: "T".into(),
        }
    }

    fn todo(id: &str, text: &str, done: bool) -> Todo {
        Todo {
            id: id.into(),
            folder: PathBuf::from("/r"),
            text: text.into(),
            created: 1,
            done: done.then_some(2),
            session: None,
            cwd: None,
        }
    }

    fn tracked(todo: &str, issue: &str, title: &str, done: bool) -> Tracked {
        Tracked {
            todo: todo.into(),
            issue: issue.into(),
            identifier: format!("DUB-{issue}"),
            url: String::new(),
            project_id: "P".into(),
            team_id: "T".into(),
            title: title.into(),
            done,
            pending: false,
            touched: 0,
        }
    }

    fn state(tracked: Vec<Tracked>) -> State {
        State {
            account: None,
            links: vec![Link { folder: PathBuf::from("/r"), project_id: "P".into(), project: "Proj".into(), team_id: "T".into() }],
            tracked,
            dismissed: Vec::new(),
        }
    }

    fn fetched(open: Vec<Issue>, by_id: Vec<Issue>) -> Fetched {
        Fetched {
            me: ME.into(),
            open: HashMap::from([("P".to_string(), open)]),
            by_id: by_id.into_iter().map(|i| (i.id.clone(), i)).collect(),
            states: HashMap::new(),
            truncated: false,
        }
    }

    #[test]
    fn new_issues_assigned_to_you_become_todos() {
        let mut st = state(vec![]);
        let mut other = issue("2", "not mine");
        other.assignee = Some("someone".into());
        let plan = reconcile(&mut st, &[], &fetched(vec![issue("1", "fix the detach"), other], vec![]));
        assert_eq!(plan.local, [Local::Add { folder: PathBuf::from("/r"), issue: issue("1", "fix the detach") }]);
        assert!(plan.ops.is_empty());
    }

    #[test]
    fn a_change_on_one_side_goes_to_the_other() {
        // Renamed here, checked off in Linear.
        let mut st = state(vec![tracked("a", "1", "old", false)]);
        let mut there = issue("1", "old");
        there.done = true;
        let plan = reconcile(&mut st, &[todo("a", "new", false)], &fetched(vec![], vec![there]));
        assert_eq!(plan.local, [Local::Done("a".into(), true)]);
        assert_eq!(plan.ops, [Op::Update { issue: "1".into(), team_id: "T".into(), title: Some("new".into()), done: None }]);
        // The base moves to what was pulled; what was pushed waits for Linear's answer.
        assert_eq!((st.tracked[0].title.as_str(), st.tracked[0].done), ("old", true));
        // Nothing changed: nothing to do.
        let mut st = state(vec![tracked("a", "1", "same", false)]);
        let plan = reconcile(&mut st, &[todo("a", "same", false)], &fetched(vec![issue("1", "same")], vec![issue("1", "same")]));
        assert_eq!(plan, Plan::default());
    }

    #[test]
    fn when_both_changed_the_later_wins() {
        let mut there = issue("1", "theirs");
        there.updated = 500;
        let mut t = tracked("a", "1", "base", false);
        t.touched = 400;
        let mut st = state(vec![t.clone()]);
        let plan = reconcile(&mut st, &[todo("a", "mine", false)], &fetched(vec![], vec![there.clone()]));
        assert_eq!(plan.local, [Local::Title("a".into(), "theirs".into())]);
        t.touched = 600;
        let mut st = state(vec![t]);
        let plan = reconcile(&mut st, &[todo("a", "mine", false)], &fetched(vec![], vec![there]));
        assert!(plan.local.is_empty());
        assert_eq!(plan.ops.len(), 1);
    }

    #[test]
    fn reassigned_or_moved_issues_leave_and_gone_ones_unlink() {
        let mut theirs = issue("1", "x");
        theirs.assignee = Some("dana".into());
        let mut moved = issue("2", "y");
        moved.project = Some("Q".into());
        let mut archived = issue("3", "z");
        archived.archived = true;
        let mut st = state(vec![tracked("a", "1", "x", false), tracked("b", "2", "y", false), tracked("c", "3", "z", false), tracked("d", "4", "w", false)]);
        let todos = [todo("a", "x", false), todo("b", "y", false), todo("c", "z", false), todo("d", "w", false)];
        let plan = reconcile(&mut st, &todos, &fetched(vec![], vec![theirs, moved, archived]));
        assert_eq!(plan.local, [Local::Remove("a".into()), Local::Remove("b".into())]);
        assert_eq!(plan.notes.len(), 4);
        assert!(st.tracked.is_empty());
    }

    #[test]
    fn deleting_here_dismisses_the_issue() {
        let mut st = state(vec![tracked("a", "1", "x", false)]);
        let open = vec![issue("1", "x")];
        let plan = reconcile(&mut st, &[], &fetched(open.clone(), open.clone()));
        assert!(plan.local.is_empty(), "{plan:?}");
        assert_eq!(st.dismissed, ["1"]);
        // Still open: stays dismissed. Closed: forgotten.
        reconcile(&mut st, &[], &fetched(open.clone(), vec![]));
        assert_eq!(st.dismissed, ["1"]);
        reconcile(&mut st, &[], &fetched(vec![], vec![]));
        assert!(st.dismissed.is_empty());
    }

    #[test]
    fn sent_todos_are_created_once() {
        let mut t = tracked("a", "new-id", "ship it", false);
        t.pending = true;
        t.identifier.clear();
        let mut st = state(vec![t]);
        let plan = reconcile(&mut st, &[todo("a", "ship it", false)], &fetched(vec![], vec![]));
        assert_eq!(
            plan.ops,
            [Op::Create { issue: "new-id".into(), team_id: "T".into(), project_id: "P".into(), title: "ship it".into(), done: false }]
        );
        assert!(st.tracked[0].pending);
        // An earlier attempt went through after all: it's in Linear now.
        let made = issue("new-id", "ship it");
        let plan = reconcile(&mut st, &[todo("a", "ship it", false)], &fetched(vec![made.clone()], vec![made]));
        assert!(plan.ops.is_empty() && plan.local.is_empty(), "{plan:?}");
        assert!(!st.tracked[0].pending);
        assert_eq!(st.tracked[0].identifier, "DUB-new-id");
    }

    #[test]
    fn settle_takes_linears_answer() {
        let mut st = state(vec![tracked("a", "1", "old", false)]);
        let mut done = issue("1", "new");
        done.done = true;
        settle(&mut st, &done);
        assert_eq!((st.tracked[0].title.as_str(), st.tracked[0].done), ("new", true));
    }

    #[test]
    fn parses_linears_times() {
        assert_eq!(parse_time("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(parse_time("2026-12-21T18:04:05.123Z"), Some(1_797_876_245));
        assert_eq!(parse_time("2000-03-01T00:00:00Z"), Some(951_868_800));
        assert_eq!(parse_time("nope"), None);
    }

    #[test]
    fn reads_a_sync_answer() {
        let data = json!({
            "viewer": { "id": "me" },
            "l1": { "nodes": [{ "id": "1", "identifier": "DUB-1", "title": "  two  spaces ", "url": "u", "updatedAt": "1970-01-01T00:01:40.000Z",
                "archivedAt": null, "assignee": { "id": "me" }, "project": { "id": "P" }, "state": { "type": "canceled" }, "team": { "id": "T" } }] },
            "l0": { "nodes": [] },
            "teams": { "nodes": [{ "id": "T", "states": { "nodes": [
                { "id": "s-done2", "type": "completed", "position": 5.0 },
                { "id": "s-done", "type": "completed", "position": 4.0 },
                { "id": "s-backlog", "type": "backlog", "position": 0.0 },
                { "id": "s-todo", "type": "unstarted", "position": 1.0 }
            ] } }] }
        });
        let mut f = Fetched::default();
        parse_into(&mut f, &data, &[List::Project("P".into()), List::Tracked(vec!["1".into()])]).unwrap();
        let i = &f.by_id["1"];
        assert!(i.done && !i.archived && i.updated == 100 && i.assignee.as_deref() == Some("me"));
        assert_eq!(i.title, "two spaces");
        assert_eq!(f.states["T"], States { done: Some("s-done".into()), open: Some("s-todo".into()) });
        assert!(f.open["P"].is_empty() && !f.truncated);
    }

    #[test]
    fn a_title_spaced_differently_isnt_sent_back() {
        // Pulled in, then synced twice more: nothing goes to Linear.
        let raw = json!({ "id": "1", "title": "Fix  the\tdetach ", "assignee": { "id": ME }, "project": { "id": "P" }, "state": { "type": "unstarted" }, "team": { "id": "T" } });
        let there = Issue::from_json(&raw).unwrap();
        let mut st = state(vec![]);
        let plan = reconcile(&mut st, &[], &fetched(vec![there.clone()], vec![]));
        assert!(matches!(&plan.local[..], [Local::Add { .. }]));
        let mut todos = Todos::in_memory();
        let id = todos.add(Path::new("/r"), &there.title, None).unwrap();
        st.tracked.push(Tracked { todo: id, issue: "1".into(), title: there.title.clone(), ..tracked("", "1", "", false) });
        for _ in 0..2 {
            let plan = reconcile(&mut st, &todos.items, &fetched(vec![there.clone()], vec![there.clone()]));
            assert_eq!(plan, Plan::default());
        }
    }

    #[test]
    fn errors_say_what_went_wrong() {
        // What Linear sends for a missing or wrong key.
        let refused = r#"{"errors":[{"message":"Authentication required, not authenticated","extensions":{"type":"authentication error","code":"AUTHENTICATION_ERROR","statusCode":401,"userError":true,"userPresentableMessage":"You need to authenticate to access this operation.","meta":{},"http":{"status":401}}}]}"#;
        assert!(answer("401", refused).unwrap_err().contains("API key"));
        assert!(answer("429", "").unwrap_err().contains("rate"));
        assert!(answer("200", r#"{"errors":[{"message":"Entity not found"}],"data":null}"#).unwrap_err().contains("Entity not found"));
        assert_eq!(answer("200", r#"{"data":{"x":1}}"#).unwrap(), json!({"x": 1}));
    }

    #[test]
    fn curl_config_quotes_survive() {
        assert_eq!(curl_quote(r#"{"a":"b\nc"}"#), r#""{\"a\":\"b\\nc\"}""#);
    }

    #[test]
    fn sync_query_asks_for_each_list() {
        let q = sync_query(&[List::Project("P".into()), List::Tracked(vec!["1".into()])], 2);
        assert!(q.starts_with("query Sync($first: Int, $teams: [ID!], $v0: ID, $v1: [ID!])"), "{q}");
        assert!(q.contains("teams(first: 2,"));
        assert!(q.contains("l1: issues(first: $first, includeArchived: true") && q.contains(r#"nin: ["completed", "canceled", "duplicate"]"#));
        assert_eq!(sync_query(&[], 0), "query Sync { viewer { id } }");
        assert!(sync_query(&[], 1).starts_with("query Sync($teams: [ID!])"));
    }
}
